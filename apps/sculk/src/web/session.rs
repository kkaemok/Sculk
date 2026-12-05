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
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex, OnceLock,
    },
    time::{Duration, Instant},
};
use tokio::sync::{mpsc, oneshot, watch};
use zeroize::Zeroizing;

pub const PROFILE: &str = "auth.json";
const WRITE_LEDGER: &str = "web-test-write.json";

#[derive(Default)]
pub struct Coordinator {
    current: Mutex<Option<Arc<Job>>>,
    next_id: AtomicU64,
}

pub enum Request {
    Rooms,
    Select(RoomId),
    Members,
    MemberList(RoomId),
    Receive,
    Send(RoomId, Zeroizing<String>),
    Activate {
        writes: bool,
        trigger: Option<Zeroizing<String>>,
        rooms: Vec<RoomId>,
    },
}

#[derive(Clone, Copy)]
pub(super) enum Controller {
    Browser(u64),
    Console,
}

struct Queued {
    controller: Controller,
    request: Request,
}

struct Review {
    room: RoomId,
    token: Zeroizing<String>,
    text: Zeroizing<String>,
    expires: Instant,
}

struct Details {
    phase: &'static str,
    action: &'static str,
    outcome: &'static str,
    updated_at: Option<u64>,
    finished_at: Option<u64>,
    server_status: Option<i64>,
    http_status: Option<u16>,
    denied_port: Option<u16>,
    busy: bool,
    registration: Option<oneshot::Sender<bool>>,
    registration_deadline: Option<tokio::time::Instant>,
    challenge_deadline: Option<tokio::time::Instant>,
    challenge: Option<Zeroizing<String>>,
    review: Option<Review>,
    selected: Option<Value>,
    rooms: Option<Value>,
    snapshot: Option<Value>,
    member_list: Option<Value>,
    test_write_used: bool,
}

fn member_list_view(room: RoomId, snapshot: MemberSnapshot) -> Value {
    let (complete, members) = match snapshot {
        MemberSnapshot::Complete(members) => (true, members),
        MemberSnapshot::Partial { members, .. } => (false, members),
    };
    if members.room != room {
        return json!({"room":room.get().to_string(),"error":"read-failed"});
    }
    json!({
        "room": room.get().to_string(),
        "complete": complete,
        "members": members.members.iter().map(|member| json!({
            "id": member.user_id.to_string(),
            "name": member.nickname,
        })).collect::<Vec<_>>(),
    })
}

impl Default for Details {
    fn default() -> Self {
        Self {
            phase: "awaiting-authorization",
            action: "none",
            outcome: "not-run",
            updated_at: super::timestamp(),
            finished_at: None,
            server_status: None,
            http_status: None,
            denied_port: None,
            busy: false,
            registration: None,
            registration_deadline: None,
            challenge_deadline: None,
            challenge: None,
            review: None,
            selected: None,
            rooms: None,
            snapshot: None,
            member_list: None,
            test_write_used: false,
        }
    }
}

pub struct Job {
    id: u64,
    owner: AtomicU64,
    verified: AtomicBool,
    room: OnceLock<RoomId>,
    started_at: Option<u64>,
    pub profile_stamp: [u8; 32],
    account_profile_stamp: OnceLock<[u8; 32]>,
    selected_profile_stamp: OnceLock<[u8; 32]>,
    pub attested: AtomicBool,
    active: AtomicBool,
    reconnects: AtomicU64,
    pub done: AtomicBool,
    stop: watch::Sender<bool>,
    runtime_stop: watch::Sender<bool>,
    reload: watch::Sender<u64>,
    requests: mpsc::Sender<Queued>,
    details: Mutex<Details>,
    progress: Progress,
    monitor: Monitor,
    runtime: Arc<Mutex<RuntimeStatus>>,
    room_control: Mutex<Option<multi::Rooms>>,
    activity: Arc<super::activity::Activity>,
    restart: Mutex<Option<Vec<RoomId>>>,
}

pub struct Start {
    pub owner: u64,
    pub room: Option<RoomId>,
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

    pub fn start(&self, state: Arc<State>, start: Start) -> std::result::Result<u64, ApiError> {
        let Start {
            owner,
            room,
            mut prepared,
            approval,
            profile_stamp,
            progress,
        } = start;
        let mut slot = self.current.lock().map_err(|_| ApiError::internal())?;
        if slot
            .as_ref()
            .is_some_and(|current| !current.done.load(Ordering::Acquire))
        {
            return Err(ApiError::conflict("an-account-operation-is-already-active"));
        }
        let (stop, cancel) = watch::channel(false);
        let (reload, _) = watch::channel(0);
        let (runtime_stop, _) = watch::channel(false);
        let (requests, receiver) = mpsc::channel(1);
        let monitor = Monitor::new(128).map_err(|_| ApiError::internal())?;
        prepared.monitor(monitor.clone());
        let id = self.next_id.fetch_add(1, Ordering::Relaxed) + 1;
        let job = Arc::new(Job {
            id,
            owner: AtomicU64::new(owner),
            verified: AtomicBool::new(false),
            room: room.map_or_else(OnceLock::new, OnceLock::from),
            started_at: super::timestamp(),
            profile_stamp,
            account_profile_stamp: OnceLock::new(),
            selected_profile_stamp: OnceLock::new(),
            attested: AtomicBool::new(
                room.is_some() && prepared.require_validated_profile().is_ok(),
            ),
            active: AtomicBool::new(false),
            reconnects: AtomicU64::new(0),
            done: AtomicBool::new(false),
            stop,
            runtime_stop,
            reload,
            requests,
            details: Mutex::new(Details::default()),
            progress,
            monitor,
            runtime: Arc::new(Mutex::new(RuntimeStatus::default())),
            room_control: Mutex::new(None),
            activity: state.activity.clone(),
            restart: Mutex::new(None),
        });
        *slot = Some(job.clone());
        state
            .activity
            .record("info", "account", "awaiting-authorization");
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
        Ok(id)
    }
}

