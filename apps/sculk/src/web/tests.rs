use super::*;
use std::{fs, os::unix::fs::symlink};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

struct Fixture {
    _root: tempfile::TempDir,
    state: Arc<State>,
    address: SocketAddr,
    stop: watch::Sender<bool>,
    task: tokio::task::JoinHandle<Result<()>>,
    token: Zeroizing<String>,
}

impl Fixture {
    async fn open() -> Self {
        let root = tempfile::tempdir().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        fs::create_dir(root.path().join("scripts")).unwrap();
        fs::write(
            root.path().join("scripts/초기.sc"),
            "command ping:\n    trigger:\n        reply \"안녕\"\n",
        )
        .unwrap();
        fs::write(
            root.path().join("sculk.toml"),
            format!("[web]\nenabled = true\nport = {}\n", address.port()),
        )
        .unwrap();
        let config = Configuration::read(&root.path().join("sculk.toml")).unwrap();
        let files = Files::open(root.path(), &config.bot.scripts).unwrap();
        let (admin, token) = Admin::open(&files.private, 5).unwrap();
        let (stop, shutdown) = watch::channel(false);
        let state = Arc::new(State {
            root: root.path().to_owned(),
            config_name: "sculk.toml".to_owned(),
            origin: Origin::load(&config.web).unwrap(),
            config,
            files,
            admin,
            coordinator: Coordinator::default(),
            activity: Arc::default(),
            changes: tokio::sync::Mutex::new(()),
            browser_command: tokio::sync::Mutex::new(()),
            preflight: Mutex::default(),
            account_request: Mutex::default(),
            started: Instant::now(),
            shutdown: shutdown.clone(),
        });
        let task = tokio::spawn(serve(listener, state.clone(), shutdown));
        Self {
            _root: root,
            state,
            address,
            stop,
            task,
            token: token.unwrap(),
        }
    }

    async fn http(&self, path: &str, data: Option<Value>, headers: &[(&str, &str)]) -> Http {
        let data = data.map(|value| serde_json::to_vec(&value).unwrap());
        let method = if data.is_some() { "POST" } else { "GET" };
        let mut stream = tokio::net::TcpStream::connect(self.address).await.unwrap();
        let mut req = format!(
            "{method} {path} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n",
            self.address
        );
        for (key, value) in headers {
            req.push_str(&format!("{key}: {value}\r\n"));
        }
        if let Some(data) = &data {
            req.push_str(&format!(
                "Content-Type: application/json\r\nContent-Length: {}\r\n",
                data.len()
            ));
        }
        req.push_str("\r\n");
        stream.write_all(req.as_bytes()).await.unwrap();
        if let Some(data) = data {
            stream.write_all(&data).await.unwrap();
        }
        let mut output = String::new();
        tokio::time::timeout(Duration::from_secs(15), stream.read_to_string(&mut output))
            .await
            .unwrap()
            .unwrap();
        let (headers, body) = output.split_once("\r\n\r\n").unwrap();
        Http {
            code: headers
                .split_ascii_whitespace()
                .nth(1)
                .unwrap()
                .parse()
                .unwrap(),
            headers: headers.to_owned(),
            value: serde_json::from_str(body).unwrap_or(Value::Null),
        }
    }

    async fn setup(&self) -> (String, String, String) {
        let origin = format!("http://{}", self.address);
        let setup = self
            .http(
                "/api/login",
                Some(json!({"password":"fixture-admin-password","setup":&*self.token})),
                &[("Origin", &origin)],
            )
            .await;
        assert_eq!(setup.code, 200);
        let cookie = setup
            .headers
            .lines()
            .find_map(|line| line.strip_prefix("set-cookie: "))
            .unwrap();
        assert!(cookie.contains("HttpOnly") && cookie.contains("SameSite=Strict"));
        let cookie = cookie.split(';').next().unwrap().to_owned();
        let session = self
            .http("/api/session", None, &[("Cookie", &cookie)])
            .await;
        let csrf = session.value["csrf"].as_str().unwrap().to_owned();
        (cookie, csrf, origin)
    }

    async fn finish(self) {
        self.stop.send_replace(true);
        self.task.await.unwrap().unwrap();
    }
}

