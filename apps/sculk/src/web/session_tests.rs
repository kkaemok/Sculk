use super::*;
use futures_util::{SinkExt, StreamExt};
use sculk_client::session::{AccessToken, Grant};
use sculk_protocol::{Command, LocoCodec, Packet};
use tokio_util::codec::Framed;

use crate::tls_support;

fn fixture() -> (Arc<Job>, mpsc::Receiver<Queued>) {
    fixture_with_room(Some(RoomId::new(9_007_199_254_740_993).unwrap()))
}

fn fixture_with_room(room: Option<RoomId>) -> (Arc<Job>, mpsc::Receiver<Queued>) {
    let (stop, _) = watch::channel(false);
    let (reload, _) = watch::channel(0);
    let (runtime_stop, _) = watch::channel(false);
    let (requests, receiver) = mpsc::channel(1);
    (
        Arc::new(Job {
            id: 1,
            owner: AtomicU64::new(7),
            verified: AtomicBool::new(false),
            room: room.map_or_else(OnceLock::new, OnceLock::from),
            started_at: super::super::timestamp(),
            profile_stamp: [0; 32],
            account_profile_stamp: OnceLock::new(),
            selected_profile_stamp: OnceLock::new(),
            attested: false.into(),
            active: false.into(),
            reconnects: AtomicU64::new(0),
            done: false.into(),
            stop,
            runtime_stop,
            reload,
            requests,
            details: Mutex::new(Details::default()),
            progress: Progress::default(),
            monitor: Monitor::new(8).unwrap(),
            runtime: Arc::new(Mutex::new(RuntimeStatus::default())),
            room_control: Mutex::new(None),
            activity: Arc::default(),
            restart: Mutex::new(None),
        }),
        receiver,
    )
}

#[tokio::test]
async fn running_test_review_is_bound_to_the_requested_room() {
    let (job, _) = fixture();
    let first = job.room().unwrap();
    let second = RoomId::new(9_007_199_254_740_994).unwrap();
    let rooms = multi::Rooms::new(vec![first, second])
        .unwrap()
        .with_writes(true);
    rooms.set_active(vec![first, second]);
    *job.room_control.lock().unwrap() = Some(rooms.clone());
    job.details.lock().unwrap().busy = true;
    job.begin_runtime(false);
    assert_eq!(job.status(7)["busy"], false);
    let preview = job
        .review(7, Zeroizing::new("test".into()), Some(second))
        .unwrap();
    assert_eq!(preview["room"], second.get().to_string());
    assert!(job
        .review(8, Zeroizing::new("test".into()), Some(second))
        .is_err());
    assert!(job
        .review(
            7,
            Zeroizing::new("test".into()),
            Some(RoomId::new(42).unwrap())
        )
        .is_err());
    job.submit(7, preview["ticket"].as_str().unwrap()).unwrap();
    let request = rooms.next_test().await.unwrap();
    assert_eq!(request.room, second);
    assert_eq!(&*request.text, "test");
    request.result.send("acknowledged").unwrap();
    tokio::task::yield_now().await;
    assert_eq!(job.status(7)["outcome"], "acknowledged");
}

#[tokio::test]
async fn browser_registration_is_private_single_use_and_cancellable() {
    let (job, _) = fixture();
    let (stop, cancel) = watch::channel(false);
    let waiting = job.approve(cancel.clone());
    tokio::pin!(waiting);
    tokio::select! { _=&mut waiting=>panic!("registration must pause"), _=tokio::task::yield_now()=>{} }
    assert_eq!(job.status(7)["phase"], "awaiting-device-approval");
    assert!(!job.status(8)["registration"].as_bool().unwrap());
    assert!(job.registration(8, "1", true).is_err());
    job.registration(7, "1", true).unwrap();
    assert!(waiting.await.unwrap());
    assert!(job.registration(7, "1", true).is_err());
    job.challenge("Synthetic-Code-42").unwrap();
    assert_eq!(
        job.private_status(7).unwrap()["challenge"],
        "Synthetic-Code-42"
    );
    assert!(job.private_status(8).is_err());
    for payload in [job.status(7), job.status(8), job.diagnostics(None)] {
        assert!(!payload.to_string().contains("Synthetic-Code-42"));
    }
    job.clear_challenge();
    assert!(job.private_status(7).unwrap()["challenge"].is_null());

    let waiting = job.approve(cancel);
    tokio::pin!(waiting);
    tokio::select! { _=&mut waiting=>panic!("registration must pause"), _=tokio::task::yield_now()=>{} }
    stop.send_replace(true);
    assert_eq!(
        waiting.await.unwrap_err().kind(),
        io::ErrorKind::Interrupted
    );
    assert!(job.registration(7, "1", true).is_err());
}

