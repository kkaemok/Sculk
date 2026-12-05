use crate::tls_support;

use super::*;
use bson::doc;
use futures_util::{SinkExt, StreamExt};
use sculk_bot::{EventKind, OutboundError, RoomId};
use sculk_client::{
    checkpoint::FileStore,
    session::{parse_loginlist_reply, AccessToken},
    synchronization::CheckpointStore,
};
use sculk_protocol::{Command as WireCommand, LocoCodec, Packet};
use sculk_script::{Compiler, Limits, Source};
use tokio::{
    io::{AsyncRead, AsyncWrite, DuplexStream},
    sync::{oneshot, Notify},
};
use tokio_rustls::server::TlsStream;
use tokio_util::codec::Framed;

const ROOM: i64 = 9_007_199_254_740_993;
type Peer = Framed<TlsStream<DuplexStream>, LocoCodec>;

fn packet(id: u32, method: &str, body: bson::Document) -> Packet {
    Packet::from_document(id, WireCommand::new(method).unwrap(), &body).unwrap()
}

pub(super) async fn connect_pair(
    cancel: watch::Receiver<bool>,
    lease: Duration,
) -> (Session, Peer) {
    connect_pair_with_heartbeat(cancel, lease, None).await
}

async fn connect_pair_with_heartbeat(
    cancel: watch::Receiver<bool>,
    lease: Duration,
    interval: Option<Duration>,
) -> (Session, Peer) {
    let (settings, acceptor) = tls_support::tls_pair();
    let (left, right) = tokio::io::duplex(8192);
    let (guest, server) = tokio::join!(
        Session::establish(
            left,
            "localhost",
            &settings,
            Duration::from_secs(2),
            sculk_client::Config {
                request_timeout: Duration::from_millis(250),
                ..Default::default()
            },
            cancel.clone()
        ),
        acceptor.accept(right),
    );
    let mut guest = guest.unwrap();
    if let Some(interval) = interval {
        guest.set_heartbeat(interval).unwrap();
    }
    let mut peer = Framed::new(server.unwrap(), LocoCodec::default());
    let (authorized, ()) = tokio::join!(
        guest.authenticate_with(
            AccessToken::new("local-fixture".into(), 42, Instant::now() + lease).unwrap(),
            Duration::from_secs(2),
            cancel,
            |client, _| async move {
                let reply = client.request(packet(0, "LOGINLIST", doc! {})).await?;
                parse_loginlist_reply(&reply, 42, lease)
            }
        ),
        async {
            let login = receive(&mut peer, "LOGINLIST").await;
            peer.send(packet(login.id, "LOGINLIST", doc! {"userId":42_i64}))
                .await
                .unwrap();
        },
    );
    authorized.unwrap();
    (guest, peer)
}

pub(super) async fn receive<T: AsyncRead + AsyncWrite + Unpin>(
    peer: &mut Framed<T, LocoCodec>,
    method: &str,
) -> Packet {
    let request = peer.next().await.unwrap().unwrap();
    assert_eq!(request.command.as_str(), method);
    request
}

async fn watermark<T: AsyncRead + AsyncWrite + Unpin>(
    peer: &mut Framed<T, LocoCodec>,
    current: i64,
) {
    let query = receive(peer, "CHATINFO").await;
    assert_eq!(query.document().unwrap(), doc! {"chatId": ROOM});
    peer.send(packet(
        query.id,
        "CHATINFO",
        doc! {
            "chatInfo": {"chatId": ROOM, "lastLogId": current}
        },
    ))
    .await
    .unwrap();
}

fn log(id: i64, predecessor: i64) -> bson::Document {
    doc! {"chatId":ROOM,"logId":id,"prevId":predecessor,"authorId":2_i64,"type":1_i32,"sendAt":10_i64,"message":"!ping"}
}

async fn push<T: AsyncRead + AsyncWrite + Unpin>(
    peer: &mut Framed<T, LocoCodec>,
    id: i64,
    predecessor: i64,
) {
    peer.send(packet(
        0,
        "MSG",
        doc! {"chatId":ROOM,"chatLog":log(id, predecessor)},
    ))
    .await
    .unwrap();
}

async fn history(peer: &mut Peer, from: i64, through: i64) {
    let query = receive(peer, "SYNCMSG").await;
    assert_eq!(
        query.document().unwrap(),
        doc! {"chatId":ROOM,"cur":from,"cnt":i32::from(PAGE_SIZE),"max":through}
    );
    peer.send(packet(
        query.id,
        "SYNCMSG",
        doc! {
            "isOK":true,"chatLogs":[log(through, from)]
        },
    ))
    .await
    .unwrap();
}

pub(super) async fn wait_boundary(path: &Path, id: i64) {
    let path = path.join("checkpoint");
    tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            if std::fs::read_to_string(&path).ok().is_some_and(|text| {
                text.lines()
                    .nth(2)
                    .and_then(|value| value.parse::<i64>().ok())
                    == Some(id)
            }) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
}

pub(super) fn program(milliseconds: u64) -> Bot {
    Compiler::new(Limits {
        handler_time: Duration::from_millis(milliseconds),
        ..Limits::default()
    })
    .compile(&[Source {
        filename: "live.sc",
        text: "command ping:\n    trigger:\n        reply \"Pong!\"\n",
    }])
    .unwrap()
    .install(Bot::new(Default::default()).unwrap())
    .unwrap()
}

