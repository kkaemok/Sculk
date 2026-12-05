mod console;
#[cfg(feature = "web")]
pub(super) mod multi;
mod outbound;
mod state;
#[cfg(test)]
mod tests;

use crate::{Host, Result};
use outbound::{EventWrites, Outcome, ReadOnly};
use sculk_auth_client::{permit_service, signal_channel, Authorized, Prepared, Progress, Stage};
use sculk_bot::{
    Bot, Connection, Event, Gap, InvocationDiagnostic, Message, MessageId, SessionOutbound,
    SessionState, StopReason, Synchronization,
};
use sculk_client::{
    auth, connect,
    managed::{self, Room},
    messaging::{Event as Incoming, MessageChange, MessageReference, ReceiveError, RoleChange},
    session::{AuthError, RequestError, Session, State as TransportSessionState},
    synchronization::{self, Cursor, Observation},
};
use state::State;
use std::{
    collections::VecDeque,
    future::Future,
    path::{Path, PathBuf},
    process::ExitCode,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    signal::unix::{signal, Signal, SignalKind},
    sync::watch,
    time::Instant,
};

const VALIDATION_WINDOW: Duration = Duration::from_secs(90);
const PAGE_SIZE: u16 = 32;

#[derive(Default)]
struct Options {
    trigger: Option<PathBuf>,
    report: Option<PathBuf>,
    refresh: bool,
}

impl Options {
    fn parse(args: &[&str], service: bool) -> Result<Self> {
        let mut options = Self::default();
        let mut args = args.iter();
        while let Some(argument) = args.next() {
            match *argument {
                "--validate-command" if !service && options.trigger.is_none() => {
                    options.trigger =
                        Some(args.next().ok_or("missing private trigger file")?.into());
                }
                "--report" if options.report.is_none() => {
                    options.report = Some(args.next().ok_or("missing report path")?.into());
                }
                "--refresh" if !options.refresh => options.refresh = true,
                _ => return Err("invalid live runtime options".into()),
            }
        }
        Ok(options)
    }
}

pub(super) fn launch(
    host_path: &Path,
    service: bool,
    auth_path: &Path,
    args: &[&str],
) -> Result<ExitCode> {
    let options = Options::parse(args, service)?;
    let progress = Arc::new(Progress::default());
    let result = Host::load(host_path)
        .and_then(|host| execute(&host, host_path, service, auth_path, &options, &progress));
    sculk_auth_client::report(
        options.report.as_deref(),
        if service {
            "live-service"
        } else if options.trigger.is_some() {
            "bot-validation"
        } else {
            "live-runtime"
        },
        &progress,
        result.as_ref().err(),
        result
            .as_ref()
            .err()
            .and_then(|error| error.downcast_ref::<RuntimeError>())
            .map(RuntimeError::diagnostic),
    )?;
    match result {
        Ok(()) => Ok(ExitCode::SUCCESS),
        Err(error) => {
            eprintln!(
                "live/stopped stage={} reason={error}",
                progress.stage.get().label()
            );
            Ok(ExitCode::from(78))
        }
    }
}

fn execute(
    host: &Host<'_>,
    host_path: &Path,
    service: bool,
    auth_path: &Path,
    options: &Options,
    progress: &Arc<Progress>,
) -> Result<()> {
    let mut prepared = Prepared::load(auth_path, progress, true)?;
    let monitor = sculk_client::monitor::Monitor::new(128)?;
    prepared.monitor(monitor.clone());
    let room = prepared.room().ok_or("authorized room is required")?;
    let trigger = options
        .trigger
        .as_ref()
        .map(|path| {
            auth::read_private_file(path, 16_384)
                .map_err(|_| "approved private trigger file unavailable")
        })
        .transpose()?;
    let trigger = trigger
        .as_ref()
        .map(|bytes| {
            let text = std::str::from_utf8(bytes).map_err(|_| "invalid UTF-8 trigger")?;
            let text = text.strip_suffix('\n').unwrap_or(text);
            if text.is_empty() || text.contains(['\n', '\r', '\0']) {
                return Err("validation trigger must be one nonempty command line");
            }
            Ok(text)
        })
        .transpose()?;
    let writes = host.config.live.enable_write || trigger.is_some();
    if trigger.is_none() {
        prepared.require_validated_profile()?;
    }
    let setup = RunSetup::open(host, room, writes, trigger.is_none(), progress)?;
    let approval = if service {
        permit_service(&prepared, writes, progress)?
    } else {
        prepared.permit_terminal(progress, true, writes)?
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async {
        let (shutdown_signal, mut signals) = signal_channel()?;
        let (stop, cancel) = watch::channel(false);
        let signal_stop = stop.clone();
        let forward = tokio::spawn(async move {
            wait_cancel(&mut signals).await;
            signal_stop.send_replace(true);
        });
        let (reloading, reload_requests) = watch::channel(0);
        let status = Arc::new(Mutex::new(RuntimeStatus::default()));
        let reload = if trigger.is_none() {
            Some(Reload {
                signal: Some(signal(SignalKind::hangup())?),
                requests: Some(reload_requests),
                #[cfg(feature = "web")]
                scripts: None,
                config: host.config.clone(),
                directory: host.directory.to_path_buf(),
            })
        } else {
            None
        };
        let result = async {
            let authorized = prepared
                .authorize(approval, options.refresh, progress, cancel.clone())
                .await?;
            let console = if trigger.is_none() {
                let context = console::Context {
                    host: host_path.to_path_buf(),
                    auth_profile: auth_path.to_path_buf(),
                    room,
                    stop,
                    reloading,
                    status: status.clone(),
                    progress: progress.clone(),
                    monitor,
                };
                Some(crate::admin_command::spawn(move |input| {
                    context.run(input)
                })?)
            } else {
                None
            };
            let result = setup
                .run(
                    &authorized,
                    RunControl {
                        progress,
                        cancel,
                        trigger,
                        reload,
                        observe: Some(status),
                        best_effort_live: true,
                    },
                )
                .await;
            if let Some(console) = console {
                console.send_replace(true);
            }
            result
        }
        .await;
        shutdown_signal.abort();
        forward.abort();
        result
    })
}

