//! Same-origin, optional native administration. No bot work is driven by HTTP polling.
mod activity;
mod console;
mod files;
pub(crate) use files::Folder;
pub(super) mod password;
mod security;
mod session;
pub(crate) use session::send_runtime_test;
#[cfg(test)]
mod tests;

use self::{
    files::{script_name, Files},
    security::{Admin, Denial, Origin},
    session::{Controller, Coordinator, Request as Operation, PROFILE},
};
use crate::{config::Configuration, Host, Result};
use axum::{
    body::to_bytes,
    extract::{Request, State as AxumState},
    http::{header, HeaderMap, HeaderValue, Method, StatusCode},
    response::{IntoResponse, Response},
    Extension, Json, Router,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use hyper_util::{
    rt::{TokioIo, TokioTimer},
    service::TowerToHyperService,
};
use sculk_auth_client::{Prepared, Progress};
use sculk_bot::RoomId;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    net::{IpAddr, SocketAddr},
    path::{Path, PathBuf},
    process::ExitCode,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::{
    net::TcpListener,
    sync::{watch, Semaphore},
    task::JoinSet,
};
use zeroize::{Zeroize, Zeroizing};

const INDEX: &str = include_str!("assets/index.html");
const STYLES: &str = include_str!("assets/style.css");
const SCRIPT: &str = include_str!("assets/app.js");
const FONT_REGULAR: &[u8] = include_bytes!("assets/JetBrainsMono-Regular.woff2");
const FONT_BOLD: &[u8] = include_bytes!("assets/JetBrainsMono-Bold.woff2");
const FONT_LICENSE: &str = include_str!("assets/JetBrainsMono-OFL.txt");
const BODY_LIMIT: usize = 96 * 1024;
const RAW_SCRIPT_LIMIT: usize = 65_536;
const OPERATING_ROOM_LIMIT: usize = 16;

struct State {
    root: PathBuf,
    config: Configuration,
    config_name: String,
    files: Files,
    origin: Origin,
    admin: Admin,
    coordinator: Coordinator,
    activity: Arc<activity::Activity>,
    changes: tokio::sync::Mutex<()>,
    browser_command: tokio::sync::Mutex<()>,
    preflight: Mutex<Preflight>,
    account_request: Mutex<Option<AccountRequest>>,
    started: Instant,
    shutdown: watch::Receiver<bool>,
}

impl State {
    fn runtime_config(&self) -> Result<Configuration> {
        let config = Configuration::read(&self.root.join(&self.config_name))?;
        if config.bot.scripts != self.config.bot.scripts {
            return Err("restart web management after changing scripts directory".into());
        }
        Ok(config)
    }
}

#[derive(Default)]
struct Preflight {
    running: bool,
    last: Option<Instant>,
    started_at: Option<u64>,
    finished_at: Option<u64>,
    result: Option<&'static str>,
}

#[derive(Debug)]
struct ApiError(StatusCode, &'static str);
type Api<T = Value> = std::result::Result<T, ApiError>;

impl ApiError {
    fn bad(label: &'static str) -> Self {
        Self(StatusCode::BAD_REQUEST, label)
    }
    fn conflict(label: &'static str) -> Self {
        Self(StatusCode::CONFLICT, label)
    }
    fn unavailable(label: &'static str) -> Self {
        Self(StatusCode::UNPROCESSABLE_ENTITY, label)
    }
    fn denied() -> Self {
        Self(StatusCode::FORBIDDEN, "request-not-authorized")
    }
    fn too_soon(label: &'static str) -> Self {
        Self(StatusCode::TOO_MANY_REQUESTS, label)
    }
    fn internal() -> Self {
        Self(
            StatusCode::INTERNAL_SERVER_ERROR,
            "private-operation-failed",
        )
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({"error":self.1}))).into_response()
    }
}

pub(super) fn launch(path: &Path) -> Result<ExitCode> {
    let host = Host::load(path)?;
    if !host.config.web.enabled {
        return Err("explicitly enable [web] in sculk.toml before starting the listener".into());
    }
    let bind = SocketAddr::new(host.config.web.bind, host.config.web.port);
    let origin = Origin::load(&host.config.web)?;
    let root = std::path::absolute(host.directory)?;
    let config_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("web requires a UTF-8 config filename")?
        .to_owned();
    let files = Files::open(&root, &host.config.bot.scripts)?;
    let (admin, setup_token) =
        Admin::open(&files.private, host.config.web.session_timeout_minutes)?;
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async move {
            let (_signal, cancel) = sculk_auth_client::signal_channel()?;
            let listener = TcpListener::bind(bind).await?;
            let state = Arc::new(State {
                root,
                config: host.config,
                config_name,
                files,
                origin,
                admin,
                coordinator: Coordinator::default(),
                activity: Arc::default(),
                changes: tokio::sync::Mutex::new(()),
                browser_command: tokio::sync::Mutex::new(()),
                preflight: Mutex::new(Preflight::default()),
                account_request: Mutex::default(),
                started: Instant::now(),
                shutdown: cancel.clone(),
            });
            state.activity.record("info", "management", "started");
            println!(
                "Sculk Web listening on {bind} ({}).",
                crate::build_version::display()
            );
            if let Some(setup) = setup_token {
                println!(
                    "Private console only. Administrator setup token (10 minutes, one use): {}",
                    *setup
                );
            }
            let console_state = state.clone();
            let server = tokio::runtime::Handle::current();
            let console = crate::admin_command::spawn(move |input| {
                console::run(console_state, input, server)
            })?;
            let result = serve(listener, state, cancel).await;
            console.send_replace(true);
            result?;
            Ok(ExitCode::SUCCESS)
        })
}

