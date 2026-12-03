#![cfg(all(unix, feature = "web"))]

use std::{
    fs::{self, OpenOptions},
    io::Write,
    os::unix::fs::{symlink, PermissionsExt},
    path::Path,
    process::{Command, Output, Stdio},
};

const FIXTURE: &str = "  synthetic panel password  ";

fn panel(directory: &Path, configuration: &Path, args: &[&str], input: &[u8]) -> Output {
    let mut process = Command::new(env!("CARGO_BIN_EXE_sculk"))
        .current_dir(directory)
        .arg("--config")
        .arg(configuration)
        .args(["panel", "password"])
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    if let Err(error) = process.stdin.take().unwrap().write_all(input) {
        assert_eq!(error.kind(), std::io::ErrorKind::BrokenPipe);
    }
    process.wait_with_output().unwrap()
}

#[test]
fn starts_with_no_verifier_and_creates_owner_private_state_for_the_selected_configuration() {
    let home = tempfile::tempdir().unwrap();
    let config = Path::new("other/instance.toml");
    fs::create_dir(home.path().join("other")).unwrap();
    fs::write(home.path().join(config), "[bot]\nscripts = \"missing\"\n").unwrap();
    let private = home.path().join("other/private");
    let verifier = private.join("web-admin.json");
    let status = panel(home.path(), config, &["status"], b"");
    assert!(status.status.success());
    assert_eq!(
        status.stdout,
        b"Administrator password is not configured.\n"
    );
    assert!(!private.exists());

    let input = format!("{FIXTURE}\r\n");
    let set = panel(home.path(), config, &["set", "--stdin"], input.as_bytes());
    assert!(set.status.success(), "{:?}", set.stderr);
    assert_eq!(set.stdout, b"Administrator password saved.\n");
    assert!(set.stderr.is_empty());
    assert_eq!(
        fs::metadata(&private).unwrap().permissions().mode() & 0o777,
        0o700
    );
    assert_eq!(
        fs::metadata(&verifier).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert_eq!(
        fs::metadata(private.join("web.lock"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
    let original = fs::read(&verifier).unwrap();
    assert!(!String::from_utf8_lossy(&original).contains(FIXTURE));
    let stored: serde_json::Value = serde_json::from_slice(&original).unwrap();
    assert_eq!(stored["version"], 1);
    assert_eq!(stored["salt"].as_str().unwrap().len(), 64);
    assert_eq!(stored["verifier"].as_array().unwrap().len(), 32);
    assert!(!home.path().join("private").exists());
    assert_eq!(
        panel(home.path(), config, &["status"], b"").stdout,
        b"Administrator password is configured.\n"
    );

    for invalid in [
        b"short\n".as_slice(),
        b"otherwise long enough\nsecond line\n",
        &[255],
        &[b'x'; 259],
    ] {
        let declined = panel(home.path(), config, &["set", "--stdin"], invalid);
        assert!(!declined.status.success());
        assert!(declined.stdout.is_empty());
        assert_eq!(fs::read(&verifier).unwrap(), original);
    }
    let argv = panel(home.path(), config, &["set", FIXTURE], b"");
    assert!(!argv.status.success());
    assert!(!String::from_utf8_lossy(&argv.stderr).contains(FIXTURE));
    assert_eq!(fs::read(&verifier).unwrap(), original);
}

#[test]
fn a_running_owner_blocks_both_password_changes_but_allows_status() {
    let home = tempfile::tempdir().unwrap();
    let config = Path::new("sculk.toml");
    fs::write(home.path().join(config), "").unwrap();
    assert!(
        panel(home.path(), config, &["set", "--stdin"], FIXTURE.as_bytes())
            .status
            .success()
    );
    let verifier = home.path().join("private/web-admin.json");
    let original = fs::read(&verifier).unwrap();
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .open(home.path().join("private/web.lock"))
        .unwrap();
    lock.try_lock().unwrap();
    for args in [&["set", "--stdin"][..], &["reset"][..]] {
        let refused = panel(home.path(), config, args, b"updated synthetic fixture");
        assert!(!refused.status.success());
        assert!(String::from_utf8_lossy(&refused.stderr).contains("Stop the web panel"));
    }
    assert_eq!(
        panel(home.path(), config, &["status"], b"").stdout,
        b"Administrator password is configured.\n"
    );
    assert_eq!(fs::read(&verifier).unwrap(), original);
    drop(lock);
    assert!(panel(
        home.path(),
        config,
        &["set", "--stdin"],
        b"updated synthetic fixture"
    )
    .status
    .success());
    assert_ne!(fs::read(&verifier).unwrap(), original);
    assert_eq!(
        fs::metadata(&verifier).unwrap().permissions().mode() & 0o777,
        0o600
    );
}

#[test]
fn a_linked_verifier_is_refused_without_touching_its_target() {
    let home = tempfile::tempdir().unwrap();
    let config = Path::new("sculk.toml");
    fs::write(home.path().join(config), "").unwrap();
    let private = home.path().join("private");
    fs::create_dir(&private).unwrap();
    fs::set_permissions(&private, fs::Permissions::from_mode(0o700)).unwrap();
    let target = home.path().join("target");
    fs::write(&target, "fixture target contents").unwrap();
    let verifier = private.join("web-admin.json");
    symlink(&target, &verifier).unwrap();
    assert!(
        !panel(home.path(), config, &["set", "--stdin"], FIXTURE.as_bytes())
            .status
            .success()
    );
    assert!(!panel(home.path(), config, &["status"], b"")
        .status
        .success());
    assert!(fs::symlink_metadata(verifier).unwrap().is_symlink());
    assert_eq!(
        fs::read_to_string(target).unwrap(),
        "fixture target contents"
    );
}