struct Http {
    code: u16,
    headers: String,
    value: Value,
}

#[tokio::test]
async fn account_reports_recovery_before_start_without_mutating_legacy_ledger() {
    let fixture = Fixture::open().await;
    let (cookie, csrf, origin) = fixture.setup().await;
    let headers = [
        ("Origin", origin.as_str()),
        ("Cookie", cookie.as_str()),
        ("X-Sculk-Csrf", csrf.as_str()),
    ];
    assert_eq!(
        fixture.http("/api/account/status", None, &[]).await.code,
        401
    );
    let saved = fixture
        .http(
            "/api/profile/reference",
            Some(json!({"email":"fixture@example.invalid","confirm":true})),
            &headers,
        )
        .await;
    assert_eq!(saved.value["ok"], true);
    let check = fixture.http("/api/account/recovery", None, &headers).await;
    assert_eq!(check.value["state"], "available");
    {
        let mut preflight = fixture.state.preflight.lock().unwrap();
        preflight.last = Some(Instant::now());
        preflight.started_at = timestamp();
        preflight.result = Some("passed");
    }
    let preflight = fixture
        .http("/api/preflight", Some(json!({"confirm":true})), &headers)
        .await;
    assert_eq!(preflight.code, 429);
    assert_eq!(preflight.value["error"], "network-preflight-cooldown");

    let ledger = br#"{"passwords":[100],"connections":[101,102],"intervention":"revoked"}"#;
    fixture
        .state
        .files
        .private
        .atomic("device.recovery.json", ledger, false)
        .unwrap();
    for _ in 0..2 {
        let denied = fixture
            .http(
                "/api/account/start",
                Some(json!({
                    "email":"fixture@example.invalid","password":"synthetic-only","room":"",
                    "account_approved":true,"room_approved":false
                })),
                &headers,
            )
            .await;
        assert_eq!(denied.code, 409);
        assert_eq!(
            denied.value["error"],
            "local-recovery-intervention-required"
        );
    }
    let report = fixture.http("/api/account/status", None, &headers).await;
    assert_eq!(report.value["operation"], Value::Null);
    assert_eq!(report.value.get("start_cooldown_seconds"), None);
    assert_eq!(
        report.value["request"]["outcome"],
        "local-recovery-intervention-required"
    );
    assert_eq!(report.value["recovery"]["intervention"], "revoked");
    assert_eq!(report.value["recovery"]["origin"], Value::Null);
    assert_eq!(
        report.value["recovery"]["passwords"]["recorded_at"],
        json!([100])
    );
    assert_eq!(
        report.value["recovery"]["connections"]["recorded_at"],
        json!([101, 102])
    );
    assert_eq!(
        report.value["recovery"]["operator_intervention_required"],
        true
    );
    assert_eq!(
        report.value["recovery"]["official_account_verification_required"],
        true
    );
    assert!(!report.value.to_string().contains("fixture@example.invalid"));
    assert!(!report.value.to_string().contains("synthetic-only"));
    assert_eq!(
        fixture
            .state
            .files
            .private
            .read("device.recovery.json", 4096)
            .unwrap(),
        ledger
    );
    assert!(!fixture.state.coordinator.pending());
    fixture.finish().await;
}