async fn serve(
    listener: TcpListener,
    state: Arc<State>,
    mut cancel: watch::Receiver<bool>,
) -> Result<()> {
    let router = Router::new().fallback(dispatch).with_state(state.clone());
    let limit = Arc::new(Semaphore::new(24));
    let mut workers = JoinSet::new();
    let outcome = loop {
        tokio::select! { biased;
            _ = crate::live::wait_cancel(&mut cancel) => break Ok(()),
            _ = workers.join_next(), if !workers.is_empty() => {},
            connection = listener.accept() => {
                let (socket, address) = match connection { Ok(conn)=>conn, Err(error)=>break Err(error.into()) };
                let Ok(slot) = limit.clone().try_acquire_owned() else { continue; };
                let svc = TowerToHyperService::new(router.clone().layer(Extension(address.ip())));
                workers.spawn(async move {
                    let _slot = slot;
                    let connection = hyper::server::conn::http1::Builder::new()
                        .keep_alive(false)
                        .timer(TokioTimer::new())
                        .header_read_timeout(Duration::from_secs(5))
                        .max_headers(32)
                        .max_buf_size(32 * 1024)
                        .serve_connection(TokioIo::new(socket), svc);
                    let _ = tokio::time::timeout(Duration::from_secs(75),connection).await;
                });
            }
        }
    };
    drop(listener);
    state.coordinator.cancel();
    workers.shutdown().await;
    let drained = tokio::time::timeout(Duration::from_secs(8), async {
        while state.coordinator.pending() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await;
    if drained.is_err() {
        return Err("web was stopped before live shutdown could be confirmed".into());
    }
    println!("Sculk Web stopped.");
    outcome
}

async fn dispatch(
    AxumState(state): AxumState<Arc<State>>,
    Extension(peer): Extension<IpAddr>,
    request: Request,
) -> Response {
    let is_get = request.method() == Method::GET;
    let is_post = request.method() == Method::POST;
    let mut response = if !is_get && !is_post {
        ApiError(StatusCode::METHOD_NOT_ALLOWED, "method-not-allowed").into_response()
    } else if !state.origin.accepts(peer, request.headers(), is_post) {
        ApiError::denied().into_response()
    } else {
        match route(state, request).await {
            Ok(response) => response,
            Err(error) => error.into_response(),
        }
    };
    for (name,value) in [
        ("cache-control","no-store"),
        ("content-security-policy","default-src 'none'; script-src 'self'; style-src 'self'; font-src 'self'; connect-src 'self'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'"),
        ("referrer-policy","no-referrer"),
        ("x-content-type-options","nosniff"),
        ("x-frame-options","DENY"),
        ("cross-origin-resource-policy","same-origin"),
        ("permissions-policy","camera=(), microphone=(), geolocation=()"),
    ] {
        response.headers_mut().insert(header::HeaderName::from_static(name),HeaderValue::from_static(value));
    }
    response
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LoginBody {
    password: Zeroizing<String>,
    setup: Option<Zeroizing<String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PasswordChange {
    current: Zeroizing<String>,
    password: Zeroizing<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StartBody {
    email: String,
    password: Zeroizing<String>,
    room: String,
    account_approved: bool,
    room_approved: bool,
    recovery_review: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Confirm {
    confirm: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SelectRoom {
    room: String,
    confirm: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Activate {
    writes: bool,
    confirm: bool,
    trigger: Option<Zeroizing<String>>,
    rooms: Option<Vec<String>>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RoomToggle {
    room: String,
    enabled: bool,
    confirm: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SendReview {
    text: Zeroizing<String>,
    room: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SendConfirm {
    ticket: Zeroizing<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Edit {
    name: String,
    text: String,
    version: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rename {
    name: String,
    to: String,
    version: String,
    confirm: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Remove {
    name: String,
    version: String,
    confirm: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OpenScript {
    name: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BotPolicy {
    writes: bool,
    member_directory: Option<bool>,
    prefixes: Option<Vec<String>>,
    confirm: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    settings: Value,
    key: Option<String>,
    trust_approved: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReferenceProfile {
    email: String,
    confirm: bool,
}

// The public-source key is an explicit, version-pinned reference preset, not
// an independently authenticated current production key. Never auto-accept
// it without the operator's separate approval.
const REFERENCE_KEY: &[u8] =
    include_bytes!("../../../../tests/fixtures/documented-server-public.der");
const REFERENCE_PIN: &str = "c64be379ff4333c91346e7d8685ab11c0ab15cf46183f5316853eb9ae4f1d3ed";

fn asset(kind: &'static str, text: &'static str) -> Response {
    ([(header::CONTENT_TYPE, kind)], text).into_response()
}

async fn parse<T: DeserializeOwned>(request: Request) -> Api<T> {
    if request
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        != Some("application/json")
    {
        return Err(ApiError(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "json-required",
        ));
    }
    let bytes = tokio::time::timeout(
        Duration::from_secs(5),
        to_bytes(request.into_body(), BODY_LIMIT),
    )
    .await
    .map_err(|_| ApiError(StatusCode::REQUEST_TIMEOUT, "body-timeout"))?
    .map_err(|_| {
        ApiError(
            StatusCode::PAYLOAD_TOO_LARGE,
            "body-too-large-or-incomplete",
        )
    })?;
    let result = serde_json::from_slice(&bytes).map_err(|_| ApiError::bad("invalid-json-fields"));
    if let Ok(mut bytes) = bytes.try_into_mut() {
        bytes.as_mut().zeroize();
    }
    result
}

fn mutation_csrf(headers: &HeaderMap) -> Option<&str> {
    let mut entries = headers.get_all("x-sculk-csrf").iter();
    let csrf = entries.next()?.to_str().ok()?;
    (entries.next().is_none() && csrf.len() == 64).then_some(csrf)
}

async fn route(state: Arc<State>, request: Request) -> Api<Response> {
    let path = request.uri().path().to_owned();
    let is_get = request.method() == Method::GET;
    if is_get {
        match path.as_str() {
            "/" => return Ok(asset("text/html; charset=utf-8", INDEX)),
            "/style.css" => return Ok(asset("text/css; charset=utf-8", STYLES)),
            "/app.js" => return Ok(asset("text/javascript; charset=utf-8", SCRIPT)),
            "/fonts/OFL.txt" => return Ok(asset("text/plain; charset=utf-8", FONT_LICENSE)),
            "/fonts/jetbrains-mono.woff2" | "/fonts/jetbrains-mono-bold.woff2" => {
                let font = if path.ends_with("-bold.woff2") { FONT_BOLD } else { FONT_REGULAR };
                return Ok(([(header::CONTENT_TYPE, "font/woff2")], axum::body::Bytes::from_static(font)).into_response());
            }
            "/api/bootstrap" => {
                return Ok(
                    Json(json!({"setup_required":state.admin.bootstrap_required(),"recovery_available":state.admin.recovery_available()}))
                        .into_response(),
                )
            }
            _ => {}
        }
    } else if path == "/api/login" {
        let input: LoginBody = parse(request).await?;
        let _change = state
            .changes
            .try_lock()
            .map_err(|_| ApiError::conflict("another-management-change-is-in-progress"))?;
        let worker = state.clone();
        let login = tokio::task::spawn_blocking(move || {
            let setup = input.setup.as_deref().map(String::as_str);
            worker
                .admin
                .authenticate(&worker.files.private, &input.password, setup)
        })
        .await
        .map_err(|_| ApiError::internal())?
        .map_err(admin_error)?;
        if let Some(principal) = state.admin.check(&login.token, None) {
            if let Some(job) = state.coordinator.get() {
                job.claim_verified(principal.epoch);
            }
        }
        let cookie = state.origin.cookie(&login.token, login.seconds);
        return Ok(([(header::SET_COOKIE, cookie)], Json(json!({"ok":true}))).into_response());
    }
    let csrf = if is_get {
        None
    } else {
        Some(mutation_csrf(request.headers()).ok_or_else(ApiError::denied)?)
    };
    let user = state
        .origin
        .session_cookie(request.headers())
        .and_then(|cookie| state.admin.check(cookie, csrf))
        .ok_or(ApiError(
            StatusCode::UNAUTHORIZED,
            "administrator-session-required",
        ))?;
    if is_get {
        let value = match path.as_str() {
            "/api/session" => json!({"csrf":&*user.csrf}),
            "/api/console/commands" => json!({
                "commands": crate::admin_command::browser_commands().collect::<Vec<_>>(),
            }),
            "/api/activity" => {
                let after = request
                    .uri()
                    .query()
                    .and_then(|value| value.strip_prefix("after="))
                    .and_then(|after| after.parse().ok())
                    .unwrap_or(0);
                json!({"entries": state.activity.since(after)})
            }
            "/api/status" => status(&state, user.epoch),
            "/api/update" => {
                #[cfg(target_os = "linux")]
                {
                    crate::panel_release::status()
                }
                #[cfg(not(target_os = "linux"))]
                {
                    json!({"managed":false})
                }
            }
            "/api/account/status" => {
                tokio::task::spawn_blocking(move || account_report(&state, user.epoch))
                    .await
                    .map_err(|_| ApiError::internal())?
            }
            "/api/account/recovery" => {
                tokio::task::spawn_blocking(move || account_recovery(&state))
                    .await
                    .map_err(|_| ApiError::internal())?
            }
            "/api/private" => job(&state)?.private_status(user.epoch)?,
            "/api/profile" => profile_view(&state)?,
            "/api/permissions/kick" => kick_permissions(&state)?,
            "/api/scripts" => {
                let names = state
                    .files
                    .scripts
                    .scripts()
                    .map_err(|_| ApiError::unavailable("unsafe-script-directory"))?;
                json!({"scripts":names})
            }
            "/api/diagnostics" => {
                let filter = request
                    .uri()
                    .query()
                    .and_then(|value| value.strip_prefix("command="))
                    .filter(|command| {
                        command.len() <= 12 && command.bytes().all(|b| b.is_ascii_uppercase())
                    });
                let mut report = state.coordinator.get().map_or_else(
                    || json!({"stage":"not-started","entries":[]}),
                    |job| job.diagnostics(filter),
                );
                report["activity"] = json!(state.activity.since(0));
                report["build"] = json!({
                    "version": crate::build_version::display(),
                    "commit": crate::build_version::COMMIT,
                });
                report
            }
            _ => return Err(ApiError(StatusCode::NOT_FOUND, "not-found")),
        };
        return Ok(Json(value).into_response());
    }
    if path == "/api/console/execute" {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Line {
            line: Zeroizing<String>,
        }
        let input: Line = parse(request).await?;
        if input.line.len() > 1024 {
            return Err(ApiError::bad("invalid-console-line"));
        }
        let _command = state
            .browser_command
            .try_lock()
            .map_err(|_| ApiError::conflict("another-console-command-is-in-progress"))?;
        let output = console::execute(
            &state,
            &input.line,
            Controller::Browser(user.epoch),
            &tokio::runtime::Handle::current(),
        )
        .await;
        return Ok(Json(match output {
            Ok(result) => json!({"ok":true,"output":result}),
            Err(error) => json!({"ok":false,"error":error.to_string()}),
        })
        .into_response());
    }
    #[cfg(target_os = "linux")]
    if matches!(path.as_str(), "/api/update/check" | "/api/update/apply") {
        let outcome = crate::panel_release::update_status(path == "/api/update/apply")
            .await
            .map_err(|_| ApiError::unavailable("update-unavailable"))?;
        state.activity.record(
            "info",
            "update",
            if path == "/api/update/apply" {
                "stage-request-finished"
            } else {
                "checked"
            },
        );
        return Ok(Json(outcome).into_response());
    }
    let _changes = match state.changes.try_lock() {
        Ok(guard) => guard,
        Err(_) => {
            let error = ApiError::conflict("another-management-change-is-in-progress");
            if path == "/api/account/start" {
                note_account_request(&state, error.1);
            }
            return Err(error);
        }
    };
    let result = match path.as_str() {
        "/api/password/change" => {
            let input: PasswordChange = parse(request).await?;
            let worker = state.clone();
            tokio::task::spawn_blocking(move || {
                worker.admin.change_password(
                    &worker.files.private,
                    user.epoch,
                    &input.current,
                    &input.password,
                )
            })
            .await
            .map_err(|_| ApiError::internal())?
            .map_err(admin_error)?;
            if let Some(job) = state.coordinator.get() {
                job.cancel_untransferred(user.epoch);
            }
            return Ok((
                [(header::SET_COOKIE, state.origin.cookie("", 0))],
                Json(json!({"ok":true})),
            )
                .into_response());
        }
        "/api/logout" => {
            let _: Confirm = parse(request).await?;
            state.admin.revoke(user.epoch);
            if let Some(job) = state.coordinator.get() {
                job.cancel_untransferred(user.epoch);
            }
            return Ok((
                [(header::SET_COOKIE, state.origin.cookie("", 0))],
                Json(json!({"ok":true})),
            )
                .into_response());
        }
        "/api/profile/validate" => {
            let _: Confirm = parse(request).await?;
            let state = state.clone();
            tokio::task::spawn_blocking(move || validate_profile(&state))
                .await
                .map_err(|_| ApiError::internal())?
        }
        "/api/profile/save" => {
            let input: Profile = parse(request).await?;
            let state = state.clone();
            tokio::task::spawn_blocking(move || save_profile(&state, input))
                .await
                .map_err(|_| ApiError::internal())??
        }
        "/api/profile/reference" => {
            let input: ReferenceProfile = parse(request).await?;
            let state = state.clone();
            tokio::task::spawn_blocking(move || save_reference_profile(&state, input))
                .await
                .map_err(|_| ApiError::internal())??
        }
        "/api/profile/room/reset" => {
            confirm(parse(request).await?)?;
            reset_profile_room(&state)?
        }
        "/api/preflight" => {
            confirm(parse(request).await?)?;
            preflight(state.clone())?;
            json!({"started":true})
        }
        "/api/account/start" => {
            let result = match parse(request).await {
                Ok(input) => start_account(&state, user.epoch, input),
                Err(error) => Err(error),
            };
            let id = match result {
                Ok(id) => {
                    note_account_request(&state, "accepted");
                    id
                }
                Err(error) => {
                    note_account_request(&state, error.1);
                    return Err(error);
                }
            };
            json!({"started":true,"attempt_id":id.to_string()})
        }
        "/api/account/cancel" => {
            confirm(parse(request).await?)?;
            let job = job(&state)?;
            job.check_controller(Controller::Browser(user.epoch))?;
            job.cancel();
            json!({"stopping":true})
        }
        "/api/account/register" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Register {
                confirm: bool,
                attempt_id: String,
            }
            let input: Register = parse(request).await?;
            job(&state)?.registration(user.epoch, &input.attempt_id, input.confirm)?;
            json!({"ok":true})
        }
        "/api/rooms/list" | "/api/rooms/members" | "/api/test/receive" => {
            confirm(parse(request).await?)?;
            let operation = match path.as_str() {
                "/api/rooms/list" => Operation::Rooms,
                "/api/rooms/members" => Operation::Members,
                _ => Operation::Receive,
            };
            job(&state)?.enqueue(user.epoch, operation)?;
            json!({"started":true})
        }
        "/api/rooms/member-list" => {
            let input: SelectRoom = parse(request).await?;
            if !input.confirm {
                return Err(ApiError::bad("confirmation-required"));
            }
            job(&state)?.enqueue(
                user.epoch,
                Operation::MemberList(parse_room_id(&input.room)?),
            )?;
            json!({"started":true})
        }
        "/api/rooms/preferences" => {
            let input: RoomPreferences = parse(request).await?;
            let rooms = parse_room_ids(&input.rooms)?;
            state
                .files
                .private
                .atomic(
                    "web-rooms.json",
                    &serde_json::to_vec(
                        &rooms
                            .iter()
                            .map(|room| room.get().to_string())
                            .collect::<Vec<_>>(),
                    )
                    .map_err(|_| ApiError::internal())?,
                    true,
                )
                .map_err(|_| ApiError::internal())?;
            json!({"ok":true})
        }
        "/api/rooms/select" => {
            let input: SelectRoom = parse(request).await?;
            if !input.confirm {
                return Err(ApiError::bad("explicit-room-consent-required"));
            }
            let room = RoomId::new(
                input
                    .room
                    .parse()
                    .map_err(|_| ApiError::bad("invalid-room-id"))?,
            )
            .map_err(|_| ApiError::bad("invalid-room-id"))?;
            job(&state)?.enqueue(user.epoch, Operation::Select(room))?;
            json!({"started":true})
        }
        "/api/test/review" => {
            let input: SendReview = parse(request).await?;
            let room = input.room.as_deref().map(parse_room_id).transpose()?;
            job(&state)?.review(user.epoch, input.text, room)?
        }
        "/api/test/send" => {
            let input: SendConfirm = parse(request).await?;
            job(&state)?.submit(user.epoch, &input.ticket)?;
            json!({"started":true})
        }
        "/api/test/resolve" => {
            confirm(parse(request).await?)?;
            if state.coordinator.pending() {
                return Err(ApiError::conflict(
                    "stop-account-operation-before-ledger-review",
                ));
            }
            session::review_unknown(&state.files)
                .map_err(|_| ApiError::conflict("no-unresolved-test-write"))?;
            json!({"ok":true})
        }
        "/api/profile/attest" => {
            confirm(parse(request).await?)?;
            attest(&state, user.epoch)?;
            json!({"ok":true})
        }
        "/api/permissions/kick" => {
            let input: KickPermission = parse(request).await?;
            if !state.admin.active(user.epoch) {
                return Err(ApiError::denied());
            }
            if state
                .coordinator
                .get()
                .is_some_and(|job| job.running() || job.status(user.epoch)["busy"] == true)
            {
                return Err(ApiError::conflict("stop-runtime-before-editing-policy"));
            }
            let state = state.clone();
            tokio::task::spawn_blocking(move || save_kick_permission(&state, input))
                .await
                .map_err(|_| ApiError::internal())??
        }
        "/api/runtime/policy" => {
            let policy: BotPolicy = parse(request).await?;
            let state = state.clone();
            tokio::task::spawn_blocking(move || save_bot_policy(&state, policy))
                .await
                .map_err(|_| ApiError::internal())??
        }
        "/api/runtime/start" => {
            let input: Activate = parse(request).await?;
            activate_runtime(&state, Controller::Browser(user.epoch), input)?;
            json!({"started":true})
        }
        "/api/runtime/room" => {
            let input: RoomToggle = parse(request).await?;
            if !input.confirm {
                return Err(ApiError::bad("confirmation-required"));
            }
            let room = input
                .room
                .parse::<i64>()
                .ok()
                .and_then(|id| RoomId::new(id).ok())
                .ok_or_else(|| ApiError::bad("invalid-room-scope"))?;
            job(&state)?.toggle_room(user.epoch, room, input.enabled)?;
            json!({"requested":true})
        }
        "/api/runtime/stop" => {
            confirm(parse(request).await?)?;
            job(&state)?.stop_runtime(user.epoch)?;
            json!({"stopping":true})
        }
        "/api/scripts/open" => {
            let input: OpenScript = parse(request).await?;
            let bytes = read_script(&state, &input.name)?;
            let version = version(&bytes);
            let text = String::from_utf8(bytes)
                .map_err(|_| ApiError::unavailable("script-is-not-utf8"))?;
            json!({"name":input.name,"version":version,"text":text})
        }
        "/api/scripts/save" => {
            let input: Edit = parse(request).await?;
            check_name(&input.name)?;
            if input.text.len() > RAW_SCRIPT_LIMIT || input.text.contains('\0') {
                return Err(ApiError::bad("script-too-large-or-invalid"));
            }
            if let Some(expected) = &input.version {
                check_version(&state, &input.name, expected)?;
            } else if state
                .files
                .scripts
                .scripts()
                .map_err(|_| ApiError::unavailable("unsafe-script-directory"))?
                .len()
                >= 16
            {
                return Err(ApiError::bad("script-count-limit"));
            }
            state
                .files
                .scripts
                .atomic(&input.name, input.text.as_bytes(), input.version.is_some())
                .map_err(|_| ApiError::conflict("script-already-exists-or-save-failed"))?;
            json!({"version":version(input.text.as_bytes())})
        }
        "/api/scripts/rename" => {
            let input: Rename = parse(request).await?;
            confirm(Confirm {
                confirm: input.confirm,
            })?;
            check_name(&input.to)?;
            check_version(&state, &input.name, &input.version)?;
            state
                .files
                .scripts
                .rename(&input.name, &input.to)
                .map_err(|_| ApiError::conflict("rename-failed"))?;
            json!({"ok":true})
        }
        "/api/scripts/delete" => {
            let input: Remove = parse(request).await?;
            confirm(Confirm {
                confirm: input.confirm,
            })?;
            check_version(&state, &input.name, &input.version)?;
            state
                .files
                .scripts
                .remove(&input.name)
                .map_err(|_| ApiError::conflict("delete-failed"))?;
            json!({"ok":true})
        }
        "/api/scripts/validate" => {
            let _: Confirm = parse(request).await?;
            let state = state.clone();
            tokio::task::spawn_blocking(move || script_diagnostics(&state))
                .await
                .map_err(|_| ApiError::internal())?
        }
        "/api/scripts/reload" => {
            confirm(parse(request).await?)?;
            job(&state)?.reload()?;
            json!({"started":true})
        }
        _ => return Err(ApiError(StatusCode::NOT_FOUND, "not-found")),
    };
    Ok(Json(result).into_response())
}

fn runtime_failure(error: &sculk_auth_client::Failure) -> &'static str {
    use sculk_client::{managed, synchronization};
    if let Some(error) = error.downcast_ref::<crate::live::SetupError>() {
        return error.code();
    }
    if let Some(error) = error.downcast_ref::<crate::live::RuntimeError>() {
        return error.diagnostic().0;
    }
    if let Some(error) = error.downcast_ref::<managed::Error>() {
        return match error {
            managed::Error::Sync(synchronization::Error::UnsupportedSchema) => {
                "room-sync-schema-unsupported"
            }
            managed::Error::Sync(synchronization::Error::InvalidResponse) => {
                "room-sync-response-invalid"
            }
            managed::Error::Sync(synchronization::Error::Storage) => "checkpoint-storage-failed",
            _ => "room-runtime-connection-failed",
        };
    }
    match error.to_string().as_str() {
        "script compilation failed" => "script-compilation-failed",
        "live.checkpoint_dir is required" => "checkpoint-directory-not-configured",
        "cannot create private live state directory" => "checkpoint-directory-unavailable",
        "operator-write-policy-denied" => "operator-write-policy-denied",
        _ => {
            let category = sculk_auth_client::failure_category(error);
            if category == "local-validation-or-operation" {
                "bot-setup-or-runtime-failed"
            } else {
                category
            }
        }
    }
}

fn activate_runtime(state: &State, controller: Controller, input: Activate) -> Api<()> {
    if !input.confirm || (input.trigger.is_some() && !input.writes) {
        return Err(ApiError::bad("explicit-runtime-consent-required"));
    }
    if input.trigger.as_ref().is_some_and(|text| {
        text.trim().is_empty() || text.len() > 4096 || text.contains(['\n', '\r', '\0'])
    }) {
        return Err(ApiError::bad("invalid-controlled-command"));
    }
    let job = job(state)?;
    if input.writes
        && (!state
            .runtime_config()
            .is_ok_and(|config| config.live.enable_write)
            || session::pending_test(&state.files).unwrap_or(true))
    {
        return Err(ApiError::conflict("operator-write-policy-denied"));
    }
    let rooms = match input.rooms {
        Some(rooms) if (1..=OPERATING_ROOM_LIMIT).contains(&rooms.len()) => rooms
            .iter()
            .map(|id| {
                id.parse::<i64>()
                    .ok()
                    .and_then(|id| RoomId::new(id).ok())
                    .ok_or_else(|| ApiError::bad("invalid-room-scope"))
            })
            .collect::<Api<Vec<_>>>()?,
        Some(_) => return Err(ApiError::bad("invalid-room-scope")),
        None => vec![job
            .room()
            .ok_or_else(|| ApiError::conflict("configure-a-selected-room-first"))?],
    };
    job.enqueue_as(
        controller,
        Operation::Activate {
            writes: input.writes,
            trigger: input.trigger,
            rooms,
        },
    )?;
    Ok(())
}

fn start_account(state: &Arc<State>, epoch: u64, input: StartBody) -> Api<u64> {
    if !input.account_approved || (!input.room.is_empty() && !input.room_approved) {
        return Err(ApiError::bad("account-and-room-consent-required"));
    }
    if state
        .preflight
        .lock()
        .map_err(|_| ApiError::internal())?
        .running
    {
        return Err(ApiError::conflict("preflight-in-progress"));
    }
    let recovery = account_recovery(state);
    if recovery["state"] == "unavailable" {
        return Err(ApiError::conflict("recovery-storage-unavailable"));
    }
    let requested_review = input.recovery_review.as_deref();
    if recovery["state"] == "blocked" {
        let revision = recovery["review_revision"].as_str();
        if requested_review.is_none() {
            return Err(ApiError::conflict("local-recovery-intervention-required"));
        }
        if requested_review != revision {
            return Err(ApiError::conflict("recovery-record-changed"));
        }
    } else if requested_review.is_some() {
        return Err(ApiError::conflict("recovery-record-changed"));
    }
    let room = if input.room.is_empty() {
        None
    } else {
        Some(
            RoomId::new(
                input
                    .room
                    .parse()
                    .map_err(|_| ApiError::bad("invalid-room-id"))?,
            )
            .map_err(|_| ApiError::bad("invalid-room-id"))?,
        )
    };
    let bytes = state
        .files
        .private
        .read(PROFILE, 16_384)
        .map_err(|_| ApiError::unavailable("profile-not-configured"))?;
    let progress = Progress::default();
    let prepared = Prepared::load_web(
        &state.files.private_path.join(PROFILE),
        &progress,
        room.is_some(),
    )
    .map_err(|_| ApiError::unavailable("profile-validation-required"))?;
    if prepared.browser_identity_missing() {
        return Err(ApiError::conflict("original-device-identity-required"));
    }
    if !prepared.matches_account(&input.email) {
        return Err(ApiError::bad("configured-account-mismatch"));
    }
    let mut approved = prepared
        .permit_confirmed_browser(&input.email, input.password, room)
        .map_err(|_| ApiError::bad("invalid-account-submission"))?;
    if let Some(revision) = input.recovery_review {
        approved = approved.with_recovery_review(revision);
    }
    if !state.admin.active(epoch) {
        return Err(ApiError::denied());
    }
    let id = state.coordinator.start(
        state.clone(),
        session::Start {
            owner: epoch,
            room,
            prepared,
            approval: approved,
            profile_stamp: session::stamp(&bytes),
            progress,
        },
    )?;
    Ok(id)
}

#[derive(Clone, Copy, Serialize)]
struct AccountRequest {
    outcome: &'static str,
    recorded_at: Option<u64>,
}

fn timestamp() -> Option<u64> {
    Some(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?
            .as_secs(),
    )
}

fn note_account_request(state: &State, outcome: &'static str) {
    state.activity.record(
        if outcome == "accepted" {
            "info"
        } else {
            "warn"
        },
        "account-request",
        outcome,
    );
    if let Ok(mut request) = state.account_request.lock() {
        *request = Some(AccountRequest {
            outcome,
            recorded_at: timestamp(),
        });
    }
}

fn account_recovery(state: &State) -> Value {
    crate::account_status::recovery(&state.files.private_path.join(PROFILE))
}

fn account_report(state: &State, epoch: u64) -> Value {
    let preflight = state.preflight.lock().ok().map(|preflight| json!({
        "state": if preflight.running { "in-progress" } else { preflight.result.unwrap_or("not-run") },
        "started_at": preflight.started_at, "finished_at": preflight.finished_at,
        "cooldown_seconds": preflight.last.and_then(|last| remaining(last, Duration::from_secs(5))),
    }));
    json!({
        "operation":state.coordinator.get().map(|job|job.status(epoch)),
        "request":state.account_request.lock().ok().and_then(|request|*request),
        "recovery":account_recovery(state),
        "preflight":preflight,
    })
}

fn remaining(start: Instant, delay: Duration) -> Option<u64> {
    let remaining = delay.checked_sub(start.elapsed())?;
    (!remaining.is_zero()).then(|| remaining.as_secs() + u64::from(remaining.subsec_nanos() != 0))
}

fn job(state: &State) -> Api<Arc<session::Job>> {
    state
        .coordinator
        .get()
        .ok_or_else(|| ApiError::conflict("no-account-operation"))
}

fn admin_error(error: Denial) -> ApiError {
    match error {
        Denial::Invalid => ApiError::denied(),
        Denial::Busy => ApiError::conflict("administrator-authentication-in-progress"),
        Denial::Limited => ApiError::too_soon("administrator-authentication-cooldown"),
        Denial::Storage => ApiError::internal(),
    }
}

fn confirm(value: Confirm) -> Api<()> {
    if !value.confirm {
        return Err(ApiError::bad("confirmation-required"));
    }
    Ok(())
}

fn status(state: &State, epoch: u64) -> Value {
    let preflight = state
        .preflight
        .lock()
        .unwrap_or_else(|poison| poison.into_inner());
    let rss = std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|text| {
            text.lines().find_map(|line| {
                line.strip_prefix("VmRSS:")
                    .and_then(|s| s.split_whitespace().next()?.parse::<u64>().ok())
            })
        });
    json!({
        "uptime_seconds":state.started.elapsed().as_secs(),"rss_kib":rss,
        "room_limit":OPERATING_ROOM_LIMIT,
        "build":{
            "version":crate::build_version::display(),"commit":crate::build_version::COMMIT,
            "channel":crate::build_version::channel(),
        },
        "profile_configured":state.files.private.exists(PROFILE).unwrap_or(false),
        "write_policy":state.runtime_config().is_ok_and(|config|config.live.enable_write),
        "member_directory":state.runtime_config().is_ok_and(|config|config.live.member_directory),
        "unresolved_test_write":session::pending_test(&state.files).unwrap_or(true),
        "preflight":if preflight.running {Some("in-progress")} else {preflight.result},
        "operation":state.coordinator.get().map(|job|job.status(epoch)),
    })
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct KickPermission {
    room: String,
    sender: String,
    grant: bool,
    confirm: bool,
}

fn kick_permissions(state: &State) -> Api {
    let config = state
        .runtime_config()
        .map_err(|_| ApiError::unavailable("invalid-host-configuration"))?;
    let permission = config
        .permissions
        .iter()
        .find(|p| p.name == "moderation.kick");
    Ok(json!({
        "default": permission.is_some_and(|p| p.default),
        "rules": permission.map(|p| p.rules.iter().map(|r| json!({
            "room": r.room.to_string(), "sender": r.sender.to_string(), "grant": r.grant,
        })).collect::<Vec<_>>()).unwrap_or_default()
    }))
}

fn edit_kick_permission(
    document: &mut toml_edit::DocumentMut,
    room: i64,
    sender: i64,
    grant: bool,
) -> Api<()> {
    if document.get("permissions").is_none() {
        document["permissions"] = toml_edit::Item::ArrayOfTables(toml_edit::ArrayOfTables::new());
    }
    let permissions = document["permissions"]
        .as_array_of_tables_mut()
        .ok_or_else(|| ApiError::bad("invalid-host-configuration"))?;
    let indices = permissions
        .iter()
        .enumerate()
        .filter_map(|(i, p)| {
            (p.get("name").and_then(toml_edit::Item::as_str) == Some("moderation.kick"))
                .then_some(i)
        })
        .collect::<Vec<_>>();
    if indices.len() > 1 {
        return Err(ApiError::bad("invalid-host-configuration"));
    }
    let index = if let Some(&index) = indices.first() {
        index
    } else {
        let mut entry = toml_edit::Table::new();
        entry["name"] = toml_edit::value("moderation.kick");
        entry["default"] = toml_edit::value(false);
        let index = permissions.len();
        permissions.push(entry);
        index
    };
    let permission = permissions.get_mut(index).ok_or_else(ApiError::internal)?;
    if permission.get("rules").is_none() {
        permission["rules"] = toml_edit::Item::ArrayOfTables(toml_edit::ArrayOfTables::new());
    }
    let rules = permission["rules"]
        .as_array_of_tables_mut()
        .ok_or_else(|| ApiError::bad("invalid-host-configuration"))?;
    let matches = rules
        .iter()
        .enumerate()
        .filter_map(|(i, r)| {
            (r.get("room").and_then(toml_edit::Item::as_integer) == Some(room)
                && r.get("sender").and_then(toml_edit::Item::as_integer) == Some(sender))
            .then_some(i)
        })
        .collect::<Vec<_>>();
    if matches.len() > 1 {
        return Err(ApiError::bad("invalid-host-configuration"));
    }
    if let Some(&index) = matches.first() {
        rules.get_mut(index).ok_or_else(ApiError::internal)?["grant"] = toml_edit::value(grant);
    } else {
        let mut rule = toml_edit::Table::new();
        rule["room"] = toml_edit::value(room);
        rule["sender"] = toml_edit::value(sender);
        rule["grant"] = toml_edit::value(grant);
        rules.push(rule);
    }
    Ok(())
}

fn save_kick_permission(state: &State, input: KickPermission) -> Api {
    if !input.confirm {
        return Err(ApiError::bad("confirmation-required"));
    }
    let room = parse_room_id(&input.room)?;
    let sender = input
        .sender
        .parse::<i64>()
        .ok()
        .and_then(|id| sculk_bot::SenderId::new(id).ok())
        .ok_or_else(|| ApiError::bad("invalid-member-id"))?;
    let old = state
        .files
        .config
        .read(&state.config_name, 65_536)
        .map_err(|_| ApiError::unavailable("host-configuration-unavailable"))?;
    let mut document = std::str::from_utf8(&old)
        .map_err(|_| ApiError::bad("invalid-host-configuration"))?
        .parse::<toml_edit::DocumentMut>()
        .map_err(|_| ApiError::bad("invalid-host-configuration"))?;
    edit_kick_permission(&mut document, room.get(), sender.get(), input.grant)?;
    save_policy_document(state, &old, document)?;
    kick_permissions(state)
}

fn save_bot_policy(state: &State, policy: BotPolicy) -> Api {
    if !policy.confirm {
        return Err(ApiError::bad("confirmation-required"));
    }
    if state.coordinator.get().is_some_and(|job| job.running()) {
        return Err(ApiError::conflict("stop-runtime-before-editing-policy"));
    }
    let old = state
        .files
        .config
        .read(&state.config_name, 65_536)
        .map_err(|_| ApiError::unavailable("host-configuration-unavailable"))?;
    let mut document = std::str::from_utf8(&old)
        .map_err(|_| ApiError::unavailable("invalid-host-configuration"))?
        .parse::<toml_edit::DocumentMut>()
        .map_err(|_| ApiError::unavailable("invalid-host-configuration"))?;
    document["live"]["enable_write"] = toml_edit::value(policy.writes);
    if let Some(enabled) = policy.member_directory {
        document["live"]["member_directory"] = toml_edit::value(enabled);
    }
    if let Some(prefixes) = policy.prefixes {
        if prefixes.len() > 16
            || prefixes.iter().any(|prefix| {
                prefix.is_empty() || prefix.len() > 64 || prefix.chars().any(char::is_control)
            })
        {
            return Err(ApiError::bad("invalid-room-prefixes"));
        }
        let profile = sculk_auth_client::browser_profile(&state.files.private_path.join(PROFILE))
            .map_err(|_| ApiError::conflict("configure-a-selected-room-first"))?;
        let room = profile["test_room_id"]
            .as_str()
            .and_then(|value| value.parse::<i64>().ok())
            .ok_or_else(|| ApiError::conflict("configure-a-selected-room-first"))?;
        if document.get("rooms").is_none() {
            let mut rooms = toml_edit::ArrayOfTables::new();
            let offline_room = state
                .runtime_config()
                .map_err(|_| ApiError::unavailable("invalid-host-configuration"))?
                .bot
                .offline_room;
            if offline_room != room {
                let mut offline = toml_edit::Table::new();
                offline["id"] = toml_edit::value(offline_room);
                rooms.push(offline);
            }
            document["rooms"] = toml_edit::Item::ArrayOfTables(rooms);
        }
        let rooms = document["rooms"]
            .as_array_of_tables_mut()
            .ok_or_else(|| ApiError::unavailable("invalid-host-room-configuration"))?;
        let existing = rooms
            .iter()
            .position(|existing| existing["id"].as_integer() == Some(room));
        let item = if let Some(index) = existing {
            rooms.get_mut(index).ok_or_else(ApiError::internal)?
        } else {
            let mut entry = toml_edit::Table::new();
            entry["id"] = toml_edit::value(room);
            let index = rooms.len();
            rooms.push(entry);
            rooms.get_mut(index).ok_or_else(ApiError::internal)?
        };
        let values: toml_edit::Array = prefixes.into_iter().collect();
        item["prefixes"] = toml_edit::value(values);
    }
    save_policy_document(state, &old, document)?;
    Ok(json!({"ok":true}))
}

fn save_policy_document(state: &State, old: &[u8], document: toml_edit::DocumentMut) -> Api<()> {
    let candidate = format!(
        ".web-config-{}.toml",
        security::token().map_err(|_| ApiError::internal())?
    );
    let replacement = document.to_string();
    state
        .files
        .config
        .atomic(&candidate, replacement.as_bytes(), false)
        .map_err(|_| ApiError::internal())?;
    let check = Configuration::read(&state.root.join(&candidate));
    state
        .files
        .config
        .remove(&candidate)
        .map_err(|_| ApiError::internal())?;
    let check = check.map_err(|_| ApiError::bad("host-policy-validation-failed"))?;
    let mut bot =
        sculk_bot::Bot::new(sculk_bot::Config::default()).map_err(|_| ApiError::internal())?;
    check
        .install_permissions(&mut bot)
        .map_err(|_| ApiError::bad("host-policy-validation-failed"))?;
    if state
        .files
        .config
        .read(&state.config_name, 65_536)
        .map_err(|_| ApiError::internal())?
        != old
    {
        return Err(ApiError::conflict("host-configuration-changed-externally"));
    }
    state
        .files
        .config
        .atomic(&state.config_name, replacement.as_bytes(), true)
        .map_err(|_| ApiError::internal())?;
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RoomPreferences {
    rooms: Vec<String>,
}
fn parse_room_id(id: &str) -> Api<RoomId> {
    id.parse::<i64>()
        .ok()
        .and_then(|id| RoomId::new(id).ok())
        .ok_or_else(|| ApiError::bad("invalid-room-id"))
}
fn parse_room_ids(ids: &[String]) -> Api<Vec<RoomId>> {
    if ids.len() > OPERATING_ROOM_LIMIT {
        return Err(ApiError::bad("invalid-room-scope"));
    }
    let mut rooms = Vec::new();
    for id in ids {
        let room = parse_room_id(id)?;
        if rooms.contains(&room) {
            return Err(ApiError::bad("invalid-room-scope"));
        }
        rooms.push(room);
    }
    Ok(rooms)
}
fn profile_view(state: &State) -> Api {
    let room_ids: Vec<String> = if state
        .files
        .private
        .exists("web-rooms.json")
        .map_err(|_| ApiError::internal())?
    {
        serde_json::from_slice(
            &state
                .files
                .private
                .read("web-rooms.json", 4096)
                .map_err(|_| ApiError::internal())?,
        )
        .map_err(|_| ApiError::internal())?
    } else {
        Vec::new()
    };
    parse_room_ids(&room_ids)?;
    if !state
        .files
        .private
        .exists(PROFILE)
        .map_err(|_| ApiError::internal())?
    {
        return Ok(json!({"profile":null,"device_identity_present":false,"room_ids":room_ids}));
    }
    let path = state.files.private_path.join(PROFILE);
    let profile = sculk_auth_client::browser_profile(&path)
        .map_err(|_| ApiError::unavailable("private-profile-unavailable"))?;
    let prepared = Prepared::load_web(&path, &Progress::default(), false).ok();
    let identity = prepared.as_ref().is_some_and(Prepared::has_device_identity);
    let missing = prepared
        .as_ref()
        .is_some_and(Prepared::browser_identity_missing);
    Ok(json!({
        "profile":profile,"device_identity_present":identity,"original_identity_missing":missing,"room_ids":room_ids,
    }))
}
fn validate_profile(state: &State) -> Value {
    let progress = Progress::default();
    let configured = Prepared::load_web(&state.files.private_path.join(PROFILE), &progress, false);
    match configured {
        Ok(_) => json!({"ok":true,"milestones":progress.milestones()}),
        Err(error) => json!({
            "ok":false,"stage":progress.stage.get(),"issues":error.downcast_ref::<sculk_auth_client::ConfigurationIssues>().map(|e|&e.0),
            "reason":sculk_auth_client::failure_category(&error),"milestones":progress.milestones()
        }),
    }
}

fn save_reference_profile(state: &State, input: ReferenceProfile) -> Api {
    if !input.confirm {
        return Err(ApiError::bad("reference-key-consent-required"));
    }
    if state
        .files
        .private
        .exists(PROFILE)
        .map_err(|_| ApiError::internal())?
    {
        return Err(ApiError::conflict("reference-preset-only-for-first-setup"));
    }
    if version(REFERENCE_KEY) != REFERENCE_PIN {
        return Err(ApiError::internal());
    }
    save_profile(
        state,
        Profile {
            settings: json!({
                "email":input.email,
                "protocol_profile":"android-tablet",
                "app_version":"25.9.2",
                "os_version":"13",
                "api_level":"33",
                "device_name":"SM-T870",
                "connection_mode":"direct",
                "follow_assigned_endpoints":true,
                "allowed_endpoints":[{"host":"booking-loco.kakao.com","port":443}],
                "server_key_sha256":REFERENCE_PIN
            }),
            key: Some(STANDARD.encode(REFERENCE_KEY)),
            trust_approved: true,
        },
    )
}

fn reset_profile_room(state: &State) -> Api {
    if state.coordinator.pending()
        || state
            .preflight
            .lock()
            .map_err(|_| ApiError::internal())?
            .running
    {
        return Err(ApiError::conflict(
            "stop-network-operation-before-editing-profile",
        ));
    }
    let bytes = state
        .files
        .private
        .read(PROFILE, 16_384)
        .map_err(|_| ApiError::unavailable("private-profile-unavailable"))?;
    let mut profile: Value = serde_json::from_slice(&bytes).map_err(|_| ApiError::internal())?;
    profile["test_room_id"] = Value::Null;
    profile["profile_validated"] = Value::Bool(false);
    profile["validated_protocol_profile"] = Value::Null;
    let replacement = serde_json::to_vec_pretty(&profile).map_err(|_| ApiError::internal())?;
    state
        .files
        .private
        .atomic(PROFILE, &replacement, true)
        .map_err(|_| ApiError::internal())?;
    Ok(json!({"ok":true}))
}

fn save_profile(state: &State, input: Profile) -> Api {
    if state.coordinator.pending()
        || state
            .preflight
            .lock()
            .map_err(|_| ApiError::internal())?
            .running
    {
        return Err(ApiError::conflict(
            "stop-network-operation-before-editing-profile",
        ));
    }
    if !input.trust_approved {
        return Err(ApiError::bad(
            "independent-key-and-endpoint-approval-required",
        ));
    }
    let mut data = input.settings;
    let fields = data
        .as_object_mut()
        .ok_or_else(|| ApiError::bad("invalid-profile-fields"))?;
    for key in ["expected_user_id", "test_room_id"] {
        let field = fields.get(key);
        if field.is_none_or(Value::is_null) || field.and_then(Value::as_str) == Some("") {
            fields.insert(
                key.to_owned(),
                if key == "expected_user_id" {
                    Value::from(0)
                } else {
                    Value::Null
                },
            );
            continue;
        }
        let number = field
            .and_then(Value::as_str)
            .and_then(|value| value.parse::<i64>().ok())
            .filter(|number| *number > 0)
            .ok_or_else(|| ApiError::bad("profile-ids-must-be-positive-decimal-strings"))?;
        fields.insert(key.to_owned(), Value::from(number));
    }
    let prior: Option<Value> = if state
        .files
        .private
        .exists(PROFILE)
        .map_err(|_| ApiError::internal())?
    {
        let current =
            sculk_client::auth::read_private_file(&state.files.private_path.join(PROFILE), 16_384)
                .map_err(|_| ApiError::conflict("private-profile-unavailable"))?;
        Some(
            serde_json::from_slice(&current)
                .map_err(|_| ApiError::conflict("private-profile-unavailable"))?,
        )
    } else {
        None
    };
    // Paths are inherited only from an operator-owned file already on disk.
    // The request schema never accepts a device or key file path.
    let device = prior
        .as_ref()
        .and_then(|current| current["device_file"].as_str())
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| state.files.private_path.join("device"));
    let registered = match device.symlink_metadata() {
        Ok(_) => true,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
        Err(_) => return Err(ApiError::conflict("registered-device-profile-unavailable")),
    };
    if registered {
        let old = prior
            .as_ref()
            .ok_or_else(|| ApiError::conflict("registered-device-profile-unavailable"))?;
        for name in [
            "expected_user_id",
            "email",
            "protocol_profile",
            "app_version",
            "os_version",
            "api_level",
            "device_name",
        ] {
            let matches = match name {
                "protocol_profile" => {
                    old[name].as_str().unwrap_or("android-legacy")
                        == data[name].as_str().unwrap_or("android-legacy")
                }
                _ => old[name] == data[name],
            };
            if !matches {
                return Err(ApiError::conflict(
                    "registered-device-profile-cannot-be-replaced",
                ));
            }
        }
    }
    let pin = data["server_key_sha256"]
        .as_str()
        .filter(|pin| pin.len() == 64 && pin.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or_else(|| ApiError::bad("independent-key-fingerprint-required"))?;
    let key_name = format!("loco-{}.der", pin.to_ascii_lowercase());
    let inherited_key = prior
        .as_ref()
        .filter(|current| {
            current["server_key_sha256"]
                .as_str()
                .is_some_and(|existing| existing.eq_ignore_ascii_case(pin))
        })
        .and_then(|current| current["server_key_file"].as_str())
        .map(PathBuf::from)
        .filter(|path| path.is_absolute());
    let mut key_created = false;
    if let Some(encoded) = input.key {
        let data = STANDARD
            .decode(encoded)
            .map_err(|_| ApiError::bad("invalid-public-key-encoding"))?;
        if !(1..=4096).contains(&data.len()) || !version(&data).eq_ignore_ascii_case(pin) {
            return Err(ApiError::bad("public-key-fingerprint-mismatch"));
        }
        if inherited_key.is_none()
            && !state
                .files
                .private
                .exists(&key_name)
                .map_err(|_| ApiError::internal())?
        {
            if state
                .files
                .private
                .entries("loco-", ".der")
                .map_err(|_| ApiError::internal())?
                .len()
                >= 2
            {
                return Err(ApiError::conflict(
                    "review-orphaned-private-key-files-before-replacing",
                ));
            }
            state
                .files
                .private
                .atomic(&key_name, &data, false)
                .map_err(|_| ApiError::internal())?;
            key_created = true;
        }
    }
    let key_path = inherited_key.unwrap_or_else(|| state.files.private_path.join(&key_name));
    let result = (|| -> Api {
        let config = sculk_auth_client::browser_configuration(data, &device, &key_path)
            .map_err(|_| ApiError::bad("invalid-profile-fields"))?;
        let candidate = format!(
            "profile-{}.staged",
            security::token().map_err(|_| ApiError::internal())?
        );
        state
            .files
            .private
            .atomic(&candidate, &config, false)
            .map_err(|_| ApiError::internal())?;
        let progress = Progress::default();
        let validated =
            Prepared::load_web(&state.files.private_path.join(&candidate), &progress, false);
        state
            .files
            .private
            .remove(&candidate)
            .map_err(|_| ApiError::internal())?;
        if let Err(error) = validated {
            return Ok(
                json!({"ok":false,"stage":progress.stage.get(),"issues":error.downcast_ref::<sculk_auth_client::ConfigurationIssues>().map(|e|&e.0),
            "reason":sculk_auth_client::failure_category(&error)}),
            );
        }
        state
            .files
            .private
            .atomic(PROFILE, &config, true)
            .map_err(|_| ApiError::internal())?;
        Ok(json!({"ok":true,"milestones":progress.milestones()}))
    })();
    if result.as_ref().is_ok_and(|result| result["ok"] == true) {
        if let Ok(keys) = state.files.private.entries("loco-", ".der") {
            for previous in keys {
                if state.files.private_path.join(&previous) != key_path
                    && previous.len() == 73
                    && previous[5..69].bytes().all(|byte| byte.is_ascii_hexdigit())
                {
                    let _ = state.files.private.remove(&previous);
                }
            }
        }
    } else if key_created {
        // Keep the key if an atomic replacement installed the profile but
        // its final fsync could not be confirmed. Never leave a broken pair.
        let consistently_referenced = state
            .files
            .private
            .read(PROFILE, 16_384)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
            .is_some_and(|value| {
                value["server_key_file"].as_str().is_some_and(|path| {
                    Path::new(path)
                        .file_name()
                        .is_some_and(|name| name == key_name.as_str())
                })
            });
        if !consistently_referenced {
            let _ = state.files.private.remove(&key_name);
        }
    }
    result
}

fn attest(state: &State, epoch: u64) -> Api<()> {
    let job = job(state)?;
    let bytes = state
        .files
        .private
        .read(PROFILE, 16_384)
        .map_err(|_| ApiError::internal())?;
    if !job.can_attest(epoch, session::stamp(&bytes)) {
        return Err(ApiError::conflict(
            "complete-identity-room-receive-and-send-tests-first",
        ));
    }
    let attested = sculk_auth_client::browser_attestation(&state.files.private_path.join(PROFILE))
        .map_err(|_| ApiError::internal())?;
    state
        .files
        .private
        .atomic(PROFILE, &attested, true)
        .map_err(|_| ApiError::internal())?;
    job.attested
        .store(true, std::sync::atomic::Ordering::Release);
    Ok(())
}

fn preflight(state: Arc<State>) -> Api<()> {
    let mut preflight = state.preflight.lock().map_err(|_| ApiError::internal())?;
    if state.coordinator.pending() || preflight.running {
        return Err(ApiError::conflict("another-network-operation-is-active"));
    }
    if preflight
        .last
        .is_some_and(|last| last.elapsed() < Duration::from_secs(5))
    {
        return Err(ApiError::too_soon("network-preflight-cooldown"));
    }
    let path = state.files.private_path.join(PROFILE);
    let worker = state.clone();
    preflight.running = true;
    preflight.last = Some(Instant::now());
    preflight.started_at = timestamp();
    preflight.finished_at = None;
    tokio::spawn(async move {
        let outcome =
            sculk_auth_client::preflight(&path, &Progress::default(), worker.shutdown.clone())
                .await;
        if let Ok(mut preflight) = worker.preflight.lock() {
            preflight.running = false;
            preflight.finished_at = timestamp();
            preflight.result = Some(if outcome.is_ok() {
                "passed"
            } else {
                "route-unavailable"
            });
        }
    });
    Ok(())
}

fn check_name(name: &str) -> Api<()> {
    if !script_name(name) {
        return Err(ApiError::bad("invalid-script-name"));
    }
    Ok(())
}
fn read_script(state: &State, name: &str) -> Api<Vec<u8>> {
    check_name(name)?;
    state
        .files
        .scripts
        .read(name, RAW_SCRIPT_LIMIT)
        .map_err(|_| ApiError::unavailable("script-missing-or-unsafe"))
}
fn version(bytes: &[u8]) -> String {
    session::stamp(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
fn check_version(state: &State, name: &str, expected: &str) -> Api<()> {
    if version(&read_script(state, name)?) != expected {
        return Err(ApiError::conflict(
            "script-changed-externally-reopen-before-saving",
        ));
    }
    Ok(())
}
fn script_diagnostics(state: &State) -> Value {
    let Ok(config) = state.runtime_config() else {
        return json!({"ok":false,"error":"invalid-host-configuration"});
    };
    let host = Host {
        config,
        directory: &state.root,
    };
    let program = compile_snapshot(&host, &state.files.scripts, Arc::default());
    match program {
        Ok(Ok(program)) if host.install(&program).is_ok() => json!({
            "ok":true,"handlers":program.handlers().len(),"commands":program.commands().map(|c|c.name).collect::<Vec<_>>(),
        }),
        Ok(Err(errors)) => json!({"ok":false,"diagnostics":errors.iter().map(|error| json!({
            "filename":error.filename,"line":error.span.line,"column":error.span.column,
            "start":error.span.start,"end":error.span.end,"category":error.category.code(),"text":error.explanation,
        })).collect::<Vec<_>>()}),
        _ => json!({"ok":false,"error":"script-loading-or-registration-failed"}),
    }
}

pub(crate) fn installed_snapshot(
    host: &Host<'_>,
    directory: &Folder,
    globals: Arc<sculk_script::GlobalCounters>,
) -> Result<(sculk_bot::Bot, sculk_script::CompiledScripts)> {
    let program =
        compile_snapshot(host, directory, globals)?.map_err(|_| "script compilation failed")?;
    let bot = host.install(&program)?;
    Ok((bot, program))
}

pub(super) fn compile_snapshot(
    host: &Host<'_>,
    directory: &files::Folder,
    globals: Arc<sculk_script::GlobalCounters>,
) -> Result<std::result::Result<sculk_script::CompiledScripts, Vec<sculk_script::Diagnostic>>> {
    let names = directory.scripts()?;
    let texts: Vec<_> = names
        .iter()
        .map(|name| {
            directory
                .read(name, RAW_SCRIPT_LIMIT)
                .map_err(|_| "unsafe script file")
                .and_then(|bytes| String::from_utf8(bytes).map_err(|_| "script must be UTF-8"))
        })
        .collect::<std::result::Result<_, _>>()?;
    let sources: Vec<_> = names
        .iter()
        .zip(&texts)
        .map(|(filename, text)| sculk_script::Source { filename, text })
        .collect();
    Ok(host.compiler(globals)?.compile(&sources))
}
