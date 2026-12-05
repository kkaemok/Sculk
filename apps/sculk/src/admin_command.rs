//! Registry shared by argv and the in-process administrative consoles.
use crate::Result;
use std::fmt::Write as _;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Command {
    Help,
    Init,
    Status,
    Doctor,
    Version,
    Syntax,
    Script,
    Run,
    Web,
    Password,
    Account,
    Rooms,
    Protocol,
    Bot,
    Update,
    Release,
}

#[derive(Clone, Copy)]
pub(crate) struct Invocation<'a> {
    pub command: Command,
    pub action: &'static str,
    pub args: &'a [&'a str],
}

struct Spec {
    path: &'static str,
    command: Command,
    action: &'static str,
    args: &'static str,
    availability: &'static str,
}

macro_rules! specs {
    ($( $path:literal, $command:ident, $action:literal, $args:literal, $availability:literal; )*) => {
        &[$(Spec {path:$path, command:Command::$command, action:$action, args:$args, availability:$availability},)*]
    };
}

const SPECS: &[Spec] = specs![
    "help", Help, "", "[COMMAND]", "all modes";
    "version", Version, "", "", "all modes";
    "status", Status, "", "", "all modes";
    "doctor", Doctor, "", "", "all modes";
    "init", Init, "", "", "native CLI, before starting";
    "syntax list", Syntax, "list", "[--category CATEGORY]", "all modes";
    "syntax search", Syntax, "search", "QUERY", "all modes";
    "syntax info", Syntax, "info", "NAME", "all modes";
    "syntax export", Syntax, "export", "--format json", "all modes";
    "script list", Script, "list", "", "all modes";
    "script check", Script, "check", "[--json]", "all modes";
    "script commands", Script, "commands", "[--all]", "all modes";
    "script reload", Script, "reload", "", "running console";
    "password set", Password, "set", "[--stdin]", "native CLI with panel stopped, or browser instructions in web console";
    "password reset", Password, "reset", "", "private terminal with panel stopped, or recovery token in web console";
    "password status", Password, "status", "", "native CLI and web console";
    "bot start", Bot, "start", "[ROOM_ID ...]", "web console, read-only on the verified connection";
    "bot stop", Bot, "stop", "", "web console";
    "bot restart", Bot, "restart", "", "web console, read-only on the same healthy connection";
    "account status", Account, "status", "", "all modes";
    "account recovery status", Account, "recovery", "[PRIVATE_JSON]", "native CLI and running web/live consoles, read only";
    "account disconnect", Account, "disconnect", "", "web and live consoles";
    "auth check", Account, "check", "[PRIVATE_JSON]", "native CLI and web console";
    "auth preflight", Account, "preflight", "PRIVATE_JSON | --confirm", "native CLI or approved web console probe";
    "auth login", Account, "login", "PRIVATE_JSON [OWNER_OPTIONS]", "private terminal or browser approval";
    "rooms list", Rooms, "list", "[PRIVATE_JSON]", "native CLI and web console";
    "rooms info", Rooms, "info", "[PRIVATE_JSON | ROOM_ID]", "native CLI and web console";
    "protocol status", Protocol, "status", "[PRIVATE_JSON]", "native CLI and running web/live consoles";
    "protocol monitor", Protocol, "monitor", "[PRIVATE_JSON [OWNER_OPTIONS]]", "native CLI and running web/live consoles";
    "protocol stats", Protocol, "stats", "[PRIVATE_JSON [OWNER_OPTIONS]]", "native CLI and running web/live consoles";
    "web", Web, "", "", "native CLI, starts web runtime";
    "run --offline", Run, "offline", "[--schedule]", "native CLI, starts offline runtime";
    "run --live", Run, "live", "PRIVATE_JSON [OWNER_OPTIONS]", "native CLI, requires owner approval";
    "run --live-service", Run, "live-service", "PRIVATE_JSON [OWNER_OPTIONS]", "native CLI, requires staged service approval";
    "update check", Update, "check", "", "managed Linux deployment";
    "update apply", Update, "apply", "", "managed Linux deployment, stages for the next restart";
    "update rollback", Update, "rollback", "", "restore the previous verified release for the next restart";
    "update resume", Update, "resume", "", "resume startup updates after rollback";
    "panel-release probe", Release, "probe", "[COMMIT]", "";
];