use sculk_bot::RoomId;

pub(super) struct RunSetup {
    bot: Bot,
    state: State,
    room: RoomId,
    interval: Option<Duration>,
    activity: Option<Arc<sculk_bot::Activity>>,
    directory: Option<Arc<sculk_bot::Directory>>,
    handlers: usize,
    commands: usize,
    scripts: Vec<String>,
}

pub(super) struct RunPolicy {
    pub writes: bool,
    pub durable: bool,
    pub allow_multiple: bool,
}

pub(super) struct RunControl<'a> {
    pub progress: &'a Progress,
    pub cancel: watch::Receiver<bool>,
    pub trigger: Option<&'a str>,
    pub reload: Option<Reload>,
    pub observe: Option<Arc<std::sync::Mutex<RuntimeStatus>>>,
    pub best_effort_live: bool,
}

impl RunSetup {
    pub fn open(
        host: &Host<'_>,
        room: RoomId,
        writes: bool,
        durable: bool,
        progress: &Progress,
    ) -> Result<Self> {
        Self::prepare(
            host,
            room,
            RunPolicy {
                writes,
                durable,
                allow_multiple: durable,
            },
            progress,
            |counters| host.compile(counters),
        )
    }

    pub fn prepare(
        host: &Host<'_>,
        room: RoomId,
        policy: RunPolicy,
        progress: &Progress,
        compile: impl FnOnce(
            Arc<sculk_script::GlobalCounters>,
        ) -> Result<(Bot, sculk_script::CompiledScripts)>,
    ) -> Result<Self> {
        let RunPolicy {
            writes,
            durable,
            allow_multiple,
        } = policy;
        let live = &host.config.live;
        let state = if durable {
            let directory = host.directory.join(
                live.checkpoint_dir
                    .as_ref()
                    .ok_or(SetupError::CheckpointConfiguration)?,
            );
            let storage = &host.config.storage;
            let storage_path = storage.enabled.then(|| host.directory.join(&storage.path));
            progress.stage.set(Stage::Checkpoint);
            let directory =
                State::scoped_directory(room, &directory).map_err(|_| SetupError::Checkpoint)?;
            State::open(
                room,
                &directory,
                writes,
                if writes && allow_multiple {
                    live.max_writes_per_event
                } else {
                    1
                },
                storage_path.as_deref(),
            )
            .map_err(|_| SetupError::Checkpoint)?
        } else {
            State::probe(room)
        };
        Self::from_state(host, room, writes, state, progress, compile)
    }

    fn from_state(
        host: &Host<'_>,
        room: RoomId,
        writes: bool,
        mut state: State,
        progress: &Progress,
        compile: impl FnOnce(
            Arc<sculk_script::GlobalCounters>,
        ) -> Result<(Bot, sculk_script::CompiledScripts)>,
    ) -> Result<Self> {
        let live = &host.config.live;
        progress.stage.set(Stage::Configuration);
        let (mut bot, program) =
            compile(state.counters.clone()).map_err(|_| SetupError::Scripts)?;
        let activity = host
            .config
            .statistics
            .open(&[room])
            .map_err(|_| SetupError::Activity)?;
        if let Some(activity) = &activity {
            state.attach_activity(activity.clone())?;
            bot.activity(activity.clone());
        }
        let directory = if live.member_directory {
            Some(Arc::new(sculk_bot::Directory::new(
                &[room],
                1024,
                Duration::from_secs(360),
            )?))
        } else {
            None
        };
        if let Some(directory) = &directory {
            bot.directory(directory.clone());
        }

        let handlers = program.handlers().len();
        let commands = program.commands().count();
        Ok(Self {
            bot,
            state,
            room,
            interval: writes.then(|| Duration::from_secs(live.write_interval_seconds)),
            activity,
            directory,
            handlers,
            commands,
            scripts: script_names(&program),
        })
    }

