//! The hosting console is a local operator interface. It never reads passwords.
use super::{
    activate_runtime, job, parse_room_id, script_diagnostics, session::Controller, Activate, State,
};
use crate::{
    admin_command::{self, Command, Invocation},
    common, script_commands, Host, Result,
};
use serde_json::json;
use std::sync::Arc;
use tokio::sync::mpsc;

pub(super) async fn run(
    state: Arc<State>,
    mut input: mpsc::Receiver<Option<String>>,
    server: tokio::runtime::Handle,
) {
    while let Some(line) = input.recv().await {
        let result = if let Some(line) = line {
            let line = line.trim_end();
            if line.is_empty() {
                continue;
            }
            execute(&state, line, &server).await
        } else {
            Err("invalid or oversized console line".into())
        };
        if let Err(error) = result {
            eprintln!("sculk: {error}");
        }
    }
}

pub(super) async fn execute(
    state: &Arc<State>,
    line: &str,
    server: &tokio::runtime::Handle,
) -> Result<()> {
    let words = admin_command::tokenize(line)?;
    let args = words.iter().map(String::as_str).collect::<Vec<_>>();
    let invocation = admin_command::resolve(&args)?;
    if common(invocation)? {
        return Ok(());
    }
    let Invocation {
        command,
        action,
        args,
    } = invocation;
    match (command, action, args) {
        (Command::Status, "", []) => {
            let state = state.clone();
            let status = tokio::task::spawn_blocking(move || super::status(&state, 0)).await?;
            println!("{status}");
        }
        (Command::Account, "status" | "recovery", []) => {
            let state = state.clone();
            let report = tokio::task::spawn_blocking(move || {
                if action == "recovery" { super::account_recovery(&state) }
                else { super::account_report(&state, 0) }
            }).await?;
            println!("{report}");
        }
        (Command::Protocol, "status" | "monitor" | "stats", []) => {
            let mut report = state.coordinator.get().map_or_else(
                || json!({"stage":"not-started","entries":[]}),
                |job| job.diagnostics(None),
            );
            if action != "monitor" {
                report.as_object_mut().expect("diagnostic object").remove("entries");
            }
            println!("{report}");
        }
        (Command::Rooms, "list" | "info", [] | [_]) => {
            let room = match (action, args) {
                ("list", []) => None,
                ("info", [id]) => Some(parse_room_id(id).map_err(|error| error.1)?),
                ("info", []) => Some(job(state).map_err(|error| error.1)?.room().ok_or("no verified room selected")?),
                _ => return Err("use sculk rooms list or sculk rooms info [ROOM_ID]".into()),
            };
            let job = job(state).map_err(|error| error.1)?;
            println!("{}", job.console_rooms(room).map_err(|error| error.1)?);
        }
        (Command::Doctor | Command::Script, "check" | "", [] | ["--json"]) => {
            if command == Command::Doctor {
                admin_command::empty(args)?;
            }
            let state = state.clone();
            let result = tokio::task::spawn_blocking(move || script_diagnostics(&state)).await?;
            println!("{result}");
        }
        (Command::Script, "list", []) => {
            let state = state.clone();
            let names = tokio::task::spawn_blocking(move || state.files.scripts.scripts()).await??;
            for name in names {
                println!("{}", name.escape_debug());
            }
        }
        (Command::Script, "commands", [] | ["--all"]) => {
            let hidden = !args.is_empty();
            let state = state.clone();
            tokio::task::spawn_blocking(move || -> Result<()> {
                let host = Host {config: state.runtime_config()?, directory: &state.root};
                let (_, program) = super::installed_snapshot(&host, &state.files.scripts, Arc::default())?;
                script_commands(&program, hidden);
                Ok(())
            }).await??;
        }
        (Command::Account, "check", []) => {
            let state = state.clone();
            println!("{}", tokio::task::spawn_blocking(move || super::validate_profile(&state)).await?);
        }
        (Command::Account, "login", _) => return Err("authorize KakaoTalk in the browser. The running console never accepts account credentials.".into()),
        (Command::Password, "status", []) => super::password::print_status(!state.admin.bootstrap_required()),
        (Command::Password, "set", []) => {
            if state.admin.bootstrap_required() {
                issue_token(state)?;
            } else {
                println!("Use Configuration → Administrator password in the browser. If locked out, use sculk password reset in this private console.");
            }
        }
        (Command::Password, "reset", []) => issue_token(state)?,
        (Command::Password, _, _) => return Err("the running console accepts no password arguments or stdin secrets. Use the browser.".into()),
        (Command::Bot, _, _) | (Command::Account, "disconnect" | "preflight", _) | (Command::Script, "reload", _) => {
            let _changes = state.changes.try_lock().map_err(|_| "another management change is in progress")?;
            match (command, action, args) {
                (Command::Account, "preflight", ["--confirm"]) => {
                    let _runtime = server.enter();
                    super::preflight(state.clone()).map_err(|error| error.1)?;
                    println!("Network preflight started. See sculk status.");
                }
                (Command::Account, "preflight", _) => return Err("use sculk auth preflight --confirm for the saved profile".into()),
                (Command::Account, "disconnect", []) => {
                    job(state).map_err(|error| error.1)?.cancel();
                    println!("Account disconnect requested.");
                }
                (Command::Script, "reload", []) => {
                    let job = job(state).map_err(|error| error.1)?;
                    job.check_controller(Controller::Console).map_err(|error| error.1)?;
                    job.reload().map_err(|error| error.1)?;
                    println!("Script reload requested. See sculk status for the result.");
                }
                (Command::Bot, "start", args) => {
                    let rooms = (!args.is_empty()).then(|| args.iter().map(|id| (*id).to_string()).collect());
                    activate_runtime(state, Controller::Console, Activate {
                        writes: false, confirm: true, trigger: None, rooms,
                    }).map_err(|error| error.1)?;
                    println!("Read-only bot start requested.");
                }
                (Command::Bot, "stop", []) => {
                    job(state).map_err(|error| error.1)?.stop(Controller::Console).map_err(|error| error.1)?;
                    println!("Bot stop requested. The account remains connected if healthy.");
                }
                (Command::Bot, "restart", []) => {
                    job(state).map_err(|error| error.1)?.restart_read_only().map_err(|error| error.1)?;
                    println!("Read-only bot restart requested on the current connection.");
                }
                _ => return Err("invalid command arguments. Use sculk help.".into()),
            }
        }
        (Command::Update, _, []) => {
            #[cfg(target_os = "linux")]
            crate::panel_release::console_update(action == "apply").await?;
            #[cfg(not(target_os = "linux"))]
            return Err("startup updates require a managed Linux deployment".into());
        }
        _ => return Err(admin_command::unavailable(invocation)),
    }
    Ok(())
}

fn issue_token(state: &State) -> Result<()> {
    let _changes = state
        .changes
        .try_lock()
        .map_err(|_| "another management change is in progress")?;
    let token = state.admin.issue_setup()?;
    println!(
        "Private console only. Administrator setup token (5 minutes, one use): {}",
        *token
    );
    Ok(())
}
