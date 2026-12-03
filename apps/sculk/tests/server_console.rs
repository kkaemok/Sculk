#![cfg(all(unix, feature = "web"))]

use std::{
    fs,
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    process::{Child, Command, Stdio},
    sync::mpsc,
    time::{Duration, Instant},
};

struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn web_console_serves_unbuffered_piped_commands_and_remains_up_at_eof() {
    let home = tempfile::tempdir().unwrap();
    fs::create_dir(home.path().join("scripts")).unwrap();
    fs::write(
        home.path().join("scripts/한글.sc"),
        "command ping:\n    trigger:\n        reply \"안녕\"\n",
    )
    .unwrap();
    let address = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    fs::write(
        home.path().join("sculk.toml"),
        format!("[web]\nenabled=true\nport={}\n", address.port()),
    )
    .unwrap();
    let mut server = Server(
        Command::new(env!("CARGO_BIN_EXE_sculk"))
            .current_dir(home.path())
            .arg("web")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let output = server.0.stdout.take().unwrap();
    let (lines, rx) = mpsc::channel();
    let reader = std::thread::spawn(move || {
        for line in BufReader::new(output)
            .lines()
            .map_while(std::result::Result::ok)
        {
            if lines.send(line).is_err() {
                break;
            }
        }
    });
    let wait_for = |fragment: &str| {
        let deadline = Instant::now() + Duration::from_secs(10);
        while let Ok(line) = rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            if line.contains(fragment) {
                return;
            }
        }
        panic!("expected console output was not received: {fragment}");
    };
    wait_for("Sculk Web listening");
    let mut input = server.0.stdin.take().unwrap();
    input
        .write_all(b"sculk syntax search \"unterminated\nsculk script list\nsculk status\n")
        .unwrap();
    wait_for("한글.sc");
    wait_for("\"operation\":null");
    drop(input);

    let mut socket = std::net::TcpStream::connect(address).unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    write!(
        socket,
        "GET /api/bootstrap HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut status = String::new();
    BufReader::new(socket).read_line(&mut status).unwrap();
    assert!(status.starts_with("HTTP/1.1 200"));
    assert!(server.0.try_wait().unwrap().is_none());

    let pid = rustix::process::Pid::from_raw(i32::try_from(server.0.id()).unwrap()).unwrap();
    rustix::process::kill_process(pid, rustix::process::Signal::TERM).unwrap();
    wait_for("Sculk Web stopped");
    assert!(server.0.wait().unwrap().success());
    reader.join().unwrap();
}