#[tokio::test]
async fn browser_rotation_revokes_cookie_and_pending_console_recovery() {
    let fixture = Fixture::open().await;
    let (cookie, csrf, origin) = fixture.setup().await;
    let ticket = fixture.state.admin.issue_setup().unwrap();
    assert_eq!(
        fixture.http("/api/bootstrap", None, &[]).await.value["recovery_available"],
        true
    );
    let body = json!({"current":"fixture-admin-password","password":"새 관리자 암호 fixture"});
    assert_eq!(
        fixture
            .http(
                "/api/password/change",
                Some(body.clone()),
                &[("Origin", &origin), ("Cookie", &cookie)]
            )
            .await
            .code,
        403
    );
    tokio::time::sleep(Duration::from_secs(1)).await;
    let result = fixture
        .http(
            "/api/password/change",
            Some(body),
            &[
                ("Origin", &origin),
                ("Cookie", &cookie),
                ("X-Sculk-Csrf", &csrf),
            ],
        )
        .await;
    assert_eq!(result.code, 200);
    assert!(result.headers.contains("Max-Age=0"));
    assert_eq!(
        fixture
            .http("/api/session", None, &[("Cookie", &cookie)])
            .await
            .code,
        401
    );
    assert_eq!(
        fixture.http("/api/bootstrap", None, &[]).await.value["recovery_available"],
        false
    );
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(
        fixture
            .http(
                "/api/login",
                Some(json!({"password":"replacement without consent","setup":&*ticket})),
                &[("Origin", &origin)]
            )
            .await
            .code,
        403
    );
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(
        fixture
            .http(
                "/api/login",
                Some(json!({"password":"fixture-admin-password"})),
                &[("Origin", &origin)]
            )
            .await
            .code,
        403
    );
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(
        fixture
            .http(
                "/api/login",
                Some(json!({"password":"새 관리자 암호 fixture"})),
                &[("Origin", &origin)]
            )
            .await
            .code,
        200
    );
    assert!(!fixture.state.coordinator.pending());
    fixture.finish().await;
}

#[tokio::test]
async fn console_recovery_is_single_use_and_serialized_against_browser_mutations() {
    let fixture = Fixture::open().await;
    let (cookie, _, origin) = fixture.setup().await;
    let lock = fixture.state.changes.lock().await;
    let handle = tokio::runtime::Handle::current();
    assert!(console::execute(
        &fixture.state,
        "sculk password reset",
        Controller::Console,
        &handle
    )
    .await
    .is_err());
    assert!(console::execute(
        &fixture.state,
        "sculk bot start",
        Controller::Console,
        &handle
    )
    .await
    .is_err());
    drop(lock);
    let token = fixture.state.admin.issue_setup().unwrap();
    tokio::time::sleep(Duration::from_secs(1)).await;
    let first = fixture
        .http(
            "/api/login",
            Some(json!({"password":"replacement admin password","setup":&*token})),
            &[("Origin", &origin)],
        )
        .await;
    assert_eq!(first.code, 200);
    assert_eq!(
        fixture
            .http("/api/session", None, &[("Cookie", &cookie)])
            .await
            .code,
        401
    );
    tokio::time::sleep(Duration::from_secs(1)).await;
    let replay = fixture
        .http(
            "/api/login",
            Some(json!({"password":"attempted repeated change","setup":&*token})),
            &[("Origin", &origin)],
        )
        .await;
    assert_eq!(replay.code, 403);
    for command in [
        "sculk bot start",
        "sculk bot restart",
        "sculk script reload",
        "sculk auth login account.json",
    ] {
        assert!(
            console::execute(&fixture.state, command, Controller::Console, &handle)
                .await
                .is_err()
        );
    }
    assert!(!fixture.state.coordinator.pending());
    fixture.finish().await;
}

#[tokio::test]
async fn loopback_bootstrap_requires_origin_single_use_csrf_and_revokes_logout() {
    let fixture = Fixture::open().await;
    assert_eq!(fixture.http("/api/status", None, &[]).await.code, 401);
    let response = fixture.http("/api/bootstrap", None, &[]).await;
    assert_eq!(response.value["setup_required"], true);
    assert!(response.headers.contains("cache-control: no-store"));
    let denied = fixture
        .http(
            "/api/login",
            Some(json!({"password":"fixture-admin-password","setup":&*fixture.token})),
            &[("Origin", "https://foreign.example")],
        )
        .await;
    assert_eq!(denied.code, 403);
    let (cookie, csrf, origin) = fixture.setup().await;
    assert_eq!(
        fixture
            .http(
                "/api/logout",
                Some(json!({"confirm":true})),
                &[("Origin", &origin), ("Cookie", &cookie)]
            )
            .await
            .code,
        403
    );
    let headers = [
        ("Origin", origin.as_str()),
        ("Cookie", cookie.as_str()),
        ("X-Sculk-CSRF", csrf.as_str()),
    ];
    assert_eq!(
        fixture
            .http("/api/logout", Some(json!({"confirm":true})), &headers)
            .await
            .code,
        200
    );
    assert_eq!(
        fixture
            .http("/api/status", None, &[("Cookie", &cookie)])
            .await
            .code,
        401
    );
    assert_eq!(
        fixture.http("/api/bootstrap", None, &[]).await.value["setup_required"],
        false
    );
    tokio::time::sleep(Duration::from_millis(1050)).await;
    let second = fixture
        .http(
            "/api/login",
            Some(json!({"password":"fixture-admin-password","setup":&*fixture.token})),
            &[("Origin", &origin)],
        )
        .await;
    assert_eq!(second.code, 403);
    tokio::time::sleep(Duration::from_millis(1050)).await;
    let authenticated = fixture
        .http(
            "/api/login",
            Some(json!({"password":"fixture-admin-password"})),
            &[("Origin", &origin)],
        )
        .await;
    assert_eq!(authenticated.code, 200);
    assert!(!authenticated.headers.contains(&cookie));
    fixture.finish().await;
}

