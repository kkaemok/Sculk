//! Local password management. The web ownership lock protects the cached verifier.
use super::{files::Folder, security};
use crate::{Host, Result};
use rustix::termios::{self, LocalModes, OptionalActions, Termios};
use std::{
    fs::{File, OpenOptions},
    io::{self, IsTerminal, Read, Write},
    path::Path,
};
use zeroize::Zeroizing;

pub(crate) fn run(path: &Path, args: &[&str]) -> Result<()> {
    enum Action {
        Set,
        Stdin,
        Reset,
        Status,
    }
    let action = match args {
        ["set"] => Action::Set,
        ["set", "--stdin"] => Action::Stdin,
        ["reset"] => Action::Reset,
        ["status"] => Action::Status,
        _ => return Err("use sculk panel password --help".into()),
    };
    let host = Host::load(path)?;
    let read_only = matches!(action, Action::Status);
    let private = Folder::private(host.directory, !read_only)?;
    if read_only {
        let configured = match &private {
            Some(folder) => security::password_configured(folder)?,
            None => false,
        };
        print_status(configured);
        return Ok(());
    }

    let private = private.ok_or("web private directory is unavailable")?;
    let _owner = private.lock_web()?;
    match action {
        Action::Set => {
            security::replace_password(&private, &confirmed_password()?)?;
        }
        Action::Stdin => {
            let stdin = io::stdin();
            if stdin.is_terminal() {
                return Err(
                    "--stdin requires redirected input. Use set for hidden terminal input.".into(),
                );
            }
            let password = read_password(stdin.lock())?;
            security::replace_password(&private, &password)?;
        }
        Action::Reset => {
            // Open the private output before replacing the old verifier.
            let mut terminal = OpenOptions::new()
                .write(true)
                .open("/dev/tty")
                .map_err(|_| {
                    "reset requires a private controlling terminal to reveal the password"
                })?;
            let password = Zeroizing::new(security::token()?);
            security::replace_password(&private, &password)?;
            writeln!(terminal, "New administrator password: {}", *password)?;
            terminal.flush()?;
            return Ok(());
        }
        Action::Status => unreachable!("status is read-only"),
    }
    println!("Administrator password saved.");
    Ok(())
}

pub(super) fn print_status(configured: bool) {
    println!("{}", status_text(configured));
}

pub(super) fn status_text(configured: bool) -> &'static str {
    if configured {
        "Administrator password is configured."
    } else {
        "Administrator password is not configured."
    }
}

struct HiddenInput {
    terminal: File,
    original: Termios,
}

impl Drop for HiddenInput {
    fn drop(&mut self) {
        let _ = termios::tcsetattr(&self.terminal, OptionalActions::Flush, &self.original);
    }
}

fn confirmed_password() -> Result<Zeroizing<String>> {
    let terminal = OpenOptions::new()
        .read(true)
        .write(true)
        .open("/dev/tty")
        .map_err(|_| {
            "hidden input requires a controlling terminal. Use set --stdin for redirected input."
        })?;
    let original = termios::tcgetattr(&terminal)?;
    let mut hidden = original.clone();
    hidden
        .local_modes
        .remove(LocalModes::ECHO | LocalModes::ECHONL | LocalModes::ISIG);
    // Disable echo before rpassword prints its first prompt. Keep it disabled
    // between prompts and restore it on cancellation or validation failure.
    termios::tcsetattr(&terminal, OptionalActions::Flush, &hidden)?;
    let _input = HiddenInput { terminal, original };
    let password = Zeroizing::new(rpassword::prompt_password("New administrator password: ")?);
    let confirmation = Zeroizing::new(rpassword::prompt_password(
        "Repeat administrator password: ",
    )?);
    if *password != *confirmation {
        return Err("administrator passwords do not match".into());
    }
    Ok(password)
}

fn read_password(reader: impl Read) -> Result<Zeroizing<String>> {
    // Allow a line ending plus one byte to detect an oversized stream.
    let limit = security::PASSWORD_MAX_BYTES + 2;
    let mut bytes = Zeroizing::new(Vec::with_capacity(limit + 1));
    reader.take((limit + 1) as u64).read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err("administrator password input is too long".into());
    }
    let line = if let Some(line) = bytes.strip_suffix(b"\n") {
        line.strip_suffix(b"\r").unwrap_or(line)
    } else {
        &bytes[..]
    };
    let password = std::str::from_utf8(line).map_err(|_| "administrator password must be UTF-8")?;
    Ok(Zeroizing::new(password.into()))
}