#[tokio::test(start_paused = true)]
async fn browser_consent_expires_at_90_seconds_and_removes_the_pending_decision() {
    let (job, _) = fixture();
    let (_stop, cancel) = watch::channel(false);
    let waiting = job.approve(cancel);
    tokio::pin!(waiting);
    tokio::select! { _=&mut waiting=>panic!("registration must pause"), _=tokio::task::yield_now()=>{} }
    assert_eq!(job.status(7)["registration_seconds"], 90);
    assert!(job.status(8)["registration_seconds"].is_null());
    assert!(job.registration(7, "2", true).is_err());
    tokio::time::advance(Duration::from_secs(89)).await;
    assert_eq!(job.status(7)["registration_seconds"], 1);
    tokio::time::advance(Duration::from_secs(1)).await;
    assert_eq!(waiting.await.unwrap_err().kind(), io::ErrorKind::TimedOut);
    assert_eq!(job.status(7)["registration"], false);
    assert!(job.status(7)["registration_seconds"].is_null());
    assert!(job.registration(7, "1", true).is_err());
}

#[tokio::test]
async fn browser_review_binds_text_and_room_and_uncertain_tls_write_cannot_resend() {
    for ack in [true, false] {
        let (job, mut queue) = fixture();
        job.phase("ready");
        let preview = job
            .review(7, Zeroizing::new("합성 메시지 😀".to_owned()), None)
            .unwrap();
        let ticket = preview["ticket"].as_str().unwrap();
        assert_eq!(preview["room"], "9007199254740993");
        assert!(queue.try_recv().is_err());
        assert!(job.submit(8, ticket).is_err());
        job.submit(7, ticket).unwrap();
        assert!(job.submit(7, ticket).is_err());
        let Request::Send(room, message) = queue.recv().await.unwrap().request else {
            panic!("expected reviewed send")
        };

        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir(root.path().join("scripts")).unwrap();
        let files = Files::open(root.path(), std::path::Path::new("scripts")).unwrap();
        let (settings, acceptor) = tls_support::tls_pair();
        let (client, peer) = tokio::io::duplex(8192);
        let (_stop, cancel) = watch::channel(false);
        let (session, peer) = tokio::join!(
            Session::establish(
                client,
                "localhost",
                &settings,
                Duration::from_secs(2),
                sculk_client::Config::default(),
                cancel.clone()
            ),
            acceptor.accept(peer),
        );
        let mut session = session.unwrap();
        session
            .authenticate_with(
                AccessToken::new(
                    "synthetic-only".into(),
                    42,
                    tokio::time::Instant::now() + Duration::from_secs(30),
                )
                .unwrap(),
                Duration::from_secs(2),
                cancel.clone(),
                |_, _| async {
                    Ok(Grant {
                        user_id: 42,
                        valid_for: Duration::from_secs(20),
                    })
                },
            )
            .await
            .unwrap();
        let mut peer = Framed::new(peer.unwrap(), LocoCodec::default());
        let (outcome, peer) = tokio::join!(
            job.send_once(&files, &session, room, &message, cancel.clone()),
            async {
                let write = peer.next().await.unwrap().unwrap();
                let body = write.document().unwrap();
                assert_eq!(write.command.as_str(), "WRITE");
                assert_eq!(body.get_i64("chatId").unwrap(), job.room().unwrap().get());
                assert_eq!(body.get_str("msg").unwrap(), "합성 메시지 😀");
                assert!(pending_test(&files).unwrap());
                if ack {
                    peer.send(
                        Packet::from_document(
                            write.id,
                            Command::new("WRITE").unwrap(),
                            &bson::doc! {"chatId":job.room().unwrap().get(),"logId":1_i64,"sendAt":1_i64},
                        )
                        .unwrap(),
                    )
                    .await
                    .unwrap();
                    Some(peer)
                } else {
                    drop(peer);
                    None
                }
            }
        );
        if ack {
            assert_eq!(outcome, "acknowledged");
            assert!(!pending_test(&files).unwrap());
            assert!(job.progress.milestones().write_acknowledged);
            let mut peer = peer.unwrap();
            session.disconnect_checked().await.unwrap();
            assert!(peer.next().await.is_none());
        } else {
            assert_eq!(outcome, "delivery-unknown");
            assert!(!job.progress.milestones().write_acknowledged);
            assert!(pending_test(&files).unwrap());
            assert_eq!(
                job.send_once(&files, &session, room, "second write", cancel)
                    .await,
                "unresolved-prior-write"
            );
            review_unknown(&files).unwrap();
            assert!(!pending_test(&files).unwrap());
        }
        let report = job.diagnostics(None).to_string();
        assert!(
            !report.contains("합성")
                && !report.contains("9007199254740993")
                && !report.contains("synthetic-only")
        );
    }
}