#[tokio::test]
async fn authenticated_script_edit_rename_delete_and_compile_never_follow_symlinks() {
    let fixture = Fixture::open().await;
    let (cookie, csrf, origin) = fixture.setup().await;
    let headers = [
        ("Origin", origin.as_str()),
        ("Cookie", cookie.as_str()),
        ("X-Sculk-CSRF", csrf.as_str()),
    ];
    let list = fixture.http("/api/scripts", None, &headers).await;
    assert_eq!(list.value["scripts"][0], "초기.sc");
    let open = fixture
        .http(
            "/api/scripts/open",
            Some(json!({"name":"초기.sc"})),
            &headers,
        )
        .await;
    assert_eq!(open.code, 200);
    let rejected = fixture
        .http(
            "/api/scripts/save",
            Some(json!({"name":"../private/web-admin.sc","text":"unexpected"})),
            &headers,
        )
        .await;
    assert_eq!(rejected.code, 400);
    let external = fixture.state.root.join("outside.sc");
    fs::write(&external, "fixture").unwrap();
    symlink(&external, fixture.state.root.join("scripts/link.sc")).unwrap();
    let rejected = fixture
        .http(
            "/api/scripts/open",
            Some(json!({"name":"link.sc"})),
            &headers,
        )
        .await;
    assert_eq!(rejected.code, 422);
    fs::remove_file(fixture.state.root.join("scripts/link.sc")).unwrap();
    let edited = fixture
        .http(
            "/api/scripts/save",
            Some(json!({"name":"초기.sc","version":open.value["version"],"text":"not a script\n"})),
            &headers,
        )
        .await;
    assert_eq!(edited.code, 200);
    let diagnostics = fixture
        .http(
            "/api/scripts/validate",
            Some(json!({"confirm":true})),
            &headers,
        )
        .await;
    assert_eq!(diagnostics.value["ok"], false);
    assert_eq!(diagnostics.value["diagnostics"][0]["filename"], "초기.sc");
    let stale = fixture
        .http(
            "/api/scripts/delete",
            Some(json!({"name":"초기.sc","version":open.value["version"],"confirm":true})),
            &headers,
        )
        .await;
    assert_eq!(stale.code, 409);
    let rename=fixture.http("/api/scripts/rename",Some(json!({"name":"초기.sc","to":"새 이름.sculk","version":edited.value["version"],"confirm":true})),&headers).await;
    assert_eq!(rename.code, 200);
    let deleted = fixture
        .http(
            "/api/scripts/delete",
            Some(json!({"name":"새 이름.sculk","version":edited.value["version"],"confirm":true})),
            &headers,
        )
        .await;
    assert_eq!(deleted.code, 200);
    assert_eq!(fs::read_to_string(&external).unwrap(), "fixture");
    fixture.finish().await;
}

