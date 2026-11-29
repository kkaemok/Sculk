//! One owner job per process. The shared device lock also excludes the CLI.
use super::{files::Files, security::Admin, ApiError, State};
use crate::{
    live::{
        multi, Reload, RunControl, RunPolicy, RunSetup, RuntimeError, RuntimeStatus, SetupError,
    },
    Host, Result,
};
use sculk_auth_client::{Approved, Prepared, Progress, RegistrationUi, Stage};
use sculk_bot::RoomId;
use sculk_client::{
    messaging::SendError,
    monitor::{Monitor, Status},
    read_only::{MemberSnapshot, RoomKind},
    session::{Session, State as SessionState},
};
use serde_json::{json, Value};
use std::{
    future::Future,
    io,
    pin::Pin,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use tokio::sync::{mpsc, oneshot, watch};
use zeroize::Zeroizing;

pub const PROFILE: &str = "auth.json";
const WRITE_LEDGER: &str = "web-test-write.json";
const AUTH_DELAY: Duration = Duration::from_secs(30);

#[derive(Default)]
pub struct Coordinator {
    current: Mutex<Option<Arc<Job>>>,
}

pub enum Request {
    Rooms,
    Members,
    Receive,
    Send(Zeroizing<String>),
    Activate {
        writes: bool,
        trigger: Option<Zeroizing<String>>,
        rooms: Vec<RoomId>,
    },
}

struct Review {
    token: Zeroizing<String>,
    text: Zeroizing<String>,
    expires: Instant,
}

struct Details {
    phase: &'static str,
    action: &'static str,
    outcome: &'static str,
    busy: bool,
    registration: Option<oneshot::Sender<bool>>,
    challenge: Option<Zeroizing<String>>,
    review: Option<Review>,
    selected: Option<Value>,
    rooms: Option<Value>,
    snapshot: Option<Value>,
    test_write_used: bool,
}

impl Default for Details {
    fn default() -> Self {
        Self {
            phase: "awaiting-authorization",
            action: "none",
            outcome: "not-run",
            busy: false,
            registration: None,
            challenge: None,
            review: None,
            selected: None,
            rooms: None,
            snapshot: None,
            test_write_used: false,
        }
    }
}

pub struct Job {
    pub owner: u64,
    pub room: RoomId,
    started: Instant,
    pub profile_stamp: [u8; 32],
    pub attested: AtomicBool,
    active: AtomicBool,
    pub done: AtomicBool,
    stop: watch::Sender<bool>,
    reload: watch::Sender<u64>,
    requests: mpsc::Sender<Request>,
    details: Mutex<Details>,
    progress: Progress,
    monitor: Monitor,
    runtime: Arc<Mutex<RuntimeStatus>>,
    room_control: Mutex<Option<multi::Rooms>>,
}

pub struct Start {
    pub owner: u64,
    pub room: RoomId,
    pub prepared: Prepared,
    pub approval: Approved,
    pub profile_stamp: [u8; 32],
    pub progress: Progress,
}

impl Coordinator {
    pub fn get(&self) -> Option<Arc<Job>> {
        self.current.lock().ok()?.clone()
    }

    pub fn pending(&self) -> bool {
        self.get()
            .is_some_and(|job| !job.done.load(Ordering::Acquire))
    }

    pub fn cancel(&self) {
        if let Some(job) = self.get() {
            job.cancel();
        }
    }

    pub fn start(&self, state: Arc<State>, start: Start) -> std::result::Result<(), ApiError> {
        let Start {
            owner,
            room,
            mut prepared,
            approval,
            profile_stamp,
            progress,
        } = start;
        let mut slot = self.current.lock().map_err(|_| ApiError::internal())?;
        if let Some(current) = &*slot {
            if !current.done.load(Ordering::Acquire) {
                return Err(ApiError::conflict("an-account-operation-is-already-active"));
            }
            if current.started.elapsed() < AUTH_DELAY {
                return Err(ApiError::limited());
            }
        }
        let (stop, cancel) = watch::channel(false);
        let (reload, _) = watch::channel(0);
        let (requests, receiver) = mpsc::channel(1);
        let monitor = Monitor::new(128).map_err(|_| ApiError::internal())?;
        prepared.monitor(monitor.clone());
        let job = Arc::new(Job {
            owner,
            room,
            started: Instant::now(),
            profile_stamp,
            attested: AtomicBool::new(prepared.require_validated_profile().is_ok()),
            active: AtomicBool::new(false),
            done: AtomicBool::new(false),
            stop,
            reload,
            requests,
            details: Mutex::new(Details::default()),
            progress,
            monitor,
            runtime: Arc::new(Mutex::new(RuntimeStatus::default())),
            room_control: Mutex::new(None),
        });
        *slot = Some(job.clone());
        tokio::spawn(async move {
            let _completion = Completion(job.clone());
            let run = job.run(state.clone(), prepared, approval, receiver, cancel);
            tokio::pin!(run);
            let outcome = tokio::select! {
                result = &mut run => result,
                _ = job.watch_owner(&state.admin) => {
                    job.cancel();
                    run.await
                }
            };
            job.finish(outcome);
        });
        Ok(())
    }
}

struct Completion(Arc<Job>);
impl Drop for Completion {
    fn drop(&mut self) {
        self.0.clear_challenge();
        self.0.done.store(true, Ordering::Release);
    }
}

impl Job {
    pub fn cancel(&self) {
        self.stop.send_replace(true);
        self.clear_challenge();
        if let Ok(mut details) = self.details.lock() {
            details.registration.take();
            details.review.take();
        }
    }

    pub fn cancel_untransferred(&self, epoch: u64) {
        if self.owner == epoch && !self.active.load(Ordering::Acquire) {
            self.cancel();
        }
    }

    async fn watch_owner(&self, admin: &Admin) {
        loop {
            tokio::time::sleep(Duration::from_secs(1)).await;
            if !self.active.load(Ordering::Acquire)
                && (self.started.elapsed() >= Duration::from_secs(600) || !admin.active(self.owner))
            {
                return;
            }
        }
    }

    fn phase(&self, phase: &'static str) {
        if let Ok(mut details) = self.details.lock() {
            details.phase = phase;
        }
    }

    pub fn running(&self) -> bool {
        self.active.load(Ordering::Acquire) && !self.done.load(Ordering::Acquire)
    }

    pub fn reload(&self) -> std::result::Result<(), ApiError> {
        if !self.active.load(Ordering::Acquire) || self.done.load(Ordering::Acquire) {
            return Err(ApiError::conflict("runtime-is-not-active"));
        }
        self.reload
            .send_modify(|sequence| *sequence = sequence.wrapping_add(1));
        Ok(())
    }

    pub fn registration(&self, owner: u64, accept: bool) -> std::result::Result<(), ApiError> {
        self.check_owner(owner)?;
        self.details
            .lock()
            .map_err(|_| ApiError::internal())?
            .registration
            .take()
            .ok_or_else(|| ApiError::conflict("no-registration-decision-pending"))?
            .send(accept)
            .map_err(|_| ApiError::conflict("registration-expired"))
    }

    fn check_owner(&self, epoch: u64) -> std::result::Result<(), ApiError> {
        if self.owner != epoch || self.done.load(Ordering::Acquire) || *self.stop.borrow() {
            return Err(ApiError::conflict("no-operation-owned-by-this-session"));
        }
        Ok(())
    }

    pub fn enqueue(&self, epoch: u64, request: Request) -> std::result::Result<(), ApiError> {
        self.check_owner(epoch)?;
        let mut details = self.details.lock().map_err(|_| ApiError::internal())?;
        if details.phase != "ready" || details.busy {
            return Err(ApiError::conflict("selected-room-probe-is-not-idle"));
        }
        if let Request::Activate { rooms, trigger, .. } = &request {
            if rooms.is_empty()
                || rooms.len() > 16
                || rooms
                    .iter()
                    .enumerate()
                    .any(|(index, id)| rooms[..index].contains(id))
                || (trigger.is_some() && rooms.as_slice() != [self.room])
                || rooms.iter().any(|id| {
                    *id != self.room
                        && !details
                            .rooms
                            .as_ref()
                            .and_then(|listing| listing["rooms"].as_array())
                            .is_some_and(|listing| {
                                listing.iter().any(|item| {
                                    item["id"].as_str() == Some(id.get().to_string().as_str())
                                })
                            })
                })
            {
                return Err(ApiError::bad("invalid-room-scope"));
            }
        }
        self.requests
            .try_send(request)
            .map_err(|_| ApiError::conflict("operation-unavailable"))?;
        details.busy = true;
        Ok(())
    }

    pub fn toggle_room(
        &self,
        epoch: u64,
        room: RoomId,
        enabled: bool,
    ) -> std::result::Result<(), ApiError> {
        self.check_owner(epoch)?;
        if !self.running() {
            return Err(ApiError::conflict("runtime-is-not-active"));
        }
        let control = self.room_control.lock().map_err(|_| ApiError::internal())?;
        control
            .as_ref()
            .ok_or_else(|| ApiError::conflict("multi-room-runtime-not-active"))?
            .toggle(room, enabled)
            .map_err(|_| ApiError::bad("room-not-approved"))
    }

    pub fn review(
        &self,
        epoch: u64,
        text: Zeroizing<String>,
    ) -> std::result::Result<Value, ApiError> {
        self.check_owner(epoch)?;
        if text.trim().is_empty() || text.len() > 4096 || text.contains('\0') {
            return Err(ApiError::bad("invalid-test-message"));
        }
        let mut details = self.details.lock().map_err(|_| ApiError::internal())?;
        if details.phase != "ready" || details.busy || details.test_write_used {
            return Err(ApiError::conflict("test-send-unavailable"));
        }
        let token = Zeroizing::new(super::security::token().map_err(|_| ApiError::internal())?);
        let preview = json!({"room": self.room.get().to_string(),"text":&*text,"ticket":&*token});
        details.review = Some(Review {
            token,
            text,
            expires: Instant::now() + Duration::from_secs(60),
        });
        Ok(preview)
    }

    pub fn submit(&self, epoch: u64, ticket: &str) -> std::result::Result<(), ApiError> {
        use subtle::ConstantTimeEq;
        self.check_owner(epoch)?;
        let mut details = self.details.lock().map_err(|_| ApiError::internal())?;
        if details.phase != "ready" || details.busy || details.test_write_used {
            return Err(ApiError::conflict("test-send-unavailable"));
        }
        let review = details
            .review
            .take()
            .filter(|review| {
                review.expires > Instant::now()
                    && bool::from(review.token.as_bytes().ct_eq(ticket.as_bytes()))
            })
            .ok_or_else(|| ApiError::conflict("test-send-review-missing-or-expired"))?;
        self.requests
            .try_send(Request::Send(review.text))
            .map_err(|_| ApiError::conflict("operation-unavailable"))?;
        details.busy = true;
        details.test_write_used = true;
        Ok(())
    }

    pub fn can_attest(&self, epoch: u64, hash: [u8; 32]) -> bool {
        let milestones = self.progress.milestones();
        self.check_owner(epoch).is_ok()
            && hash == self.profile_stamp
            && milestones.https_authentication
            && milestones.loginlist
            && milestones.selected_room
            && milestones.controlled_message
            && milestones.write_acknowledged
            && self
                .details
                .lock()
                .is_ok_and(|d| d.phase == "ready" && !d.busy)
    }

    pub fn status(&self, epoch: u64) -> Value {
        let details = self.details.lock().unwrap_or_else(|err| err.into_inner());
        let runtime = self.runtime.lock().unwrap_or_else(|err| err.into_inner());
        let stage = self.progress.stage.get();
        json!({
            "phase": details.phase, "stage": stage, "milestones": self.progress.milestones(),
            "action": details.action, "outcome": details.outcome, "busy": details.busy,
            "owner": epoch == self.owner, "registration": epoch == self.owner && details.registration.is_some(),
            "challenge_available": epoch == self.owner && details.challenge.is_some(),
            "running": self.active.load(Ordering::Acquire) && !self.done.load(Ordering::Acquire),
            "attested": self.attested.load(Ordering::Acquire),
            "runtime": &*runtime
        })
    }

    pub fn private_status(&self, epoch: u64) -> std::result::Result<Value, ApiError> {
        self.check_owner(epoch)?;
        let details = self.details.lock().map_err(|_| ApiError::internal())?;
        Ok(json!({
            "challenge":details.challenge.as_deref().map(String::as_str),
            "selected":details.selected, "rooms": details.rooms, "snapshot": details.snapshot,
            "room_id": self.room.get().to_string(),
            "runtime_rooms": self.room_control.lock().map_err(|_| ApiError::internal())?.as_ref().map(multi::Rooms::status),
        }))
    }

    pub fn diagnostics(&self, filter: Option<&str>) -> Value {
        let (stats, recent) = self.monitor.snapshot();
        let entries: Vec<_> = recent.into_iter().filter(|entry| filter.is_none_or(|filter| entry.command == filter))
            .map(|entry| json!({
                "time_ms": entry.time_ms, "generation": entry.generation, "command": entry.command,
                "direction": match entry.status {
                    Status::Request | Status::WriteFailed => "tx",
                    Status::Timeout => "local",
                    _ => "rx",
                },
                "status": format!("{:?}",entry.status),
                "bytes":entry.packet_bytes, "elapsed_ms":entry.elapsed.map(|d|d.as_millis()),
                "pending":entry.pending,"queued":entry.queued,
            })).collect();
        let status = self.status(self.owner);
        json!({
            "stage": self.progress.stage.get(), "milestones": self.progress.milestones(),
            "phase": status["phase"], "outcome": status["outcome"],
            "requests": stats.requests, "acknowledgments": stats.acknowledgments, "rejections":stats.rejections,
            "events":stats.events, "generations":stats.generations, "pending_peak":stats.pending_peak,
            "queued_peak":stats.queued_peak, "dropped":stats.dropped,"overwritten":stats.overwritten,
            "entries":entries,
        })
    }

    fn complete_action(&self, action: &'static str, outcome: &'static str) {
        if let Ok(mut details) = self.details.lock() {
            details.busy = false;
            details.action = action;
            details.outcome = outcome;
        }
    }

    fn finish(&self, result: Result<()>) {
        let mut details = self.details.lock().unwrap_or_else(|err| err.into_inner());
        details.challenge.take();
        details.registration.take();
        details.review.take();
        details.busy = false;
        details.phase = match &result {
            Err(err)
                if matches!(
                    err.downcast_ref::<RuntimeError>(),
                    Some(RuntimeError::Intervention)
                ) || matches!(
                    err.downcast_ref::<sculk_client::auth::Error>(),
                    Some(sculk_client::auth::Error::Expired)
                ) || matches!(
                    err.downcast_ref::<sculk_client::connect::Error>(),
                    Some(sculk_client::connect::Error::Expired)
                ) =>
            {
                "reauthorization-required"
            }
            Err(_) if !*self.stop.borrow() => "failed",
            _ => "disconnected",
        };
        if let Err(error) = &result {
            details.outcome = if let Some(runtime) = error.downcast_ref::<RuntimeError>() {
                match runtime {
                    RuntimeError::UnknownDelivery => "delivery-unknown",
                    RuntimeError::ValidationTimeout => "command-timeout",
                    RuntimeError::Rejected(_) => "write-rejected",
                    RuntimeError::Intervention => "reauthorization-required",
                    _ => runtime.diagnostic().0,
                }
            } else if let Some(setup) = error.downcast_ref::<SetupError>() {
                setup.code()
            } else {
                match error.to_string().as_str() {
                    "invalid-host-configuration" => "invalid-host-configuration",
                    "owner-profile-attestation-required" => "profile-attestation-required",
                    "operator-write-policy-denied" => "operator-write-policy-denied",
                    "runtime setup worker failed" => "runtime-setup-worker-failed",
                    _ => sculk_auth_client::failure_category(error),
                }
            };
        }
    }

    async fn run(
        &self,
        state: Arc<State>,
        prepared: Prepared,
        approval: Approved,
        receiver: mpsc::Receiver<Request>,
        cancel: watch::Receiver<bool>,
    ) -> Result<()> {
        if !state.admin.active(self.owner) {
            return Ok(());
        }
        self.phase("authenticating");
        let authorized = prepared
            .authorize_with(approval, false, &self.progress, cancel.clone(), self)
            .await?;
        self.phase("connecting");
        let session = authorized.connect(&self.progress, cancel.clone()).await?;
        self.probe(state, authorized, session, receiver, cancel)
            .await
    }

    async fn probe(
        &self,
        state: Arc<State>,
        authorized: sculk_auth_client::Authorized,
        mut session: Session,
        mut requests: mpsc::Receiver<Request>,
        mut cancel: watch::Receiver<bool>,
    ) -> Result<()> {
        let mut session_state = session.subscribe();
        let outcome = async {
            self.progress.stage.set(Stage::RoomSelection);
            let details = tokio::select! {biased;
                _ = crate::live::wait_cancel(&mut cancel) => return Ok(None),
                details = session.room_details(self.room) => details?,
            };
            self.progress.completed(Stage::RoomSelection);
            {
                let mut shared = self.details.lock().map_err(|_| "room status unavailable")?;
                shared.selected = Some(json!({
                    "id":details.info.id.get().to_string(),
                    "name":details.name,
                    "type":details.kind.map(|kind|match kind {RoomKind::Named(name)=>Value::from(name),RoomKind::Numeric(code)=>Value::from(code)}),
                    "member_count":details.info.active_members,
                    "role":Value::Null,
                }));
            }
            self.phase("ready");
            loop {
                let request = tokio::select! { biased;
                    _ = crate::live::wait_cancel(&mut cancel) => return Ok(None),
                    change = session_state.changed() => {
                        if change.is_err() {
                            return Ok(None);
                        }
                        match &*session_state.borrow() {
                            SessionState::Authenticated => continue,
                            SessionState::Closed => return Ok(None),
                            SessionState::Failed(sculk_client::session::AuthError::Expired) => {
                                return Err(RuntimeError::Intervention.into());
                            }
                            SessionState::Failed(error) => return Err(error.clone().into()),
                            _ => return Err("selected-room session lost authentication".into()),
                        }
                    },
                    request = requests.recv() => match request { Some(value) => value, None => return Ok(None) },
                };
                if !state.admin.active(self.owner) { return Ok(None); }
                match request {
                    Request::Rooms => {
                        self.progress.stage.set(Stage::RoomPage);
                        let listing = tokio::time::timeout(Duration::from_secs(25), session.list_rooms(4, 128, cancel.clone())).await;
                        let status = match listing {
                            Ok(Ok(listing)) => {
                                let rooms: Vec<_> = listing.rooms.into_iter().map(|room| json!({
                                    "id":room.id.get().to_string(), "type":room.kind, "member_count":room.active_members,
                                })).collect();
                                if let Ok(mut details) = self.details.lock() {
                                    details.rooms = Some(json!({
                                        "rooms":rooms,"complete":listing.status.is_ok(),
                                        "limit":listing.status.err().map(|limit| format!("{limit:?}")),
                                    }));
                                }
                                "passed"
                            },
                            _ => "read-failed",
                        };
                        self.complete_action("room-list",status);
                    }
                    Request::Members => {
                        let results = tokio::time::timeout(Duration::from_secs(25), session.room_member_snapshot(self.room, cancel.clone())).await;
                        let status = match results {
                            Ok(Ok(snapshot)) => {
                                let (complete, count, expected, reason) = match snapshot {
                                    MemberSnapshot::Complete(members) => (true, members.members.len(), None, None),
                                    MemberSnapshot::Partial {members, expected_count, reason} => (false,members.members.len(),expected_count,Some(format!("{reason:?}"))),
                                };
                                if let Ok(mut details) = self.details.lock() {
                                    details.snapshot = Some(json!({"complete":complete,"observed":count,"expected":expected,"reason":reason}));
                                }
                                "passed"
                            },
                            _ => "read-failed",
                        };
                        self.complete_action("member-snapshot",status);
                    }
                    Request::Receive => {
                        let received = sculk_auth_client::validation::receive_one(
                            &session, self.room, Duration::from_secs(35), cancel.clone(), &self.progress,
                        ).await;
                        self.complete_action("receive", match received {
                            Ok(()) => "passed",
                            Err(sculk_auth_client::validation::Error::Timeout) => "timed-out",
                            Err(_) => "receive-failed",
                        });
                    }
                    Request::Send(text) => {
                        let result = self.send_once(&state.files, &session, &text, cancel.clone()).await;
                        self.complete_action("send", result);
                    }
                    Request::Activate {writes, trigger, rooms} => {
                        return Ok(Some((writes, trigger, rooms)));
                    }
                }
            }
        }.await;
        let (writes, trigger, rooms) = match outcome {
            Ok(Some(action)) => action,
            other => {
                let closed =
                    tokio::time::timeout(Duration::from_secs(6), session.disconnect_checked())
                        .await;
                if matches!(closed, Ok(Ok(()))) {
                    self.progress.completed(Stage::Shutdown);
                }
                return other.map(|_| ());
            }
        };

        let single = trigger.is_some();
        if !single {
            let control = multi::Rooms::new(rooms.clone())?;
            let setup_state = state.clone();
            let setups = tokio::task::spawn_blocking(move || -> Result<_> {
                let config = setup_state
                    .runtime_config()
                    .map_err(|_| "invalid-host-configuration")?;
                if writes && (!config.live.enable_write || pending_test(&setup_state.files)?) {
                    return Err("operator-write-policy-denied".into());
                }
                let host = Host {
                    config: config.clone(),
                    directory: &setup_state.root,
                };
                let setups = multi::prepare(&host, &rooms, writes, &setup_state.files.scripts)?;
                Ok((setups, config))
            })
            .await
            .map_err(|_| "runtime setup worker failed")?;
            let (setups, config) = match setups {
                Ok(value) => value,
                Err(error) => {
                    let _ =
                        tokio::time::timeout(Duration::from_secs(6), session.disconnect_checked())
                            .await;
                    return Err(error);
                }
            };
            if *cancel.borrow() || !state.admin.active(self.owner) {
                let _ = tokio::time::timeout(Duration::from_secs(6), session.disconnect_checked())
                    .await;
                return Ok(());
            }
            *self
                .room_control
                .lock()
                .map_err(|_| "room control unavailable")? = Some(control.clone());
            self.active.store(true, Ordering::Release);
            self.phase("running");
            return multi::run(
                setups,
                authorized,
                session,
                RunControl {
                    progress: &self.progress,
                    cancel,
                    trigger: None,
                    reload: Some(Reload {
                        signal: None,
                        requests: Some(self.reload.subscribe()),
                        scripts: Some(state.files.scripts.clone()),
                        config,
                        directory: state.root.clone(),
                    }),
                    observe: Some(self.runtime.clone()),
                },
                control,
            )
            .await;
        }
        let state_for_setup = state.clone();
        let vetted = self.attested.load(Ordering::Acquire);
        let room = self.room;
        let setup = tokio::task::spawn_blocking(move || {
            let config = state_for_setup
                .runtime_config()
                .map_err(|_| "invalid-host-configuration")?;
            if !vetted && !single {
                return Err("owner-profile-attestation-required".into());
            }
            if writes && (!config.live.enable_write || pending_test(&state_for_setup.files)?) {
                return Err("operator-write-policy-denied".into());
            }
            let host = Host {
                config: config.clone(),
                directory: &state_for_setup.root,
            };
            let progress = Progress::default();
            let setup = RunSetup::prepare(
                &host,
                room,
                RunPolicy {
                    writes,
                    durable: true,
                    allow_multiple: !single,
                },
                &progress,
                |counters| {
                    super::installed_snapshot(&host, &state_for_setup.files.scripts, counters)
                },
            )?;
            Ok((setup, config))
        })
        .await
        .map_err(|_| "runtime setup worker failed")?;
        let (setup, config) = match setup {
            Ok(setup) => setup,
            Err(error) => {
                let _ = tokio::time::timeout(Duration::from_secs(6), session.disconnect_checked())
                    .await;
                return Err(error);
            }
        };
        if *cancel.borrow() || !state.admin.active(self.owner) {
            let _ =
                tokio::time::timeout(Duration::from_secs(6), session.disconnect_checked()).await;
            return Ok(());
        }
        self.active.store(true, Ordering::Release);
        self.phase(if trigger.is_some() {
            "controlled-command"
        } else {
            "running"
        });
        let reload = if trigger.is_none() {
            Some(Reload {
                signal: None,
                requests: Some(self.reload.subscribe()),
                scripts: Some(state.files.scripts.clone()),
                config,
                directory: state.root.clone(),
            })
        } else {
            None
        };
        setup
            .run(
                authorized,
                Some(session),
                RunControl {
                    progress: &self.progress,
                    cancel,
                    trigger: trigger.as_deref().map(String::as_str),
                    reload,
                    observe: Some(self.runtime.clone()),
                },
            )
            .await
    }

    async fn send_once(
        &self,
        files: &Files,
        session: &Session,
        text: &str,
        cancel: watch::Receiver<bool>,
    ) -> &'static str {
        if *cancel.borrow() {
            return "cancelled-before-submission";
        }
        match pending_test(files) {
            Ok(false) => {}
            Ok(true) => return "unresolved-prior-write",
            Err(_) => return "write-ledger-unavailable",
        }
        if record_test(files, self.room, "pending").is_err() {
            return "write-ledger-unavailable";
        }
        self.progress.stage.set(Stage::MessageSend);
        let outcome = match session.send_text(self.room, text, cancel).await {
            Ok(_) => {
                self.progress.completed(Stage::MessageSend);
                "acknowledged"
            }
            Err(SendError::InvalidRequest | SendError::NotSent | SendError::Unsupported(_)) => {
                "not-submitted"
            }
            Err(SendError::Cancelled) => "cancelled-before-submission",
            Err(SendError::Rejected(_)) => "rejected",
            Err(SendError::DeliveryUnknown | SendError::TimeoutUnknown) => {
                return "delivery-unknown"
            }
        };
        if record_test(files, self.room, outcome).is_err() {
            return if outcome == "acknowledged" {
                "acknowledged-ledger-unconfirmed"
            } else {
                "write-ledger-unconfirmed"
            };
        }
        outcome
    }
}

