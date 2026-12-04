//! Restart-resistant account-operation admission. No credentials are stored here.
use crate::Stage;
use sculk_client::{connect::Error, session::AuthError};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const WINDOW_SECONDS: u64 = 60 * 60;
const CONNECTION_LIMIT: usize = 5;
const PASSWORD_LIMIT: usize = 3;

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Intervention {
    Budget,
    Rejected,
    Revoked,
    Protocol,
    Credential,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
enum Budget {
    Password,
    Connection,
    Recovery,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Origin {
    stage: Stage,
    recorded_at: u64,
    budget: Option<Budget>,
    server_status: Option<i64>,
    http_status: Option<u16>,
}

/// Credential-free snapshot of the configured recovery ledger.
#[derive(Serialize)]
pub struct RecoveryStatus {
    state: &'static str,
    intervention: Option<Intervention>,
    origin: Option<Origin>,
    passwords: Attempts,
    connections: Attempts,
    window_seconds: u64,
    operator_intervention_required: bool,
    official_account_verification_required: bool,
}

#[derive(Serialize)]
struct Attempts {
    recorded_at: Vec<u64>,
    within_window: usize,
    limit: usize,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Record {
    passwords: Vec<u64>,
    connections: Vec<u64>,
    intervention: Option<Intervention>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    origin: Option<Origin>,
}

pub(crate) struct Admission {
    path: PathBuf,
    record: Record,
}

impl Admission {
    // The owner holds the device lock when mutating. Status reads a single
    // atomic snapshot and neither acquires ownership nor writes the ledger.
    pub(crate) fn open(device: &Path) -> Result<Self, Error> {
        let mut path = device.as_os_str().to_owned();
        path.push(".recovery.json");
        let path = PathBuf::from(path);
        let record: Record = match fs::symlink_metadata(&path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Record::default(),
            Ok(meta) if meta.is_file() && meta.nlink() == 1 => {
                let bytes = sculk_client::auth::read_private_file(&path, 4096)
                    .map_err(|_| Error::RecoveryStorage)?;
                serde_json::from_slice(&bytes).map_err(|_| Error::RecoveryStorage)?
            }
            _ => return Err(Error::RecoveryStorage),
        };
        if record.passwords.len() > PASSWORD_LIMIT || record.connections.len() > CONNECTION_LIMIT {
            return Err(Error::RecoveryStorage);
        }
        Ok(Self { path, record })
    }

    fn now() -> Result<u64, Error> {
        Ok(SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| Error::RecoveryStorage)?
            .as_secs())
    }

    pub(crate) fn snapshot(device: &Path) -> Result<RecoveryStatus, Error> {
        let record = Self::open(device)?.record;
        let now = Self::now()?;
        let attempts = |recorded_at: Vec<u64>, limit| Attempts {
            within_window: recorded_at
                .iter()
                .filter(|time| now.saturating_sub(**time) < WINDOW_SECONDS)
                .count(),
            recorded_at,
            limit,
        };
        let passwords = attempts(record.passwords, PASSWORD_LIMIT);
        let connections = attempts(record.connections, CONNECTION_LIMIT);
        Ok(RecoveryStatus {
            state: if record.intervention.is_some() {
                "blocked"
            } else if passwords.within_window >= PASSWORD_LIMIT
                || connections.within_window >= CONNECTION_LIMIT
            {
                "budget-exhausted"
            } else {
                "available"
            },
            intervention: record.intervention,
            origin: record.origin,
            passwords,
            connections,
            window_seconds: WINDOW_SECONDS,
            operator_intervention_required: record.intervention.is_some(),
            official_account_verification_required: matches!(
                record.intervention,
                Some(Intervention::Rejected | Intervention::Revoked)
            ),
        })
    }

    pub(crate) fn admit(&mut self, password: bool, stage: Stage) -> Result<usize, Error> {
        self.admit_at(password, Self::now()?, stage)
    }

    pub(crate) fn check_connection(&mut self) -> Result<(), Error> {
        self.check_at(false, Self::now()?, Stage::ConnectionAdmission)
    }

    fn check_at(&mut self, password: bool, now: u64, stage: Stage) -> Result<(), Error> {
        if self.record.intervention.is_some() {
            return Err(Error::RecoveryRequired);
        }
        let recent = |time: &u64| now.saturating_sub(*time) < WINDOW_SECONDS;
        self.record.passwords.retain(recent);
        self.record.connections.retain(recent);
        let budget = if self.record.connections.len() >= CONNECTION_LIMIT {
            Some(Budget::Connection)
        } else if password && self.record.passwords.len() >= PASSWORD_LIMIT {
            Some(Budget::Password)
        } else {
            None
        };
        if let Some(budget) = budget {
            self.latch(
                Intervention::Budget,
                Origin {
                    stage,
                    recorded_at: now,
                    budget: Some(budget),
                    server_status: None,
                    http_status: None,
                },
            )?;
            return Err(Error::RecoveryRequired);
        }
        Ok(())
    }

    fn admit_at(&mut self, password: bool, now: u64, stage: Stage) -> Result<usize, Error> {
        self.check_at(password, now, stage)?;
        let entries = if password {
            &mut self.record.passwords
        } else {
            &mut self.record.connections
        };
        entries.push(now);
        let attempt = entries.len();
        self.persist()?;
        Ok(attempt)
    }

    pub(crate) fn block(
        &mut self,
        reason: Intervention,
        stage: Stage,
        codes: (Option<i64>, Option<u16>),
    ) -> Result<(), Error> {
        self.latch(
            reason,
            Origin {
                stage,
                recorded_at: Self::now()?,
                budget: matches!(reason, Intervention::Budget).then_some(Budget::Recovery),
                server_status: codes.0,
                http_status: codes.1,
            },
        )
    }

    fn latch(&mut self, reason: Intervention, origin: Origin) -> Result<(), Error> {
        if self.record.intervention.is_none() {
            self.record.intervention = Some(reason);
            self.record.origin = Some(origin);
            self.persist()?;
        }
        Ok(())
    }

    fn persist(&self) -> Result<(), Error> {
        let mut temp = self.path.as_os_str().to_owned();
        temp.push(".tmp");
        let temp = PathBuf::from(temp);
        let result = (|| -> std::io::Result<()> {
            // Stale temporary files from a killed writer contain only counters.
            match fs::remove_file(&temp) {
                Ok(()) => (),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => (),
                Err(error) => return Err(error),
            }
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&temp)?;
            serde_json::to_writer(&mut file, &self.record)?;
            file.write_all(b"\n")?;
            file.sync_all()?;
            fs::rename(&temp, &self.path)?;
            File::open(self.path.parent().unwrap_or_else(|| Path::new(".")))?.sync_all()
        })();
        result.map_err(|_| Error::RecoveryStorage)
    }
}

// A private, canonical namespace for account ownership across device/config
// paths in one Unix user/container. The per-device file still locks the identity.
pub(crate) fn lock_account(key: impl AsRef<[u8]>) -> Result<File, Error> {
    use sha2::{Digest, Sha256};
    let uid = unsafe { libc::geteuid() };
    let root = PathBuf::from(format!("/tmp/sculk-sessions-{uid}"));
    match fs::DirBuilder::new().mode(0o700).create(&root) {
        Ok(()) => (),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => (),
        Err(_) => return Err(Error::RecoveryStorage),
    }
    let meta = fs::symlink_metadata(&root).map_err(|_| Error::RecoveryStorage)?;
    if !meta.is_dir() || meta.uid() != uid || meta.mode() & 0o077 != 0 {
        return Err(Error::RecoveryStorage);
    }
    let path = root.join(format!("{:x}.lock", Sha256::digest(key)));
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .map_err(|_| Error::RecoveryStorage)?;
    let meta = file.metadata().map_err(|_| Error::RecoveryStorage)?;
    if !meta.is_file() || meta.uid() != uid || meta.mode() & 0o077 != 0 || meta.nlink() != 1 {
        return Err(Error::RecoveryStorage);
    }
    file.try_lock().map_err(|_| Error::SessionOwned)?;
    Ok(file)
}

pub(crate) fn session_intervention(reason: &AuthError) -> Option<Intervention> {
    match reason {
        AuthError::Expired
        | AuthError::Interrupted
        | AuthError::HeartbeatTimeout
        | AuthError::Cancelled => None,
        AuthError::Revoked => Some(Intervention::Revoked),
        AuthError::Rejected(_) => Some(Intervention::Rejected),
        AuthError::Protocol | AuthError::InvalidResponse | AuthError::InvalidGrant => {
            Some(Intervention::Protocol)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn operator_read_preserves_origin_and_counters_without_admission() {
        let dir = std::env::temp_dir().join(format!("sculk-recovery-view-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("device");
        let now = Admission::now().unwrap();
        let mut ledger = Admission::open(&path).unwrap();
        ledger
            .admit_at(true, now, Stage::PasswordAdmission)
            .unwrap();
        ledger
            .admit_at(false, now, Stage::ConnectionAdmission)
            .unwrap();
        ledger
            .block(
                Intervention::Rejected,
                Stage::PostRegistrationLogin,
                (None, Some(429)),
            )
            .unwrap();
        ledger
            .block(Intervention::Protocol, Stage::Recovery, (None, None))
            .unwrap();
        let bytes = fs::read(&ledger.path).unwrap();
        for _ in 0..5 {
            let view = serde_json::to_value(Admission::snapshot(&path).unwrap()).unwrap();
            assert_eq!(view["state"], "blocked");
            assert_eq!(view["intervention"], "rejected");
            assert_eq!(view["origin"]["stage"], "post-registration-login");
            assert_eq!(view["origin"]["http_status"], 429);
            assert!(view["origin"]["recorded_at"].as_u64().unwrap() >= now);
            assert_eq!(view["connections"]["within_window"], 1);
            assert_eq!(view["passwords"]["within_window"], 1);
            assert_eq!(view["official_account_verification_required"], true);
            assert_eq!(view["operator_intervention_required"], true);
        }
        assert_eq!(fs::read(&ledger.path).unwrap(), bytes);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn f4de081_attempt_limit_and_terminal_decisions_survive_restart() {
        let dir = std::env::temp_dir().join(format!("sculk-circuit-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("device");
        for attempt in 1..=CONNECTION_LIMIT {
            // A new manager opened on each attempt simulates a restart.
            assert_eq!(
                Admission::open(&path)
                    .unwrap()
                    .admit_at(false, 100, Stage::ConnectionAdmission)
                    .unwrap(),
                attempt
            );
        }
        assert!(matches!(
            Admission::open(&path)
                .unwrap()
                .admit_at(false, 101, Stage::ConnectionAdmission),
            Err(Error::RecoveryRequired)
        ));
        assert!(matches!(
            Admission::open(&path)
                .unwrap()
                .admit_at(true, 100_000, Stage::ConnectionAdmission),
            Err(Error::RecoveryRequired)
        ));
        let other = dir.join("other-device");
        Admission::open(&other)
            .unwrap()
            .block(Intervention::Revoked, Stage::Session, (None, None))
            .unwrap();
        assert!(matches!(
            Admission::open(&other)
                .unwrap()
                .admit_at(false, 200, Stage::ConnectionAdmission),
            Err(Error::RecoveryRequired)
        ));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn checking_admission_before_a_credential_decision_does_not_record_a_connection() {
        let dir =
            std::env::temp_dir().join(format!("sculk-admission-check-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("device");
        let mut admission = Admission::open(&path).unwrap();
        for _ in 0..8 {
            admission.check_connection().unwrap();
        }
        assert!(Admission::open(&path)
            .unwrap()
            .record
            .connections
            .is_empty());
        admission
            .block(Intervention::Credential, Stage::Session, (None, None))
            .unwrap();
        let restored = Admission::open(&path).unwrap();
        assert!(restored.record.connections.is_empty());
        assert!(matches!(
            restored.record.intervention,
            Some(Intervention::Credential)
        ));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn restarted_process_cannot_restart_an_open_circuit() {
        use std::{
            net::{TcpListener, TcpStream},
            process::Command,
        };
        const DEVICE: &str = "SCULK_TEST_RESTART_DEVICE";
        const PEER: &str = "SCULK_TEST_RESTART_PEER";
        if let Some(device) = std::env::var_os(DEVICE) {
            let mut admission = Admission::open(Path::new(&device)).unwrap();
            if admission.admit(false, Stage::ConnectionAdmission).is_ok() {
                TcpStream::connect(std::env::var(PEER).unwrap()).unwrap();
            }
            return;
        }
        let dir = std::env::temp_dir().join(format!("sculk-restart-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("device");
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let executable = std::env::current_exe().unwrap();
        let mut connections = 0;
        for _ in 0..(CONNECTION_LIMIT + 3) {
            let child = Command::new(&executable)
                .arg("--exact")
                .arg("session_policy::tests::restarted_process_cannot_restart_an_open_circuit")
                .env(DEVICE, &path)
                .env(PEER, listener.local_addr().unwrap().to_string())
                .output()
                .unwrap();
            assert!(child.status.success());
            assert!(String::from_utf8_lossy(&child.stdout).contains("1 passed"));
            if listener.accept().is_ok() {
                connections += 1;
            }
        }
        assert_eq!(connections, CONNECTION_LIMIT);
        assert_eq!(
            Admission::open(&path).unwrap().record.connections.len(),
            CONNECTION_LIMIT
        );
        assert!(matches!(
            Admission::open(&path)
                .unwrap()
                .admit(true, Stage::ConnectionAdmission),
            Err(Error::RecoveryRequired)
        ));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn process_account_lock_excludes_same_account_across_device_paths() {
        let key = format!("test-{}", std::process::id());
        let guard = lock_account(&key).unwrap();
        assert!(matches!(lock_account(&key), Err(Error::SessionOwned)));
        drop(guard);
        assert!(lock_account(&key).is_ok());
    }
}