const ALIASES: &[(&str, &str)] = &[
    ("--help", "help"),
    ("panel-release rollback", "update rollback"),
    ("panel-release resume", "update resume"),
    ("-h", "help"),
    ("--version", "version"),
    ("-V", "version"),
    ("auth status", "account status"),
    ("run --web", "web"),
    ("panel password set", "password set"),
    ("panel password reset", "password reset"),
    ("panel password status", "password status"),
    ("panel password --help", "help password"),
    ("panel password -h", "help password"),
];

pub(crate) fn resolve<'a>(args: &'a [&'a str]) -> Result<Invocation<'a>> {
    if args.is_empty() {
        return Ok(Invocation {
            command: Command::Help,
            action: "",
            args,
        });
    }
    let mut best = None;
    for spec in SPECS {
        if let Some(rest) = tail(spec.path, args) {
            if best
                .as_ref()
                .is_none_or(|(_, len)| spec.path.split_ascii_whitespace().count() > *len)
            {
                best = Some((
                    Invocation {
                        command: spec.command,
                        action: spec.action,
                        args: rest,
                    },
                    args.len() - rest.len(),
                ));
            }
        }
    }
    for &(alias, canonical) in ALIASES {
        if let Some(rest) = tail(alias, args) {
            if canonical == "help password" {
                if !rest.is_empty() {
                    return Err("unexpected argument. Use sculk help password.".into());
                }
                return Ok(Invocation {
                    command: Command::Help,
                    action: "password",
                    args: rest,
                });
            }
            let spec = SPECS
                .iter()
                .find(|spec| spec.path == canonical)
                .expect("registered alias");
            return Ok(Invocation {
                command: spec.command,
                action: spec.action,
                args: rest,
            });
        }
    }
    best.map(|(invocation, _)| invocation)
        .ok_or_else(|| "unknown command. Use sculk help.".into())
}

fn tail<'a>(prefix: &str, args: &'a [&'a str]) -> Option<&'a [&'a str]> {
    let mut rest = args;
    for word in prefix.split_ascii_whitespace() {
        let (first, next) = rest.split_first()?;
        if word != *first {
            return None;
        }
        rest = next;
    }
    Some(rest)
}

pub(crate) fn help(invocation: Invocation<'_>) -> Result<String> {
    let mut output = String::new();
    let requested = if invocation.action.is_empty() {
        if invocation.args.len() > 3 {
            return Err("use sculk help [COMMAND]".into());
        }
        invocation.args.join(" ")
    } else {
        invocation.action.to_owned()
    };
    let requested = requested.strip_prefix("panel ").unwrap_or(&requested);
    let mut any = false;
    for spec in SPECS.iter().filter(|spec| !spec.availability.is_empty()) {
        if requested.is_empty()
            || spec.path == requested
            || spec
                .path
                .strip_prefix(requested)
                .is_some_and(|suffix| suffix.starts_with(' '))
        {
            writeln!(
                &mut output,
                "sculk {}{}{}  ({})",
                spec.path,
                if spec.args.is_empty() { "" } else { " " },
                spec.args,
                spec.availability
            )?;
            any = true;
        }
    }
    if !any {
        return Err("no matching command. Use sculk help.".into());
    }
    if requested.is_empty() {
        writeln!(&mut output,"Native CLI: --config PATH precedes the command. In a running console, begin every administrative line with sculk.")?;
        writeln!(&mut output,"Legacy offline controls (:reload, :list, :room, :status, :quit) and synthetic fixture events remain available.")?;
    }
    if requested == "password" {
        writeln!(&mut output,"Legacy alias: sculk panel password. Never type a password in a hosting console; use the browser.")?;
    }
    Ok(output)
}

pub(crate) fn version() -> String {
    use crate::build_version;
    format!(
        "Sculk {} ({}/{}){}{}\n",
        build_version::display(),
        std::env::consts::OS,
        std::env::consts::ARCH,
        build_version::BUILD
            .zip(build_version::ATTEMPT)
            .map_or_else(String::new, |(build, attempt)| format!(
                " build {build}.{attempt}"
            )),
        build_version::COMMIT.map_or_else(String::new, |commit| format!(" commit {commit}"))
    )
}

#[cfg(feature = "web")]
pub(crate) fn browser_commands() -> impl Iterator<Item = &'static str> {
    SPECS
        .iter()
        .filter(|spec| browser_available(spec.command, spec.action))
        .map(|spec| spec.path)
}

#[cfg(feature = "web")]
pub(crate) fn browser_available(command: Command, action: &str) -> bool {
    match command {
        Command::Init | Command::Run | Command::Web | Command::Release => false,
        Command::Password => action == "status",
        Command::Account => action != "login",
        _ => true,
    }
}

#[cfg(feature = "web")]
pub(crate) fn history_path(invocation: Invocation<'_>) -> Option<&'static str> {
    if !invocation.args.is_empty() {
        return None;
    }
    SPECS
        .iter()
        .find(|spec| {
            spec.command == invocation.command
                && spec.action == invocation.action
                && browser_available(spec.command, spec.action)
        })
        .map(|spec| spec.path)
}

pub(crate) fn empty(args: &[&str]) -> Result<()> {
    if !args.is_empty() {
        return Err("unexpected argument. Use sculk help for command syntax.".into());
    }
    Ok(())
}

pub(crate) fn unavailable(invocation: Invocation<'_>) -> Box<dyn std::error::Error + Send + Sync> {
    let spec = SPECS
        .iter()
        .find(|spec| spec.command == invocation.command && spec.action == invocation.action);
    match spec {
        Some(spec) if !spec.availability.is_empty() => format!(
            "invalid arguments or unavailable in this mode. Use sculk help {} ({})",
            spec.path, spec.availability
        )
        .into(),
        _ => "command unavailable in this mode".into(),
    }
}

pub(crate) const MAX_LINE: usize = 16_384;

pub(crate) fn is_command(line: &str) -> bool {
    line == "sculk"
        || line
            .strip_prefix("sculk")
            .is_some_and(|rest| rest.starts_with(char::is_whitespace))
}

pub(crate) fn tokenize(line: &str) -> Result<Vec<String>> {
    if line.len() > MAX_LINE || line.chars().any(|c| c.is_control() && c != '\t') {
        return Err("invalid console line".into());
    }
    if !is_command(line) {
        return Err("administrative commands must begin with sculk".into());
    }
    let mut tokens = Vec::new();
    let mut word = String::new();
    let mut quote = None;
    let mut escaped = false;
    let mut started = false;
    for ch in line["sculk".len()..].chars() {
        if escaped {
            word.push(ch);
            escaped = false;
        } else if ch == '\\' && quote != Some('\'') {
            started = true;
            escaped = true;
        } else if let Some(delimiter) = quote {
            if ch == delimiter {
                quote = None;
            } else {
                word.push(ch);
            }
        } else if matches!(ch, '"' | '\'') {
            started = true;
            quote = Some(ch);
        } else if ch.is_whitespace() {
            if started {
                tokens.push(std::mem::take(&mut word));
            }
            started = false;
        } else {
            started = true;
            word.push(ch);
        }
    }
    if quote.is_some() || escaped {
        return Err("unfinished quote or escape in console command".into());
    }
    if started {
        tokens.push(word);
    }
    if tokens.len() > 64 {
        return Err("too many console arguments".into());
    }
    Ok(tokens)
}

#[cfg(all(unix, feature = "live-validation"))]
fn input() -> std::io::Result<tokio::sync::mpsc::Receiver<Option<String>>> {
    use rustix::event::{poll, PollFd, PollFlags, Timespec};
    use std::io;
    let (tx, rx) = tokio::sync::mpsc::channel(4);
    // Use the OS descriptor instead of Tokio's stdin. A panel may keep its
    // pipe open after SIGTERM, so the runtime must never wait for a read.
    std::thread::Builder::new()
        .name("sculk-console-input".into())
        .spawn(move || {
            let source = io::stdin();
            let mut chunk = [0; 1024];
            let mut line = Vec::new();
            let mut oversized = false;
            let send = |line: &mut Vec<u8>, oversized| {
                if line.last() == Some(&b'\r') {
                    line.pop();
                }
                let message = if oversized {
                    None
                } else {
                    String::from_utf8(std::mem::take(line)).ok()
                };
                line.clear();
                tx.blocking_send(message).is_ok()
            };
            while !tx.is_closed() {
                let mut ready = [PollFd::new(&source, PollFlags::IN)];
                let timeout = Timespec {
                    tv_sec: 0,
                    tv_nsec: 200_000_000,
                };
                match poll(&mut ready, Some(&timeout)) {
                    Ok(0) | Err(rustix::io::Errno::INTR) => continue,
                    Err(_) => break,
                    Ok(_) => {}
                }
                match rustix::io::read(&source, &mut chunk) {
                    Ok(0) => {
                        if !line.is_empty() || oversized {
                            send(&mut line, oversized);
                        }
                        break;
                    }
                    Ok(size) => {
                        for &byte in &chunk[..size] {
                            if byte == b'\n' {
                                if !send(&mut line, oversized) {
                                    return;
                                }
                                oversized = false;
                            } else if line.len() < MAX_LINE {
                                line.push(byte);
                            } else {
                                oversized = true;
                            }
                        }
                    }
                    Err(rustix::io::Errno::INTR | rustix::io::Errno::AGAIN) => continue,
                    Err(_) => break,
                }
            }
        })?;
    Ok(rx)
}

#[cfg(all(unix, feature = "live-validation"))]
pub(crate) fn spawn<F, Task>(run: F) -> Result<tokio::sync::watch::Sender<bool>>
where
    F: FnOnce(tokio::sync::mpsc::Receiver<Option<String>>) -> Task + Send + 'static,
    Task: std::future::Future<Output = ()> + 'static,
{
    let input = input()?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let (stop, mut cancel) = tokio::sync::watch::channel(false);
    std::thread::Builder::new()
        .name("sculk-console".into())
        .spawn(move || {
            runtime.block_on(async {
                tokio::select! {
                    _ = cancel.changed() => {},
                    _ = run(input) => {},
                }
            });
        })?;
    Ok(stop)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn quotes_legacy_aliases_and_prefix_only() {
        let parsed = tokenize(r#"sculk syntax search "한글 검색" '🙂 값' \"quoted\""#).unwrap();
        assert_eq!(
            parsed,
            ["syntax", "search", "한글 검색", "🙂 값", "\"quoted\""]
        );
        assert_eq!(
            resolve(&["panel", "password", "set", "--stdin"])
                .unwrap()
                .args,
            ["--stdin"]
        );
        assert_eq!(resolve(&["run", "--web"]).unwrap().command, Command::Web);
        assert_eq!(resolve(&["--version"]).unwrap().command, Command::Version);
        assert!(tokenize("sculk help 'broken").is_err());
        assert!(tokenize("sculkhelp").is_err());
        assert!(tokenize("reset").is_err());
        assert!(tokenize("sculk \0").is_err());
    }
}