struct Completion(Arc<Job>);
impl Drop for Completion {
    fn drop(&mut self) {
        let mut details = self
            .0
            .details
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        details.challenge.take();
        if !matches!(
            details.phase,
            "failed" | "disconnected" | "reauthorization-required"
        ) {
            details.phase = "failed";
            details.outcome = "account-worker-ended";
            details.busy = false;
            details.finished_at = super::timestamp();
            details.updated_at = details.finished_at;
        }
        self.0.done.store(true, Ordering::Release);
    }
}

impl Job {
    pub(super) fn room(&self) -> Option<RoomId> {
        self.room.get().copied()
    }

    fn current_profile_stamp(&self) -> [u8; 32] {
        self.selected_profile_stamp
            .get()
            .or_else(|| self.account_profile_stamp.get())
            .copied()
            .unwrap_or(self.profile_stamp)
    }

    pub fn cancel(&self) {
        self.stop.send_replace(true);
        self.clear_challenge();
        if let Ok(mut details) = self.details.lock() {
            details.registration.take();
            details.review.take();
        }
    }

    pub fn cancel_untransferred(&self, epoch: u64) {
        if self.owner.load(Ordering::Acquire) == epoch {
            if self.verified.load(Ordering::Acquire) {
                if let Ok(mut details) = self.details.lock() {
                    details.review.take();
                }
            } else {
                self.cancel();
            }
        }
    }

    // Called only after a fresh successful administrator login. The console
    // is single-admin; a rotated web session may manage the verified account.
    pub(super) fn claim_verified(&self, epoch: u64) {
        if self.verified.load(Ordering::Acquire)
            && !self.done.load(Ordering::Acquire)
            && !*self.stop.borrow()
        {
            if let Ok(mut details) = self.details.lock() {
                details.review.take();
                self.owner.store(epoch, Ordering::Release);
            }
        }
    }