#[tokio::test]
async fn profile_browser_keeps_exact_ids_and_requires_independent_pin_and_owner_consent() {
    let fixture = Fixture::open().await;
    let (cookie, csrf, origin) = fixture.setup().await;
    let headers = [
        ("Origin", origin.as_str()),
        ("Cookie", cookie.as_str()),
        ("X-Sculk-CSRF", csrf.as_str()),
    ];
    let key = include_bytes!("../../../../tests/fixtures/documented-server-public.der");
    let profile = json!({"expected_user_id":"9007199254740993","email":"fixture@example.invalid","connection_mode":"direct",
        "allowed_endpoints":[{"host":"booking-loco.kakao.com","port":443}],
        "app_version":"1.2.3","os_version":"13","api_level":"33","device_name":"합성",
        "protocol_profile":"android-legacy","test_room_id":"9007199254740995","server_key_sha256":version(key)});
    let attempt = fixture
        .http(
            "/api/profile/save",
            Some(json!({"settings":profile,"key":STANDARD.encode(key),"trust_approved":false})),
            &headers,
        )
        .await;
    assert_eq!(attempt.code, 400);
    let saved = fixture
        .http(
            "/api/profile/save",
            Some(json!({"settings":profile,"key":STANDARD.encode(key),"trust_approved":true})),
            &headers,
        )
        .await;
    assert_eq!(saved.code, 200);
    assert_eq!(saved.value["ok"], true);
    let mut no_room = profile.clone();
    no_room["test_room_id"] = "".into();
    no_room["expected_user_id"] = "".into();
    let discovery = fixture
        .http(
            "/api/profile/save",
            Some(json!({"settings":no_room,"key":null,"trust_approved":true})),
            &headers,
        )
        .await;
    assert_eq!(discovery.code, 200);
    assert_eq!(discovery.value["ok"], true);
    let viewed = fixture.http("/api/profile", None, &headers).await;
    assert!(viewed.value["profile"]["test_room_id"].is_null());
    assert!(viewed.value["profile"]["expected_user_id"].is_null());
    assert!(Prepared::load(
        &fixture.state.files.private_path.join(PROFILE),
        &Progress::default(),
        false,
    )
    .is_err());
    let mut tablet = no_room.clone();
    tablet["protocol_profile"] = "android-tablet".into();
    tablet["app_version"] = "25.9.2".into();
    tablet["device_name"] = "SM-T870".into();
    tablet["follow_assigned_endpoints"] = true.into();
    let automatic = fixture
        .http(
            "/api/profile/save",
            Some(json!({"settings":tablet,"key":null,"trust_approved":true})),
            &headers,
        )
        .await;
    assert_eq!(automatic.code, 200);
    assert_eq!(automatic.value["ok"], true);
    let mut strict = tablet.clone();
    strict["follow_assigned_endpoints"] = false.into();
    let rejected = fixture
        .http(
            "/api/profile/save",
            Some(json!({"settings":strict,"key":null,"trust_approved":true})),
            &headers,
        )
        .await;
    assert_eq!(rejected.value["ok"], false);
    let restored = fixture
        .http(
            "/api/profile/save",
            Some(json!({"settings":profile,"key":null,"trust_approved":true})),
            &headers,
        )
        .await;
    assert_eq!(restored.value["ok"], true);
    let legacy_device = fixture.state.files.private_path.join("legacy-device");
    sculk_client::auth::DeviceIdentity::load_or_create(&legacy_device).unwrap();
    let legacy_key = fixture.state.files.private_path.join("operator-public.der");
    fixture
        .state
        .files
        .private
        .atomic("operator-public.der", key, false)
        .unwrap();
    let mut from_cli: Value =
        serde_json::from_slice(&fixture.state.files.private.read(PROFILE, 16_384).unwrap())
            .unwrap();
    from_cli["device_file"] = json!(&legacy_device);
    from_cli["server_key_file"] = json!(&legacy_key);
    from_cli["protocol_profile"] = Value::Null;
    fixture
        .state
        .files
        .private
        .atomic(PROFILE, &serde_json::to_vec(&from_cli).unwrap(), true)
        .unwrap();
    let resaved = fixture
        .http(
            "/api/profile/save",
            Some(json!({"settings":profile,"key":null,"trust_approved":true})),
            &headers,
        )
        .await;
    assert_eq!(resaved.code, 200);
    assert_eq!(resaved.value["ok"], true);
    let preserved: Value =
        serde_json::from_slice(&fixture.state.files.private.read(PROFILE, 16_384).unwrap())
            .unwrap();
    assert_eq!(preserved["device_file"], json!(&legacy_device));
    assert_eq!(preserved["server_key_file"], json!(&legacy_key));
    let mut different = profile.clone();
    different["expected_user_id"] = "9007199254740994".into();
    assert_eq!(
        fixture
            .http(
                "/api/profile/save",
                Some(json!({"settings":different,"key":null,"trust_approved":true})),
                &headers
            )
            .await
            .code,
        409
    );
    let viewed = fixture.http("/api/profile", None, &headers).await;
    assert_eq!(viewed.value["profile"]["test_room_id"], "9007199254740995");
    assert_eq!(
        viewed.value["profile"]["expected_user_id"],
        "9007199254740993"
    );
    assert_eq!(viewed.value["profile"]["profile_validated"], false);
    assert!(viewed.value["profile"].get("server_key_file").is_none());
    for (room, approved) in [("9007199254740995", false), ("42", true)] {
        let response=fixture.http("/api/account/start",Some(json!({"email":"fixture@example.invalid","password":"synthetic-never-submitted","room":room,
            "account_approved":approved,"room_approved":true})),&headers).await;
        assert!(response.code == 400 || response.code == 403);
    }
    let policy = fixture
        .http(
            "/api/runtime/policy",
            Some(
                json!({"writes":true,"member_directory":true,"prefixes":["봇아 "],"confirm":true}),
            ),
            &headers,
        )
        .await;
    assert_eq!(policy.code, 200);
    let host = fixture.state.runtime_config().unwrap();
    assert!(host.live.enable_write);
    assert!(host.live.member_directory);
    assert!(host
        .rooms
        .iter()
        .any(|room| room.id == 9_007_199_254_740_995 && room.prefixes == ["봇아 "]));
    assert!(host
        .rooms
        .iter()
        .any(|room| room.id == host.bot.offline_room));
    let room = "9007199254740995";
    let sender = "9007199254740993";
    let input =
        |grant, confirm| json!({"room":room,"sender":sender,"grant":grant,"confirm":confirm});
    assert_eq!(
        fixture
            .http("/api/permissions/kick", Some(input(true, false)), &headers)
            .await
            .code,
        400
    );
    let granted = fixture
        .http("/api/permissions/kick", Some(input(true, true)), &headers)
        .await;
    assert_eq!(granted.code, 200);
    assert_eq!(
        granted.value["rules"][0],
        json!({"room":room,"sender":sender,"grant":true})
    );
    let revoked = fixture
        .http("/api/permissions/kick", Some(input(false, true)), &headers)
        .await;
    assert_eq!(revoked.code, 200);
    assert_eq!(revoked.value["rules"][0]["grant"], false);
    let viewed = fixture.http("/api/permissions/kick", None, &headers).await;
    assert_eq!(viewed.value, revoked.value);
    assert!(fixture.state.runtime_config().unwrap().live.enable_write);
    assert!(!fixture.state.coordinator.pending());
    let report = fixture.http("/api/diagnostics", None, &headers).await;
    assert!(!report.value.to_string().contains("fixture@example.invalid"));
    fixture.finish().await;
}