impl RegistrationUi for Job {
    fn approve(
        &self,
        mut cancel: watch::Receiver<bool>,
    ) -> Pin<Box<dyn Future<Output = io::Result<bool>> + Send + '_>> {
        Box::pin(async move {
            let (sender, receiver) = oneshot::channel();
            {
                let mut shared = self.details.lock().map_err(|_| io::ErrorKind::Other)?;
                shared.registration = Some(sender);
                shared.phase = "awaiting-device-approval";
            }
            let outcome = tokio::select! {biased;
                _ = crate::live::wait_cancel(&mut cancel) => Err(io::ErrorKind::Interrupted.into()),
                result = tokio::time::timeout(Duration::from_secs(90), receiver) => result
                    .map_err(|_|io::ErrorKind::TimedOut)?.map_err(|_|io::ErrorKind::Interrupted.into()),
            };
            if let Ok(mut shared) = self.details.lock() {
                shared.registration.take();
            }
            outcome
        })
    }

    fn challenge(&self, code: &str) -> io::Result<()> {
        if code.is_empty()
            || code.len() > 128
            || !code.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            || *self.stop.borrow()
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        self.details
            .lock()
            .map_err(|_| io::ErrorKind::Other)?
            .challenge = Some(Zeroizing::new(code.to_owned()));
        Ok(())
    }

    fn clear_challenge(&self) {
        if let Ok(mut details) = self.details.lock() {
            details.challenge.take();
        }
    }
}

