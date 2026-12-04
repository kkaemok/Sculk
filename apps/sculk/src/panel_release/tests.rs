use super::*;
use axum::{
    body::{Body, Bytes},
    extract::State,
    http::{StatusCode, Uri},
    response::IntoResponse,
    Json, Router,
};
use futures_util::{stream, StreamExt};
use serde_json::json;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

const OLD: &str = "1111111111111111111111111111111111111111";
const NEW: &str = "2222222222222222222222222222222222222222";
const TAG: &str = "3333333333333333333333333333333333333333";

struct Installation {
    home: tempfile::TempDir,
}

impl Installation {
    fn new() -> Self {
        let home = tempfile::tempdir().unwrap();
        let releases = home.path().join(".sculk/releases");
        fs::create_dir_all(releases.join(OLD)).unwrap();
        for name in ["sculk", "start"] {
            let path = releases.join(OLD).join(name);
            fs::write(&path, b"previous installation").unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
        }
        symlink(
            format!("releases/{OLD}"),
            home.path().join(".sculk/current"),
        )
        .unwrap();
        for path in ["scripts", "private", "data/checkpoint"] {
            fs::create_dir_all(home.path().join(path)).unwrap();
        }
        for path in [
            "sculk.toml",
            "scripts/chat.sc",
            "private/web-admin.json",
            "private/device.json",
            "private/device.json.recovery.json",
            "data/sculk.db",
            "data/checkpoint/test",
        ] {
            fs::write(home.path().join(path), path).unwrap();
        }
        Self { home }
    }

    fn root(&self) -> PathBuf {
        self.home.path().join(".sculk")
    }

