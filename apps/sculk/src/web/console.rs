//! The hosting and browser consoles use the same command parser and services.
use super::{
    activate_runtime, job, parse_room_id, script_diagnostics, session::Controller, Activate, State,
};
use crate::{
    admin_command::{self, Command, Invocation},
    common_output, script_command_output, Host, Result,
};
use serde::Serialize;
use serde_json::json;
use std::sync::Arc;
use tokio::sync::mpsc;
use zeroize::Zeroizing;

#[derive(Serialize)]
pub(super) struct Output {
    text: String,
    history: Option<&'static str>,
}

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
            execute(&state, line, Controller::Console, &server).await
        } else {
            Err("invalid or oversized console line".into())
        };
        match result {
            Ok(output) => print!("{}", output.text),
            Err(error) => eprintln!("sculk: {error}"),
        }
    }
}

pub(super) async fn execute(
    state: &Arc<State>,
    line: &str,
    controller: Controller,
    server: &tokio::runtime::Handle,
) -> Result<Output> {
    let words = Zeroizing::new(admin_command::tokenize(line)?);
    let args = words.iter().map(String::as_str).collect::<Vec<_>>();
    let invocation = admin_command::resolve(&args)?;
    if matches!(controller, Controller::Browser(_))
        && !admin_command::browser_available(invocation.command, invocation.action)
    {
        return Err("Use the Account or Settings page for authentication and passwords. Startup commands require the host.".into());
    }
    let text = command(state, invocation, controller, server).await?;
    let history = admin_command::history_path(invocation);
    Ok(Output { text, history })
}

