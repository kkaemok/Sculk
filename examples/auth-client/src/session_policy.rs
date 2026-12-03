//! Restart-resistant account-operation admission. No credentials are stored here.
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
pub(crate) enum Intervention {
    Budget,
    Rejected,
    Revoked,
    Protocol,
    Credential,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Record {
    passwords: Vec<u64>,
    connections: Vec<u64>,
    intervention: Option<Intervention>,
}

pub(crate) struct Admission {
    path: PathBuf,
    record: Record,
}

impl Admission {
    // The caller holds the device lock during every read/write of this file.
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

    pub(crate) fn admit(&mut self, password: bool) -> Result<usize, Error> {
        self.admit_at(password, Self::now()?)
    }

    pub(crate) fn check_connection(&mut self) -> Result<(), Error> {
        self.check_at(false, Self::now()?)
    }

    fn check_at(&mut self, password: bool, now: u64) -> Result<(), Error> {
        if self.record.intervention.is_some() {
            return Err(Error::RecoveryRequired);
        }
        let recent = |time: &u64| now.saturating_sub(*time) < WINDOW_SECONDS;
        self.record.passwords.retain(recent);
        self.record.connections.retain(recent);
        if self.record.connections.len() >= CONNECTION_LIMIT
            || password && self.record.passwords.len() >= PASSWORD_LIMIT
        {
            self.block(Intervention::Budget)?;
            return Err(Error::RecoveryRequired);
        }
        Ok(())
    }

    fn admit_at(&mut self, password: bool, now: u64) -> Result<usize, Error> {
        self.check_at(password, now)?;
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

    pub(crate) fn block(&mut self, reason: Intervention) -> Result<(), Error> {
        self.record.intervention.get_or_insert(reason);
        self.persist()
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
        _ => Some(Intervention::Protocol),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
                    .admit_at(false, 100)
                    .unwrap(),
                attempt
            );
        }
        assert!(matches!(
            Admission::open(&path).unwrap().admit_at(false, 101),
            Err(Error::RecoveryRequired)
        ));
        assert!(matches!(
            Admission::open(&path).unwrap().admit_at(true, 100_000),
            Err(Error::RecoveryRequired)
        ));
        let other = dir.join("other-device");
        Admission::open(&other)
            .unwrap()
            .block(Intervention::Revoked)
            .unwrap();
        assert!(matches!(
            Admission::open(&other).unwrap().admit_at(false, 200),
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
        admission.block(Intervention::Credential).unwrap();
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
            if admission.admit(false).is_ok() {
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
            Admission::open(&path).unwrap().admit(true),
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