#[tokio::test]
async fn live_reload_replaces_valid_program_and_rolls_back_invalid_changes() {
    let (_stop, cancel) = watch::channel(false);
    let root = tempfile::tempdir().unwrap();
    let scripts = root.path().join("scripts");
    std::fs::create_dir(&scripts).unwrap();
    let script = scripts.join("reload.sc");
    let id = RoomId::new(ROOM).unwrap();
    let state = State::probe(id);
    let room = Room::new(id, 32, managed::Budget::default(), &state.staged).unwrap();
    let progress = Progress::default();
    let mut runner = Runner::new(program(1000), room, state, &progress, cancel, None, None);
    let event = |text| {
        Event::Message(Message::from_packet(packet(0, "MSG", doc! {
        "chatId":ROOM,"chatLog":{"logId":9_i64,"authorId":10_i64,"type":1,"sendAt":1_i64,"message":text}
    })).unwrap())
    };
    assert_eq!(
        runner
            .dispatch_event(event("!ping"))
            .await
            .unwrap()
            .commands,
        1
    );
    std::fs::write(&script, "command fresh:\n    trigger:\n        stop\n").unwrap();
    runner
        .reload_scripts(crate::config::Configuration::default(), root.path().into())
        .await;
    assert_eq!(
        runner
            .dispatch_event(event("!fresh"))
            .await
            .unwrap()
            .commands,
        1
    );
    std::fs::write(&script, "command BROKEN").unwrap();
    runner
        .reload_scripts(crate::config::Configuration::default(), root.path().into())
        .await;
    assert_eq!(
        runner
            .dispatch_event(event("!fresh"))
            .await
            .unwrap()
            .commands,
        1
    );
    assert_eq!(
        runner
            .dispatch_event(event("!ping"))
            .await
            .unwrap()
            .commands,
        0
    );
    assert_eq!(runner.room.generation(), 0);
}

#[tokio::test]
async fn one_session_routes_only_authorized_rooms_and_shares_outbound_limits() {
    use sculk_bot::{EventSource, Outbound, SessionSource};
    let (_stop, cancel) = watch::channel(false);
    let (session, mut peer) = connect_pair(cancel.clone(), Duration::from_secs(20)).await;
    let rooms = [RoomId::new(ROOM).unwrap(), RoomId::new(ROOM + 1).unwrap()];
    let (source, ()) = tokio::join!(
        SessionSource::select_rooms(session, &rooms, cancel.clone()),
        async {
            for room in rooms {
                let request = receive(&mut peer, "CHATINFO").await;
                assert_eq!(
                    request.document().unwrap().get_i64("chatId").unwrap(),
                    room.get()
                );
                peer.send(packet(
                    request.id,
                    "CHATINFO",
                    doc! {"chatInfo":{"chatId":room.get()}},
                ))
                .await
                .unwrap();
            }
        }
    );
    let mut source = source.unwrap();
    let gateway = source
        .scoped_outbound(
            &rooms.map(|room| (room, Duration::from_secs(60))),
            Duration::from_secs(60),
        )
        .unwrap();
    assert!(matches!(
        source.recv(cancel.clone()).await.unwrap(),
        Some(Event::Connection(_))
    ));
    for (room, log) in [(ROOM, 1_i64), (ROOM + 2, 2), (ROOM + 1, 3), (ROOM, 4)] {
        peer.send(packet(0, "MSG", doc! {
            "chatId":room, "chatLog":{"logId":log,"authorId":42_i64,"type":1,"message":"test","sendAt":1_i64}
        })).await.unwrap();
    }
    for (room, id) in [(ROOM, 1_i64), (ROOM + 1, 3), (ROOM, 4)] {
        let Event::Message(message) = source.recv(cancel.clone()).await.unwrap().unwrap() else {
            panic!("message expected")
        };
        assert_eq!((message.room.get(), message.id.get()), (room, id));
    }
    let (receipt, ()) = tokio::join!(gateway.send(rooms[0], "ok", cancel.clone()), async {
        let write = receive(&mut peer, "WRITE").await;
        peer.send(packet(
            write.id,
            "WRITE",
            doc! {"chatId":ROOM,"logId":5_i64,"sendAt":1_i64},
        ))
        .await
        .unwrap();
    });
    assert!(matches!(
        receipt,
        Ok(sculk_bot::OutboundReceipt::ServerAcknowledged(_))
    ));
    assert_eq!(
        gateway.send(rooms[1], "limited", cancel).await.unwrap_err(),
        OutboundError::NotSent
    );
    source.shutdown().await.unwrap();
}

#[tokio::test]
async fn recovers_via_the_real_runner_reconciles_history_and_suppresses_duplicates_and_echoes() {
    let (stop, cancel) = watch::channel(false);
    let (first, mut lost) = connect_pair(cancel.clone(), Duration::from_secs(20)).await;
    let (peer_tx, peer_rx) = oneshot::channel();
    let mut peer_tx = Some(peer_tx);
    let connector_cancel = cancel.clone();
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("state");
    let id = RoomId::new(ROOM).unwrap();
    let state = State::open(id, &path, true, 1, None).unwrap();
    let room = Room::new(id, 32, managed::Budget::default(), &state.staged).unwrap();
    let p = Progress::default();
    let ready = Arc::new(Notify::new());
    let notify = ready.clone();
    let mut bot = program(1000);
    bot.on(EventKind::Connection, move |ctx| {
        let notify = notify.clone();
        async move {
            if matches!(ctx.event(), Event::Connection(Connection::State { .. })) {
                notify.notify_one();
            }
            Ok(())
        }
    })
    .unwrap();
    let mut initial = Some(first);
    let runner = Runner::new(
        bot,
        room,
        state,
        &p,
        cancel,
        None,
        Some(Duration::from_secs(1)),
    );
    let (result, ()) = tokio::time::timeout(Duration::from_secs(6), async {
        tokio::join!(
            runner.run(|| {
                let first = initial.take();
                let sender = if first.is_none() {
                    peer_tx.take()
                } else {
                    None
                };
                let cancel = connector_cancel.clone();
                async move {
                    if let Some(session) = first {
                        return Ok(session);
                    }
                    let (session, peer) = connect_pair(cancel, Duration::from_secs(20)).await;
                    sender.expect("exactly one reconnect").send(peer).unwrap();
                    Ok(session)
                }
            }),
            async {
                watermark(&mut lost, 0).await;
                ready.notified().await;
                wait_boundary(&path, 0).await;
                drop(lost);
                let mut peer = peer_rx.await.unwrap();
                watermark(&mut peer, 101).await;
                history(&mut peer, 0, 101).await;
                push(&mut peer, 101, 0).await;
                push(&mut peer, 102, 101).await;
                let write = receive(&mut peer, "WRITE").await;
                assert_eq!(
                    write.document().unwrap(),
                    doc! {
                        "chatId":ROOM,"msg":"Pong!","type":1_i32,"noSeen":false
                    }
                );
                peer.send(packet(
                    write.id,
                    "WRITE",
                    doc! {
                        "chatId":ROOM,"logId":103_i64,"sendAt":10_i64
                    },
                ))
                .await
                .unwrap();
                push(&mut peer, 103, 102).await;
                wait_boundary(&path, 103).await;
                stop.send_replace(true);
                assert!(peer.next().await.is_none());
            }
        )
    })
    .await
    .unwrap();
    result.unwrap();
    assert!(initial.is_none() && peer_tx.is_none());
    let restored = FileStore::open(&path, id).unwrap();
    assert_eq!(restored.load(id).unwrap().get(), 103);
    assert!(p.milestones().write_acknowledged && p.milestones().shutdown);
}