#[test]
fn panel_egg_matches_install_script_and_has_no_credential_variables() {
    let egg: Value = serde_json::from_str(include_str!(
        "../../../../deploy/hydrodactyl/egg-sculk.json"
    ))
    .unwrap();
    assert_eq!(egg["meta"]["version"], "PTDL_v2");
    assert_eq!(egg["startup"], "bash start.sh");
    assert_eq!(egg["config"]["stop"], "^C");
    let installer = &egg["scripts"]["installation"];
    assert_eq!(installer["container"], egg["docker_images"]["Debian"]);
    let script = installer["script"].as_str().unwrap();
    assert!(script.contains(include_str!("../../../../deploy/hydrodactyl/start.sh")));
    assert!(script.contains("sha256sum --check"));
    assert!(script.contains("--install"));
    for source_tool in ["git clone", "git fetch", "cargo ", "rustup"] {
        assert!(!script.contains(source_tool));
    }
    assert!(egg["variables"].as_array().unwrap().iter().all(|variable| {
        let name = variable["env_variable"].as_str().unwrap();
        matches!(
            name,
            "SCULK_AUTO_UPDATE"
                | "SCULK_VERSION"
                | "SCULK_MODE"
                | "SCULK_PUBLIC_ORIGIN"
                | "SCULK_TRUSTED_PROXY"
        )
    }));
    for (name, default) in [("SCULK_AUTO_UPDATE", "true"), ("SCULK_VERSION", "")] {
        assert!(egg["variables"].as_array().unwrap().iter().any(|variable| {
            variable["env_variable"] == name && variable["default_value"] == default
        }));
    }
}

