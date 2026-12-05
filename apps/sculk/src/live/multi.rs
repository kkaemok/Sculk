//! A single account transport with independently checkpointed room processors.
use super::*;
use std::sync::Mutex;
use tokio::sync::{mpsc, oneshot};
use zeroize::Zeroizing;

pub(crate) struct TestSend {
    pub(crate) room: RoomId,
    pub(crate) text: Zeroizing<String>,
    pub(crate) result: oneshot::Sender<&'static str>,
}

#[derive(Clone)]
pub(crate) struct Rooms {
    approved: Vec<RoomId>,
    desired: watch::Sender<Vec<RoomId>>,
    active: Arc<Mutex<Vec<RoomId>>>,
    writes: bool,
    tests: mpsc::Sender<TestSend>,
    test_receiver: Arc<tokio::sync::Mutex<mpsc::Receiver<TestSend>>>,
}

impl Rooms {
    pub(crate) fn new(approved: Vec<RoomId>) -> Result<Self> {
        if !(1..=16).contains(&approved.len())
            || approved
                .iter()
                .enumerate()
                .any(|(i, id)| approved[..i].contains(id))
        {
            return Err("invalid room scope".into());
        }
        let (desired, _) = watch::channel(approved.clone());
        let (tests, test_receiver) = mpsc::channel(1);
        Ok(Self {
            approved,
            desired,
            active: Arc::new(Mutex::new(Vec::new())),
            writes: false,
            tests,
            test_receiver: Arc::new(tokio::sync::Mutex::new(test_receiver)),
        })
    }

    pub(crate) fn with_writes(mut self, writes: bool) -> Self {
        self.writes = writes;
        self
    }
    pub(crate) fn enabled(&self) -> Vec<RoomId> {
        self.desired.borrow().clone()
    }
    pub(crate) fn can_test(&self, room: RoomId) -> bool {
        self.writes
            && self.desired.borrow().contains(&room)
            && self.active.lock().is_ok_and(|rooms| rooms.contains(&room))
    }
    pub(crate) fn queue_test(
        &self,
        room: RoomId,
        text: Zeroizing<String>,
    ) -> Result<oneshot::Receiver<&'static str>> {
        if !self.can_test(room) {
            return Err("test-room-not-active-or-read-only".into());
        }
        let (result, receiver) = oneshot::channel();
        self.tests
            .try_send(TestSend { room, text, result })
            .map_err(|_| "test-send-unavailable")?;
        Ok(receiver)
    }
    pub(crate) async fn next_test(&self) -> Option<TestSend> {
        self.test_receiver.lock().await.recv().await
    }
    pub(crate) fn toggle(&self, room: RoomId, enabled: bool) -> Result<()> {
        if !self.approved.contains(&room) {
            return Err("room not approved for this run".into());
        }
        self.desired.send_modify(|rooms| {
            if enabled && !rooms.contains(&room) {
                rooms.push(room);
            } else if !enabled {
                rooms.retain(|id| *id != room);
            }
        });
        Ok(())
    }

    pub(crate) fn status(&self) -> serde_json::Value {
        let active = self
            .active
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        serde_json::json!(self
            .approved
            .iter()
            .map(|id| serde_json::json!({
                "id": id.get().to_string(),
                "enabled": self.desired.borrow().contains(id),
                "active": active.contains(id),
                "test_allowed": self.writes && active.contains(id) && self.desired.borrow().contains(id),
            }))
            .collect::<Vec<_>>())
    }

    pub(crate) fn set_active(&self, rooms: Vec<RoomId>) {
        *self
            .active
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = rooms;
    }
}