#[tokio::test]
async fn uncertain_write_does_not_replay_and_independent_events_continue() {
    for disconnect in [true, false] {
        let (stop, cancel) = watch::channel(false);
        let (session, mut first_peer) = connect_pair(cancel.clone(), Duration::from_secs(15)).await;
        let mut first = Some(session);
        let mut reconnect = if disconnect {
            let (session, peer) = connect_pair(cancel.clone(), Duration::from_secs(15)).await;
            Some((Some(session), peer))
        } else {
            None
        };
        let second = reconnect.as_mut().and_then(|(session, _)| session.take());
        let mut connections = [first.take(), second].into_iter().flatten();
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("state");
        let id = RoomId::new(ROOM).unwrap();
        let state = State::open(id, &path, true, 1, None).unwrap();
        let room = Room::new(id, 32, managed::Budget::default(), &state.staged).unwrap();
        let progress = Progress::default();
        let observer = Arc::new(Mutex::new(RuntimeStatus::default()));
        let mut runner = Runner::new(
            program(120),
            room,
            state,
            &progress,
            cancel,
            None,
            Some(Duration::from_millis(20)),
        );
        runner.observe = Some(observer.clone());
        let (result, ()) = tokio::time::timeout(Duration::from_secs(4), async {
            tokio::join!(
                runner
                    .run(|| std::future::ready(Ok(connections.next().expect("bounded recovery")))),
                async {
                    watermark(&mut first_peer, 200).await;
                    push(&mut first_peer, 201, 200).await;
                    receive(&mut first_peer, "WRITE").await;
                    let mut peer = if let Some((_, mut second_peer)) = reconnect {
                        drop(first_peer);
                        watermark(&mut second_peer, 201).await;
                        second_peer
                    } else {
                        first_peer
                    };
                    wait_boundary(&path, 201).await;
                    push(&mut peer, 201, 200).await;
                    push(&mut peer, 202, 201).await;
                    let write = receive(&mut peer, "WRITE").await;
                    peer.send(packet(write.id, "WRITE", doc! {"logId":203_i64}))
                        .await
                        .unwrap();
                    wait_boundary(&path, 202).await;
                    stop.send_replace(true);
                    assert!(peer.next().await.is_none());
                }
            )
        })
        .await
        .unwrap();
        result.unwrap();
        assert!(connections.next().is_none());
        let state = State::open(id, &path, true, 1, None).unwrap();
        assert_eq!(state.committed.get(), 202);
        assert_eq!(state.attempted.get(), 202);
        drop(state);
        let uncertain_path = path.join("write-attempts/uncertain");
        assert_eq!(
            FileStore::open(&uncertain_path, id)
                .unwrap()
                .load(id)
                .unwrap()
                .get(),
            201
        );
        let status = observer.lock().unwrap();
        assert_eq!(status.uncertain_writes, 1);
        assert_eq!(status.acknowledged_writes, 1);
        assert_eq!(
            status.last_outbound_issue.unwrap().reason,
            if disconnect {
                "transport-disconnected"
            } else {
                "unresolved-at-handler-end"
            }
        );
    }
}