#[test]
fn discovery_is_read_only_until_an_explicit_listed_room_is_selected() {
    let (job, mut queue) = fixture_with_room(None);
    let room = RoomId::new(9_007_199_254_740_993).unwrap();
    job.phase("awaiting-room-selection");
    assert!(job.enqueue(7, Request::Receive).is_err());
    assert!(job.enqueue(7, Request::Members).is_err());
    assert!(job
        .enqueue(
            7,
            Request::Activate {
                writes: true,
                trigger: None,
                rooms: vec![room],
            }
        )
        .is_err());
    assert!(job
        .review(7, Zeroizing::new("fixture".into()), None)
        .is_err());
    assert!(job.submit(7, "fixture").is_err());
    assert!(job.enqueue(7, Request::Select(room)).is_err());
    job.details.lock().unwrap().rooms = Some(json!({"rooms":[{"id":room.get().to_string()}]}));
    assert!(job.enqueue(8, Request::Select(room)).is_err());
    assert!(job
        .enqueue(7, Request::Select(RoomId::new(42).unwrap()))
        .is_err());
    job.enqueue(7, Request::Select(room)).unwrap();
    assert!(
        matches!(queue.try_recv().map(|queued| queued.request), Ok(Request::Select(id)) if id == room)
    );
    assert!(job.room().is_none());
    assert!(!job.can_attest(7, [0; 32]));
}

#[test]
fn diagnostics_preserve_typed_route_failure_without_peer_data() {
    let (job, _) = fixture();
    job.finish(Err(sculk_client::connect::Error::AssignedRoute(
        sculk_client::connect::Stage::Checkin,
        sculk_client::dial::AssignedRouteError::Port(22),
    )
    .into()));
    let report = job.diagnostics(None);
    assert_eq!(report["phase"], "failed");
    assert_eq!(report["outcome"], "assigned-port-denied");
    assert_eq!(report["denied_port"], 22);
    assert!(report["server_status"].is_null());
    assert_eq!(job.status(7)["outcome"], report["outcome"]);
}