pub(crate) fn prepare(
    host: &Host<'_>,
    rooms: &[RoomId],
    writes: bool,
    scripts: &crate::web::Folder,
) -> Result<Vec<RunSetup>> {
    let progress = Progress::default();
    let live = &host.config.live;
    let root = host.directory.join(
        live.checkpoint_dir
            .as_ref()
            .ok_or(SetupError::CheckpointConfiguration)?,
    );
    // Resolve the legacy layout before opening any room lock.
    let paths = rooms
        .iter()
        .map(|room| State::scoped_directory(*room, &root))
        .collect::<Result<Vec<_>>>()
        .map_err(|_| SetupError::Checkpoint)?;
    let storage = host
        .config
        .storage
        .enabled
        .then(|| host.directory.join(&host.config.storage.path));
    let mut setups: Vec<RunSetup> = Vec::with_capacity(rooms.len());
    let mut compiled: Option<sculk_script::CompiledScripts> = None;
    for (&room, path) in rooms.iter().zip(paths) {
        let mut state = State::open(
            room,
            &path,
            writes,
            if writes { live.max_writes_per_event } else { 1 },
            if setups.is_empty() {
                storage.as_deref()
            } else {
                None
            },
        )
        .map_err(|_| SetupError::Checkpoint)?;
        if let Some(first) = setups.first() {
            state
                .share_storage(&first.state)
                .map_err(|_| SetupError::Checkpoint)?;
        }
        let setup = RunSetup::from_state(host, room, writes, state, &progress, |counters| {
            if let Some(program) = &compiled {
                return Ok((host.install(program)?, program.clone()));
            }
            let (bot, program) = crate::web::installed_snapshot(host, scripts, counters)?;
            compiled = Some(program.clone());
            Ok((bot, program))
        })?;
        setups.push(setup);
    }
    Ok(setups)
}

pub(crate) async fn run(
    setups: Vec<RunSetup>,
    authorized: &Authorized,
    slot: &mut Option<Session>,
    control: RunControl<'_>,
    rooms: Rooms,
    test_dir: &crate::web::Folder,
) -> Result<()> {
    let mut group = Group {
        runners: Vec::with_capacity(setups.len()),
        control,
        rooms,
        generation: 0,
        test_dir: Some(test_dir),
    };
    for setup in setups {
        let room = Room::new(
            setup.room,
            512,
            managed::Budget::default(),
            &setup.state.staged,
        )?;
        let mut runner = Runner::new(
            setup.bot,
            room,
            setup.state,
            group.control.progress,
            group.control.cancel.clone(),
            None,
            setup.interval,
        );
        runner.activity = setup.activity;
        runner.directory = setup.directory;
        runner.health.handlers = setup.handlers;
        runner.health.commands = setup.commands;
        runner.health.scripts = setup.scripts;
        runner.best_effort_live = group.control.best_effort_live;
        runner.observe = group.control.observe.clone();
        observe_invocations(&mut runner.bot, &runner.observe);
        group.runners.push(runner);
    }
    loop {
        let session = slot.take().ok_or(RuntimeError::Shutdown)?;
        let shared = Arc::new(session);
        group.generation += 1;
        let result = group.drive(shared.clone()).await;
        group.rooms.set_active(Vec::new());
        for runner in &mut group.runners {
            runner.room.detach_shared();
        }
        let mut session = Arc::try_unwrap(shared).map_err(|_| RuntimeError::Shutdown)?;
        let Some(reason) = session_loss(&session) else {
            group.status("stopped");
            *slot = Some(session);
            return result;
        };
        let (_, final_loss) = close_session(&mut session, group.control.progress).await;
        let reason = final_loss.unwrap_or(reason);
        let retry = authorized.record_loss(&reason)?;
        if result.as_ref().err().is_some_and(recovery_unsafe) {
            return result;
        }
        if !retry {
            return Err(reason.into());
        }
        if group.stopping() {
            return result;
        }
        group.status("reconnecting");
        match authorized
            .recover(group.control.progress, group.control.cancel.clone())
            .await
        {
            Ok(session) => *slot = Some(session),
            Err(connect::Error::Cancelled) => return Ok(()),
            Err(error) => return Err(error.into()),
        }
    }
}

struct Group<'a> {
    runners: Vec<Runner<'a>>,
    control: RunControl<'a>,
    rooms: Rooms,
    generation: u64,
    test_dir: Option<&'a crate::web::Folder>,
}