#[tokio::test]
async fn failed_handler_and_member_command_leave_the_next_command_live() {
    let (stop, cancel) = watch::channel(false);
    let (session, mut peer) = connect_pair(cancel.clone(), Duration::from_secs(15)).await;
    let mut session = Some(session);
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("state");
    let id = RoomId::new(ROOM).unwrap();
    let state = State::open(id, &path, true, 1, None).unwrap();
    let room = Room::new(id, 32, managed::Budget::default(), &state.staged).unwrap();
    let program = Compiler::new(Limits { handler_time: Duration::from_millis(75), ..Limits::default() })
        .compile(&[
            Source { filename: "broken.sc", text: "on message:\n    if message starts with \"/정보\":\n        wait 500 milliseconds\n\ncommand /정보 <대상: room-member>:\n    trigger:\n        reply \"%name of arg-1%\"\n" },
            Source { filename: "healthy.sculk", text: "command ping:\n    trigger:\n        reply \"Pong!\"\n" },
        ]).unwrap();
    let progress = Progress::default();
    let observer = Arc::new(Mutex::new(RuntimeStatus::default()));
    let mut runner = Runner::new(
        program
            .install(Bot::new(Default::default()).unwrap())
            .unwrap(),
        room,
        state,
        &progress,
        cancel,
        None,
        Some(Duration::from_millis(20)),
    );
    runner.observe = Some(observer.clone());
    observe_invocations(&mut runner.bot, &runner.observe);
    let (result, ()) = tokio::time::timeout(Duration::from_secs(4), async {
        tokio::join!(
            runner.run(|| std::future::ready(Ok(session.take().expect("single connection")))),
            async {
                watermark(&mut peer, 0).await;
                let mut command = log(1, 0);
                command.insert("message", "/정보 깨목 • kkaemok");
                peer.send(packet(0, "MSG", doc! {"chatId":ROOM,"chatLog":command}))
                    .await
                    .unwrap();
                wait_boundary(&path, 1).await;
                // The dashboard updates after the durable checkpoint is written.
                while observer.lock().unwrap().dispatched == 0 {
                    tokio::time::sleep(Duration::from_millis(1)).await;
                }
                {
                    let report = observer.lock().unwrap();
                    let failure = report.last_invocation_failure.as_ref().unwrap();
                    assert_eq!(
                        (&*failure.filename, &*failure.handler),
                        ("broken.sc", "정보")
                    );
                    assert!(failure.reason.contains("Unavailable"));
                    assert!(failure.line > 0 && failure.column > 0);
                    assert_eq!(failure.deadline_ms, 75);
                    assert_eq!(report.failed_invocations, 2);
                }
                push(&mut peer, 2, 1).await;
                let write = receive(&mut peer, "WRITE").await;
                assert_eq!(write.document().unwrap().get_str("msg"), Ok("Pong!"));
                peer.send(packet(write.id, "WRITE", doc! {"logId":3_i64}))
                    .await
                    .unwrap();
                wait_boundary(&path, 2).await;
                stop.send_replace(true);
                assert!(peer.next().await.is_none());
            }
        )
    })
    .await
    .unwrap();
    result.unwrap();
    assert_eq!(observer.lock().unwrap().acknowledged_writes, 1);
}

#[tokio::test]
async fn native_delete_uses_own_acknowledged_message_and_notices_do_not_replay() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let (stop, cancel) = watch::channel(false);
    let (session, mut peer) = connect_pair(cancel.clone(), Duration::from_secs(15)).await;
    let mut session = Some(session);
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("state");
    let id = RoomId::new(ROOM).unwrap();
    let state = State::open(id, &path, true, 1, None).unwrap();
    let room = Room::new(id, 32, managed::Budget::default(), &state.staged).unwrap();
    let program = Compiler::default().compile(&[Source {filename: "moderation.sc", text:
        "command ping:\n    trigger:\n        reply \"Pong!\"\ncommand 삭제:\n    trigger:\n        delete last sent message\n" }]).unwrap();
    let mut bot = Bot::new(Default::default()).unwrap();
    bot.permission(
        sculk_bot::PermissionId::new("moderation.delete-own").unwrap(),
        true,
    )
    .unwrap();
    let notices = Arc::new(AtomicUsize::new(0));
    let observed = notices.clone();
    bot.on(EventKind::MessageDelete, move |_| {
        observed.fetch_add(1, Ordering::Relaxed);
        async { Ok(()) }
    })
    .unwrap();
    let progress = Progress::default();
    let runner = Runner::new(
        program.install(bot).unwrap(),
        room,
        state,
        &progress,
        cancel,
        None,
        Some(Duration::from_millis(1)),
    );
    let (result, ()) = tokio::time::timeout(Duration::from_secs(4), async {
        tokio::join!(
            runner.run(|| std::future::ready(Ok(session.take().expect("single connection")))),
            async {
                watermark(&mut peer, 0).await;
                push(&mut peer, 1, 0).await;
                let write = receive(&mut peer, "WRITE").await;
                peer.send(packet(write.id, "WRITE", doc! {"logId":33_i64}))
                    .await
                    .unwrap();
                wait_boundary(&path, 1).await;
                let mut command = log(2, 1);
                command.insert("message", "!삭제");
                peer.send(packet(0, "MSG", doc! {"chatId":ROOM,"chatLog":command}))
                    .await
                    .unwrap();
                let delete = receive(&mut peer, "DELETEMSG").await;
                assert_eq!(
                    delete.document().unwrap(),
                    doc! {"chatId":ROOM,"logId":33_i64}
                );
                peer.send(packet(delete.id, "DELETEMSG", doc! {"status":0}))
                    .await
                    .unwrap();
                wait_boundary(&path, 2).await;
                for room in [ROOM + 1, ROOM, ROOM] {
                    peer.send(packet(0, "SYNCDLMSG", doc! {"chatId":room,"logId":33_i64}))
                        .await
                        .unwrap();
                }
                push(&mut peer, 3, 2).await;
                let write = receive(&mut peer, "WRITE").await;
                peer.send(packet(write.id, "WRITE", doc! {"logId":34_i64}))
                    .await
                    .unwrap();
                wait_boundary(&path, 3).await;
                stop.send_replace(true);
            }
        )
    })
    .await
    .unwrap();
    result.unwrap();
    assert_eq!(notices.load(Ordering::Relaxed), 1);
}

#[tokio::test]
async fn credential_expiration_stops_instead_of_running_a_second_login() {
    let (_tx, cancel) = watch::channel(false);
    let (session, mut peer) = connect_pair(cancel.clone(), Duration::from_millis(300)).await;
    let id = RoomId::new(ROOM).unwrap();
    let state = State::probe(id);
    let room = Room::new(id, 32, managed::Budget::default(), &state.staged).unwrap();
    let progress = Progress::default();
    let mut selected = Some(session);
    let runner = Runner::new(program(100), room, state, &progress, cancel, None, None);
    let (result, ()) = tokio::time::timeout(Duration::from_secs(3), async {
        tokio::join!(
            runner.run(|| std::future::ready(Ok(selected
                .take()
                .expect("one attempt before expiry")))),
            async {
                watermark(&mut peer, 0).await;
                let _ = peer.next().await;
            },
        )
    })
    .await
    .unwrap();
    assert!(matches!(
        result.unwrap_err().downcast_ref(),
        Some(RuntimeError::Intervention)
    ));
}