#[tokio::test]
async fn version_and_update_controls_require_administrator_access() {
    let fixture = Fixture::open().await;
    let (cookie, _, origin) = fixture.setup().await;
    let trusted = [("Origin", origin.as_str()), ("Cookie", cookie.as_str())];
    let status = fixture.http("/api/status", None, &trusted).await;
    assert_eq!(
        status.value["build"]["version"],
        crate::build_version::display()
    );
    let rejected = fixture
        .http("/api/update/check", Some(json!({})), &trusted)
        .await;
    assert_eq!(rejected.code, 403);
    let allowed = fixture.http("/api/update", None, &trusted).await;
    assert_eq!(allowed.code, 200);
    assert!(allowed.value["managed"].is_boolean());
    fixture.finish().await;
}

#[tokio::test]
async fn reference_preset_requires_explicit_consent_and_does_not_replace_profile() {
    let fixture = Fixture::open().await;
    let (cookie, csrf, origin) = fixture.setup().await;
    let headers = [
        ("Origin", origin.as_str()),
        ("Cookie", cookie.as_str()),
        ("X-Sculk-CSRF", csrf.as_str()),
    ];
    assert_eq!(version(REFERENCE_KEY), REFERENCE_PIN);
    let denied = fixture
        .http(
            "/api/profile/reference",
            Some(json!({"email":"fixture@example.invalid","confirm":false})),
            &headers,
        )
        .await;
    assert_eq!(denied.code, 400);
    assert!(!fixture.state.files.private.exists(PROFILE).unwrap());
    let saved = fixture
        .http(
            "/api/profile/reference",
            Some(json!({"email":"fixture@example.invalid","confirm":true})),
            &headers,
        )
        .await;
    assert_eq!(saved.code, 200);
    assert_eq!(saved.value["ok"], true);
    let viewed = fixture.http("/api/profile", None, &headers).await;
    let profile = &viewed.value["profile"];
    assert!(profile["expected_user_id"].is_null());
    assert!(profile["test_room_id"].is_null());
    assert_eq!(profile["follow_assigned_endpoints"], true);
    assert_eq!(profile["server_key_sha256"], REFERENCE_PIN);
    assert_eq!(profile["protocol_profile"], "android-tablet");
    assert_eq!(profile["connection_mode"], "direct");
    assert_eq!(profile["allowed_endpoints"].as_array().unwrap().len(), 1);
    assert!(!fixture.state.coordinator.pending());
    let replacement = fixture
        .http(
            "/api/profile/reference",
            Some(json!({"email":"other@example.invalid","confirm":true})),
            &headers,
        )
        .await;
    assert_eq!(replacement.code, 409);
    let reset = fixture
        .http(
            "/api/profile/room/reset",
            Some(json!({"confirm":true})),
            &headers,
        )
        .await;
    assert_eq!(reset.code, 200);
    let viewed = fixture.http("/api/profile", None, &headers).await;
    assert_eq!(viewed.value["profile"]["email"], "fixture@example.invalid");
    assert_eq!(viewed.value["profile"]["server_key_sha256"], REFERENCE_PIN);
    fixture.finish().await;
}