impl Group<'_> {
    fn stopping(&self) -> bool {
        *self.control.cancel.borrow() || self.control.cancel.has_changed().is_err()
    }

    fn status(&self, status: &'static str) {
        if let Some(observer) = &self.control.observe {
            if let Ok(mut observer) = observer.lock() {
                let reload_result = match status {
                    "scripts-reloaded" | "script-reload-rejected" => Some(status),
                    _ => observer.reload_result,
                };
                *observer = RuntimeStatus {
                    status,
                    generation: self.generation,
                    dispatched: self.runners.iter().map(|room| room.health.dispatched).sum(),
                    history_checked: self.runners.iter().map(|room| room.health.reconciled).sum(),
                    suppressed: self.runners.iter().map(|room| room.health.suppressed).sum(),
                    acknowledged_writes: self.runners.iter().map(|room| room.health.writes).sum(),
                    failed_invocations: self.runners.iter().map(|room| room.health.failures).sum(),
                    uncertain_writes: self.runners.iter().map(|room| room.health.uncertain).sum(),
                    last_invocation_failure: observer.last_invocation_failure.take(),
                    last_outbound_issue: observer.last_outbound_issue,
                    handlers: self.runners.first().map_or(0, |room| room.health.handlers),
                    commands: self.runners.first().map_or(0, |room| room.health.commands),
                    reload_result,
                    scripts: self
                        .runners
                        .first()
                        .map_or_else(Vec::new, |room| room.health.scripts.clone()),
                };
            }
        }
    }

    async fn apply_rooms(
        &mut self,
        desired: &[RoomId],
        active: &mut Vec<RoomId>,
        session: &Arc<Session>,
    ) -> Result<()> {
        active.retain(|id| desired.contains(id));
        self.rooms.set_active(active.clone());
        for runner in &mut self.runners {
            let id = runner.room.room_id();
            if !desired.contains(&id) || active.contains(&id) {
                continue;
            }
            // Every enable is a read-only recovery boundary; disabled messages
            // are never replayed into handlers or outbound effects.
            runner.room.detach_shared();
            runner.room.attach_shared(session.clone())?;
            runner.synchronize().await?;
            runner.directory_refresh = None;
            runner.refresh_directory().await;
            active.push(id);
            self.rooms.set_active(active.clone());
        }
        Ok(())
    }

    async fn reconcile_all(&mut self, active: &[RoomId]) -> Result<()> {
        for runner in &mut self.runners {
            if active.contains(&runner.room.room_id()) {
                runner.room.tracker_mut().suspect_gap();
                if let Some(directory) = &runner.directory {
                    directory.invalidate_members(runner.room.room_id());
                }
                runner.synchronize().await?;
            }
        }
        Ok(())
    }

    async fn drive(&mut self, session: Arc<Session>) -> Result<()> {
        let mut events = session.message_events().map_err(managed::Error::from)?;
        let mut selection = self.rooms.desired.subscribe();
        let mut active = Vec::new();
        for runner in &mut self.runners {
            // Keep an attached handle for account heartbeat even when all rooms
            // are disabled. Each enabled room is verified by apply_rooms.
            runner.room.attach_shared(session.clone())?;
        }
        let desired = selection.borrow_and_update().clone();
        self.apply_rooms(&desired, &mut active, &session).await?;
        let interval = self.runners.first().and_then(|runner| runner.interval);
        let adapter = if let Some(interval) = interval {
            let scope = self
                .rooms
                .approved
                .iter()
                .map(|id| (*id, interval))
                .collect::<Vec<_>>();
            Some(Arc::new(SessionOutbound::new_scoped(
                session.text_sender()?,
                &scope,
                interval,
            )?))
        } else {
            None
        };
        self.status("ready");
        for runner in &mut self.runners {
            if active.contains(&runner.room.room_id()) {
                runner
                    .notify(Event::Connection(Connection::State {
                        generation: self.generation,
                        state: SessionState::Authenticated,
                    }))
                    .await?;
            }
        }
        loop {
            self.control.progress.stage.set(Stage::MessageReception);
            let mut cancel = self.control.cancel.clone();
            let event = tokio::select! { biased;
                _ = wait_cancel(&mut cancel) => return Ok(()),
                changed = selection.changed() => {
                    if changed.is_err() { return Ok(()); }
                    let desired = selection.borrow_and_update().clone();
                    self.apply_rooms(&desired, &mut active, &session).await?;
                    self.status("ready");
                    continue;
                },
                request = self.rooms.next_test() => {
                    if let Some(request) = request {
                        let outcome = if self.rooms.can_test(request.room) {
                            if let (Some(dir), Some(adapter)) = (self.test_dir, adapter.as_ref()) {
                                crate::web::send_runtime_test(dir, adapter, request.room, &request.text, self.control.cancel.clone(), self.control.progress).await
                            } else { "not-submitted" }
                        } else { "not-submitted" };
                        let _ = request.result.send(outcome);
                    }
                    continue;
                },
                _ = hangup(&mut self.control.reload) => {
                    self.reload().await;
                    continue;
                },
                item = events.recv(self.control.cancel.clone()) => item,
            };
            match event {
                Ok(Incoming::Message(message)) => {
                    if !active.contains(&message.room) {
                        continue;
                    }
                    let Some(runner) = self
                        .runners
                        .iter_mut()
                        .find(|runner| runner.room.room_id() == message.room)
                    else {
                        continue;
                    };
                    runner.refresh_directory().await;
                    let mut observed = runner.room.tracker().observe(&message)?;
                    if !runner.best_effort_live
                        && observed == Observation::New
                        && (runner.room.tracker().gap() != Gap::None
                            || message.previous_id() != Some(runner.room.cursor().get()))
                    {
                        runner.room.tracker_mut().suspect_gap();
                        runner.synchronize().await?;
                        observed = runner.room.tracker().observe(&message)?;
                        if observed == Observation::New
                            && message.previous_id() != Some(runner.room.cursor().get())
                        {
                            return Err(RuntimeError::Continuity.into());
                        }
                    }
                    if observed != Observation::New {
                        runner.health.suppressed = runner.health.suppressed.saturating_add(1);
                    } else if runner.echoes.contains(&message.id)
                        || message.id.get() <= runner.state.attempted.get()
                    {
                        runner.acknowledge(&message, false).await?;
                        runner.health.suppressed = runner.health.suppressed.saturating_add(1);
                    } else {
                        runner.dispatch(&message, adapter.clone()).await?;
                    }
                    self.status("healthy");
                }
                Ok(Incoming::Malformed(_)) => {
                    for runner in &mut self.runners {
                        runner.previous_message = None;
                    }
                    if self.control.best_effort_live {
                        self.status("malformed-message-skipped");
                    } else {
                        self.status("lagged");
                        self.reconcile_all(&active).await?;
                    }
                }
                Err(ReceiveError::Lagged(count)) => {
                    for runner in &mut self.runners {
                        runner.previous_message = None;
                    }
                    self.status("lagged");
                    for runner in &mut self.runners {
                        if active.contains(&runner.room.room_id()) {
                            runner.notify(Event::Lagged(count)).await?;
                        }
                    }
                    if !self.control.best_effort_live {
                        self.reconcile_all(&active).await?;
                    }
                }
                Ok(event) => {
                    if let Some(notice) = Notice::parse(&event) {
                        let room = notice.room();
                        if active.contains(&room) {
                            if let Some(runner) = self
                                .runners
                                .iter_mut()
                                .find(|runner| runner.room.room_id() == room)
                            {
                                runner.observe_notice(notice).await?;
                            }
                        }
                    }
                }
                Err(ReceiveError::Cancelled) => return Ok(()),
                Err(error @ ReceiveError::Expired) => return Err(error.into()),
                Err(error) => return Err(managed::Error::from(error).into()),
            }
        }
    }

    async fn reload(&mut self) {
        let Some(reload) = &self.control.reload else {
            return;
        };
        let Some(scripts) = reload.scripts.clone() else {
            return;
        };
        let config = reload.config.clone();
        let directory = reload.directory.clone();
        let counters = self.runners[0].state.counters.clone();
        let count = self.runners.len();
        let replacement = tokio::task::spawn_blocking(move || -> Result<_> {
            let host = Host {
                config,
                directory: &directory,
            };
            let (bot, program) = crate::web::installed_snapshot(&host, &scripts, counters)?;
            let mut bots = vec![bot];
            for _ in 1..count {
                bots.push(host.install(&program)?);
            }
            let handlers = program.handlers().len();
            let commands = program.commands().count();
            Ok((bots, handlers, commands, script_names(&program)))
        })
        .await;
        if let Ok(Ok((bots, handlers, commands, scripts))) = replacement {
            for (runner, mut bot) in self.runners.iter_mut().zip(bots) {
                if let Some(activity) = &runner.activity {
                    bot.activity(activity.clone());
                }
                if let Some(directory) = &runner.directory {
                    bot.directory(directory.clone());
                }
                observe_invocations(&mut bot, &runner.observe);
                runner.bot = bot;
                runner.health.handlers = handlers;
                runner.health.commands = commands;
                runner.health.scripts = scripts.clone();
            }
            self.status("scripts-reloaded");
        } else {
            self.status("script-reload-rejected");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::live::tests::{connect_pair, program, receive, wait_boundary};
    use bson::doc;
    use futures_util::{SinkExt, StreamExt};
    use sculk_protocol::{Command, Packet};

    #[tokio::test]
    async fn shared_session_routes_two_rooms_and_toggles_without_relogin() {
        let root = tempfile::tempdir().unwrap();
        let private = crate::web::Folder::open(root.path()).unwrap();
        let first = RoomId::new(9_007_199_254_740_993).unwrap();
        let second = RoomId::new(9_007_199_254_740_994).unwrap();
        let paths = [root.path().join("first"), root.path().join("second")];
        let progress = Progress::default();
        let (stop, cancel) = watch::channel(false);
        let (session, mut peer) = connect_pair(cancel.clone(), Duration::from_secs(30)).await;
        let rooms = Rooms::new(vec![first, second]).unwrap().with_writes(true);
        let mut group = Group {
            runners: Vec::new(),
            control: RunControl {
                progress: &progress,
                cancel: cancel.clone(),
                trigger: None,
                reload: None,
                observe: None,
                best_effort_live: false,
            },
            rooms: rooms.clone(),
            generation: 1,
            test_dir: Some(&private),
        };
        for (room, path) in [first, second].into_iter().zip(&paths) {
            let state = State::open(room, path, true, 1, None).unwrap();
            let tracker = Room::new(room, 32, managed::Budget::default(), &state.staged).unwrap();
            group.runners.push(Runner::new(
                program(1000),
                tracker,
                state,
                &progress,
                cancel.clone(),
                None,
                Some(Duration::from_millis(1)),
            ));
        }
        let shared = Arc::new(session);
        let packet = |id, name, body: bson::Document| {
            Packet::from_document(id, Command::new(name).unwrap(), &body).unwrap()
        };
        let (result, ()) = tokio::join!(group.drive(shared.clone()), async {
            for room in [first, second] {
                let query = receive(&mut peer, "CHATINFO").await;
                assert_eq!(query.document().unwrap(), doc! {"chatId":room.get()});
                peer.send(packet(
                    query.id,
                    "CHATINFO",
                    doc! {
                        "chatInfo":{"chatId":room.get(),"lastLogId":0_i64}
                    },
                ))
                .await
                .unwrap();
            }
            for (room, path) in [first, second].into_iter().zip(&paths) {
                peer.send(packet(0, "MSG", doc! {
                    "chatId":room.get(),
                    "chatLog":{"chatId":room.get(),"logId":1_i64,"prevId":0_i64,"authorId":2_i64,"type":1_i32,"sendAt":10_i64,"message":"!ping"}
                })).await.unwrap();
                let write = receive(&mut peer, "WRITE").await;
                assert_eq!(
                    write.document().unwrap().get_i64("chatId").unwrap(),
                    room.get()
                );
                peer.send(packet(
                    write.id,
                    "WRITE",
                    doc! {"chatId":room.get(),"logId":2_i64,"sendAt":11_i64},
                ))
                .await
                .unwrap();
                wait_boundary(path, 1).await;
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            let receipt = rooms
                .queue_test(second, Zeroizing::new("test message".into()))
                .unwrap();
            let write = receive(&mut peer, "WRITE").await;
            assert_eq!(
                write.document().unwrap().get_i64("chatId").unwrap(),
                second.get()
            );
            assert_eq!(
                write.document().unwrap().get_str("msg").unwrap(),
                "test message"
            );
            peer.send(packet(
                write.id,
                "WRITE",
                doc! {"chatId":second.get(),"logId":3_i64,"sendAt":11_i64},
            ))
            .await
            .unwrap();
            assert_eq!(receipt.await.unwrap(), "acknowledged");
            rooms.toggle(second, false).unwrap();
            tokio::time::timeout(Duration::from_secs(2), async {
                while rooms.status()[1]["active"] != false {
                    tokio::task::yield_now().await;
                }
            })
            .await
            .unwrap();
            // An unapproved/disabled message cannot enter the second handler.
            peer.send(packet(0, "MSG", doc! {
                "chatId":second.get(),
                "chatLog":{"chatId":second.get(),"logId":2_i64,"prevId":1_i64,"authorId":2_i64,"type":1_i32,"sendAt":12_i64,"message":"!ping"}
            })).await.unwrap();
            rooms.toggle(second, true).unwrap();
            let query = receive(&mut peer, "CHATINFO").await;
            assert_eq!(query.document().unwrap(), doc! {"chatId":second.get()});
            peer.send(packet(
                query.id,
                "CHATINFO",
                doc! {
                    "chatInfo":{"chatId":second.get(),"lastLogId":2_i64}
                },
            ))
            .await
            .unwrap();
            let sync = receive(&mut peer, "SYNCMSG").await;
            assert_eq!(
                sync.document().unwrap().get_i64("chatId").unwrap(),
                second.get()
            );
            peer.send(packet(sync.id, "SYNCMSG", doc! {
                "isOK":true,"chatLogs":[{"chatId":second.get(),"logId":2_i64,"prevId":1_i64,"authorId":2_i64,"type":1_i32,"sendAt":12_i64,"message":"!ping"}]
            })).await.unwrap();
            wait_boundary(&paths[1], 2).await;
            stop.send_replace(true);
        });
        result.unwrap();
        assert_eq!(group.runners[0].health.writes, 1);
        assert_eq!(group.runners[1].health.writes, 1);
        assert_eq!(group.runners[1].health.reconciled, 1);
        for runner in &mut group.runners {
            runner.room.detach_shared();
        }
        // Stopping the last room returns the same socket to the account owner.
        let session = Arc::try_unwrap(shared)
            .ok()
            .expect("room handles were detached");
        assert_eq!(session.state(), TransportSessionState::Authenticated);
        let (_alive, read_cancel) = watch::channel(false);
        let (result, ()) = tokio::join!(session.room_watermark(first, read_cancel), async {
            let request = receive(&mut peer, "CHATINFO").await;
            peer.send(packet(
                request.id,
                "CHATINFO",
                doc! {
                    "chatInfo":{"chatId":first.get(),"lastLogId":1_i64}
                },
            ))
            .await
            .unwrap();
        });
        assert_eq!(result.unwrap().map(MessageId::get), Some(1));
        drop(group);
        let (restart_stop, restart_cancel) = watch::channel(false);
        let restarted_rooms = Rooms::new(vec![first]).unwrap();
        let state = State::open(first, &paths[0], false, 1, None).unwrap();
        let tracker = Room::new(first, 32, managed::Budget::default(), &state.staged).unwrap();
        let mut restarted = Group {
            runners: vec![Runner::new(
                program(1000),
                tracker,
                state,
                &progress,
                restart_cancel.clone(),
                None,
                None,
            )],
            control: RunControl {
                progress: &progress,
                cancel: restart_cancel,
                trigger: None,
                reload: None,
                observe: None,
                best_effort_live: false,
            },
            rooms: restarted_rooms.clone(),
            generation: 1,
            test_dir: Some(&private),
        };
        let shared = Arc::new(session);
        let (restarted_result, ()) = tokio::time::timeout(Duration::from_secs(4), async {
            tokio::join!(restarted.drive(shared.clone()), async {
                // These are room operations on the original TLS stream, with
                // one LOGINLIST performed in connect_pair for both runtimes.
                let query = receive(&mut peer, "CHATINFO").await;
                assert_eq!(query.document().unwrap(), doc! {"chatId":first.get()});
                peer.send(packet(
                    query.id,
                    "CHATINFO",
                    doc! {"chatInfo":{"chatId":first.get(),"lastLogId":1_i64}},
                ))
                .await
                .unwrap();
                while restarted_rooms.status()[0]["active"] != true {
                    tokio::task::yield_now().await;
                }
                restart_stop.send_replace(true);
            })
        })
        .await
        .unwrap();
        restarted_result.unwrap();
        for runner in &mut restarted.runners {
            runner.room.detach_shared();
        }
        let mut session = Arc::try_unwrap(shared)
            .ok()
            .expect("same account connection");
        assert_eq!(session.state(), TransportSessionState::Authenticated);
        session.disconnect_checked().await.unwrap();
        assert!(peer.next().await.is_none());
    }
}