pub fn stamp(bytes: &[u8]) -> [u8; 32] {
    ring::digest::digest(&ring::digest::SHA256, bytes)
        .as_ref()
        .try_into()
        .expect("SHA-256 length")
}

pub fn pending_test(files: &Files) -> Result<bool> {
    if !files.private.exists(WRITE_LEDGER)? {
        return Ok(false);
    }
    let value: Value = serde_json::from_slice(&files.private.read(WRITE_LEDGER, 512)?)?;
    match value.get("outcome").and_then(Value::as_str) {
        Some("pending") => Ok(true),
        Some(
            "acknowledged"
            | "not-submitted"
            | "rejected"
            | "cancelled-before-submission"
            | "operator-reviewed",
        ) => Ok(false),
        _ => Err("invalid test write ledger".into()),
    }
}
fn record_test(files: &Files, room: RoomId, outcome: &str) -> Result<()> {
    files.private.atomic(
        WRITE_LEDGER,
        &serde_json::to_vec(&json!({"version":1,"room":room.get().to_string(),"outcome":outcome}))?,
        true,
    )
}

pub fn review_unknown(files: &Files) -> Result<()> {
    let value: Value = serde_json::from_slice(&files.private.read(WRITE_LEDGER, 512)?)?;
    if value["outcome"] != "pending" {
        return Err("no unresolved test send".into());
    }
    let room = RoomId::new(
        value["room"]
            .as_str()
            .ok_or("invalid ledger room")?
            .parse()?,
    )?;
    record_test(files, room, "operator-reviewed")
}

#[cfg(test)]
#[path = "session_tests.rs"]
mod tests;