    async fn watch_owner(&self, admin: &Admin) {
        loop {
            if self.verified.load(Ordering::Acquire) {
                std::future::pending::<()>().await;
            }
            if !admin.active(self.owner.load(Ordering::Acquire)) {
                return;
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    }

    fn phase(&self, phase: &'static str) {
        if let Ok(mut details) = self.details.lock() {
            if details.phase != phase {
                self.activity.record("info", "session", phase);
            }
            details.phase = phase;
            details.updated_at = super::timestamp();
        }
    }

    fn begin_runtime(&self, single: bool) {
        self.active.store(true, Ordering::Release);
        if single {
            self.phase("controlled-command");
        } else if let Ok(mut details) = self.details.lock() {
            self.activity.record("info", "bot-start", "passed");
            details.phase = "running";
            details.updated_at = super::timestamp();
            details.busy = false;
            details.action = "bot-start";
            details.outcome = "passed";
        }
    }

    pub fn running(&self) -> bool {
        self.active.load(Ordering::Acquire) && !self.done.load(Ordering::Acquire)
    }

    pub fn stop_runtime(&self, epoch: u64) -> std::result::Result<(), ApiError> {
        self.stop(Controller::Browser(epoch))
    }

    pub(super) fn stop(&self, controller: Controller) -> std::result::Result<(), ApiError> {
        self.check_controller(controller)?;
        let mut restart = self.restart.lock().map_err(|_| ApiError::internal())?;
        if !self.running() {
            return Err(ApiError::conflict("runtime-is-not-active"));
        }
        restart.take();
        self.runtime_stop.send_replace(true);
        Ok(())
    }

    pub(super) fn restart_read_only(&self) -> std::result::Result<(), ApiError> {
        self.check_controller(Controller::Console)?;
        if !self.running() || *self.runtime_stop.borrow() {
            return Err(ApiError::conflict("runtime-is-not-active-or-stopping"));
        }
        let rooms = self
            .room_control
            .lock()
            .map_err(|_| ApiError::internal())?
            .as_ref()
            .ok_or_else(|| ApiError::conflict("controlled-test-cannot-be-restarted"))?
            .enabled();
        if rooms.is_empty() {
            return Err(ApiError::conflict("no-enabled-rooms-to-restart"));
        }
        let mut restart = self.restart.lock().map_err(|_| ApiError::internal())?;
        if !self.running() || *self.runtime_stop.borrow() {
            return Err(ApiError::conflict("runtime-is-not-active-or-stopping"));
        }
        *restart = Some(rooms);
        self.runtime_stop.send_replace(true);
        Ok(())
    }

    pub fn reload(&self) -> std::result::Result<(), ApiError> {
        if !self.active.load(Ordering::Acquire) || self.done.load(Ordering::Acquire) {
            return Err(ApiError::conflict("runtime-is-not-active"));
        }
        self.reload
            .send_modify(|sequence| *sequence = sequence.wrapping_add(1));
        self.activity.record("info", "script-reload", "requested");
        Ok(())
    }

    pub fn registration(
        &self,
        owner: u64,
        attempt: &str,
        accept: bool,
    ) -> std::result::Result<(), ApiError> {
        self.check_owner(owner)?;
        if attempt.parse::<u64>().ok() != Some(self.id) {
            return Err(ApiError::conflict("registration-attempt-changed"));
        }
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
        if self.owner.load(Ordering::Acquire) != epoch
            || self.done.load(Ordering::Acquire)
            || *self.stop.borrow()
        {
            return Err(ApiError::conflict("no-operation-owned-by-this-session"));
        }
        Ok(())
    }

    pub fn enqueue(&self, epoch: u64, request: Request) -> std::result::Result<(), ApiError> {
        self.enqueue_as(Controller::Browser(epoch), request)
    }

    pub(super) fn check_controller(
        &self,
        controller: Controller,
    ) -> std::result::Result<(), ApiError> {
        match controller {
            Controller::Browser(epoch) => self.check_owner(epoch),
            Controller::Console
                if self.verified.load(Ordering::Acquire)
                    && !self.done.load(Ordering::Acquire)
                    && !*self.stop.borrow() =>
            {
                Ok(())
            }
            Controller::Console => Err(ApiError::conflict(
                "establish-an-owner-authorized-account-in-the-browser",
            )),
        }
    }

    pub(super) fn enqueue_as(
        &self,
        controller: Controller,
        request: Request,
    ) -> std::result::Result<(), ApiError> {
        self.check_controller(controller)?;
        let mut details = self.details.lock().map_err(|_| ApiError::internal())?;
        let allowed = match &request {
            Request::Rooms => matches!(
                details.phase,
                "ready" | "awaiting-room-selection" | "room-verification-required"
            ),
            Request::Select(room) => {
                details.phase == "awaiting-room-selection"
                    && self.room().is_none()
                    && details
                        .rooms
                        .as_ref()
                        .and_then(|listing| listing["rooms"].as_array())
                        .is_some_and(|rooms| {
                            rooms.iter().any(|item| {
                                item["id"].as_str() == Some(room.get().to_string().as_str())
                            })
                        })
            }
            Request::MemberList(room) => {
                matches!(details.phase, "ready" | "awaiting-room-selection")
                    && (Some(*room) == self.room()
                        || details
                            .rooms
                            .as_ref()
                            .and_then(|listing| listing["rooms"].as_array())
                            .is_some_and(|rooms| {
                                rooms.iter().any(|item| {
                                    item["id"].as_str() == Some(room.get().to_string().as_str())
                                })
                            }))
            }
            _ => details.phase == "ready" && self.room().is_some(),
        };
        if !allowed || details.busy {
            return Err(ApiError::conflict("selected-room-probe-is-not-idle"));
        }
        if let Request::Activate { rooms, trigger, .. } = &request {
            if rooms.is_empty()
                || rooms.len() > 16
                || rooms
                    .iter()
                    .enumerate()
                    .any(|(index, id)| rooms[..index].contains(id))
                || (trigger.is_some() && self.room().is_none_or(|room| rooms.as_slice() != [room]))
                || rooms.iter().any(|id| {
                    Some(*id) != self.room()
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
        let member_lookup = matches!(&request, Request::MemberList(_));
        self.requests
            .try_send(Queued {
                controller,
                request,
            })
            .map_err(|_| ApiError::conflict("operation-unavailable"))?;
        if member_lookup {
            details.member_list = None;
        }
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
        requested: Option<RoomId>,
    ) -> std::result::Result<Value, ApiError> {
        self.check_owner(epoch)?;
        if text.trim().is_empty() || text.len() > 4096 || text.contains('\0') {
            return Err(ApiError::bad("invalid-test-message"));
        }
        let mut details = self.details.lock().map_err(|_| ApiError::internal())?;
        if !matches!(details.phase, "ready" | "running") || details.busy || details.test_write_used
        {
            return Err(ApiError::conflict("test-send-unavailable"));
        }
        let room = requested
            .or_else(|| self.room())
            .ok_or_else(|| ApiError::conflict("select-a-room-first"))?;
        if details.phase == "running" {
            if !self
                .room_control
                .lock()
                .map_err(|_| ApiError::internal())?
                .as_ref()
                .is_some_and(|control| control.can_test(room))
            {
                return Err(ApiError::conflict("test-room-not-active-or-read-only"));
            }
        } else if Some(room) != self.room()
            && !details
                .rooms
                .as_ref()
                .and_then(|listing| listing["rooms"].as_array())
                .is_some_and(|rooms| {
                    rooms
                        .iter()
                        .any(|item| item["id"].as_str() == Some(room.get().to_string().as_str()))
                })
        {
            return Err(ApiError::bad("invalid-room-scope"));
        }
        let token = Zeroizing::new(super::security::token().map_err(|_| ApiError::internal())?);
        let preview = json!({"room": room.get().to_string(),"text":&*text,"ticket":&*token});
        details.review = Some(Review {
            room,
            token,
            text,
            expires: Instant::now() + Duration::from_secs(60),
        });
        Ok(preview)
    }

    pub fn submit(self: &Arc<Self>, epoch: u64, ticket: &str) -> std::result::Result<(), ApiError> {
        use subtle::ConstantTimeEq;
        self.check_owner(epoch)?;
        let mut details = self.details.lock().map_err(|_| ApiError::internal())?;
        if !matches!(details.phase, "ready" | "running") || details.busy || details.test_write_used
        {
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
        if details.phase == "running" {
            let control = self.room_control.lock().map_err(|_| ApiError::internal())?;
            let response = control
                .as_ref()
                .ok_or_else(|| ApiError::conflict("test-send-unavailable"))?
                .queue_test(review.room, review.text)
                .map_err(|_| ApiError::conflict("test-send-unavailable"))?;
            let job = self.clone();
            tokio::spawn(async move {
                let outcome = response.await.unwrap_or("not-submitted");
                if let Ok(mut details) = job.details.lock() {
                    details.test_write_used = false;
                    details.busy = false;
                    details.action = "send";
                    details.outcome = outcome;
                }
            });
        } else {
            self.requests
                .try_send(Queued {
                    controller: Controller::Browser(epoch),
                    request: Request::Send(review.room, review.text),
                })
                .map_err(|_| ApiError::conflict("operation-unavailable"))?;
        }
        details.busy = true;
        details.test_write_used = true;
        Ok(())
    }

    pub fn can_attest(&self, epoch: u64, hash: [u8; 32]) -> bool {
        let milestones = self.progress.milestones();
        self.check_owner(epoch).is_ok()
            && self.room().is_some()
            && hash == self.current_profile_stamp()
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
        let stage = if self.progress.stage.get() == Stage::ChatTransport
            && self.progress.login_submission() != "not-submitted"
        {
            Stage::Loginlist
        } else {
            self.progress.stage.get()
        };
        let (generation, heartbeat) = self.monitor.heartbeat_status();
        let phase_seconds = |deadline: Option<tokio::time::Instant>| {
            deadline.map(|value| {
                let remaining = value.saturating_duration_since(tokio::time::Instant::now());
                remaining.as_secs() + u64::from(remaining.subsec_nanos() > 0)
            })
        };
        let owner = epoch == self.owner.load(Ordering::Acquire);

        json!({
            "generation": generation,
            "heartbeat": heartbeat.map(|entry| json!({
                "time_ms": entry.time_ms, "status":format!("{:?}",entry.status),
                "elapsed_ms":entry.elapsed.map(|elapsed| elapsed.as_millis()),
            })),
            "reconnect_attempts":self.reconnects.load(Ordering::Relaxed),
            "attempt_id":self.id.to_string(), "pending":!self.done.load(Ordering::Acquire),
            "started_at":self.started_at,"updated_at":details.updated_at,"finished_at":details.finished_at,
            "loginlist_submission":self.progress.login_submission(),
            "phase": details.phase, "stage": stage, "milestones": self.progress.milestones(),
            "action": details.action, "outcome": details.outcome, "busy": details.busy,
            "server_status": details.server_status, "http_status": details.http_status,
            "denied_port": details.denied_port,
            "owner": owner, "registration": owner && details.registration.is_some(),
            "registration_seconds": (owner && details.registration.is_some()).then(|| phase_seconds(details.registration_deadline)).flatten(),
            "challenge_available": owner && details.challenge.is_some(),
            "challenge_seconds": (owner && details.challenge.is_some()).then(|| phase_seconds(details.challenge_deadline)).flatten(),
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
            "selected":details.selected, "rooms": details.rooms, "snapshot": details.snapshot, "member_list": details.member_list,
            "room_id": self.room().map(|room| room.get().to_string()),
            "runtime_rooms": self.room_control.lock().map_err(|_| ApiError::internal())?.as_ref().map(multi::Rooms::status),
        }))
    }

    pub(super) fn console_rooms(
        &self,
        controller: Controller,
        room: Option<RoomId>,
    ) -> std::result::Result<Value, ApiError> {
        self.check_controller(controller)?;
        let details = self.details.lock().map_err(|_| ApiError::internal())?;
        if let Some(room) = room {
            if Some(room) == self.room() {
                if let Some(selected) = &details.selected {
                    return Ok(selected.clone());
                }
            }
            let id = room.get().to_string();
            return details
                .rooms
                .as_ref()
                .and_then(|listing| listing["rooms"].as_array())
                .and_then(|rooms| rooms.iter().find(|row| row["id"].as_str() == Some(&id)))
                .cloned()
                .ok_or_else(|| ApiError::conflict("room-is-not-in-the-verified-listing"));
        }
        details
            .rooms
            .clone()
            .ok_or_else(|| ApiError::conflict("room-list-not-available"))
    }

    pub fn diagnostics(&self, filter: Option<&str>) -> Value {
        let details = self.details.lock().unwrap_or_else(|err| err.into_inner());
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
        json!({
            "stage": self.progress.stage.get(), "milestones": self.progress.milestones(),
            "phase": details.phase, "outcome": details.outcome,
            "server_status": details.server_status, "http_status": details.http_status,
            "denied_port": details.denied_port,
            "requests": stats.requests, "acknowledgments": stats.acknowledgments, "rejections":stats.rejections,
            "events":stats.events, "generations":stats.generations, "pending_peak":stats.pending_peak,
            "queued_peak":stats.queued_peak, "dropped":stats.dropped,"overwritten":stats.overwritten,
            "entries":entries,
        })
    }

    fn complete_action(&self, action: &'static str, outcome: &'static str) {
        self.activity.record(
            match outcome {
                "passed" | "stopped" | "acknowledged" => "info",
                "reconnecting" | "delivery-unknown" => "warn",
                _ => "error",
            },
            action,
            outcome,
        );
        if let Ok(mut details) = self.details.lock() {
            details.busy = false;
            details.action = action;
            details.outcome = outcome;
            details.updated_at = super::timestamp();
        }
    }

    fn finish(&self, result: Result<()>) {
        let mut details = self.details.lock().unwrap_or_else(|err| err.into_inner());
        details.challenge.take();
        details.registration.take();
        details.review.take();
        details.busy = false;
        details.finished_at = super::timestamp();
        details.updated_at = details.finished_at;
        details.phase = match &result {
            Err(err)
                if matches!(
                    err.downcast_ref::<RuntimeError>(),
                    Some(RuntimeError::Intervention)
                ) || matches!(
                    err.downcast_ref::<sculk_client::auth::Error>(),
                    Some(
                        sculk_client::auth::Error::Expired
                            | sculk_client::auth::Error::Rejected(_)
                            | sculk_client::auth::Error::InvalidCredentials(_)
                            | sculk_client::auth::Error::Http(401 | 403 | 429)
                    )
                ) || matches!(
                    err.downcast_ref::<sculk_client::session::AuthError>(),
                    Some(
                        sculk_client::session::AuthError::Revoked
                            | sculk_client::session::AuthError::Protocol
                    )
                ) || matches!(
                    err.downcast_ref::<sculk_client::connect::Error>(),
                    Some(
                        sculk_client::connect::Error::Expired
                            | sculk_client::connect::Error::RecoveryRequired
                            | sculk_client::connect::Error::Renewal(_)
                            | sculk_client::connect::Error::Rejected(..)
                            | sculk_client::connect::Error::Auth(
                                sculk_client::session::AuthError::Revoked
                                    | sculk_client::session::AuthError::Rejected(_)
                                    | sculk_client::session::AuthError::Expired
                            )
                    )
                ) =>
            {
                "reauthorization-required"
            }
            Err(_) if !*self.stop.borrow() => "failed",
            _ => "disconnected",
        };
        if let Err(error) = &result {
            (details.server_status, details.http_status) = sculk_auth_client::status_codes(error);
            if let Some(sculk_client::connect::Error::AssignedRoute(
                _,
                sculk_client::dial::AssignedRouteError::Port(port),
            )) = error.downcast_ref::<sculk_client::connect::Error>()
            {
                details.denied_port = Some(*port);
            }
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
                sculk_auth_client::failure_category(error)
            };
            eprintln!(
                "protocol-failure stage={} outcome={} denied-port={:?} server-status={:?} http-status={:?}",
                self.progress.stage.get().label(),
                details.outcome,
                details.denied_port,
                details.server_status,
                details.http_status
            );
        } else {
            details.outcome = "disconnected";
        }
        let level = match details.phase {
            "failed" => "error",
            "reauthorization-required" => "warn",
            _ => "info",
        };
        self.activity.record(level, details.phase, details.outcome);
    }

    async fn run(
        &self,
        state: Arc<State>,
        prepared: Prepared,
        approval: Approved,
        receiver: mpsc::Receiver<Queued>,
        cancel: watch::Receiver<bool>,
    ) -> Result<()> {
        if !state.admin.active(self.owner.load(Ordering::Acquire)) {
            return Ok(());
        }
        self.phase("authenticating");
        let authorized = prepared
            .authorize_with(approval, false, &self.progress, cancel.clone(), self)
            .await?;
        self.phase("connecting");
        let mut session = authorized.connect(&self.progress, cancel.clone()).await?;
        if let Err(error) = self.pin_verified_account(&state, authorized.user_id(), &cancel) {
            crate::live::close_session(&mut session, &self.progress).await;
            authorized.record_session_failure(&session)?;
            return Err(error);
        }
        self.verified.store(true, Ordering::Release);
        self.probe(state, authorized, session, receiver, cancel)
            .await
    }

    fn pin_verified_account(
        &self,
        state: &State,
        user_id: u64,
        cancel: &watch::Receiver<bool>,
    ) -> Result<()> {
        if *cancel.borrow() || !state.admin.active(self.owner.load(Ordering::Acquire)) {
            return Err("account selection cancelled".into());
        }
        if !(1..=i64::MAX as u64).contains(&user_id) {
            return Err("invalid verified account identity".into());
        }
        let bytes = state.files.private.read(PROFILE, 16_384)?;
        if stamp(&bytes) != self.profile_stamp {
            return Err("profile changed externally".into());
        }
        let mut profile: Value = serde_json::from_slice(&bytes)?;
        match profile["expected_user_id"].as_u64() {
            Some(id) if id == user_id => return Ok(()),
            Some(0) if profile["test_room_id"].is_null() => {}
            _ => return Err("verified account does not match the configured identity".into()),
        }
        profile["expected_user_id"] = json!(user_id);
        profile["profile_validated"] = Value::Bool(false);
        profile["validated_protocol_profile"] = Value::Null;
        let replacement = serde_json::to_vec_pretty(&profile)?;
        state.files.private.atomic(PROFILE, &replacement, true)?;
        self.account_profile_stamp
            .set(stamp(&replacement))
            .map_err(|_| "account identity already pinned")?;
        Ok(())
    }

    async fn probe(
        &self,
        state: Arc<State>,
        authorized: sculk_auth_client::Authorized,
        mut session: Session,
        mut requests: mpsc::Receiver<Queued>,
        mut cancel: watch::Receiver<bool>,
    ) -> Result<()> {
        let mut restart = None;
        loop {
            let mut session_state = session.subscribe();
            let outcome: Result<_> = async {
                if let Some(reason) = crate::live::session_loss(&session) {
                    return Err(reason.into());
                }
                if let Some(rooms) = restart.take() {
                    return Ok(Some((false, None, rooms)));
                }
                if let Some(room) = self.room() {
                    self.verify_selected(&session, room, cancel.clone()).await?;
                    let list_missing = {
                        let details = self.details.lock().map_err(|_| "room status unavailable")?;
                        details.phase == "ready" && details.rooms.is_none()
                    };
                    if list_missing {
                        self.list_rooms(&session, cancel.clone()).await;
                    }
                } else {
                    self.phase("listing-rooms");
                    self.list_rooms(&session, cancel.clone()).await;
                    self.phase("awaiting-room-selection");
                }
                loop {
                    if let Some(reason) = crate::live::session_loss(&session) {
                        return Err(reason.into());
                    }
                    let request = tokio::select! { biased;
                        _ = crate::live::wait_cancel(&mut cancel) => return Ok(None),
                        change = session_state.changed() => {
                            if change.is_err() {
                                return Err(sculk_client::session::AuthError::Interrupted.into());
                            }
                            match &*session_state.borrow() {
                                SessionState::Authenticated => continue,
                                SessionState::Closed => return Err(sculk_client::session::AuthError::Interrupted.into()),
                                SessionState::Failed(sculk_client::session::AuthError::Expired) => {
                                    return Err(sculk_client::session::AuthError::Expired.into());
                                }
                                SessionState::Failed(error) => return Err(error.clone().into()),
                                _ => return Err(sculk_client::session::AuthError::State.into()),
                            }
                        },
                        request = requests.recv() => match request { Some(value) => value, None => return Ok(None) },
                    };
                    if self.check_controller(request.controller).is_err()
                        || matches!(request.controller, Controller::Browser(epoch) if !state.admin.active(epoch))
                    {
                        if matches!(request.request, Request::Send(..)) {
                            if let Ok(mut details) = self.details.lock() {
                                details.test_write_used = false;
                            }
                        }
                        self.complete_action("management", "administrator-session-required");
                        continue;
                    }
                    match request.request {
                        Request::Rooms => {
                            self.list_rooms(&session, cancel.clone()).await;
                            let needs_verification = self.details.lock().map_err(|_| "room status unavailable")?.selected.is_none();
                            if let Some(room) = self.room().filter(|_| needs_verification) {
                                self.verify_selected(&session, room, cancel.clone()).await?;
                            }
                        }
                        Request::Select(room) => {
                            let result = self.select_room(&state, &session, room, cancel.clone()).await;
                            self.complete_action("room-selection", if result.is_ok() { "passed" } else { "read-failed" });
                            if result.is_ok() {
                                self.phase("ready");
                            } else if self.room().is_some() {
                                return Err("room selection could not be completed safely".into());
                            }
                        }
                        Request::MemberList(room) => {
                            let result = tokio::time::timeout(Duration::from_secs(25), session.room_member_snapshot(room, cancel.clone())).await;
                            let listing = match result {
                                Ok(Ok(snapshot)) => member_list_view(room, snapshot),
                                _ => json!({"room":room.get().to_string(),"error":"read-failed"}),
                            };
                            let outcome = if listing.get("error").is_some() { "read-failed" } else { "passed" };
                            if let Ok(mut details) = self.details.lock() {
                                details.member_list = Some(listing);
                            }
                            self.complete_action("member-list", outcome);
                        }
                        Request::Members => {
                            let results = tokio::time::timeout(Duration::from_secs(25), session.room_member_snapshot(self.room().ok_or("selected room required")?, cancel.clone())).await;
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
                                &session, self.room().ok_or("selected room required")?, Duration::from_secs(35), cancel.clone(), &self.progress,
                            ).await;
                            let outcome = match received {
                                Ok(()) => "passed",
                                Err(error) => {
                                    let error: sculk_auth_client::Failure = Box::new(error);
                                    sculk_auth_client::failure_category(&error)
                                }
                            };
                            println!("controlled-receive outcome={outcome}");
                            self.complete_action("receive", outcome);
                        }
                        Request::Send(room, text) => {
                            let result = if Some(room) == self.room() || self.verify_room(&session, room, cancel.clone()).await.is_ok() {
                                self.send_once(&state.files, &session, room, &text, cancel.clone()).await
                            } else { "room-verification-failed" };
                            if let Ok(mut details) = self.details.lock() {
                                details.test_write_used = false;
                            }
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
                    let (_, loss) = crate::live::close_session(&mut session, &self.progress).await;
                    let retry = loss
                        .as_ref()
                        .map(|reason| authorized.record_loss(reason))
                        .transpose()?;
                    if let Some(reason) = loss {
                        if retry == Some(false) {
                            return Err(reason.into());
                        }
                        if !*cancel.borrow() {
                            self.phase("connecting");
                            self.complete_action("account", "reconnecting");
                            self.reconnects.fetch_add(1, Ordering::Relaxed);
                            session = authorized.recover(&self.progress, cancel.clone()).await?;
                            continue;
                        }
                    }
                    return other.map(|_| ());
                }
            };

            let state_for_setup = state.clone();
            let single = trigger.is_some();
            let control = if single {
                None
            } else {
                Some(multi::Rooms::new(rooms.clone())?.with_writes(writes))
            };
            let room = self.room().ok_or("selected room required")?;
            let setup = tokio::task::spawn_blocking(move || {
                let config = state_for_setup.runtime_config()?;
                if writes && (!config.live.enable_write || pending_test(&state_for_setup.files)?) {
                    return Err("operator-write-policy-denied".into());
                }
                let host = Host {
                    config: config.clone(),
                    directory: &state_for_setup.root,
                };
                let progress = Progress::default();
                let setups = if single {
                    vec![RunSetup::prepare(
                        &host,
                        room,
                        RunPolicy {
                            writes,
                            durable: true,
                            allow_multiple: !single,
                        },
                        &progress,
                        |counters| {
                            super::installed_snapshot(
                                &host,
                                &state_for_setup.files.scripts,
                                counters,
                            )
                        },
                    )?]
                } else {
                    multi::prepare(&host, &rooms, writes, &state_for_setup.files.scripts)?
                };
                Ok((setups, config))
            })
            .await;
            let (mut setups, config) = match setup {
                Ok(Ok(setup)) => setup,
                Ok(Err(error)) => {
                    let reason = super::runtime_failure(&error);
                    eprintln!("bot-start-failed outcome={reason}");
                    self.complete_action("bot-start", reason);
                    continue;
                }
                Err(_) => {
                    self.complete_action("bot-start", "runtime-setup-worker-failed");
                    continue;
                }
            };
            if *cancel.borrow() {
                crate::live::close_session(&mut session, &self.progress).await;
                authorized.record_session_failure(&session)?;
                return Ok(());
            }
            self.runtime_stop.send_replace(false);
            let run_cancel = self.runtime_stop.subscribe();
            *self
                .room_control
                .lock()
                .map_err(|_| "room control unavailable")? = control.clone();
            self.begin_runtime(trigger.is_some());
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
            let mut slot = Some(session);
            let result = {
                let run = async {
                    let run_control = RunControl {
                        progress: &self.progress,
                        cancel: run_cancel,
                        trigger: trigger.as_deref().map(String::as_str),
                        reload,
                        observe: Some(self.runtime.clone()),
                        best_effort_live: true,
                    };
                    if let Some(control) = control {
                        multi::run(
                            setups,
                            &authorized,
                            &mut slot,
                            run_control,
                            control,
                            &state.files.private,
                        )
                        .await
                    } else {
                        setups
                            .pop()
                            .ok_or("missing room setup")?
                            .run_attached(&mut slot, run_control)
                            .await
                    }
                };
                tokio::pin!(run);
                tokio::select! {
                    result = &mut run => result,
                    _ = crate::live::wait_cancel(&mut cancel) => {
                        self.runtime_stop.send_replace(true);
                        run.await
                    }
                }
            };
            let requested_restart = {
                let mut restart = self
                    .restart
                    .lock()
                    .map_err(|_| "restart state unavailable")?;
                self.active.store(false, Ordering::Release);
                restart.take()
            };
            *self
                .room_control
                .lock()
                .map_err(|_| "room control unavailable")? = None;
            let Some(mut returned) = slot else {
                return result;
            };
            if *cancel.borrow() || crate::live::session_loss(&returned).is_some() {
                let (_, loss) = crate::live::close_session(&mut returned, &self.progress).await;
                let retry = loss
                    .as_ref()
                    .map(|reason| authorized.record_loss(reason))
                    .transpose()?;
                if *cancel.borrow()
                    || result
                        .as_ref()
                        .err()
                        .is_some_and(crate::live::recovery_unsafe)
                {
                    return result;
                }
                if retry == Some(false) {
                    return Err(loss.expect("terminal loss").into());
                }
                self.phase("connecting");
                self.complete_action("account", "reconnecting");
                self.reconnects.fetch_add(1, Ordering::Relaxed);
                session = authorized.recover(&self.progress, cancel.clone()).await?;
                continue;
            }
            let reason = match &result {
                Ok(()) => "stopped",
                Err(error) => super::runtime_failure(error),
            };
            eprintln!("bot-stopped outcome={reason}");
            self.complete_action("bot-stop", reason);
            // Transfer the very same connection back to the account probe.
            session = returned;
            if result.is_ok() {
                restart = requested_restart;
            }
        }
    }

    async fn verify_selected(
        &self,
        session: &Session,
        room: RoomId,
        cancel: watch::Receiver<bool>,
    ) -> Result<()> {
        let selected = self.verify_room(session, room, cancel).await;
        let mut details = self.details.lock().map_err(|_| "room status unavailable")?;
        details.updated_at = super::timestamp();
        match selected {
            Ok(room) => {
                self.progress.completed(Stage::RoomSelection);
                details.selected = Some(room);
                if details.phase == "room-verification-required" {
                    details.action = "room";
                    details.outcome = "passed";
                    details.server_status = None;
                    details.http_status = None;
                }
                details.phase = "ready";
            }
            Err(error) => {
                details.selected = None;
                details.snapshot = None;
                details.phase = "room-verification-required";
                details.action = "room";
                details.outcome = sculk_auth_client::failure_category(&error);
                (details.server_status, details.http_status) =
                    sculk_auth_client::status_codes(&error);
            }
        }
        Ok(())
    }

    async fn verify_room(
        &self,
        session: &Session,
        room: RoomId,
        mut cancel: watch::Receiver<bool>,
    ) -> Result<Value> {
        self.progress.stage.set(Stage::RoomSelection);
        let details = tokio::select! {
            biased;
            _ = crate::live::wait_cancel(&mut cancel) => return Err("room verification cancelled".into()),
            details = session.room_details(room) => details?,
        };
        Ok(json!({
            "id":details.info.id.get().to_string(),
            "name":details.name,
            "type":details.kind.map(|kind|match kind {RoomKind::Named(name)=>Value::from(name),RoomKind::Numeric(code)=>Value::from(code)}),
            "member_count":details.info.active_members,
            "role":Value::Null,
        }))
    }

    async fn list_rooms(&self, session: &Session, cancel: watch::Receiver<bool>) {
        self.progress.stage.set(Stage::RoomPage);
        let listing = tokio::time::timeout(
            Duration::from_secs(25),
            session.list_rooms(20, 512, cancel.clone()),
        )
        .await;
        let status = match listing {
            Ok(Ok(listing)) => {
                let mut rooms: Vec<_> = listing.rooms.iter().map(|room| json!({
                    "id":room.id.get().to_string(), "type":room.kind, "member_count":room.active_members,
                })).collect();
                // Enrich returned rooms in bounded groups without creating sessions.
                async fn name(session: &Session, room: RoomId) -> Option<String> {
                    let details =
                        tokio::time::timeout(Duration::from_secs(4), session.room_details(room))
                            .await
                            .ok()?
                            .ok()?;
                    if details.name.is_some() {
                        return details.name;
                    }
                    let link = details.link?;
                    tokio::time::timeout(Duration::from_secs(3), session.open_link_info(link))
                        .await
                        .ok()?
                        .ok()?
                        .map(|link| link.name)
                }
                let _ = tokio::time::timeout(Duration::from_secs(30), async {
                    for (summaries, values) in listing.rooms.chunks(4).zip(rooms.chunks_mut(4)) {
                        if *cancel.borrow() {
                            break;
                        }
                        let get = |index: usize| async move {
                            match summaries.get(index) {
                                Some(summary) => name(session, summary.id).await,
                                None => None,
                            }
                        };
                        let (a, b, c, d) = tokio::join!(get(0), get(1), get(2), get(3));
                        for (value, name) in values.iter_mut().zip([a, b, c, d]) {
                            if let Some(name) = name {
                                value["name"] = json!(name);
                            }
                        }
                    }
                })
                .await;
                if let Ok(mut details) = self.details.lock() {
                    details.rooms = Some(json!({
                        "rooms":rooms,"complete":listing.status.is_ok(),
                        "limit":listing.status.err().map(|limit| format!("{limit:?}")),
                    }));
                }
                "passed"
            }
            _ => "read-failed",
        };
        self.complete_action("room-list", status);
    }

    async fn select_room(
        &self,
        state: &State,
        session: &Session,
        room: RoomId,
        cancel: watch::Receiver<bool>,
    ) -> Result<()> {
        if self.room().is_some() {
            return Err("room is already selected".into());
        }
        let details = self.verify_room(session, room, cancel.clone()).await?;
        if *cancel.borrow() || !state.admin.active(self.owner.load(Ordering::Acquire)) {
            return Err("room selection cancelled".into());
        }
        let bytes = state.files.private.read(PROFILE, 16_384)?;
        if stamp(&bytes) != self.current_profile_stamp() {
            return Err("profile changed externally".into());
        }
        let mut profile: Value = serde_json::from_slice(&bytes)?;
        if !profile["test_room_id"].is_null() {
            return Err("profile already contains a room".into());
        }
        profile["test_room_id"] = json!(room.get());
        profile["profile_validated"] = Value::Bool(false);
        profile["validated_protocol_profile"] = Value::Null;
        let replacement = serde_json::to_vec_pretty(&profile)?;
        state.files.private.atomic(PROFILE, &replacement, true)?;
        self.selected_profile_stamp
            .set(stamp(&replacement))
            .map_err(|_| "selection stamp already set")?;
        self.room.set(room).map_err(|_| "room already selected")?;
        self.attested.store(false, Ordering::Release);
        self.details
            .lock()
            .map_err(|_| "room status unavailable")?
            .selected = Some(details);
        self.progress.completed(Stage::RoomSelection);
        Ok(())
    }

    async fn send_once(
        &self,
        files: &Files,
        session: &Session,
        room: RoomId,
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
        if record_test(files, room, "pending").is_err() {
            return "write-ledger-unavailable";
        }
        self.progress.stage.set(Stage::MessageSend);
        let outcome = match session.send_text(room, text, cancel).await {
            Ok(_) => {
                self.progress.completed(Stage::MessageSend);
                "acknowledged"
            }
            Err(SendError::InvalidRequest | SendError::NotSent | SendError::Unsupported(_)) => {
                "not-submitted"
            }
            Err(SendError::Cancelled) => "cancelled-before-submission",
            Err(SendError::Rejected(_)) => "rejected",
            Err(
                SendError::DeliveryUnknown
                | SendError::TimeoutUnknown
                | SendError::InvalidAcknowledgment
                | SendError::TransportInterrupted
                | SendError::CancelledUnknown,
            ) => return "delivery-unknown",
        };
        if record_test(files, room, outcome).is_err() {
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
            let deadline = tokio::time::Instant::now() + Duration::from_secs(90);
            {
                let mut shared = self.details.lock().map_err(|_| io::ErrorKind::Other)?;
                shared.registration = Some(sender);
                shared.registration_deadline = Some(deadline);
                shared.phase = "awaiting-device-approval";
                shared.updated_at = super::timestamp();
            }
            let outcome = tokio::select! {biased;
                _ = crate::live::wait_cancel(&mut cancel) => Err(io::ErrorKind::Interrupted.into()),
                _ = tokio::time::sleep_until(deadline) => Err(io::ErrorKind::TimedOut.into()),
                result = receiver => result.map_err(|_|io::ErrorKind::Interrupted.into()),
            };
            if let Ok(mut shared) = self.details.lock() {
                shared.registration.take();
                shared.registration_deadline = None;
            }
            if matches!(outcome, Ok(true)) {
                self.phase("requesting-device-code");
            }
            outcome
        })
    }

    fn challenge(&self, code: &str) -> io::Result<()> {
        self.challenge_with_window(code, Duration::ZERO)
    }

    fn challenge_with_window(&self, code: &str, window: Duration) -> io::Result<()> {
        if code.is_empty()
            || code.len() > 128
            || !code.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            || *self.stop.borrow()
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut details = self.details.lock().map_err(|_| io::ErrorKind::Other)?;
        details.challenge = Some(Zeroizing::new(code.to_owned()));
        details.challenge_deadline =
            (!window.is_zero()).then(|| tokio::time::Instant::now() + window);
        details.phase = "awaiting-device-confirmation";
        details.updated_at = super::timestamp();
        Ok(())
    }

    fn clear_challenge(&self) {
        if let Ok(mut details) = self.details.lock() {
            details.challenge.take();
            details.challenge_deadline = None;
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
    pending_test_in(&files.private)
}
fn pending_test_in(private: &super::Folder) -> Result<bool> {
    if !private.exists(WRITE_LEDGER)? {
        return Ok(false);
    }
    let value: Value = serde_json::from_slice(&private.read(WRITE_LEDGER, 512)?)?;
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
    record_test_in(&files.private, room, outcome)
}
fn record_test_in(private: &super::Folder, room: RoomId, outcome: &str) -> Result<()> {
    private.atomic(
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

// Share the same ledger and outbound rate policy with the running bot.
pub(crate) async fn send_runtime_test(
    private: &super::Folder,
    adapter: &sculk_bot::SessionOutbound,
    room: RoomId,
    text: &str,
    cancel: watch::Receiver<bool>,
    progress: &Progress,
) -> &'static str {
    use sculk_bot::{Outbound, OutboundError};
    if *cancel.borrow() {
        return "cancelled-before-submission";
    }
    match pending_test_in(private) {
        Ok(false) => {}
        Ok(true) => return "unresolved-prior-write",
        Err(_) => return "write-ledger-unavailable",
    }
    if record_test_in(private, room, "pending").is_err() {
        return "write-ledger-unavailable";
    }
    let outcome = match adapter.send(room, text, cancel).await {
        Ok(_) => {
            progress.completed(Stage::MessageSend);
            "acknowledged"
        }
        Err(OutboundError::NotSent | OutboundError::Unavailable) => "not-submitted",
        Err(OutboundError::Cancelled) => "cancelled-before-submission",
        Err(OutboundError::Rejected(_)) => "rejected",
        Err(_) => return "delivery-unknown",
    };
    if record_test_in(private, room, outcome).is_err() {
        return "write-ledger-unconfirmed";
    }
    outcome
}