#[tokio::test]
async fn authenticated_transport_sends_ping_before_activation() {
    let (settings, acceptor) = tls_support::tls_pair();
    let (client, peer) = tokio::io::duplex(8192);
    let (_stop, cancel) = watch::channel(false);
    let (session, peer) = tokio::join!(
        Session::establish(
            client,
            "localhost",
            &settings,
            Duration::from_secs(2),
            sculk_client::Config::default(),
            cancel.clone()
        ),
        acceptor.accept(peer),
    );
    let mut session = session.unwrap();
    session.set_heartbeat(Duration::from_secs(1)).unwrap();
    session
        .authenticate_with(
            AccessToken::new(
                "synthetic-only".into(),
                42,
                tokio::time::Instant::now() + Duration::from_secs(60),
            )
            .unwrap(),
            Duration::from_secs(2),
            cancel,
            |_, _| async {
                Ok(Grant {
                    user_id: 42,
                    valid_for: Duration::from_secs(60),
                })
            },
        )
        .await
        .unwrap();
    let mut peer = Framed::new(peer.unwrap(), LocoCodec::default());
    let ping = tokio::time::timeout(Duration::from_secs(3), peer.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(ping.command.as_str(), "PING");
    peer.send(
        Packet::from_document(ping.id, Command::new("PING").unwrap(), &bson::doc! {}).unwrap(),
    )
    .await
    .unwrap();
    session.disconnect_checked().await.unwrap();
}

#[tokio::test]
async fn rejected_saved_room_reports_the_block_without_discarding_the_account() {
    let (job, mut queue) = fixture();
    let room = job.room().unwrap();
    let (settings, acceptor) = tls_support::tls_pair();
    let (client, peer) = tokio::io::duplex(8192);
    let (_stop, cancel) = watch::channel(false);
    let (session, peer) = tokio::join!(
        Session::establish(
            client,
            "localhost",
            &settings,
            Duration::from_secs(2),
            sculk_client::Config::default(),
            cancel.clone()
        ),
        acceptor.accept(peer),
    );
    let mut session = session.unwrap();
    session
        .authenticate_with(
            AccessToken::new(
                "synthetic-only".into(),
                42,
                tokio::time::Instant::now() + Duration::from_secs(10),
            )
            .unwrap(),
            Duration::from_secs(2),
            cancel.clone(),
            |_, _| async {
                Ok(Grant {
                    user_id: 42,
                    valid_for: Duration::from_secs(10),
                })
            },
        )
        .await
        .unwrap();
    let mut peer = Framed::new(peer.unwrap(), LocoCodec::default());
    let (result, ()) = tokio::join!(job.verify_selected(&session, room, cancel), async {
        let request = peer.next().await.unwrap().unwrap();
        assert_eq!(request.command.as_str(), "CHATINFO");
        let mut response = Packet::from_document(
            request.id,
            Command::new("CHATINFO").unwrap(),
            &bson::doc! {},
        )
        .unwrap();
        response.status = (-12i16) as u16;
        peer.send(response).await.unwrap();
    });
    result.unwrap();
    let status = job.status(7);
    assert_eq!(status["phase"], "room-verification-required");
    assert_eq!(status["outcome"], "room-query-rejected");
    assert_eq!(status["server_status"], -12);
    assert!(!*job.stop.borrow());
    job.enqueue(7, Request::Rooms).unwrap();
    assert!(matches!(queue.try_recv().unwrap().request, Request::Rooms));
    session.disconnect_checked().await.unwrap();
}

#[test]
fn runtime_stop_does_not_cancel_account() {
    let (job, _) = fixture();
    assert!(job.stop_runtime(7).is_err());
    job.active.store(true, Ordering::Release);
    assert!(job.stop_runtime(8).is_err());
    job.stop_runtime(7).unwrap();
    assert!(*job.runtime_stop.borrow());
    assert!(!*job.stop.borrow());
}

#[test]
fn local_lifecycle_uses_only_verified_scope_and_does_not_reauthenticate() {
    let (job, mut queue) = fixture();
    let room = job.room().unwrap();
    let first = || Request::Activate {
        writes: false,
        trigger: None,
        rooms: vec![room],
    };
    job.phase("ready");
    assert!(job.enqueue_as(Controller::Console, first()).is_err());
    job.verified.store(true, Ordering::Release);
    job.enqueue_as(Controller::Console, first()).unwrap();
    assert!(matches!(
        queue.try_recv().unwrap(),
        Queued {
            controller: Controller::Console,
            request: Request::Activate {
                writes: false,
                trigger: None,
                ..
            }
        }
    ));
    let other = RoomId::new(room.get() + 1).unwrap();
    let control = multi::Rooms::new(vec![room, other])
        .unwrap()
        .with_writes(true);
    control.toggle(other, false).unwrap();
    *job.room_control.lock().unwrap() = Some(control);
    job.begin_runtime(false);
    let reload = job.reload.borrow().to_owned();
    job.reload().unwrap();
    assert_ne!(*job.reload.borrow(), reload);
    job.restart_read_only().unwrap();
    assert_eq!(*job.restart.lock().unwrap(), Some(vec![room]));
    assert!(*job.runtime_stop.borrow());
    assert!(!*job.stop.borrow());
    assert_eq!(job.owner.load(Ordering::Acquire), 7);
    assert_eq!(job.monitor.snapshot().0.requests, 0);
    job.stop(Controller::Console).unwrap();
    assert!(job.restart.lock().unwrap().is_none());
    assert!(queue.try_recv().is_err());
}

#[test]
fn member_lookup_is_scoped_to_listed_rooms_and_private() {
    let (job, mut queue) = fixture();
    job.phase("ready");
    let other = RoomId::new(9_007_199_254_740_994).unwrap();
    job.details.lock().unwrap().rooms = Some(json!({"rooms":[{"id":other.get().to_string()}]}));
    assert!(job.enqueue(8, Request::MemberList(other)).is_err());
    assert!(job
        .enqueue(7, Request::MemberList(RoomId::new(42).unwrap()))
        .is_err());
    job.enqueue(7, Request::MemberList(other)).unwrap();
    assert!(
        matches!(queue.try_recv().map(|queued| queued.request), Ok(Request::MemberList(id)) if id == other)
    );
    let members = sculk_client::read_only::Members {
        room: other,
        members: vec![sculk_client::read_only::Member {
            user_id: 9_007_199_254_740_995,
            nickname: Some("fixture-name".into()),
        }],
        token: 0,
    };
    job.details.lock().unwrap().member_list =
        Some(member_list_view(other, MemberSnapshot::Complete(members)));
    assert_eq!(
        job.private_status(7).unwrap()["member_list"]["members"][0]["id"],
        "9007199254740995"
    );
    assert_eq!(
        job.private_status(7).unwrap()["member_list"]["members"][0]["name"],
        "fixture-name"
    );
    assert!(job.private_status(8).is_err());
    assert!(!job.status(7).to_string().contains("fixture-name"));
    assert!(!job.diagnostics(None).to_string().contains("fixture-name"));
}

#[test]
fn multi_room_scope_requires_listed_ids_and_owner() {
    let (job, mut queue) = fixture();
    job.phase("ready");
    let other = RoomId::new(9_007_199_254_740_994).unwrap();
    let unknown = RoomId::new(9_007_199_254_740_995).unwrap();
    job.details.lock().unwrap().rooms = Some(json!({
        "rooms": [{"id": other.get().to_string()}],
    }));
    let request = |rooms| Request::Activate {
        writes: true,
        trigger: None,
        rooms,
    };
    assert!(job
        .enqueue(8, request(vec![job.room().unwrap(), other]))
        .is_err());
    assert!(job
        .enqueue(7, request(vec![job.room().unwrap(), unknown]))
        .is_err());
    assert!(job
        .enqueue(7, request(vec![job.room().unwrap(), job.room().unwrap()]))
        .is_err());
    job.enqueue(7, request(vec![job.room().unwrap(), other]))
        .unwrap();
    assert!(
        matches!(queue.try_recv().unwrap().request, Request::Activate { rooms, .. } if rooms == vec![job.room().unwrap(), other])
    );
    *job.room_control.lock().unwrap() =
        Some(multi::Rooms::new(vec![job.room().unwrap(), other]).unwrap());
    job.active.store(true, Ordering::Release);
    assert!(job.toggle_room(8, other, false).is_err());
    assert!(job.toggle_room(7, unknown, true).is_err());
    job.toggle_room(7, other, false).unwrap();
    let view = job.private_status(7).unwrap();
    assert_eq!(view["runtime_rooms"][1]["enabled"], false);
    job.toggle_room(7, other, true).unwrap();
    assert_eq!(
        job.private_status(7).unwrap()["runtime_rooms"][1]["enabled"],
        true
    );
    assert!(!job
        .diagnostics(None)
        .to_string()
        .contains(&other.get().to_string()));
}

#[test]
fn verified_account_survives_console_logout_and_new_admin_session() {
    let (job, _) = fixture();
    job.verified.store(true, Ordering::Release);
    job.phase("ready");
    job.review(7, Zeroizing::new("test".into()), None).unwrap();
    job.cancel_untransferred(7);
    assert!(!*job.stop.borrow());
    assert!(job.details.lock().unwrap().review.is_none());
    job.begin_runtime(false);
    job.cancel_untransferred(7);
    assert!(job.running());
    job.claim_verified(8);
    assert!(job.private_status(7).is_err());
    assert!(job.private_status(8).is_ok());
    job.stop_runtime(8).unwrap();
    assert!(!*job.stop.borrow());
    job.cancel();
    assert!(*job.stop.borrow());
}

#[test]
fn unverified_registration_cannot_be_transferred() {
    let (job, _) = fixture();
    job.claim_verified(8);
    assert!(job.private_status(8).is_err());
    job.cancel_untransferred(7);
    assert!(*job.stop.borrow());
}