#[tokio::test]
async fn selected_command_runs_after_the_full_tls_connector_and_one_room_subscription() {
    use sculk_client::{
        connect::{BookingSchema, DeviceProfile, Endpoint, Options, Protection},
        dial::DirectTcp,
    };
    use tokio::net::TcpListener;

    let (settings, acceptor) = tls_support::tls_pair();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let endpoint = Endpoint::new("localhost", port).unwrap();
    let route = DirectTcp::new(vec![endpoint.clone()], Duration::from_secs(1)).unwrap();
    let options = Options {
        booking: endpoint,
        booking_schema: BookingSchema::AgentMessenger,
        checkin: Protection::Tls,
        chat: Protection::Tls,
        tls: settings,
        transport: Default::default(),
        stage_timeout: Duration::from_secs(1),
        total_timeout: Duration::from_secs(3),
        session_lease: Duration::from_secs(10),
    };
    let profile = DeviceProfile {
        os: "android".into(),
        app_version: "fixture".into(),
        protocol_version: "1".into(),
        mccmnc: "99999".into(),
        language: "ko".into(),
        country_iso: "KR".into(),
        use_sub: true,
    };
    let (_tx, cancel) = watch::channel(false);
    let room = RoomId::new(ROOM).unwrap();
    let state = State::probe(room);
    let manager = Room::new(room, 32, managed::Budget::default(), &state.staged).unwrap();
    let progress = Progress::default();
    let runner = Runner::new(
        program(1000),
        manager,
        state,
        &progress,
        cancel.clone(),
        Some("!ping"),
        Some(Duration::from_secs(1)),
    );
    let (result, ()) = tokio::time::timeout(Duration::from_secs(5), async {
        tokio::join!(
            runner.run(|| async {
                let token = AccessToken::new(
                    "test-only".into(),
                    42,
                    Instant::now() + Duration::from_secs(10),
                )
                .unwrap();
                options
                    .connect(
                        &profile,
                        token,
                        "local-device",
                        cancel.clone(),
                        |stage, endpoint| {
                            progress.protocol_enter(stage);
                            route.dial(endpoint, cancel.clone())
                        },
                    )
                    .await
                    .inspect(|_| progress.completed(Stage::Loginlist))
            }),
            async {
                for (method, reply) in [
                    (
                        "GETCONF",
                        doc! {"hosts":["localhost"],"wifi":{"ports":[i32::from(port)]}},
                    ),
                    ("CHECKIN", doc! {"host":"localhost","port":i32::from(port)}),
                ] {
                    let (tcp, _) = listener.accept().await.unwrap();
                    let mut peer =
                        Framed::new(acceptor.accept(tcp).await.unwrap(), LocoCodec::default());
                    let request = receive(&mut peer, method).await;
                    peer.send(packet(request.id, method, reply)).await.unwrap();
                }
                let (tcp, _) = listener.accept().await.unwrap();
                let mut peer =
                    Framed::new(acceptor.accept(tcp).await.unwrap(), LocoCodec::default());
                let auth = receive(&mut peer, "LOGINLIST").await;
                peer.send(packet(auth.id, "LOGINLIST", doc! {"userId":42_i64}))
                    .await
                    .unwrap();
                watermark(&mut peer, 42).await;
                let mut nonmatch = log(45, 42);
                nonmatch.insert("message", "!unknown");
                peer.send(packet(0, "MSG", doc! {"chatId": ROOM, "chatLog": nonmatch}))
                    .await
                    .unwrap();
                push(&mut peer, 70, 45).await;
                let write = receive(&mut peer, "WRITE").await;
                assert_eq!(write.document().unwrap().get_str("msg").unwrap(), "Pong!");
                peer.send(packet(
                    write.id,
                    "WRITE",
                    doc! {"chatId":ROOM,"logId":90_i64,"sendAt":10_i64},
                ))
                .await
                .unwrap();
                assert!(peer.next().await.is_none());
            }
        )
    })
    .await
    .unwrap();
    result.unwrap();
    let m = progress.milestones();
    assert!(m.getconf && m.checkin && m.loginlist && m.selected_room && m.synchronized);
    assert!(m.controlled_message && m.bot_command_dispatched && m.write_acknowledged && m.shutdown);
}

#[tokio::test]
async fn cancelling_a_command_probe_cannot_report_success() {
    let (stop, cancel) = watch::channel(false);
    let (session, mut peer) = connect_pair(cancel.clone(), Duration::from_secs(15)).await;
    let id = RoomId::new(ROOM).unwrap();
    let state = State::probe(id);
    let room = Room::new(id, 32, managed::Budget::default(), &state.staged).unwrap();
    let p = Progress::default();
    let mut selected = Some(session);
    let runner = Runner::new(
        program(250),
        room,
        state,
        &p,
        cancel,
        Some("!ping"),
        Some(Duration::from_secs(1)),
    );
    let (result, ()) = tokio::time::timeout(Duration::from_secs(3), async {
        tokio::join!(
            runner.run(|| std::future::ready(Ok(selected.take().unwrap()))),
            async {
                watermark(&mut peer, 42).await;
                while !p.milestones().synchronized {
                    tokio::task::yield_now().await;
                }
                stop.send_replace(true);
                assert!(peer.next().await.is_none());
            },
        )
    })
    .await
    .unwrap();
    assert!(matches!(
        result.unwrap_err().downcast_ref(),
        Some(RuntimeError::ValidationCancelled)
    ));
    assert!(!p.milestones().bot_command_dispatched && !p.milestones().write_acknowledged);
    assert!(p.milestones().shutdown);
}

