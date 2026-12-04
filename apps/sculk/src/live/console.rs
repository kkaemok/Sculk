use super::{Progress, RoomId, RuntimeStatus};
use crate::{
    admin_command::{self, Command},
    common, doctor, local_scripts, Host, Result,
};
use sculk_client::monitor::Monitor;
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};
use tokio::sync::{mpsc, watch};

pub(super) struct Context {
    pub host: PathBuf,
    pub auth_profile: PathBuf,
    pub room: RoomId,
    pub stop: watch::Sender<bool>,
    pub reloading: watch::Sender<u64>,
    pub status: Arc<Mutex<RuntimeStatus>>,
    pub progress: Arc<Progress>,
    pub monitor: Monitor,
}

impl Context {
    pub async fn run(self, mut input: mpsc::Receiver<Option<String>>) {
        while let Some(line) = input.recv().await {
            let result = match line {
                Some(line) if line.trim().is_empty() => continue,
                Some(line) => self.execute(&line).await,
                None => Err("invalid or oversized console line".into()),
            };
            if let Err(error) = result {
                eprintln!("sculk: {error}");
            }
        }
    }

    async fn execute(&self, line: &str) -> Result<()> {
        let words = admin_command::tokenize(line)?;
        let args = words.iter().map(String::as_str).collect::<Vec<_>>();
        let invocation = admin_command::resolve(&args)?;
        if common(invocation)? {
            return Ok(());
        }
        match (invocation.command, invocation.action, invocation.args) {
            (Command::Status | Command::Account, "status" | "", []) => {
                let runtime = self.status.lock().map_err(|_| "runtime state unavailable")?.clone();
                println!("{}", serde_json::json!({
                    "stage":self.progress.stage.get(), "milestones":self.progress.milestones(), "runtime":runtime,
                    "loginlist_submission":self.progress.login_submission(),
                    "recovery":crate::account_status::recovery(&self.auth_profile)
                }));
            }
            (Command::Account, "recovery", []) => println!("{}", crate::account_status::recovery(&self.auth_profile)),
            (Command::Protocol, "status" | "monitor" | "stats", []) => {
                let (stats, entries) = self.monitor.snapshot();
                println!("stage={} {stats:?}", self.progress.stage.get().label());
                if invocation.action == "monitor" {
                    for entry in entries {
                        println!("{entry:?}");
                    }
                }
            }
            (Command::Script, "reload", []) => {
                self.reloading.send_modify(|sequence| *sequence = sequence.wrapping_add(1));
                println!("Script reload requested. See sculk status for the result.");
            }
            (Command::Script, action, args) => {
                if local_scripts(&self.host, action, args)? != std::process::ExitCode::SUCCESS {
                    return Err("script check failed".into());
                }
            }
            (Command::Doctor, "", []) => doctor(&Host::load(&self.host)?)?,
            (Command::Rooms, "list" | "info", []) => println!("Authorized room {}", self.room.get()),
            (Command::Rooms, "info", [id]) if id.parse() == Ok(self.room.get()) => println!("Authorized room {}", self.room.get()),
            (Command::Account, "disconnect", []) => {
                self.stop.send_replace(true);
                println!("Account disconnect requested. This terminal-owned runtime will exit.");
            }
            (Command::Bot, _, _) => return Err("independent bot start, stop and restart are available in the web runtime; this terminal owns a single live run".into()),
            (Command::Update, action, []) => {
                #[cfg(all(target_os = "linux", feature = "web"))]
                crate::panel_release::console_update(action == "apply").await?;
                #[cfg(not(all(target_os = "linux", feature = "web")))]
                {
                    let _ = action;
                    return Err("startup updates require a managed Linux deployment with --features web".into());
                }
            }
            _ => return Err(admin_command::unavailable(invocation)),
        }
        Ok(())
    }
}
