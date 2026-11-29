use super::*;
use futures_util::{SinkExt, StreamExt};
use sculk_client::session::{AccessToken, Grant};
use sculk_protocol::{Command, LocoCodec, Packet};
use tokio_util::codec::Framed;

use crate::tls_support;

fn fixture() -> (Arc<Job>, mpsc::Receiver<Request>) {
    let room = RoomId::new(9_007_199_254_740_993).unwrap();
    let (stop, _) = watch::channel(false);
    let (reload, _) = watch::channel(0);
    let (requests, receiver) = mpsc::channel(1);
    (
        Arc::new(Job {
            owner: 7,
            room,
            started: Instant::now(),
            profile_stamp: [0; 32],
            attested: false.into(),
            active: false.into(),
            done: false.into(),
            stop,
            reload,
            requests,
            details: Mutex::new(Details::default()),
            progress: Progress::default(),
            monitor: Monitor::new(8).unwrap(),
            runtime: Arc::new(Mutex::new(RuntimeStatus::default())),
            room_control: Mutex::new(None),
        }),
        receiver,
    )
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
    assert!(job.registration(8, true).is_err());
    job.registration(7, true).unwrap();
    assert!(waiting.await.unwrap());
    assert!(job.registration(7, true).is_err());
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
    assert!(job.registration(7, true).is_err());
}

#[tokio::test]
async fn browser_review_binds_text_and_room_and_uncertain_tls_write_cannot_resend() {
    for ack in [true, false] {
        let (job, mut queue) = fixture();
        job.phase("ready");
        let preview = job
            .review(7, Zeroizing::new("합성 메시지 😀".to_owned()))
            .unwrap();
        let ticket = preview["ticket"].as_str().unwrap();
        assert_eq!(preview["room"], "9007199254740993");
        assert!(queue.try_recv().is_err());
        assert!(job.submit(8, ticket).is_err());
        job.submit(7, ticket).unwrap();
        assert!(job.submit(7, ticket).is_err());
        let Request::Send(message) = queue.recv().await.unwrap() else {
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
            job.send_once(&files, &session, &message, cancel.clone()),
            async {
                let write = peer.next().await.unwrap().unwrap();
                let body = write.document().unwrap();
                assert_eq!(write.command.as_str(), "WRITE");
                assert_eq!(body.get_i64("chatId").unwrap(), job.room.get());
                assert_eq!(body.get_str("msg").unwrap(), "합성 메시지 😀");
                assert!(pending_test(&files).unwrap());
                if ack {
                    peer.send(
                        Packet::from_document(
                            write.id,
                            Command::new("WRITE").unwrap(),
                            &bson::doc! {"chatId":job.room.get(),"logId":1_i64,"sendAt":1_i64},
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
                job.send_once(&files, &session, "second write", cancel)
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
    assert!(job.enqueue(8, request(vec![job.room, other])).is_err());
    assert!(job.enqueue(7, request(vec![job.room, unknown])).is_err());
    assert!(job.enqueue(7, request(vec![job.room, job.room])).is_err());
    job.enqueue(7, request(vec![job.room, other])).unwrap();
    assert!(
        matches!(queue.try_recv().unwrap(), Request::Activate { rooms, .. } if rooms == vec![job.room, other])
    );
    *job.room_control.lock().unwrap() = Some(multi::Rooms::new(vec![job.room, other]).unwrap());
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