#[tokio::test]
async fn multiple_writes_have_separate_durable_fences_and_never_replay_an_ambiguous_second_write() {
    for second_ack in [true, false] {
        let (stop, cancel) = watch::channel(false);
        let (session, mut peer) = connect_pair(cancel.clone(), Duration::from_secs(15)).await;
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("state");
        let id = RoomId::new(ROOM).unwrap();
        let state = State::open(id, &path, true, 2, None).unwrap();
        let room = Room::new(id, 32, managed::Budget::default(), &state.staged).unwrap();
        let progress = Progress::default();
        let bot = Compiler::new(Limits {
            handler_time: Duration::from_secs(2),
            ..Limits::default()
        })
        .compile(&[Source {
            filename: "multi.sc",
            text: "command ping:\n    trigger:\n        reply \"첫째\"\n        reply \"둘째\"\n",
        }])
        .unwrap()
        .install(Bot::new(Default::default()).unwrap())
        .unwrap();
        let mut session = Some(session);
        let runner = Runner::new(
            bot,
            room,
            state,
            &progress,
            cancel.clone(),
            None,
            Some(Duration::from_millis(20)),
        );
        let (result, ()) = tokio::time::timeout(Duration::from_secs(4), async {
            tokio::join!(
                runner.run(|| std::future::ready(Ok(session.take().expect("single session")))),
                async {
                    watermark(&mut peer, 10).await;
                    push(&mut peer, 11, 10).await;
                    for (index, expected) in ["첫째", "둘째"].into_iter().enumerate() {
                        let write = receive(&mut peer, "WRITE").await;
                        assert_eq!(write.document().unwrap().get_str("msg").unwrap(), expected);
                        let ordinal = path.join(format!("write-attempts/effect-{}", index + 1));
                        wait_boundary(&ordinal, 11).await;
                        let ack = if index == 1 && !second_ack {
                            doc! {"chatId":ROOM + 1, "logId":21_i64}
                        } else {
                            doc! {"chatId":ROOM,"logId":20 + index as i64,"sendAt":1_i64}
                        };
                        peer.send(packet(write.id, "WRITE", ack)).await.unwrap();
                    }
                    wait_boundary(&path, 11).await;
                    stop.send_replace(true);
                    assert!(peer.next().await.is_none());
                },
            )
        })
        .await
        .unwrap();
        let state = State::open(id, &path, true, 2, None).unwrap();
        assert_eq!(state.attempted.get(), 11);
        assert!(progress.milestones().write_acknowledged);
        result.unwrap();
        assert_eq!(state.committed.get(), 11);
        if second_ack {
            continue;
        }

        stop.send_replace(false);
        let (session, mut peer) = connect_pair(cancel.clone(), Duration::from_secs(15)).await;
        let mut session = Some(session);
        let room = Room::new(id, 32, managed::Budget::default(), &state.staged).unwrap();
        let progress = Progress::default();
        let runner = Runner::new(
            program(500),
            room,
            state,
            &progress,
            cancel,
            None,
            Some(Duration::from_millis(20)),
        );
        let (result, ()) = tokio::time::timeout(Duration::from_secs(4), async {
            tokio::join!(
                runner.run(|| std::future::ready(Ok(session
                    .take()
                    .expect("single recovery session")))),
                async {
                    watermark(&mut peer, 11).await;
                    push(&mut peer, 11, 10).await;
                    while !progress.milestones().synchronized {
                        tokio::task::yield_now().await;
                    }
                    assert!(tokio::time::timeout(Duration::from_millis(50), peer.next())
                        .await
                        .is_err());
                    stop.send_replace(true);
                    assert!(peer.next().await.is_none());
                },
            )
        })
        .await
        .unwrap();
        result.unwrap();
        assert!(!progress.milestones().write_acknowledged);
    }
}

#[tokio::test]
async fn live_directory_requires_a_complete_read_only_snapshot_before_structured_mentions() {
    let (stop, cancel) = watch::channel(false);
    let (session, mut peer) = connect_pair(cancel.clone(), Duration::from_secs(15)).await;
    let id = RoomId::new(ROOM).unwrap();
    let state = State::probe(id);
    let room = Room::new(id, 32, managed::Budget::default(), &state.staged).unwrap();
    let progress = Progress::default();
    let directory = Arc::new(sculk_bot::Directory::new(&[id], 8, Duration::from_secs(30)).unwrap());
    let mut bot = Compiler::default().compile(&[Source {
        filename: "directory.sc",
        text: "command ping:\n    trigger:\n        if member snapshot of event-room is complete:\n            send mention of sender to event-room\n",
    }]).unwrap().install(Bot::new(Default::default()).unwrap()).unwrap();
    bot.directory(directory.clone());
    let mut runner = Runner::new(
        bot,
        room,
        state,
        &progress,
        cancel,
        Some("!ping"),
        Some(Duration::from_secs(1)),
    );
    runner.directory = Some(directory);
    let mut session = Some(session);
    let (result, ()) = tokio::time::timeout(Duration::from_secs(4), async {
        tokio::join!(
            runner.run(|| std::future::ready(Ok(session.take().expect("single session")))),
            async {
                watermark(&mut peer, 10).await;
                for method in ["CHATINFO", "CHATINFO", "GETMEM", "CHATINFO", "GETMEM"] {
                    let query = receive(&mut peer, method).await;
                    assert_eq!(query.document().unwrap(), doc! {"chatId": ROOM});
                    let body = if method == "CHATINFO" {
                        doc! {"chatInfo": {"chatId": ROOM, "activeMembersCount": 1_i32}}
                    } else {
                        doc! {"chatId":ROOM,"token":1_i64,
                        "members":[{"userId":2_i64,"nickName":"홍 길동"}]}
                    };
                    peer.send(packet(query.id, method, body)).await.unwrap();
                }
                push(&mut peer, 11, 10).await;
                let write = receive(&mut peer, "WRITE").await;
                let body = write.document().unwrap();
                assert_eq!(body.get_str("msg").unwrap(), "@홍 길동");
                let extra: serde_json::Value =
                    serde_json::from_str(body.get_str("extra").unwrap()).unwrap();
                assert_eq!(extra["mentions"][0]["at"], serde_json::json!([1]));
                assert_eq!(extra["mentions"][0]["len"], 4);
                assert_eq!(extra["mentions"][0]["user_id"], 2);
                peer.send(packet(
                    write.id,
                    "WRITE",
                    doc! {"chatId":ROOM,"logId":12_i64,"sendAt":1_i64},
                ))
                .await
                .unwrap();
                assert!(peer.next().await.is_none());
                drop(stop);
            }
        )
    })
    .await
    .unwrap();
    result.unwrap();
    assert!(progress.milestones().write_acknowledged);
}

