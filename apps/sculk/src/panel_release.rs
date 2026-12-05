//! The shell updater owns release selection and installation. Sculk exposes
//! its operations to the CLI and panel, and identifies binaries during a probe.
use crate::{build_version, Result};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    fs::{self, OpenOptions},
    io::Read,
    os::unix::fs::OpenOptionsExt,
    path::Path,
    process::{ExitCode, Output, Stdio},
};

const START: &str = "./start.sh";
const STATE: &str = ".sculk-update";

pub(super) fn run(args: &[&str]) -> Result<ExitCode> {
    match args {
        ["probe"] => {}
        ["probe", commit] if Some(*commit) == build_version::COMMIT => {}
        ["probe", commit, version, build, attempt]
            if Some(*commit) == build_version::COMMIT
                && *version == build_version::display()
                && Some(*build) == build_version::BUILD
                && Some(*attempt) == build_version::ATTEMPT => {}
        _ => return Err("unexpected distribution identity".into()),
    }
    Ok(ExitCode::SUCCESS)
}

fn managed() -> bool {
    fs::symlink_metadata(START).is_ok_and(|file| file.is_file())
        && fs::symlink_metadata(STATE).is_ok_and(|file| file.is_dir())
}

fn tag(path: &str) -> Option<String> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags((rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK).bits() as i32)
        .open(path)
        .ok()?;
    let metadata = file.metadata().ok()?;
    if !metadata.is_file() || metadata.len() > 16384 {
        return None;
    }
    let manifest: Value = serde_json::from_reader(file.take(16384)).ok()?;
    let tag = manifest["tag"].as_str()?;
    (tag.len() <= 64
        && tag.starts_with('v')
        && tag[1..].bytes().all(|b| b.is_ascii_digit() || b == b'.'))
    .then(|| tag.into())
}

pub(super) fn status() -> Value {
    let managed = managed();
    let held = managed && Path::new(".sculk-update/hold").exists();
    let pin = std::env::var("SCULK_VERSION")
        .ok()
        .filter(|value| !value.is_empty());
    let installed = managed.then(|| tag("version.json")).flatten();
    let pending = managed
        .then(|| tag(".sculk-update/staged.json"))
        .flatten()
        .filter(|tag| Some(tag) != installed.as_ref());
    json!({
        "managed": managed,
        "auto": managed && !held && pin.is_none()
            && std::env::var("SCULK_AUTO_UPDATE").map_or(true, |value| value == "true"),
        "channel": managed.then_some("stable"),
        "held": held,
        "pin": pin,
        "pending": pending,
        "installed": installed,
    })
}

#[derive(Deserialize, serde::Serialize)]
pub(super) struct UpdateStatus {
    installed: String,
    available: Option<String>,
    staged: bool,
}

async fn updater(option: &'static str) -> Result<Output> {
    if !managed() {
        return Err(
            "Install Sculk with the GitHub Releases Egg before using managed updates.".into(),
        );
    }
    let output = tokio::process::Command::new("/bin/bash")
        .arg(START)
        .arg(option)
        .env_remove("BASH_ENV")
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output()
        .await?;
    if !output.status.success() {
        let details = String::from_utf8_lossy(&output.stderr);
        return Err(format!("Sculk update failed. {}", details.trim()).into());
    }
    Ok(output)
}

pub(super) async fn update_status(apply: bool) -> Result<UpdateStatus> {
    let output = updater(if apply { "--apply" } else { "--check" }).await?;
    Ok(serde_json::from_slice(&output.stdout)?)
}

pub(super) async fn console_update(action: &str) -> Result<()> {
    print!("{}", command_output(action).await?);
    Ok(())
}

pub(super) async fn command_output(action: &str) -> Result<String> {
    match action {
        "rollback" | "resume" => {
            let output = updater(if action == "rollback" {
                "--rollback"
            } else {
                "--resume"
            })
            .await?;
            Ok(String::from_utf8(output.stdout)?)
        }
        "check" | "apply" => {
            let result = update_status(action == "apply").await?;
            Ok(match result.available {
                Some(version) if result.staged => {
                    format!("Verified {version} staged for restart.\n")
                }
                Some(version) => format!(
                    "Verified update available: {version} (installed {}).\n",
                    result.installed
                ),
                None => format!("Sculk is current at {}.\n", result.installed),
            })
        }
        _ => Err("Unknown update command.".into()),
    }
}