#[tokio::test]
async fn browser_console_uses_shared_commands_without_capturing_private_input() {
    let fixture = Fixture::open().await;
    let (cookie, csrf, origin) = fixture.setup().await;
    let headers = [
        ("Origin", origin.as_str()),
        ("Cookie", cookie.as_str()),
        ("X-Sculk-Csrf", csrf.as_str()),
    ];
    assert_eq!(fixture.http("/api/activity", None, &[]).await.code, 401);
    let command = |line| Some(json!({"line":line}));
    assert_eq!(
        fixture
            .http(
                "/api/console/execute",
                command("sculk status"),
                &headers[..2]
            )
            .await
            .code,
        403,
    );
    let catalog = fixture.http("/api/console/commands", None, &headers).await;
    let names = catalog.value["commands"].as_array().unwrap();
    assert!(names.contains(&json!("account recovery status")));
    assert!(!names.contains(&json!("password reset")));
    let version = fixture
        .http("/api/console/execute", command("sculk version"), &headers)
        .await;
    assert_eq!(version.value["ok"], true);
    assert_eq!(version.value["output"]["history"], "version");
    assert!(version.value["output"]["text"]
        .as_str()
        .unwrap()
        .contains(crate::build_version::VERSION));
    let search = fixture
        .http(
            "/api/console/execute",
            command("sculk syntax search \"message\""),
            &headers,
        )
        .await;
    assert_eq!(search.value["ok"], true);
    assert!(search.value["output"]["history"].is_null());
    let room_check = fixture
        .http(
            "/api/console/execute",
            command("sculk rooms list"),
            &headers,
        )
        .await;
    assert_eq!(room_check.value["error"], "no-account-operation");
    let forbidden = fixture
        .http(
            "/api/console/execute",
            command("sculk password reset never-record-this"),
            &headers,
        )
        .await;
    assert_eq!(forbidden.value["ok"], false);
    assert!(!forbidden.value.to_string().contains("never-record-this"));
    assert!(!fixture.state.admin.recovery_available());
    let malformed = fixture
        .http("/api/console/execute", command("echo hello"), &headers)
        .await;
    assert_eq!(malformed.value["ok"], false);
    assert!(fixture.state.coordinator.get().is_none());

    fixture.state.activity.record("info", "test", "passed");
    let activity = fixture.http("/api/activity?after=0", None, &headers).await;
    assert_eq!(activity.value["entries"][0]["event"], "test");
    let cleared = fixture.http("/api/activity?after=1", None, &headers).await;
    assert_eq!(cleared.value["entries"], json!([]));
    let export = fixture.http("/api/diagnostics", None, &headers).await;
    assert_eq!(export.value["activity"][0]["outcome"], "passed");
    assert!(!export.value.to_string().contains("never-record-this"));
    fixture.finish().await;
}

#[tokio::test]
async fn original_device_is_required_when_history_survives_reinstallation() {
    let fixture = Fixture::open().await;
    let (cookie, csrf, origin) = fixture.setup().await;
    let headers = [
        ("Origin", origin.as_str()),
        ("Cookie", cookie.as_str()),
        ("X-Sculk-Csrf", csrf.as_str()),
    ];
    let saved = fixture
        .http(
            "/api/profile/reference",
            Some(json!({"email":"fixture@example.invalid","confirm":true})),
            &headers,
        )
        .await;
    assert_eq!(saved.value["ok"], true);
    let ledger = br#"{"passwords":[100],"connections":[101],"intervention":"budget"}"#;
    fixture
        .state
        .files
        .private
        .atomic("device.recovery.json", ledger, false)
        .unwrap();
    let profile = fixture.http("/api/profile", None, &headers).await;
    assert_eq!(profile.value["original_identity_missing"], true);
    let body = json!({"email":"fixture@example.invalid","password":"synthetic-only","room":"","account_approved":true,"room_approved":false});
    for _ in 0..2 {
        let response = fixture
            .http("/api/account/start", Some(body.clone()), &headers)
            .await;
        assert_eq!(response.value["error"], "original-device-identity-required");
    }
    let diagnostics = fixture.http("/api/account/status", None, &headers).await;
    assert_eq!(diagnostics.value["recovery"]["state"], "available");
    assert!(diagnostics.value["operation"].is_null());
    assert!(!fixture.state.files.private.exists("device").unwrap());
    assert_eq!(
        fixture
            .state
            .files
            .private
            .read("device.recovery.json", 4096)
            .unwrap(),
        ledger
    );
    fixture.finish().await;
}