#[tokio::test]
async fn explicit_web_start_skips_old_history_and_dispatches_new_command() {
    let (stop, cancel) = watch::channel(false);
    let (session, mut peer) = connect_pair(cancel.clone(), Duration::from_secs(15)).await;
    let id = RoomId::new(ROOM).unwrap();
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("state");
    let mut state = State::open(id, &path, true, 1, None).unwrap();
    state
        .staged
        .commit(id, Cursor::default(), Cursor::new(10).unwrap())
        .unwrap();
    state.flush(false).await.unwrap();
    let room = Room::new(id, 32, managed::Budget::default(), &state.staged).unwrap();
    let progress = Progress::default();
    let mut runner = Runner::new(
        program(1000),
        room,
        state,
        &progress,
        cancel,
        None,
        Some(Duration::from_secs(1)),
    );
    runner.best_effort_live = true;
    let mut session = Some(session);
    let (result, ()) = tokio::time::timeout(Duration::from_secs(12), async {
        tokio::join!(
            runner.run(|| std::future::ready(Ok(session.take().expect("single session")))),
            async {
                watermark(&mut peer, 20).await;
                wait_boundary(&path, 20).await;
                peer.send(packet(0, "MSG", doc! {"chatId":ROOM,"chatLog":{}}))
                    .await
                    .unwrap();
                let mut message = log(21, 20);
                message.remove("prevId");
                let incoming = packet(0, "MSG", doc! {"chatId":ROOM,"chatLog":message});
                assert!(Message::from_packet(incoming.clone()).is_ok());
                peer.send(incoming).await.unwrap();
                let write =
                    tokio::time::timeout(Duration::from_secs(3), receive(&mut peer, "WRITE"))
                        .await
                        .expect("first command must write without SYNCMSG");
                assert_eq!(write.document().unwrap().get_str("msg").unwrap(), "Pong!");
                peer.send(packet(
                    write.id,
                    "WRITE",
                    doc! {"chatId":ROOM,"logId":22_i64,"sendAt":1_i64},
                ))
                .await
                .unwrap();
                wait_boundary(&path, 21).await;
                push(&mut peer, 21, 20).await;
                // The production outbound adapter deliberately rejects writes
                // inside its one-second pacing window.
                tokio::time::sleep(Duration::from_millis(1100)).await;
                push(&mut peer, 24, 23).await;
                let write =
                    tokio::time::timeout(Duration::from_secs(3), receive(&mut peer, "WRITE"))
                        .await
                        .expect("second command must write without SYNCMSG");
                assert_eq!(write.document().unwrap().get_str("msg").unwrap(), "Pong!");
                peer.send(packet(
                    write.id,
                    "WRITE",
                    doc! {"chatId":ROOM,"logId":25_i64,"sendAt":1_i64},
                ))
                .await
                .unwrap();
                wait_boundary(&path, 24).await;
                stop.send_replace(true);
                assert!(peer.next().await.is_none());
            }
        )
    })
    .await
    .unwrap();
    result.unwrap();
    assert!(progress.milestones().write_acknowledged);
}

#[tokio::test]
async fn live_activity_survives_sqlite_restart_without_counting_history() {
    let (_stop, cancel) = watch::channel(false);
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("state");
    let database = root.path().join("data").join("sculk.db");
    let id = RoomId::new(ROOM).unwrap();
    let member = sculk_bot::RoomMemberId::new(2).unwrap();
    let activity = Arc::new(sculk_bot::Activity::new(&[id], 32, 540).unwrap());
    {
        let mut state = State::open(id, &path, false, 1, Some(&database)).unwrap();
        state.attach_activity(activity.clone()).unwrap();
        let room = Room::new(id, 32, managed::Budget::default(), &state.staged).unwrap();
        let progress = Progress::default();
        let mut bot = program(1000);
        bot.activity(activity.clone());
        let mut runner = Runner::new(bot, room, state, &progress, cancel, None, None);
        runner.best_effort_live = true;
        runner
            .room
            .tracker_mut()
            .resume_live_at(Some(MessageId::new(10).unwrap()), &mut runner.state.staged)
            .unwrap();
        runner.persist(false).await.unwrap();
        let incoming =
            Message::from_packet(packet(0, "MSG", doc! {"chatId":ROOM,"chatLog":log(11,10)}))
                .unwrap();
        runner.dispatch(&incoming, None).await.unwrap();
        assert_eq!(activity.member(id, member).unwrap().messages, 1);
    }
    let restored = Arc::new(sculk_bot::Activity::new(&[id], 32, 540).unwrap());
    let mut state = State::open(id, &path, false, 1, Some(&database)).unwrap();
    state.attach_activity(restored.clone()).unwrap();
    let saved = restored.member(id, member).unwrap();
    assert_eq!(saved.messages, 1);
    assert_eq!(saved.messages_today, 1);
    assert_eq!(saved.commands, 1);
    assert_eq!(state.committed.get(), 11);
}

