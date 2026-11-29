use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Command, Output, Stdio},
};

fn command(dir: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_sculk"));
    cmd.current_dir(dir);
    cmd
}

fn run(dir: &Path, input: &[u8]) -> Output {
    let mut child = command(dir)
        .args(["run", "--offline"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let write = child.stdin.take().unwrap().write_all(input);
    let output = child.wait_with_output().unwrap();
    if let Err(error) = write {
        assert!(
            !output.status.success() && error.kind() == std::io::ErrorKind::BrokenPipe,
            "{error}: {output:?}"
        );
    }
    output
}

#[test]
fn installs_runs_both_extensions_and_reloads_with_rollback() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    assert!(command(root).arg("init").status().unwrap().success());
    fs::write(
        root.join("scripts/native.sc"),
        "command more:\n    trigger:\n        reply \"More\"\n",
    )
    .unwrap();
    assert!(command(root)
        .args(["script", "check"])
        .status()
        .unwrap()
        .success());
    let script = root.join("scripts/chat.sculk");
    let mut child = command(root)
        .args(["run", "--offline"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let mut read = || {
        let mut line = String::new();
        assert!(output.read_line(&mut line).unwrap() > 0);
        line
    };
    assert!(read().contains("offline mode"));
    input.write_all(b"!ping\n/more\n").unwrap();
    assert_eq!(read().trim(), "Bot (mock): Pong!");
    assert_eq!(read().trim(), "Bot (mock): More");

    fs::write(&script, "not a declaration").unwrap();
    input.write_all(b":reload\n!ping\n").unwrap();
    assert_eq!(read().trim(), "Bot (mock): Pong!");

    fs::write(
        &script,
        "command ping:\n    trigger:\n        reply \"Updated\"\n",
    )
    .unwrap();
    input.write_all(b":reload\n!ping\n:quit\n").unwrap();
    assert_eq!(read().trim(), "Scripts reloaded.");
    assert_eq!(read().trim(), "Bot (mock): Updated");
    drop(input);
    assert!(child.wait().unwrap().success());
}

#[test]
#[cfg(unix)]
fn sqlite_survives_restart_and_refuses_corruption() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    assert!(command(root).arg("init").status().unwrap().success());
    let config = root.join("sculk.toml");
    fs::write(
        &config,
        fs::read_to_string(&config)
            .unwrap()
            .replace("enabled = false", "enabled = true"),
    )
    .unwrap();
    for counter in 1..=2 {
        let output = run(root, b"!count\n");
        assert!(output.status.success(), "{output:?}");
        assert!(String::from_utf8(output.stdout)
            .unwrap()
            .contains(&format!("Counter: {counter}")));
    }
    let state = root.join("data/sculk.db");
    fs::write(state, "not sqlite").unwrap();
    assert!(!run(root, b"!count\n").status.success());
}

#[cfg(unix)]
#[test]
fn sqlite_migrates_legacy_counters_and_restores_exact_typed_state_per_room() {
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    assert!(command(root).arg("init").status().unwrap().success());
    fs::write(
        root.join("sculk.toml"),
        "[storage]\nenabled = true\n[[rooms]]\nid = 1\n[[rooms]]\nid = 2\n",
    )
    .unwrap();
    fs::DirBuilder::new()
        .mode(0o700)
        .create(root.join("data"))
        .unwrap();
    let db = root.join("data/sculk.db");
    fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&db)
        .unwrap();
    let database = rusqlite::Connection::open(&db).unwrap();
    database
        .execute_batch(
            "CREATE TABLE counters (name TEXT PRIMARY KEY NOT NULL, value INTEGER NOT NULL) STRICT;
        INSERT INTO counters VALUES ('fixture', 42);
        PRAGMA user_version=1;",
        )
        .unwrap();
    drop(database);
    fs::write(
        root.join("scripts/state.sc"),
        r#"
command store:
    trigger:
        set {state::text::room::greeting} to "한글 😀"
        set {state::integer-list::values} to integer-list(9223372036854775807)
        set {state::boolean-map::flags} to put(boolean-map(), "valid", true)
command state:
    trigger:
        if get({state::boolean-map::flags}, "valid"):
            set {_greeting} to state-or({state::text::room::greeting}, "missing")
            set {_value} to item({state::integer-list::values}, 0)
            reply "%{_greeting}%:%{_value}%:%{global::fixture}%"
"#,
    )
    .unwrap();
    let written = run(root, b"!store\n");
    assert!(written.status.success(), "{written:?}");
    let restored = run(root, b"!state\n:room 2\n!state\n");
    assert!(restored.status.success(), "{restored:?}");
    let restored = String::from_utf8(restored.stdout).unwrap();
    assert!(
        restored.contains("Bot (mock): 한글 😀:9223372036854775807:42"),
        "{restored}"
    );
    assert!(
        restored.contains("Bot (mock): missing:9223372036854775807:42"),
        "{restored}"
    );
}

#[test]
fn room_prefix_and_permission_rules_share_the_script_command_registry() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    assert!(command(root).arg("init").status().unwrap().success());
    fs::write(
        root.join("sculk.toml"),
        r#"
[[rooms]]
id = 1
prefixes = [">", ">>"]

[[rooms]]
id = 2
prefixes = ["봇아 "]

[[permissions]]
name = "bot.manage"

[[permissions.rules]]
sender = 2
room = 2
grant = true
"#,
    )
    .unwrap();
    fs::write(
        root.join("scripts/chat.sculk"),
        r#"command ping:
    permissions: "bot.manage"
    trigger:
        reply "Allowed"
"#,
    )
    .unwrap();
    let output = run(root, ">>ping\n:room 2\n봇아 ping\n".as_bytes());
    assert!(output.status.success(), "{output:?}");
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert_eq!(stdout.matches("Bot (mock): Allowed").count(), 1);
    assert!(String::from_utf8(output.stderr)
        .unwrap()
        .contains("Permission denied."));
}