    fn check_untouched(&self) {
        for path in [
            "sculk.toml",
            "scripts/chat.sc",
            "private/web-admin.json",
            "private/device.json",
            "private/device.json.recovery.json",
            "data/sculk.db",
            "data/checkpoint/test",
        ] {
            assert_eq!(
                fs::read(self.home.path().join(path)).unwrap(),
                path.as_bytes()
            );
        }
        assert_eq!(
            fs::read(self.root().join("releases").join(OLD).join("sculk")).unwrap(),
            b"previous installation"
        );
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Healthy,
    Unchanged,
    Pinned,
    PinnedOld,
    WrongPin,
    Unavailable,
    Corrupt,
    Interrupted,
    WrongArch,
    WrongProvenance,
    Behind,
    Versioned,
    VersionPin,
    Downgrade,
    OldBuild,
    WrongVersionManifest,
}

struct Peer {
    mode: Mode,
    binary: Vec<u8>,
    digest: String,
    requests: AtomicUsize,
    downloads: AtomicUsize,
}

struct Fixture {
    github: GitHub,
    peer: Arc<Peer>,
    task: tokio::task::JoinHandle<()>,
}

impl Fixture {
    async fn start(mode: Mode) -> Self {
        // A tiny native executable that exits successfully for the fixture
        // probe. The official binary's exact commit probe is checked by CI.
        let mut binary = fs::read("/usr/bin/true").unwrap();
        if mode == Mode::VersionPin {
            binary[9] ^= 1; // ELF padding is ignored by native execution.
        }
        if mode == Mode::WrongArch {
            binary[18] = match host_arch().unwrap() {
                Arch::X86_64 => 183,
                Arch::Aarch64 => 62,
            };
        }
        let digest = ring::digest::digest(&SHA256, &binary)
            .as_ref()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        if mode == Mode::Corrupt {
            binary[30] ^= 0xff;
        }
        let peer = Arc::new(Peer {
            mode,
            binary,
            digest,
            requests: AtomicUsize::new(0),
            downloads: AtomicUsize::new(0),
        });
        let app = Router::new().fallback(serve).with_state(peer.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Self {
            github: GitHub {
                client: Client::builder().no_proxy().build().unwrap(),
                api: base.clone(),
                downloads: base,
            },
            peer,
            task,
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn serve(State(peer): State<Arc<Peer>>, uri: Uri) -> axum::response::Response {
    let mode = peer.mode;
    peer.requests.fetch_add(1, Ordering::Relaxed);
    let commit = if matches!(mode, Mode::PinnedOld | Mode::WrongPin) {
        OLD
    } else {
        NEW
    };
    let name = format!("sculk-main-{commit}-123-1");
    let build_tag = "sculk-build-123-1";
    let versioned = matches!(
        mode,
        Mode::Versioned
            | Mode::VersionPin
            | Mode::Downgrade
            | Mode::OldBuild
            | Mode::WrongVersionManifest
    );
    let version_object = "4444444444444444444444444444444444444444";
    let run_number = if mode == Mode::OldBuild { 7 } else { 9 };
    let run = json!({
        "id":123,"run_attempt":1,"run_number":run_number,"head_sha":commit,"head_branch":"main",
        "event":"push","path":WORKFLOW,"status":"completed","conclusion":"success",
        "head_repository":{"full_name":if mode == Mode::WrongProvenance {"another/Sculk"} else {REPOSITORY}},
    });
    let path = uri.path();
    let canonical_query = "branch=main&event=push&status=success&per_page=1";
    if path == "/actions/workflows/distribution.yml/runs" {
        let query = match mode {
            Mode::Pinned | Mode::WrongPin => format!("{canonical_query}&head_sha={NEW}"),
            Mode::PinnedOld => format!("{canonical_query}&head_sha={OLD}"),
            _ => canonical_query.into(),
        };
        assert_eq!(uri.query(), Some(query.as_str()));
        if mode == Mode::Unavailable {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
        return Json(json!({ "workflow_runs": [run] })).into_response();
    }
    if versioned && path == "/actions/runs/123/attempts/1" {
        return Json(run).into_response();
    }
    if path == format!("/compare/{OLD}...{NEW}") && mode != Mode::Pinned {
        assert_eq!(uri.query(), Some("per_page=1&page=2"));
        return Json(json!({ "status": if mode == Mode::Behind { "behind" } else { "ahead" } }))
            .into_response();
    }
    if path == format!("/git/ref/tags/{name}") {
        return Json(json!({"object":{"sha":TAG,"type":"tag"}})).into_response();
    }
    if versioned
        && [
            "/git/ref/tags/v0.2.0",
            "/git/ref/tags/v0.2.0+dev.9.1",
            "/git/ref/tags/sculk-build-123-1",
        ]
        .contains(&path)
    {
        return Json(json!({"object":{"sha":version_object,"type":"tag"}})).into_response();
    }
    if versioned && path == format!("/git/tags/{version_object}") {
        let artifact = json!({"sha256":peer.digest,"bytes":peer.binary.len()});
        let manifest = json!({
            "schema":2,"commit":commit,"run_id":123,"run_attempt":1,
            "version":if mode == Mode::Downgrade { "0.1.9" } else { "0.2.0" },
            "build_number":if mode == Mode::WrongVersionManifest { 20 } else { run_number },
            "stable":mode == Mode::VersionPin,"x86_64":artifact,"aarch64":artifact,
        });
        return Json(json!({"object":{"sha":commit,"type":"commit"}, "tag":build_tag,"message":manifest.to_string()})).into_response();
    }
    if path == format!("/git/tags/{TAG}") {
        let artifact = json!({"sha256":peer.digest,"bytes":peer.binary.len()});
        let manifest = json!({
            "schema":1,"commit":commit,"run_id":123,"run_attempt":1,
            "x86_64":artifact,"aarch64":artifact
        });
        return Json(json!({
            "object":{"sha":commit,"type":"commit"},"tag":name,"message":manifest.to_string()
        }))
        .into_response();
    }
    if path == format!("/{name}/sculk-linux-{}", host_arch().unwrap().name()) {
        peer.downloads.fetch_add(1, Ordering::Relaxed);
        return if mode == Mode::Interrupted {
            let prefix = Bytes::copy_from_slice(&peer.binary[..256]);
            Body::from_stream(
                stream::once(async { Ok(prefix) }).chain(stream::once(async {
                    tokio::time::sleep(Duration::from_millis(25)).await;
                    Err(io::Error::other("fixture connection interrupted"))
                })),
            )
            .into_response()
        } else {
            peer.binary.clone().into_response()
        };
    }
    StatusCode::NOT_FOUND.into_response()
}

fn automatic() -> Policy {
    Policy {
        auto: true,
        official: true,
        channel: "main".into(),
        pin: String::new(),
        version: String::new(),
    }
}

#[test]
fn stage_unlocks_even_if_a_child_still_holds_a_descriptor() {
    let patch = Installation::new();
    let root = patch.root();
    let store = Store::open(&root).unwrap();
    let lock = store.stage_lock().unwrap();
    let inherited = lock.0.try_clone().unwrap();
    assert!(store.stage_lock().is_err());
    drop(lock);
    assert!(store.stage_lock().is_ok());
    drop(inherited);
}

#[tokio::test]
async fn installs_fresh_release_and_recovers_from_an_interrupted_download() {
    let home = tempfile::tempdir().unwrap();
    let root = home.path().join(".sculk");
    let store = Store::initialize(&root).unwrap();
    let _lock = store.lock().unwrap();
    let interrupted = Fixture::start(Mode::Interrupted).await;
    assert!(
        install_published(&store, &automatic(), || Ok(interrupted.github.clone()))
            .await
            .is_err()
    );
    assert_eq!(interrupted.peer.downloads.load(Ordering::Relaxed), 1);
    assert!(store.installed().unwrap().is_none());
    assert!(!root.join("launcher").exists());
    assert!(!root.join("releases").join(NEW).exists());

    let peer = Fixture::start(Mode::Healthy).await;
    let (commit, version) = install_published(&store, &automatic(), || Ok(peer.github.clone()))
        .await
        .unwrap();
    assert_eq!(commit, NEW);
    assert!(version.is_none());
    assert_eq!(store.current().unwrap(), NEW);
    assert!(!root.join("previous").exists());
    assert!(!home.path().join("sculk.toml").exists());
    assert_eq!(peer.peer.downloads.load(Ordering::Relaxed), 1);
    assert_eq!(
        fs::read(store.release(NEW).unwrap().join("start")).unwrap(),
        PANEL_START
    );
    let launcher = fs::read(root.join("launcher")).unwrap();
    if build_version::BUILD.is_some() {
        // Installing an old binary keeps the running version-aware launcher.
        assert!(launcher == fs::read(env::current_exe().unwrap()).unwrap());
    } else {
        assert!(launcher == peer.peer.binary);
    }
}

#[tokio::test]
async fn migrates_a_failed_and_then_a_pinned_source_installation_and_updates() {
    let installation = Installation::new();
    let root = installation.root();
    let store = Store::initialize(&root).unwrap();
    let _lock = store.lock().unwrap();
    fs::remove_file(store.release(OLD).unwrap().join("start")).unwrap();
    assert!(store.installed().unwrap().is_none());
    let mut policy = automatic();
    policy.pin = OLD.into();
    let pinned = Fixture::start(Mode::PinnedOld).await;
    assert_eq!(
        install_published(&store, &policy, || Ok(pinned.github.clone()))
            .await
            .unwrap()
            .0,
        OLD
    );
    assert_eq!(store.current().unwrap(), OLD);
    assert_eq!(pinned.peer.downloads.load(Ordering::Relaxed), 1);
    let archived = root.join(format!("releases/.legacy-{OLD}/sculk"));
    assert_eq!(fs::read(&archived).unwrap(), b"previous installation");

    let revision = store.release(OLD).unwrap().join("sculk");
    let expected = fs::read(&revision).unwrap();
    install_published(&store, &policy, || Ok(pinned.github.clone()))
        .await
        .unwrap();
    assert_eq!(pinned.peer.downloads.load(Ordering::Relaxed), 1);
    assert_eq!(fs::read(revision).unwrap(), expected);

    let peer = Fixture::start(Mode::Healthy).await;
    startup(&store, OLD, &policy, || {
        panic!("installed pin must skip network")
    })
    .await
    .unwrap();
    startup(&store, OLD, &automatic(), || Ok(peer.github.clone()))
        .await
        .unwrap();
    assert_eq!(store.current().unwrap(), NEW);
    assert_eq!(store.rollback().unwrap(), OLD);
    assert_eq!(fs::read(&archived).unwrap(), b"previous installation");
    for path in [
        "sculk.toml",
        "scripts/chat.sc",
        "private/web-admin.json",
        "private/device.json",
        "private/device.json.recovery.json",
        "data/sculk.db",
        "data/checkpoint/test",
    ] {
        assert_eq!(
            fs::read(installation.home.path().join(path)).unwrap(),
            path.as_bytes()
        );
    }
}

#[tokio::test]
async fn reinstall_leaves_the_existing_release_on_failed_verification() {
    let installation = Installation::new();
    let root = installation.root();
    let store = Store::initialize(&root).unwrap();
    let _lock = store.lock().unwrap();
    for mode in [
        Mode::Unavailable,
        Mode::Corrupt,
        Mode::WrongArch,
        Mode::WrongProvenance,
        Mode::Interrupted,
    ] {
        let peer = Fixture::start(mode).await;
        assert!(
            install_published(&store, &automatic(), || Ok(peer.github.clone()))
                .await
                .is_err()
        );
        assert_eq!(store.current().unwrap(), OLD);
        assert!(!root.join("launcher").exists());
        installation.check_untouched();
    }
    let peer = Fixture::start(Mode::Healthy).await;
    install_published(&store, &automatic(), || Ok(peer.github.clone()))
        .await
        .unwrap();
    assert_eq!(store.current().unwrap(), NEW);
    assert_eq!(store.link("previous").unwrap(), OLD);
    installation.check_untouched();
}

#[tokio::test]
async fn distributes_only_once_and_keeps_data_during_rollback_and_resume() {
    let install = Installation::new();
    let root = install.root();
    let store = Store::open(&root).unwrap();
    // Simulate a forced termination during an earlier staged download.
    let abandoned = root.join("releases/.pending/interrupted");
    fs::create_dir_all(&abandoned).unwrap();
    fs::write(abandoned.join("sculk"), b"partial").unwrap();
    let _lock = store.lock().unwrap();
    let peer = Fixture::start(Mode::Healthy).await;
    startup(&store, OLD, &automatic(), || Ok(peer.github.clone()))
        .await
        .unwrap();
    assert_eq!(store.current().unwrap(), NEW);
    assert_eq!(store.link("previous").unwrap(), OLD);
    assert!(!abandoned.exists());
    install.check_untouched();

    let unchanged = Fixture::start(Mode::Unchanged).await;
    startup(&store, NEW, &automatic(), || Ok(unchanged.github.clone()))
        .await
        .unwrap();
    assert_eq!(unchanged.peer.requests.load(Ordering::Relaxed), 1);
    assert_eq!(unchanged.peer.downloads.load(Ordering::Relaxed), 0);

    assert_eq!(store.rollback().unwrap(), OLD);
    startup(&store, OLD, &automatic(), || {
        panic!("rollback hold must skip network")
    })
    .await
    .unwrap();
    assert_eq!(store.current().unwrap(), OLD);
    assert_eq!(store.link("previous").unwrap(), NEW);
    store.hold(false).unwrap();
    startup(&store, OLD, &automatic(), || Ok(peer.github.clone()))
        .await
        .unwrap();
    assert_eq!(store.current().unwrap(), NEW);
    assert_eq!(peer.peer.downloads.load(Ordering::Relaxed), 1);
    store.rollback().unwrap();
    store.hold(false).unwrap();
    let cached = store.release(NEW).unwrap().join("sculk");
    fs::write(cached, b"corrupt cached release").unwrap();
    startup(&store, OLD, &automatic(), || Ok(peer.github.clone()))
        .await
        .unwrap();
    assert_eq!(store.current().unwrap(), OLD);
    assert_eq!(peer.peer.downloads.load(Ordering::Relaxed), 1);
    install.check_untouched();
}

#[tokio::test]
async fn automatic_failures_keep_the_installed_release_and_reject_unverified_binaries() {
    for (mode, expected_downloads) in [
        (Mode::Unavailable, 0),
        (Mode::Corrupt, 1),
        (Mode::Interrupted, 1),
        (Mode::WrongArch, 1),
        (Mode::WrongProvenance, 0),
        (Mode::Behind, 0),
    ] {
        let install = Installation::new();
        let root = install.root();
        let store = Store::open(&root).unwrap();
        let _lock = store.lock().unwrap();
        let fixture = Fixture::start(mode).await;
        startup(&store, OLD, &automatic(), || Ok(fixture.github.clone()))
            .await
            .unwrap();
        assert_eq!(store.current().unwrap(), OLD);
        assert!(!root.join("releases").join(NEW).exists());
        assert!(!root.join("previous").exists());
        assert_eq!(
            fixture.peer.downloads.load(Ordering::Relaxed),
            expected_downloads
        );
        install.check_untouched();
    }
}

#[tokio::test]
async fn pin_overrides_automatic_updates_and_never_selects_a_different_commit() {
    let install = Installation::new();
    let root = install.root();
    let store = Store::open(&root).unwrap();
    let _lock = store.lock().unwrap();
    let mut policy = automatic();
    policy.pin = OLD.into();
    startup(&store, OLD, &policy, || {
        panic!("local pin must skip network")
    })
    .await
    .unwrap();
    assert_eq!(store.current().unwrap(), OLD);

    policy.pin = NEW.into();
    policy.auto = false;
    let wrong = Fixture::start(Mode::WrongPin).await;
    assert!(startup(&store, OLD, &policy, || Ok(wrong.github.clone()))
        .await
        .is_err());
    assert_eq!(store.current().unwrap(), OLD);

    let pinned = Fixture::start(Mode::Pinned).await;
    startup(&store, OLD, &policy, || Ok(pinned.github.clone()))
        .await
        .unwrap();
    assert_eq!(store.current().unwrap(), NEW);
    assert_eq!(pinned.peer.downloads.load(Ordering::Relaxed), 1);
}

#[test]
fn only_one_launcher_can_own_a_volume() {
    let install = Installation::new();
    let root = install.root();
    let first = Store::open(&root).unwrap();
    let second = Store::open(&root).unwrap();
    let lock = first.lock().unwrap();
    assert!(second.lock().is_err());
    drop(lock);
    assert!(second.lock().is_ok());
}

#[tokio::test]
async fn console_stages_without_switching_the_running_release() {
    let install = Installation::new();
    let root = install.root();
    let store = Store::open(&root).unwrap();
    let _running = store.lock().unwrap();
    let peer = Fixture::start(Mode::Healthy).await;
    stage_update(&store, &peer.github, false).await.unwrap();
    assert_eq!(peer.peer.downloads.load(Ordering::Relaxed), 0);
    stage_update(&store, &peer.github, true).await.unwrap();
    assert_eq!(store.current().unwrap(), OLD);
    assert_eq!(peer.peer.downloads.load(Ordering::Relaxed), 1);
    let policy = Policy {
        auto: false,
        ..automatic()
    };
    startup(&store, OLD, &policy, || {
        panic!("staged update should not connect at restart")
    })
    .await
    .unwrap();
    assert_eq!(store.current().unwrap(), NEW);
    assert_eq!(store.link("previous").unwrap(), OLD);
    assert!(!root.join("staged.json").exists());
    install.check_untouched();
}

#[tokio::test]
async fn installs_an_exact_semantic_pin_and_restarts_without_network() {
    let home = tempfile::tempdir().unwrap();
    let root = home.path().join(".sculk");
    let store = Store::initialize(&root).unwrap();
    let peer = Fixture::start(Mode::VersionPin).await;
    let policy = Policy {
        version: "0.2.0".into(),
        ..automatic()
    };
    let (selected, version) = install_published(&store, &policy, || Ok(peer.github.clone()))
        .await
        .unwrap();
    assert_eq!(selected, NEW);
    assert_eq!(version.unwrap().label(), "v0.2.0");
    assert_eq!(store.label(NEW).unwrap(), "v0.2.0");
    assert_eq!(peer.peer.downloads.load(Ordering::Relaxed), 1);
    startup(&store, NEW, &policy, || {
        panic!("active version pin must not resolve again")
    })
    .await
    .unwrap();

    let conflict = Policy {
        pin: OLD.into(),
        ..policy
    };
    assert!(startup(&store, NEW, &conflict, || panic!(
        "conflicting pins must not connect"
    ))
    .await
    .is_err());
    for bad in [
        "0.2",
        "02.0.0",
        "0.2.0/../../main",
        "0.2.0+dev.0.1",
        "0.2.0+dev.1.00",
    ] {
        assert!(version_tag(bad).is_err(), "{bad}");
    }
    assert_eq!(version_tag("v0.2.0+dev.9.1").unwrap(), "v0.2.0+dev.9.1");
    let peer = Fixture::start(Mode::Versioned).await;
    let development = Pin::Version("v0.2.0+dev.9.1".into());
    let candidate = peer
        .github
        .candidate(None, Some(&development), host_arch().unwrap())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(candidate.version.unwrap().label(), "v0.2.0+dev.9.1");
}

#[tokio::test]
async fn automatic_updates_require_monotonic_version_and_commit_ancestry() {
    let install = Installation::new();
    let root = install.root();
    let store = Store::open(&root).unwrap();
    let previous = ReleaseVersion {
        version: "0.2.0".into(),
        build_number: 8,
        run_attempt: 1,
        stable: true,
    };
    write_version(&store.release(OLD).unwrap(), Some(&previous)).unwrap();
    for mode in [
        Mode::Healthy,
        Mode::Downgrade,
        Mode::OldBuild,
        Mode::WrongVersionManifest,
        Mode::Behind,
    ] {
        let peer = Fixture::start(mode).await;
        assert!(stage_update(&store, &peer.github, true).await.is_err());
        assert_eq!(store.current().unwrap(), OLD);
        assert_eq!(peer.peer.downloads.load(Ordering::Relaxed), 0);
    }
    let peer = Fixture::start(Mode::Versioned).await;
    let outcome = stage_update(&store, &peer.github, true).await.unwrap();
    assert_eq!(outcome.available.as_deref(), Some("v0.2.0+dev.9.1"));
    assert!(outcome.staged);
    assert_eq!(store.current().unwrap(), OLD);
    startup(&store, OLD, &automatic(), || {
        panic!("verified staged update should stay offline")
    })
    .await
    .unwrap();
    assert_eq!(store.label(NEW).unwrap(), "v0.2.0+dev.9.1");
    assert_eq!(store.rollback().unwrap(), OLD);
    assert_eq!(store.label(OLD).unwrap(), "v0.2.0");
    install.check_untouched();
}

#[tokio::test]
async fn pins_another_build_of_the_same_commit_without_discarding_the_archive() {
    let home = tempfile::tempdir().unwrap();
    let root = home.path().join(".sculk");
    let store = Store::initialize(&root).unwrap();
    let policy = Policy {
        version: "v0.2.0".into(),
        ..automatic()
    };
    let stable = Fixture::start(Mode::VersionPin).await;
    install_published(&store, &policy, || Ok(stable.github.clone()))
        .await
        .unwrap();
    let old = store.root.join("releases").join(format!(".legacy-{NEW}"));
    fs::create_dir(&old).unwrap();
    fs::write(old.join("sculk"), b"original source build").unwrap();
    let newer = Fixture::start(Mode::Versioned).await;
    let policy = Policy {
        version: "v0.2.0+dev.9.1".into(),
        ..automatic()
    };
    startup(&store, NEW, &policy, || Ok(newer.github.clone()))
        .await
        .unwrap();
    assert_eq!(store.label(NEW).unwrap(), "v0.2.0+dev.9.1");
    assert_eq!(
        fs::read(old.join("sculk")).unwrap(),
        b"original source build"
    );
}