async fn command(
    state: &Arc<State>,
    invocation: Invocation<'_>,
    controller: Controller,
    server: &tokio::runtime::Handle,
) -> Result<String> {
    if let Some(output) = common_output(invocation)? {
        return Ok(output);
    }
    let Invocation {
        command,
        action,
        args,
    } = invocation;
    let epoch = match controller {
        Controller::Browser(epoch) => epoch,
        Controller::Console => 0,
    };
    let output = match (command, action, args) {
        (Command::Status, "", []) => {
            let state = state.clone();
            tokio::task::spawn_blocking(move || super::status(&state, epoch)).await?.to_string()
        }
        (Command::Account, "status" | "recovery", []) => {
            let state = state.clone();
            tokio::task::spawn_blocking(move || {
                if action == "recovery" { super::account_recovery(&state) }
                else { super::account_report(&state, epoch) }
            }).await?.to_string()
        }
        (Command::Protocol, "status" | "monitor" | "stats", []) => {
            let mut report = state.coordinator.get().map_or_else(
                || json!({"stage":"not-started","entries":[]}),
                |job| job.diagnostics(None),
            );
            if action != "monitor" {
                report.as_object_mut().expect("diagnostic object").remove("entries");
            }
            report.to_string()
        }
        (Command::Rooms, "list" | "info", [] | [_]) => {
            let job = job(state).map_err(|error| error.1)?;
            let room = match (action, args) {
                ("list", []) => None,
                ("info", [id]) => Some(parse_room_id(id).map_err(|error| error.1)?),
                ("info", []) => Some(job.room().ok_or("no verified room selected")?),
                _ => return Err("use sculk rooms list or sculk rooms info [ROOM_ID]".into()),
            };
            job.console_rooms(controller, room).map_err(|error| error.1)?.to_string()
        }
        (Command::Doctor | Command::Script, "check" | "", [] | ["--json"]) => {
            if command == Command::Doctor {
                admin_command::empty(args)?;
            }
            let state = state.clone();
            tokio::task::spawn_blocking(move || script_diagnostics(&state)).await?.to_string()
        }
        (Command::Script, "list", []) => {
            let state = state.clone();
            let names = tokio::task::spawn_blocking(move || state.files.scripts.scripts()).await??;
            names.iter().map(|name| name.escape_debug().to_string()).collect::<Vec<_>>().join("\n")
        }
        (Command::Script, "commands", [] | ["--all"]) => {
            let hidden = !args.is_empty();
            let state = state.clone();
            tokio::task::spawn_blocking(move || -> Result<String> {
                let host = Host {config: state.runtime_config()?, directory: &state.root};
                let (_, program) = super::installed_snapshot(&host, &state.files.scripts, Arc::default())?;
                Ok(script_command_output(&program, hidden))
            }).await??
        }
        (Command::Account, "check", []) => {
            let state = state.clone();
            tokio::task::spawn_blocking(move || super::validate_profile(&state)).await?.to_string()
        }
        (Command::Account, "login", _) => return Err("authorize KakaoTalk or review a provider restriction on the browser Account page. Use sculk account recovery status for diagnostics. The running console never accepts account credentials.".into()),
        (Command::Password, "status", []) => super::password::status_text(!state.admin.bootstrap_required()).into(),
        (Command::Password, "set", []) if !state.admin.bootstrap_required() => {
            "Use Settings → Administrator password in the browser. If locked out, use sculk password reset in this private console.".into()
        }
        (Command::Password, "set" | "reset", []) => {
            // The token is written only to the hosting terminal. It never enters an Output.
            issue_token(state)?;
            String::new()
        }
        (Command::Password, _, _) => return Err("the running console accepts no password arguments or stdin secrets. Use the browser.".into()),
        (Command::Bot, _, _) | (Command::Account, "disconnect" | "preflight", _) | (Command::Script, "reload", _) => {
            let _changes = state.changes.try_lock().map_err(|_| "another management change is in progress")?;
            match (command, action, args) {
                (Command::Account, "preflight", ["--confirm"]) => {
                    let _runtime = server.enter();
                    super::preflight(state.clone()).map_err(|error| error.1)?;
                    "Network preflight started. See sculk status."
                }
                (Command::Account, "preflight", _) => return Err("use sculk auth preflight --confirm for the saved profile".into()),
                (Command::Account, "disconnect", []) => {
                    let job = job(state).map_err(|error| error.1)?;
                    if matches!(controller, Controller::Browser(_)) {
                        job.check_controller(controller).map_err(|error| error.1)?;
                    }
                    job.cancel();
                    "Account disconnect requested."
                }
                (Command::Script, "reload", []) => {
                    let job = job(state).map_err(|error| error.1)?;
                    job.check_controller(controller).map_err(|error| error.1)?;
                    job.reload().map_err(|error| error.1)?;
                    "Script reload requested. See sculk status for the result."
                }
                (Command::Bot, "start", args) => {
                    let rooms = (!args.is_empty()).then(|| args.iter().map(|id| (*id).to_string()).collect());
                    activate_runtime(state, controller, Activate {
                        writes: false, confirm: true, trigger: None, rooms,
                    }).map_err(|error| error.1)?;
                    "Read-only bot start requested."
                }
                (Command::Bot, "stop", []) => {
                    job(state).map_err(|error| error.1)?.stop(controller).map_err(|error| error.1)?;
                    "Bot stop requested. The account remains connected if healthy."
                }
                (Command::Bot, "restart", []) => {
                    let job = job(state).map_err(|error| error.1)?;
                    job.check_controller(controller).map_err(|error| error.1)?;
                    job.restart_read_only().map_err(|error| error.1)?;
                    "Read-only bot restart requested on the current connection."
                }
                _ => return Err("invalid command arguments. Use sculk help.".into()),
            }.into()
        }
        (Command::Update, _, []) => {
            #[cfg(target_os = "linux")]
            {
                let result = crate::panel_release::command_output(action).await;
                if matches!(controller, Controller::Browser(_)) {
                    result.map_err(|_| "Update failed. Check deployment and network access in Settings.")?
                } else {
                    result?
                }
            }
            #[cfg(not(target_os = "linux"))]
            return Err("startup updates require a managed Linux deployment".into());
        }
        _ => return Err(admin_command::unavailable(invocation)),
    };
    Ok(if output.is_empty() || output.ends_with('\n') {
        output
    } else {
        output + "\n"
    })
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