#[test]
fn room_directories_keep_legacy_checkpoint_and_isolate_new_rooms() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("checkpoint");
    let first = RoomId::new(ROOM).unwrap();
    let second = RoomId::new(ROOM + 1).unwrap();
    drop(State::open(first, &root, true, 1, None).unwrap());
    {
        let mut store = FileStore::open(&root, first).unwrap();
        store
            .commit(first, Cursor::default(), Cursor::new(7).unwrap())
            .unwrap();
    }
    assert_eq!(State::scoped_directory(first, &root).unwrap(), root);
    let second_path = State::scoped_directory(second, &root).unwrap();
    assert_eq!(second_path, root.join(format!("room-{}", second.get())));
    let state = State::open(second, &second_path, true, 1, None).unwrap();
    assert_eq!(state.committed, Cursor::default());
    drop(state);
    assert_eq!(
        State::open(first, &root, true, 1, None).unwrap().committed,
        Cursor::new(7).unwrap()
    );
}

#[test]
fn new_room_directories_are_stable_and_independent() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("checkpoint");
    let first = RoomId::new(ROOM).unwrap();
    let second = RoomId::new(ROOM + 1).unwrap();
    let a = State::scoped_directory(first, &root).unwrap();
    let b = State::scoped_directory(second, &root).unwrap();
    assert_ne!(a, b);
    drop(State::open(first, &a, true, 1, None).unwrap());
    drop(State::open(second, &b, true, 1, None).unwrap());
    assert_eq!(State::scoped_directory(first, &root).unwrap(), a);
    assert_eq!(State::scoped_directory(second, &root).unwrap(), b);
}

#[tokio::test]
async fn heartbeat_remains_independent_of_a_blocked_room_handler() {
    let (stop, cancel) = watch::channel(false);
    let (session, mut peer) = connect_pair_with_heartbeat(
        cancel.clone(),
        Duration::from_secs(180),
        Some(Duration::from_secs(30)),
    )
    .await;
    tokio::time::pause();
    let mut state_rx = session.subscribe();
    let room_id = RoomId::new(ROOM).unwrap();
    let state = State::probe(room_id);
    let room = Room::new(room_id, 32, managed::Budget::default(), &state.staged).unwrap();
    let mut bot = Bot::new(Default::default()).unwrap();
    let working = Arc::new(Notify::new());
    let ready = working.clone();
    let release = Arc::new(Notify::new());
    let wait = release.clone();
    bot.on(EventKind::Message, move |_| {
        let ready = ready.clone();
        let wait = wait.clone();
        async move {
            ready.notify_one();
            wait.notified().await;
            Ok(())
        }
    })
    .unwrap();
    let progress = Progress::default();
    let mut session = Some(session);
    let runner = Runner::new(bot, room, state, &progress, cancel, None, None);
    let (result, ()) = tokio::join!(
        runner.run(|| std::future::ready(Ok(session.take().expect("one login only")))),
        async {
            watermark(&mut peer, 0).await;
            push(&mut peer, 1, 0).await;
            working.notified().await;
            for _ in 0..2 {
                let ping = receive(&mut peer, "PING").await;
                peer.send(packet(ping.id, "PING", doc! {})).await.unwrap();
                assert_eq!(
                    *state_rx.borrow_and_update(),
                    TransportSessionState::Authenticated
                );
            }
            release.notify_one();
            stop.send_replace(true);
            assert!(peer.next().await.is_none());
        }
    );
    result.unwrap();
}

#[tokio::test]
async fn compiled_script_wait_does_not_delay_heartbeat() {
    let (stop, cancel) = watch::channel(false);
    let (mut session, mut peer) = connect_pair_with_heartbeat(
        cancel.clone(),
        Duration::from_secs(30),
        Some(Duration::from_secs(1)),
    )
    .await;
    tokio::time::pause();
    let room_id = RoomId::new(ROOM).unwrap();
    let state = State::probe(room_id);
    let room = Room::new(room_id, 32, managed::Budget::default(), &state.staged).unwrap();
    let bot = Compiler::new(Limits { handler_time: Duration::from_secs(3), ..Limits::default() })
        .compile(&[Source { filename: "wait.sculk", text: "command ping:\n    trigger:\n        wait 1500 milliseconds\n        reply \"Finished\"\n" }])
        .unwrap().install(Bot::new(Default::default()).unwrap()).unwrap();
    let progress = Progress::default();
    let mut runner = Runner::new(
        bot,
        room,
        state,
        &progress,
        cancel,
        Some("!ping"),
        Some(Duration::from_millis(1)),
    );
    let (result, ()) = {
        let shared = Arc::new(session);
        let result = tokio::join!(runner.run_on(&shared), async {
            watermark(&mut peer, 0).await;
            push(&mut peer, 1, 0).await;
            let ping = receive(&mut peer, "PING").await;
            peer.send(packet(ping.id, "PING", doc! {})).await.unwrap();
            let write = receive(&mut peer, "WRITE").await;
            assert_eq!(write.document().unwrap().get_str("msg"), Ok("Finished"));
            peer.send(packet(
                write.id,
                "WRITE",
                doc! {"chatId":ROOM,"logId":2_i64,"sendAt":11_i64},
            ))
            .await
            .unwrap();
        });
        session = Arc::try_unwrap(shared).ok().unwrap();
        result
    };
    result.unwrap();
    assert_eq!(runner.health.writes, 1);
    stop.send_replace(true);
    session.disconnect_checked().await.unwrap();
}