#[test]
#[cfg(unix)]
fn opt_in_batches_keep_prior_transactions_and_flush_on_clean_eof() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    assert!(command(root).arg("init").status().unwrap().success());
    let config = root.join("sculk.toml");
    fs::write(
        &config,
        fs::read_to_string(&config)
            .unwrap()
            .replace("enabled = false", "enabled = true\ncommit_every = 3"),
    )
    .unwrap();

    let mut process = command(root)
        .args(["run", "--offline"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut writer = process.stdin.take().unwrap();
    let mut lines = BufReader::new(process.stdout.take().unwrap()).lines();
    assert!(lines.next().unwrap().unwrap().contains("offline mode"));
    for count in 1..=4 {
        writer.write_all(b"!count\n").unwrap();
        assert_eq!(
            lines.next().unwrap().unwrap(),
            format!("Bot (mock): Counter: {count}")
        );
    }
    process.kill().unwrap();
    assert!(!process.wait().unwrap().success());
    let clean = run(root, b"!count\n");
    assert!(clean.status.success(), "{clean:?}");
    assert!(String::from_utf8_lossy(&clean.stdout).contains("Counter: 4\n"));
    let restored = run(root, b"!count\n");
    assert!(restored.status.success(), "{restored:?}");
    assert!(String::from_utf8_lossy(&restored.stdout).contains("Counter: 5\n"));
}

#[cfg(all(unix, feature = "live-validation"))]
#[test]
fn a_piped_live_command_validation_stops_at_operator_authorization() {
    use std::os::unix::fs::PermissionsExt;
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    assert!(command(root).arg("init").status().unwrap().success());
    let key = root.join("test.der");
    let auth = root.join("auth.json");
    let trigger = root.join("trigger");
    let report = root.join("stages.json");
    fs::write(
        &key,
        include_bytes!("../../../tests/fixtures/documented-server-public.der"),
    )
    .unwrap();
    fs::write(&trigger, "!ping\n").unwrap();
    fs::write(&auth, format!(
        r#"{{"expected_user_id":42,"email":"fixture@example.invalid",
        "device_file":"{root}/device","server_key_file":"{root}/test.der",
        "server_key_sha256":"c64be379ff4333c91346e7d8685ab11c0ab15cf46183f5316853eb9ae4f1d3ed",
        "connection_mode":"direct","allowed_endpoints":[{{"host":"booking-loco.kakao.com","port":443}}],
        "app_version":"fixture","os_version":"13","api_level":"33","device_name":"fixture","test_room_id":2024}}"#,
        root = root.display()
    )).unwrap();
    for path in [&key, &auth, &trigger] {
        fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
    }
    let output = command(root)
        .args([
            "run",
            "--live",
            auth.to_str().unwrap(),
            "--validate-command",
            trigger.to_str().unwrap(),
            "--report",
            report.to_str().unwrap(),
        ])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(78));
    let report = fs::read_to_string(report).unwrap();
    assert!(report.contains(r#""last_stage": "account-authorization""#));
    assert!(report.contains(r#""https_authentication": false"#));
    assert!(!report.contains("fixture@example.invalid") && !report.contains("!ping"));
    assert!(!root.join("device").exists());
}

#[test]
fn room_scoped_fixtures_exercise_typed_context_options_statistics_and_messaging() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    assert!(command(root).arg("init").status().unwrap().success());
    fs::write(
        root.join("sculk.toml"),
        "[bot]\noffline_room = 9007199254740993\noffline_sender = 1\n[statistics]\nenabled = true\n[[rooms]]\nid = 9007199254740993\n",
    )
    .unwrap();
    fs::write(
        root.join("scripts/chat.sculk"),
        r#"
options:
    bot-name: "스컬크"
    prefixes: "스컬크야 "
멤버가 입장했을 때:
    "%name of event-member%님, 환영합니다!"라고 답장
on member rejoin:
    reply "다시 오셨군요!"
on member leave:
    reply "%name of event-member%님이 퇴장하셨습니다."
on bot ready:
    reply "{@bot-name} 준비 완료"
on bot join:
    reply "{@bot-name} 입장"
command 정보 <target: member = sender>:
    trigger:
        if name of arg-1 is available:
            reply "%name of arg-1%:%id of current-room%:%message count of sender%"
command 멘션 <target: member = sender>:
    trigger:
        set {_draft} to message builder
        append mention of arg-1 to {_draft}
        append "님 😀" to {_draft}
        send {_draft} to event-room
command 인용:
    trigger:
        set {_target} to event-message
        reply to {_target} with "확인"
"#,
    )
    .unwrap();
    let output = run(
        root,
        concat!(
            ":ready\n:member-add 2 둘 😀\n:member-leave 2\n:member-add 2 둘 😀\n",
            ":member-add 1 한 사람\n스컬크야 정보\n스컬크야 멘션\n스컬크야 인용\n:quit\n"
        )
        .as_bytes(),
    );
    assert!(output.status.success(), "{output:?}");
    let stdout = String::from_utf8(output.stdout).unwrap();
    for expected in [
        "스컬크 준비 완료",
        "둘 😀님, 환영합니다!",
        "둘 😀님이 퇴장하셨습니다.",
        "다시 오셨군요!",
        "한 사람:9007199254740993:1",
        "Bot (mock structured): @한 사람님 😀",
        "Bot (mock quote): 확인",
    ] {
        assert!(
            stdout.contains(expected),
            "missing {expected:?} in {stdout:?}"
        );
    }
    assert!(!stdout.contains("스컬크 입장"), "{stdout}");
}

#[test]
fn syntax_catalog_is_machine_readable_and_searches_aliases() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let output = command(root)
        .args(["syntax", "export", "--format", "json"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let catalog: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(catalog["schema_version"], 1);
    assert!(catalog["counts"]["events"].as_u64().unwrap() > 10);
    let entries = catalog["entries"].as_array().unwrap();
    assert_eq!(
        entries
            .iter()
            .filter(|entry| entry["category"] == "effects" && entry["name"] == "reply")
            .count(),
        1
    );
    let output = command(root)
        .args(["syntax", "search", "멤버가 입장했을 때"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert!(String::from_utf8(output.stdout)
        .unwrap()
        .contains("member join"));
}

#[test]
fn documented_advanced_example_compiles_and_runs() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    assert!(command(root).arg("init").status().unwrap().success());
    fs::write(root.join("sculk.toml"), "[statistics]\nenabled = true\n").unwrap();
    fs::write(
        root.join("scripts/chat.sculk"),
        include_str!("../../../examples/openchat-bot/advanced.sculk"),
    )
    .unwrap();
    let commands = command(root).args(["script", "commands"]).output().unwrap();
    assert!(commands.status.success(), "{commands:?}");
    let commands = String::from_utf8(commands.stdout).unwrap();
    assert!(
        commands.contains("/정보 [닉네임 또는 방 멤버 ID]"),
        "{commands}"
    );
    let output = run(
        root,
        ":ready\n:member-add 2 홍 길동\n안녕\n/정보\n!채팅수\n스컬크야 멘션\n".as_bytes(),
    );
    assert!(output.status.success(), "{output:?}");
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.is_empty(), "{stderr}");
    let output = String::from_utf8(output.stdout).unwrap();
    for fragment in [
        "스컬크 봇이 준비되었습니다.",
        "홍 길동님, 환영합니다!",
        "Bot (mock quote): 안녕하세요!",
        "홍 길동 · ID 2",
        "이 실행에서 관찰한 메시지: 3",
        "Bot (mock structured): @홍 길동님, 안녕하세요! 😀",
    ] {
        assert!(
            output.contains(fragment),
            "missing {fragment:?} in {output:?}"
        );
    }
}

#[test]
fn offline_scheduler_dispatches_once_and_preserves_explicit_room_scope() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    assert!(command(root).arg("init").status().unwrap().success());
    let config = root.join("sculk.toml");
    fs::write(
        &config,
        "[[rooms]]\nid = 1\n[[rooms]]\nid = 2\n[offline_schedule]\nrun_for_ms = 250\n\
         [[offline_schedule.timers]]\nroom = 2\nafter_ms = 10\n",
    )
    .unwrap();
    fs::write(
        root.join("scripts/chat.sculk"),
        "on scheduled:\n    reply \"timer=%event-timer% room=%room-id%\"\n",
    )
    .unwrap();
    let output = command(root)
        .args(["run", "--offline", "--schedule"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert_eq!(stdout.matches("Bot (mock): timer=1 room=2").count(), 1);
    assert!(stdout.contains("Events completed=1"));

    let settings = fs::read_to_string(&config).unwrap();
    fs::write(config, settings.replace("room = 2", "room = 999")).unwrap();
    assert!(!command(root)
        .args(["run", "--offline", "--schedule"])
        .status()
        .unwrap()
        .success());
}

#[test]
#[cfg(unix)]
fn local_warnings_are_permission_checked_room_scoped_and_persisted() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    assert!(command(root).arg("init").status().unwrap().success());
    fs::write(
        root.join("sculk.toml"),
        "[storage]\nenabled = true\n[[rooms]]\nid = 1\n[[rooms]]\nid = 2\n\
        [[permissions]]\nname = \"moderation.warn\"\n\
        [[permissions.rules]]\nroom = 1\nsender = 2\ngrant = true\n",
    )
    .unwrap();
    fs::write(
        root.join("scripts/chat.sculk"),
        r#"
command warning:
    trigger:
        warn sender
        add 2 to warnings of sender
        set {global::member::counter} to 9
        add 1 to {user::%sender-id%::counter}
command info:
    trigger:
        reply "%warnings of sender%:%{global::member::counter}%:%{user::%sender-id%::counter}%"
command clear:
    trigger:
        clear warnings of sender
"#,
    )
    .unwrap();
    let first = run(root, b"!warning\n!info\n:room 2\n!warning\n!info\n");
    assert!(first.status.success(), "{first:?}");
    let out = String::from_utf8(first.stdout).unwrap();
    assert!(out.contains("Bot (mock): 3:9:1"), "{out}");
    assert!(out.contains("Bot (mock): 0:9:0"), "{out}");
    let second = run(root, b"!info\n!clear\n!info\n");
    assert!(second.status.success(), "{second:?}");
    let out = String::from_utf8(second.stdout).unwrap();
    assert!(out.contains("Bot (mock): 3:9:1"), "{out}");
    assert!(out.contains("Bot (mock): 0:9:1"), "{out}");
}