    fn runner(self, control: RunControl<'_>) -> Result<Runner<'_>> {
        let RunControl {
            progress,
            cancel,
            trigger,
            reload,
            observe,
            best_effort_live,
        } = control;
        let manager = Room::new(
            self.room,
            512,
            managed::Budget::default(),
            &self.state.staged,
        )?;
        let mut runner = Runner::new(
            self.bot,
            manager,
            self.state,
            progress,
            cancel.clone(),
            trigger,
            self.interval,
        );
        runner.reload = reload;
        runner.activity = self.activity;
        runner.directory = self.directory;
        runner.observe = observe;
        observe_invocations(&mut runner.bot, &runner.observe);
        runner.best_effort_live = best_effort_live;
        runner.health.handlers = self.handlers;
        runner.health.commands = self.commands;
        runner.health.scripts = self.scripts;
        Ok(runner)
    }

    pub async fn run(self, authorized: &Authorized, control: RunControl<'_>) -> Result<()> {
        let progress = control.progress;
        let cancel = control.cancel.clone();
        let validation = control.trigger.is_some();
        let mut runner = self.runner(control)?;
        runner
            .drive(
                |recovery| {
                    let cancel = cancel.clone();
                    async move {
                        if recovery {
                            authorized.recover(progress, cancel).await
                        } else {
                            match authorized.connect(progress, cancel.clone()).await {
                                Err(error) if !validation && error.is_retryable() => {
                                    authorized.recover(progress, cancel).await
                                }
                                other => other,
                            }
                        }
                    }
                },
                |reason| authorized.record_loss(reason),
            )
            .await
    }

    #[cfg(feature = "web")]
    pub async fn run_attached(
        self,
        slot: &mut Option<Session>,
        control: RunControl<'_>,
    ) -> Result<()> {
        let mut runner = self.runner(control)?;
        let session = Arc::new(slot.take().ok_or(RuntimeError::Shutdown)?);
        let result = runner.run_on(&session).await;
        *slot = Some(Arc::try_unwrap(session).map_err(|_| RuntimeError::Shutdown)?);
        match result {
            Ok(()) if runner.health.dispatched == 0 => {
                Err(RuntimeError::ValidationCancelled.into())
            }
            other => other,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub(super) enum SetupError {
    #[error("checkpoint directory is not configured")]
    CheckpointConfiguration,
    #[error("checkpoint or durable state could not be opened")]
    Checkpoint,
    #[error("script compilation or registration failed")]
    Scripts,
    #[error("activity configuration failed")]
    Activity,
}

impl SetupError {
    pub(super) fn code(&self) -> &'static str {
        match self {
            Self::CheckpointConfiguration => "checkpoint-not-configured",
            Self::Checkpoint => "checkpoint-state-unavailable",
            Self::Scripts => "script-setup-failed",
            Self::Activity => "activity-setup-failed",
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub(super) enum RuntimeError {
    #[error("credentials expired or the account requires explicit intervention")]
    Intervention,
    #[error("selected-room continuity could not be verified")]
    Continuity,
    #[error("selected-room history is no longer available at the checkpoint")]
    HistoryUnavailable,
    #[error("room history did not cover the last recorded write attempt")]
    UnreconciledWrite,
    #[error("script dispatch did not complete successfully")]
    Dispatch,
    #[error("the peer rejected the script WRITE with status {0}")]
    Rejected(i64),
    #[error("script WRITE delivery is unknown")]
    UnknownDelivery,
    #[error("validation did not observe the authorized command")]
    ValidationTimeout,
    #[error("command validation was cancelled before completion")]
    ValidationCancelled,
    #[error("validation did not dispatch a command with one acknowledged WRITE")]
    ValidationCommand,
    #[error("selected-room connection was interrupted during command validation")]
    ValidationInterrupted,
    #[error("live checkpoint or counter storage operation failed")]
    Storage,
    #[error("shutdown did not confirm a clean transport close")]
    Shutdown,
}

impl RuntimeError {
    pub(super) fn diagnostic(&self) -> (&'static str, Option<i64>) {
        match self {
            Self::Intervention => ("reauthorization-required", None),
            Self::Continuity => ("room-continuity-unverified", None),
            Self::HistoryUnavailable => ("history-unavailable", None),
            Self::UnreconciledWrite => ("unreconciled-write-boundary", None),
            Self::Dispatch => ("script-dispatch-failed", None),
            Self::Rejected(status) => ("write-rejected", Some(*status)),
            Self::UnknownDelivery => ("write-delivery-unknown", None),
            Self::ValidationTimeout => ("bot-validation-timeout", None),
            Self::ValidationCancelled => ("bot-validation-cancelled", None),
            Self::ValidationCommand => ("bot-validation-incomplete", None),
            Self::ValidationInterrupted => ("bot-validation-interrupted", None),
            Self::Storage => ("checkpoint-storage-failed", None),
            Self::Shutdown => ("shutdown-unconfirmed", None),
        }
    }
}

enum Next {
    Stop,
    Reconnect,
    Message(Message),
}

enum Notice {
    Members(sculk_bot::RoomId),
    Message(MessageChange),
    Roles(Vec<RoleChange>),
}

impl Notice {
    fn parse(event: &Incoming) -> Option<Self> {
        if let Some(change) = event.membership().ok().flatten() {
            return Some(Self::Members(change.room));
        }
        if let Some(change) = event.message_change().ok().flatten() {
            return Some(Self::Message(change));
        }
        event.role_changes().ok().flatten().map(Self::Roles)
    }

    fn room(&self) -> sculk_bot::RoomId {
        match self {
            Self::Members(room) => *room,
            Self::Message(change) => change.room,
            Self::Roles(changes) => changes[0].room,
        }
    }
}

#[derive(Default)]
struct Health {
    dispatched: u64,
    reconciled: u64,
    suppressed: u64,
    writes: u64,
    failures: u64,
    uncertain: u64,
    handlers: usize,
    commands: usize,
    scripts: Vec<String>,
}

#[derive(Clone, Default, serde::Serialize)]
pub(super) struct RuntimeStatus {
    pub status: &'static str,
    generation: u64,
    dispatched: u64,
    history_checked: u64,
    suppressed: u64,
    acknowledged_writes: u64,
    failed_invocations: u64,
    uncertain_writes: u64,
    last_invocation_failure: Option<InvocationDiagnostic>,
    last_outbound_issue: Option<OutboundIssue>,
    handlers: usize,
    commands: usize,
    reload_result: Option<&'static str>,
    scripts: Vec<String>,
}

#[derive(Clone, Copy, serde::Serialize)]
struct OutboundIssue {
    stage: &'static str,
    reason: &'static str,
    server_status: Option<i64>,
}

fn observe_invocations(bot: &mut Bot, observe: &Option<Arc<Mutex<RuntimeStatus>>>) {
    let observe = observe.clone();
    bot.invocation_diagnostics(move |failure| {
        crate::print_invocation_failure(failure.clone());
        if let Some(observer) = &observe {
            if let Ok(mut observer) = observer.lock() {
                observer.last_invocation_failure = Some(failure);
            }
        }
    });
}

struct Runner<'a> {
    bot: Bot,
    room: Room,
    state: State,
    progress: &'a Progress,
    cancel: watch::Receiver<bool>,
    trigger: Option<&'a str>,
    interval: Option<Duration>,
    echoes: VecDeque<MessageId>,
    previous_message: Option<Message>,
    last_sent: Option<MessageReference>,
    message_changes: VecDeque<MessageChange>,
    role_changes: VecDeque<RoleChange>,
    health: Health,
    reload: Option<Reload>,
    activity: Option<Arc<sculk_bot::Activity>>,
    directory: Option<Arc<sculk_bot::Directory>>,
    directory_refresh: Option<Instant>,
    observe: Option<Arc<std::sync::Mutex<RuntimeStatus>>>,
    best_effort_live: bool,
}

pub(super) struct Reload {
    pub signal: Option<Signal>,
    pub requests: Option<watch::Receiver<u64>>,
    #[cfg(feature = "web")]
    pub scripts: Option<Arc<crate::web::Folder>>,
    pub config: crate::config::Configuration,
    pub directory: PathBuf,
}

async fn hangup(reload: &mut Option<Reload>) {
    let Some(reload) = reload else {
        return std::future::pending().await;
    };
    tokio::select! {
        _ = async {
            if let Some(signal) = &mut reload.signal {
                if signal.recv().await.is_some() { return; }
            }
            std::future::pending().await
        } => {},
        _ = async {
            if let Some(requests) = &mut reload.requests {
                if requests.changed().await.is_ok() { return; }
            }
            std::future::pending().await
        } => {},
    }
}

impl<'a> Runner<'a> {
    fn new(
        bot: Bot,
        room: Room,
        state: State,
        progress: &'a Progress,
        cancel: watch::Receiver<bool>,
        trigger: Option<&'a str>,
        interval: Option<Duration>,
    ) -> Self {
        Self {
            bot,
            room,
            state,
            progress,
            cancel,
            trigger,
            interval,
            echoes: VecDeque::new(),
            previous_message: None,
            last_sent: None,
            message_changes: VecDeque::new(),
            role_changes: VecDeque::new(),
            health: Health::default(),
            reload: None,
            activity: None,
            directory: None,
            directory_refresh: None,
            observe: None,
            best_effort_live: false,
        }
    }

    fn stopping(&self) -> bool {
        *self.cancel.borrow() || self.cancel.has_changed().is_err()
    }

    fn health(&self, status: &'static str) {
        if let Some(observer) = &self.observe {
            if let Ok(mut observer) = observer.lock() {
                let reload_result = match status {
                    "scripts-reloaded" | "script-reload-rejected" => Some(status),
                    _ => observer.reload_result,
                };
                *observer = RuntimeStatus {
                    status,
                    generation: self.room.generation(),
                    dispatched: self.health.dispatched,
                    history_checked: self.health.reconciled,
                    suppressed: self.health.suppressed,
                    acknowledged_writes: self.health.writes,
                    failed_invocations: self.health.failures,
                    uncertain_writes: self.health.uncertain,
                    last_invocation_failure: observer.last_invocation_failure.take(),
                    last_outbound_issue: observer.last_outbound_issue,
                    handlers: self.health.handlers,
                    commands: self.health.commands,
                    reload_result,
                    scripts: self.health.scripts.clone(),
                };
            }
        }
        println!("live/{status} generation={} dispatched={} history-checked={} suppressed={} acknowledged-writes={}",
            self.room.generation(), self.health.dispatched, self.health.reconciled, self.health.suppressed, self.health.writes);
    }

    #[cfg(test)]
    async fn run<F, Fut>(mut self, mut connector: F) -> Result<()>
    where
        F: FnMut() -> Fut,
        Fut: Future<Output = std::result::Result<Session, connect::Error>>,
    {
        self.drive(
            |_| connector(),
            |reason| {
                Ok(matches!(
                    reason,
                    AuthError::Interrupted | AuthError::HeartbeatTimeout
                ))
            },
        )
        .await
    }

    async fn drive<F, Fut>(
        &mut self,
        mut connect: F,
        record_loss: impl Fn(&AuthError) -> std::result::Result<bool, connect::Error>,
    ) -> Result<()>
    where
        F: FnMut(bool) -> Fut,
        Fut: Future<Output = std::result::Result<Session, connect::Error>>,
    {
        let mut recovery = false;
        loop {
            if self.stopping() {
                return Ok(());
            }
            let session = match connect(recovery).await {
                Ok(session) => session,
                Err(connect::Error::Cancelled) => return Ok(()),
                Err(error) => return Err(error.into()),
            };
            let session = Arc::new(session);
            let result = self.run_on(&session).await;
            let mut session = Arc::try_unwrap(session).map_err(|_| RuntimeError::Shutdown)?;
            let failed_stage = self.progress.stage.get();
            let (closed, loss) = close_session(&mut session, self.progress).await;
            let retry = loss.as_ref().map(&record_loss).transpose()?;
            if let Some(reason) = loss {
                // A failed WRITE still reports its actual result and never replays.
                if result.as_ref().err().is_some_and(recovery_unsafe) {
                    return result;
                }
                if retry == Some(false) {
                    return if reason == AuthError::Expired {
                        Err(RuntimeError::Intervention.into())
                    } else {
                        Err(reason.into())
                    };
                }
                if !self.stopping() {
                    if self.trigger.is_some() {
                        if result.is_err() {
                            self.progress.stage.set(failed_stage);
                            return result;
                        }
                        return Err(if reason == AuthError::Expired {
                            RuntimeError::Intervention
                        } else {
                            RuntimeError::ValidationInterrupted
                        }
                        .into());
                    }
                    self.notify(Event::Connection(Connection::Lost {
                        expired: reason == AuthError::Expired,
                    }))
                    .await?;
                    self.health("reconnecting");
                    recovery = true;
                    continue;
                }
            }
            if result.is_err() {
                self.progress.stage.set(failed_stage);
                return result;
            }
            if self.trigger.is_some() && self.health.dispatched == 0 {
                return Err(RuntimeError::ValidationCancelled.into());
            }
            self.health(if closed {
                "closed"
            } else {
                "close-unconfirmed"
            });
            if !closed && !self.stopping() {
                return Err(RuntimeError::Shutdown.into());
            }
            self.progress.stage.set(Stage::Complete);
            return Ok(());
        }
    }

    async fn run_on(&mut self, session: &Arc<Session>) -> Result<()> {
        self.room.subscribe_shared(session.clone())?;
        let result = self.run_generation().await;
        self.room.detach_shared();
        result
    }

    async fn run_generation(&mut self) -> Result<()> {
        self.synchronize().await?;
        let adapter = if let Some(interval) = self.interval {
            Some(Arc::new(SessionOutbound::new(
                self.room.text_sender()?,
                self.room.room_id(),
                interval,
            )?))
        } else {
            None
        };
        self.directory_refresh = None;
        self.refresh_directory().await;
        if self.stopping() {
            return Ok(());
        }
        self.health("ready");
        self.notify(Event::Connection(Connection::State {
            generation: self.room.generation(),
            state: SessionState::Authenticated,
        }))
        .await?;
        if self.trigger.is_some() {
            println!("live/validation-ready: send the authorized command in the selected room");
        }
        let deadline = self.trigger.map(|_| Instant::now() + VALIDATION_WINDOW);
        loop {
            let message = match self.next(deadline).await? {
                Next::Stop => return Ok(()),
                Next::Reconnect => return Err(AuthError::Interrupted.into()),
                Next::Message(message) => message,
            };
            self.refresh_directory().await;
            let echo = self.echoes.contains(&message.id);
            let chosen = self
                .trigger
                .is_none_or(|trigger| message.text() == Some(trigger));
            if echo || !chosen || message.id.get() <= self.state.attempted.get() {
                self.acknowledge(&message, false).await?;
                self.health.suppressed = self.health.suppressed.saturating_add(1);
                continue;
            }
            if self.dispatch(&message, adapter.clone()).await? {
                return Ok(());
            }
        }
    }

    async fn synchronize(&mut self) -> Result<()> {
        self.previous_message = None;
        self.progress.stage.set(Stage::RoomSelection);
        // This is a room-bound CHATINFO request, requiring its exact echoed ID.
        let through = self.room.watermark(self.cancel.clone()).await?;
        self.progress.completed(Stage::RoomSelection);
        self.progress.stage.set(Stage::Synchronization);
        let value = through.map_or(0, MessageId::get);
        let current = self.room.cursor().get();
        if self.best_effort_live {
            // Never replay messages that arrived while disconnected. A durable
            // attempted event remains fenced even if its delivery was unknown.
            self.room
                .tracker_mut()
                .resume_live_at(through, &mut self.state.staged)?;
            self.persist(false).await?;
            self.health("live-start-boundary");
        } else if value < current {
            return Err(RuntimeError::Continuity.into());
        } else if value < self.state.attempted.get() {
            return Err(RuntimeError::UnreconciledWrite.into());
        } else if value == current || !self.state.initialized {
            self.room.tracker_mut().align_watermark(
                through,
                !self.state.initialized,
                &mut self.state.staged,
            )?;
            self.persist(false).await?;
        } else if let Some(through) = through {
            while self.room.cursor().get() < value {
                let page = self
                    .room
                    .synchronize(through, PAGE_SIZE, self.cancel.clone())
                    .await?;
                if page.messages().is_empty() {
                    return Err(RuntimeError::Continuity.into());
                }
                self.room.tracker_mut().begin_page(&page)?;
                if self.room.tracker().gap() == Gap::UnavailableHistory {
                    return Err(RuntimeError::HistoryUnavailable.into());
                }
                for index in 0..page.messages().len() {
                    // Historical processing validates and classifies the page.
                    // No handler or outbound effect is invoked for these logs.
                    self.room.tracker_mut().acknowledge_history(
                        &page,
                        index,
                        &mut self.state.staged,
                    )?;
                    self.health.reconciled = self.health.reconciled.saturating_add(1);
                }
                let gap = self.room.tracker_mut().finish_page()?;
                if self.room.cursor().get() == value && gap != Gap::None {
                    return Err(RuntimeError::Continuity.into());
                }
                self.persist(false).await?;
            }
        }
        self.progress.completed(Stage::Synchronization);
        self.notify(Event::Synchronization(Synchronization {
            room: self.room.room_id(),
            cursor: self.state.committed,
            gap: self.room.tracker().gap(),
        }))
        .await?;
        Ok(())
    }

    async fn reconcile(&mut self) -> Result<Option<Next>> {
        match self.synchronize().await {
            Ok(()) => Ok(None),
            Err(_) if self.stopping() => Ok(Some(Next::Stop)),
            Err(error)
                if error
                    .downcast_ref::<managed::Error>()
                    .is_some_and(recoverable) =>
            {
                Ok(Some(Next::Reconnect))
            }
            Err(error) => Err(error),
        }
    }

    async fn refresh_directory(&mut self) {
        let Some(directory) = &self.directory else {
            return;
        };
        let now = Instant::now();
        if self.directory_refresh.is_some_and(|due| now < due) {
            return;
        }
        self.directory_refresh = Some(now + Duration::from_secs(300));
        let room = self.room.room_id();
        let Ok(Ok((details, members))) = tokio::time::timeout(
            Duration::from_secs(8),
            self.room.read_directory(self.cancel.clone()),
        )
        .await
        else {
            directory.invalidate(room);
            self.health("directory-unavailable");
            return;
        };
        let now = std::time::Instant::now();
        if directory.update_room(details.into(), now).is_err()
            || directory.update_members(members, now).is_err()
        {
            directory.invalidate(room);
            self.health("directory-unavailable");
        }
    }

    async fn next(&mut self, deadline: Option<Instant>) -> Result<Next> {
        loop {
            self.progress.stage.set(Stage::MessageReception);
            let mut cancel = self.cancel.clone();
            let event = tokio::select! { biased;
                _ = wait_cancel(&mut cancel) => return Ok(Next::Stop),
                _ = until(deadline) => return Err(RuntimeError::ValidationTimeout.into()),
                _ = hangup(&mut self.reload) => {
                    if let Some(reload) = &self.reload {
                        self.reload_scripts(reload.config.clone(), reload.directory.clone()).await;
                    }
                    continue;
                },
                item = self.room.recv(self.cancel.clone()) => item,
            };
            let message = match event {
                Ok(Incoming::Message(message)) if message.room == self.room.room_id() => message,
                Ok(Incoming::Malformed(_)) if self.best_effort_live => {
                    self.previous_message = None;
                    self.health.suppressed = self.health.suppressed.saturating_add(1);
                    self.health("malformed-message-skipped");
                    continue;
                }
                Ok(Incoming::Malformed(_)) => {
                    self.room.tracker_mut().suspect_gap();
                    if let Some(step) = self.reconcile().await? {
                        return Ok(step);
                    }
                    continue;
                }
                Ok(event) => {
                    if let Some(notice) = Notice::parse(&event) {
                        self.observe_notice(notice).await?;
                    }
                    continue;
                }
                Err(managed::Error::Receive(ReceiveError::Cancelled)) => return Ok(Next::Stop),
                Err(managed::Error::Receive(ReceiveError::Expired)) => {
                    return Err(RuntimeError::Intervention.into())
                }
                Err(managed::Error::Receive(ReceiveError::Lagged(count))) => {
                    self.previous_message = None;
                    if let Some(directory) = &self.directory {
                        directory.invalidate_members(self.room.room_id());
                    }
                    self.health("lagged");
                    self.notify(Event::Lagged(count)).await?;
                    if self.best_effort_live {
                        // The receiver can resume at its oldest retained push.
                        // Do not discard it by jumping to the room watermark.
                        continue;
                    }
                    if let Some(step) = self.reconcile().await? {
                        return Ok(step);
                    }
                    continue;
                }
                Err(error) if recoverable(&error) => return Ok(Next::Reconnect),
                Err(error) => return Err(error.into()),
            };
            let mut observation = self.room.tracker().observe(&message)?;
            if !self.best_effort_live
                && observation == Observation::New
                && (self.room.tracker().gap() != Gap::None
                    || message.previous_id() != Some(self.room.cursor().get()))
            {
                self.room.tracker_mut().suspect_gap();
                if let Some(step) = self.reconcile().await? {
                    return Ok(step);
                }
                observation = self.room.tracker().observe(&message)?;
                if observation == Observation::New
                    && message.previous_id() != Some(self.room.cursor().get())
                {
                    return Err(RuntimeError::Continuity.into());
                }
            }
            if observation != Observation::New {
                self.health.suppressed = self.health.suppressed.saturating_add(1);
                continue;
            }
            return Ok(Next::Message(message));
        }
    }

    async fn reload_scripts(&mut self, config: crate::config::Configuration, directory: PathBuf) {
        let counters = self.state.counters.clone();
        #[cfg(feature = "web")]
        let scripts = self
            .reload
            .as_ref()
            .and_then(|reload| reload.scripts.clone());
        let replacement = tokio::task::spawn_blocking(move || {
            let host = Host {
                config,
                directory: &directory,
            };
            #[cfg(feature = "web")]
            if let Some(scripts) = scripts {
                return crate::web::installed_snapshot(&host, &scripts, counters).map(
                    |(bot, program)| {
                        (
                            bot,
                            program.handlers().len(),
                            program.commands().count(),
                            script_names(&program),
                        )
                    },
                );
            }
            host.compile(counters).map(|(bot, program)| {
                (
                    bot,
                    program.handlers().len(),
                    program.commands().count(),
                    script_names(&program),
                )
            })
        })
        .await;
        if let Ok(Ok((mut bot, handlers, commands, scripts))) = replacement {
            self.health.handlers = handlers;
            self.health.commands = commands;
            self.health.scripts = scripts;
            if let Some(activity) = &self.activity {
                bot.activity(activity.clone());
            }
            if let Some(directory) = &self.directory {
                bot.directory(directory.clone());
            }
            observe_invocations(&mut bot, &self.observe);
            self.bot = bot;
            self.health("scripts-reloaded");
        } else {
            self.health("script-reload-rejected");
        }
    }

    async fn dispatch(
        &mut self,
        message: &Message,
        adapter: Option<Arc<SessionOutbound>>,
    ) -> Result<bool> {
        let write = if let Some(adapter) = adapter {
            self.progress.stage.set(Stage::Checkpoint);
            self.state
                .fence(Cursor::new(message.id.get())?)
                .await
                .map_err(|_| RuntimeError::Storage)?;
            let interval = self.interval.ok_or(RuntimeError::Dispatch)?;
            let outbound = Arc::new(EventWrites::new(adapter, interval, self.state.admission()));
            self.bot.outbound(outbound.clone());
            Some(outbound)
        } else {
            self.bot.outbound(Arc::new(ReadOnly));
            None
        };
        if self.trigger.is_some() {
            self.progress.completed(Stage::MessageReception);
        }
        self.progress.stage.set(Stage::BotDispatch);
        self.bot.last_sent_message(self.last_sent);
        let report = self.dispatch_event(Event::Message(message.clone())).await?;
        if report.commands == 1 {
            self.progress.completed(Stage::BotDispatch);
        }
        let outcomes = write
            .as_ref()
            .map_or_else(Vec::new, |outbound| outbound.outcomes());
        self.bot.outbound(Arc::new(ReadOnly));
        let mut acknowledged = 0;
        let mut validation_error = None;
        for outcome in &outcomes {
            match *outcome {
                Outcome::Pending | Outcome::Unknown(_) => {
                    self.health.uncertain = self.health.uncertain.saturating_add(1);
                    let reason = match outcome {
                        Outcome::Unknown(reason) => reason,
                        _ => "unresolved-at-handler-end",
                    };
                    self.outbound_issue("possibly-submitted", reason, None);
                    validation_error = Some(RuntimeError::UnknownDelivery);
                }
                Outcome::Rejected(status) => {
                    self.outbound_issue("peer-response", "peer-rejected", Some(status));
                    validation_error = Some(RuntimeError::Rejected(status));
                }
                Outcome::Acknowledged(reference) => {
                    acknowledged += 1;
                    self.progress.completed(Stage::MessageSend);
                    self.health.writes = self.health.writes.saturating_add(1);
                    if self.echoes.len() == 512 {
                        self.echoes.pop_front();
                    }
                    self.echoes.push_back(reference.id());
                    self.last_sent = Some(reference);
                }
                Outcome::ModerationAcknowledged => {
                    acknowledged += 1;
                    self.health.writes = self.health.writes.saturating_add(1);
                }
                Outcome::StorageFailed => {
                    self.progress.stage.set(Stage::Checkpoint);
                    self.health("write-fence-failed");
                    return Err(RuntimeError::Storage.into());
                }
                Outcome::NotSubmitted(reason) => self.outbound_issue("not-submitted", reason, None),
            }
        }
        if matches!(validation_error, Some(RuntimeError::UnknownDelivery)) {
            self.state
                .record_uncertainty()
                .await
                .map_err(|_| RuntimeError::Storage)?;
        }
        if report.stop == StopReason::Cancelled && self.stopping() {
            // Leave the pre-dispatch fence in place if dispatch was interrupted.
            return Ok(true);
        }
        if report.shutdown.is_err()
            || !matches!(
                report.stop,
                StopReason::Exhausted | StopReason::EventTooLarge
            )
            || (report.stop == StopReason::Exhausted && report.completed != 1)
        {
            return Err(RuntimeError::Dispatch.into());
        }
        self.health.failures = self.health.failures.saturating_add(report.failures);
        // Dispatch was consumed. Acknowledging its cursor records observation,
        // never receipt of an effect, and prevents replay after transport loss.
        self.acknowledge(message, true).await?;
        self.health.dispatched = self.health.dispatched.saturating_add(1);
        if let Some(observer) = &self.observe {
            if let Ok(mut observer) = observer.lock() {
                observer.dispatched = self.health.dispatched;
                observer.suppressed = self.health.suppressed;
                observer.acknowledged_writes = self.health.writes;
                observer.failed_invocations = self.health.failures;
                observer.uncertain_writes = self.health.uncertain;
            }
        }
        if self.trigger.is_some() {
            if let Some(error) = validation_error {
                self.progress.stage.set(Stage::MessageSend);
                return Err(error.into());
            }
            if report.commands != 1 || acknowledged != 1 || report.failures != 0 {
                return Err(RuntimeError::ValidationCommand.into());
            }
        }
        Ok(self.trigger.is_some())
    }

    fn outbound_issue(
        &self,
        stage: &'static str,
        reason: &'static str,
        server_status: Option<i64>,
    ) {
        eprintln!("live/outbound stage={stage} outcome={reason} server-status={server_status:?}");
        if let Some(observer) = &self.observe {
            if let Ok(mut observer) = observer.lock() {
                observer.last_outbound_issue = Some(OutboundIssue {
                    stage,
                    reason,
                    server_status,
                });
            }
        }
    }

    async fn notify(&mut self, event: Event) -> Result<()> {
        self.bot.outbound(Arc::new(ReadOnly));
        let report = self.dispatch_event(event).await?;
        self.health.failures = self.health.failures.saturating_add(report.failures);
        Ok(())
    }

    async fn observe_notice(&mut self, notice: Notice) -> Result<()> {
        let room = self.room.room_id();
        if notice.room() != room {
            return Ok(());
        }
        match notice {
            Notice::Members(_) => {
                if let Some(directory) = &self.directory {
                    directory.invalidate_members(room);
                }
            }
            Notice::Message(change) => {
                if !self.message_changes.iter().any(|prior| {
                    prior.id == change.id
                        && prior.kind == change.kind
                        && prior.revision == change.revision
                }) {
                    if self.message_changes.len() == 512 {
                        self.message_changes.pop_front();
                    }
                    self.message_changes.push_back(change);
                    self.notify(Event::MessageChange(change)).await?;
                }
            }
            Notice::Roles(changes) => {
                if let Some(directory) = &self.directory {
                    if directory
                        .room(room, std::time::Instant::now())
                        .and_then(|info| info.open_link)
                        .is_some_and(|link| link != changes[0].link)
                    {
                        return Ok(());
                    }
                    directory.invalidate_members(room);
                }
                for change in changes {
                    if let Some(prior) = self
                        .role_changes
                        .iter()
                        .position(|prior| prior.member == change.member)
                    {
                        let prior = self
                            .role_changes
                            .remove(prior)
                            .expect("observed role index");
                        if prior == change {
                            self.role_changes.push_back(prior);
                            continue;
                        }
                    }
                    if self.role_changes.len() == 512 {
                        self.role_changes.pop_front();
                    }
                    self.role_changes.push_back(change);
                    self.notify(Event::RoleChange(change)).await?;
                }
            }
        }
        Ok(())
    }

    async fn dispatch_event(&self, event: Event) -> Result<sculk_bot::RunReport> {
        let (sender, source) = sculk_bot::channel(1)?;
        sender.try_send(event).map_err(|_| RuntimeError::Dispatch)?;
        drop(sender);
        Ok(self
            .bot
            .run_source_with_previous(source, self.cancel.clone(), self.previous_message.clone())
            .await)
    }

    async fn acknowledge(&mut self, message: &Message, save_counters: bool) -> Result<()> {
        if self.best_effort_live {
            self.room
                .tracker_mut()
                .acknowledge_observed_live(message, &mut self.state.staged)?;
        } else {
            self.room
                .tracker_mut()
                .acknowledge_live(message, &mut self.state.staged)?;
        }
        if self.room.cursor().get() != message.id.get() {
            return Err(RuntimeError::Continuity.into());
        }
        self.persist(save_counters).await?;
        self.previous_message = (message.packet().body().len() <= 65536).then(|| message.clone());
        Ok(())
    }

    async fn persist(&mut self, save_counters: bool) -> Result<()> {
        let prior = self.state.committed;
        if prior == self.room.cursor() && !save_counters && self.state.initialized {
            return Ok(());
        }
        let stage = self.progress.stage.replace(Stage::Checkpoint);
        let initialize = !self.state.initialized;
        self.state
            .flush(save_counters)
            .await
            .map_err(|_| RuntimeError::Storage)?;
        if initialize || prior != self.state.committed {
            self.progress.completed(Stage::Checkpoint);
        }
        self.progress.stage.set(stage);
        Ok(())
    }
}

fn script_names(program: &sculk_script::CompiledScripts) -> Vec<String> {
    let mut names: Vec<_> = program
        .handlers()
        .map(|handler| handler.filename.to_owned())
        .collect();
    names.sort();
    names.dedup();
    names
}

pub(super) fn session_loss(session: &Session) -> Option<AuthError> {
    match session.state() {
        TransportSessionState::Failed(reason) => Some(reason),
        TransportSessionState::Closed => Some(AuthError::Interrupted),
        _ => None,
    }
}

pub(super) fn recovery_unsafe(error: &sculk_auth_client::Failure) -> bool {
    matches!(
        error.downcast_ref::<RuntimeError>(),
        Some(RuntimeError::UnreconciledWrite | RuntimeError::Storage)
    )
}

pub(super) async fn close_session(
    session: &mut Session,
    progress: &Progress,
) -> (bool, Option<AuthError>) {
    let before = session_loss(session);
    let closed = matches!(
        tokio::time::timeout(Duration::from_secs(6), session.disconnect_checked()).await,
        Ok(Ok(()))
    );
    if closed {
        progress.completed(Stage::Shutdown);
    }
    // A late, explicit terminal signal wins over incidental loss while closing.
    let loss = match session.state() {
        TransportSessionState::Failed(
            reason @ (AuthError::Revoked | AuthError::Protocol | AuthError::Rejected(_)),
        ) => Some(reason),
        _ => before,
    };
    (closed, loss)
}

fn recoverable(error: &managed::Error) -> bool {
    matches!(
        error,
        managed::Error::Receive(ReceiveError::Inactive)
            | managed::Error::Sync(synchronization::Error::Session(RequestError::Transport(
                sculk_client::Error::Closed | sculk_client::Error::Timeout
            )))
    )
}

async fn until(deadline: Option<Instant>) {
    if let Some(deadline) = deadline {
        tokio::time::sleep_until(deadline).await;
    } else {
        std::future::pending::<()>().await;
    }
}

pub(super) async fn wait_cancel(cancel: &mut watch::Receiver<bool>) {
    while !*cancel.borrow_and_update() {
        if cancel.changed().await.is_err() {
            break;
        }
    }
}
