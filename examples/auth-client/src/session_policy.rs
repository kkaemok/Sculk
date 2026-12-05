//! Restart-resistant account-operation admission. No credentials are stored here.
use crate::Stage;
use sculk_client::{connect::Error, session::AuthError};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const WINDOW_SECONDS: u64 = 60 * 60;
const CONNECTION_HISTORY: usize = 5;
const PASSWORD_HISTORY: usize = 3;
const REVIEW_HISTORY_LIMIT: usize = 8;

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Intervention {
    Budget,
    Rejected,
    Revoked,
    Protocol,
    Credential,
    Timeout,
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

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ReviewedRestriction {
    intervention: Intervention,
    origin: Option<Origin>,
    reviewed_at: u64,
    verified_at: u64,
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
    review_revision: Option<String>,
    last_review_admitted_at: Option<u64>,
    verified_reviews: Vec<ReviewedRestriction>,
    last_failure: Option<RecordedFailure>,
    provider_restriction: Option<&'static str>,
}

impl RecoveryStatus {
    pub(crate) fn review_revision(&self) -> Option<&str> {
        self.review_revision.as_deref()
    }
}

#[derive(Serialize)]
struct Attempts {
    recorded_at: Vec<u64>,
    within_window: usize,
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

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct RecordedFailure {
    kind: Intervention,
    origin: Option<Origin>,
}

fn provider_restriction(
    kind: Option<Intervention>,
    origin: Option<Origin>,
) -> Option<&'static str> {
    if matches!(kind, Some(Intervention::Revoked)) {
        return Some("provider-session-revoked");
    }
    let origin = origin?;
    if !matches!(kind, Some(Intervention::Rejected))
        || !matches!(
            origin.stage,
            Stage::HttpsAuthentication
                | Stage::PostRegistrationLogin
                | Stage::DeviceChallenge
                | Stage::DeviceConfirmation
                | Stage::ExplicitRefresh
        )
    {
        return None;
    }
    match (origin.http_status, origin.server_status) {
        (Some(429), _) | (_, Some(13 | -20 | -30)) => Some("provider-rate-limited"),
        (Some(403), _) => Some("provider-http-refused"),
        (_, Some(27 | -997)) => Some("provider-account-restricted"),
        _ => None,
    }
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Reviews {
    last_review_admitted_at: Option<u64>,
    sequence: u64,
    verified: Vec<ReviewedRestriction>,
    #[serde(default)]
    failures: Vec<RecordedFailure>,
}

pub(crate) struct Admission {
    path: PathBuf,
    record: Record,
    review_path: PathBuf,
    reviews: Reviews,
    reviewing: bool,
}

fn sibling(device: &Path, suffix: &str) -> PathBuf {
    let mut path = device.as_os_str().to_owned();
    path.push(suffix);
    PathBuf::from(path)
}

fn read<T: serde::de::DeserializeOwned + Default>(path: &Path, limit: usize) -> Result<T, Error> {
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(T::default()),
        Ok(meta) if meta.is_file() && meta.nlink() == 1 => {
            let bytes = sculk_client::auth::read_private_file(path, limit)
                .map_err(|_| Error::RecoveryStorage)?;
            serde_json::from_slice(&bytes).map_err(|_| Error::RecoveryStorage)
        }
        _ => Err(Error::RecoveryStorage),
    }
}

impl Admission {
    // The owner holds the device lock when mutating. Reads are bounded and
    // never acquire ownership. The sidecar keeps the original ledger format
    // readable by the prior release after rollback.
    pub(crate) fn open(device: &Path) -> Result<Self, Error> {
        let path = sibling(device, ".recovery.json");
        let review_path = sibling(device, ".recovery-review.json");
        let record: Record = read(&path, 4096)?;
        let reviews: Reviews = read(&review_path, 8192)?;
        if record.passwords.len() > PASSWORD_HISTORY
            || record.connections.len() > CONNECTION_HISTORY
            || reviews.verified.len() > REVIEW_HISTORY_LIMIT
            || reviews.failures.len() > REVIEW_HISTORY_LIMIT
        {
            return Err(Error::RecoveryStorage);
        }
        Ok(Self {
            path,
            record,
            review_path,
            reviews,
            reviewing: false,
        })
    }

    fn now() -> Result<u64, Error> {
        Ok(SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| Error::RecoveryStorage)?
            .as_secs())
    }

    pub(crate) fn snapshot(device: &Path) -> Result<RecoveryStatus, Error> {
        let admission = Self::open(device)?;
        let revision = admission.review_revision()?;
        let Self {
            record, reviews, ..
        } = admission;
        let now = Self::now()?;
        let attempts = |recorded_at: Vec<u64>| Attempts {
            within_window: recorded_at
                .iter()
                .filter(|time| now.saturating_sub(**time) < WINDOW_SECONDS)
                .count(),
            recorded_at,
        };
        let restriction = provider_restriction(record.intervention, record.origin);
        let passwords = attempts(record.passwords);
        let connections = attempts(record.connections);
        Ok(RecoveryStatus {
            state: if restriction.is_some() {
                "blocked"
            } else {
                "available"
            },
            intervention: record.intervention,
            origin: record.origin,
            passwords,
            connections,
            window_seconds: WINDOW_SECONDS,
            operator_intervention_required: restriction.is_some(),
            official_account_verification_required: restriction.is_some(),
            review_revision: revision,
            last_review_admitted_at: reviews.last_review_admitted_at,
            verified_reviews: reviews.verified,
            last_failure: reviews.failures.last().copied(),
            provider_restriction: restriction,
        })
    }

    fn review_revision(&self) -> Result<Option<String>, Error> {
        if provider_restriction(self.record.intervention, self.record.origin).is_none() {
            return Ok(None);
        }
        let data = serde_json::to_vec(&(
            self.record.intervention,
            self.record.origin,
            self.reviews.sequence,
        ))
        .map_err(|_| Error::RecoveryStorage)?;
        let mut hash = Sha256::new();
        hash.update(self.path.as_os_str().as_encoded_bytes());
        hash.update([0]);
        hash.update(data);
        Ok(Some(format!("{:x}", hash.finalize())))
    }

    pub(crate) fn admit_reviewed(&mut self, revision: &str, stage: Stage) -> Result<(), Error> {
        self.admit_reviewed_at(revision, Self::now()?, stage)
    }

    fn admit_reviewed_at(&mut self, revision: &str, now: u64, stage: Stage) -> Result<(), Error> {
        if self.review_revision()?.as_deref() != Some(revision) {
            return Err(Error::RecoveryRequired);
        }
        // The durable restriction stays latched while this one explicitly reviewed
        // authentication flow owns the device. A restart cannot reuse its consent.
        self.reviewing = true;
        let result = (|| {
            self.reviews.sequence = self
                .reviews
                .sequence
                .checked_add(1)
                .ok_or(Error::RecoveryStorage)?;
            self.reviews.last_review_admitted_at = Some(now);
            // Consume the review snapshot before charging the attempt. An
            // interruption at either write cannot admit a request or restore consent.
            Self::persist(&self.review_path, &self.reviews)?;
            self.admit_at(true, now, stage).map(|_| ())
        })();
        if result.is_err() {
            self.reviewing = false;
        }
        result
    }

    pub(crate) fn complete_review(&mut self) -> Result<(), Error> {
        if !self.reviewing {
            return Ok(());
        }
        let review = ReviewedRestriction {
            intervention: self.record.intervention.ok_or(Error::RecoveryStorage)?,
            origin: self.record.origin,
            reviewed_at: self
                .reviews
                .last_review_admitted_at
                .ok_or(Error::RecoveryStorage)?,
            verified_at: Self::now()?,
        };
        if self.reviews.verified.len() == REVIEW_HISTORY_LIMIT {
            self.reviews.verified.remove(0);
        }
        self.reviews.verified.push(review);
        // Archive the original restriction before releasing the circuit.
        Self::persist(&self.review_path, &self.reviews)?;
        self.record.intervention = None;
        self.record.origin = None;
        self.reviewing = false;
        self.persist_record()
    }

    pub(crate) fn exists(device: &Path) -> bool {
        [".recovery.json", ".recovery-review.json"].into_iter().any(|suffix| {
            !matches!(fs::symlink_metadata(sibling(device, suffix)), Err(err) if err.kind() == std::io::ErrorKind::NotFound)
        })
    }

    pub(crate) fn admit(&mut self, password: bool, stage: Stage) -> Result<usize, Error> {
        self.admit_at(password, Self::now()?, stage)
    }

    pub(crate) fn check_connection(&self) -> Result<(), Error> {
        if !self.reviewing
            && provider_restriction(self.record.intervention, self.record.origin).is_some()
        {
            return Err(Error::RecoveryRequired);
        }
        Ok(())
    }

    fn admit_at(&mut self, password: bool, now: u64, _stage: Stage) -> Result<usize, Error> {
        self.check_connection()?;
        let (entries, max) = if password {
            (&mut self.record.passwords, PASSWORD_HISTORY)
        } else {
            (&mut self.record.connections, CONNECTION_HISTORY)
        };
        if entries.len() == max {
            entries.remove(0);
        }
        entries.push(now);
        let recorded = entries.len();
        self.persist_record()?;
        Ok(recorded)
    }

    pub(crate) fn block(
        &mut self,
        reason: Intervention,
        stage: Stage,
        codes: (Option<i64>, Option<u16>),
    ) -> Result<(), Error> {
        let origin = Origin {
            stage,
            recorded_at: Self::now()?,
            budget: matches!(reason, Intervention::Budget).then_some(Budget::Recovery),
            server_status: codes.0,
            http_status: codes.1,
        };
        if self.reviews.failures.len() == REVIEW_HISTORY_LIMIT {
            self.reviews.failures.remove(0);
        }
        self.reviews.failures.push(RecordedFailure {
            kind: reason,
            origin: Some(origin),
        });
        // Preserve the old record before replacing it with an explicit provider
        // gate. An existing provider gate remains in place.
        if provider_restriction(Some(reason), Some(origin)).is_some()
            && provider_restriction(self.record.intervention, self.record.origin).is_none()
        {
            if let Some(kind) = self.record.intervention {
                if self.reviews.failures.len() == REVIEW_HISTORY_LIMIT {
                    self.reviews.failures.remove(0);
                }
                let latest = self.reviews.failures.len() - 1;
                self.reviews.failures.insert(
                    latest,
                    RecordedFailure {
                        kind,
                        origin: self.record.origin,
                    },
                );
            }
            Self::persist(&self.review_path, &self.reviews)?;
            self.record.intervention = Some(reason);
            self.record.origin = Some(origin);
            return self.persist_record();
        }
        Self::persist(&self.review_path, &self.reviews)
    }

    fn persist_record(&self) -> Result<(), Error> {
        Self::persist(&self.path, &self.record)
    }

    fn persist(path: &Path, value: &impl Serialize) -> Result<(), Error> {
        let temp = sibling(path, ".tmp");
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
            serde_json::to_writer(&mut file, value)?;
            file.write_all(b"\n")?;
            file.sync_all()?;
            fs::rename(&temp, path)?;
            File::open(path.parent().unwrap_or_else(|| Path::new(".")))?.sync_all()
        })();
        result.map_err(|_| Error::RecoveryStorage)
    }
}

// A private, canonical namespace for account ownership across device/config
// paths in one Unix user/container. The per-device file still locks the identity.
pub(crate) fn lock_account(key: impl AsRef<[u8]>) -> Result<File, Error> {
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
    fn manual_attempts_have_no_quota_and_revocation_survives_restart() {
        let dir = std::env::temp_dir().join(format!("sculk-circuit-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("device");
        for attempt in 1..=16 {
            // A new manager opened on each attempt simulates a restart.
            let mut ledger = Admission::open(&path).unwrap();
            assert_eq!(
                ledger
                    .admit_at(false, 100, Stage::ConnectionAdmission)
                    .unwrap(),
                attempt.min(CONNECTION_HISTORY)
            );
            assert_eq!(
                ledger
                    .admit_at(true, 100, Stage::PasswordAdmission)
                    .unwrap(),
                attempt.min(PASSWORD_HISTORY)
            );
        }
        Admission::open(&path)
            .unwrap()
            .block(Intervention::Revoked, Stage::Session, (None, None))
            .unwrap();
        assert!(matches!(
            Admission::open(&path)
                .unwrap()
                .admit_at(false, 100_000, Stage::ConnectionAdmission),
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
            restored.reviews.failures.last().map(|failure| failure.kind),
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
        Admission::open(&path)
            .unwrap()
            .block(Intervention::Revoked, Stage::Session, (None, None))
            .unwrap();
        let mut connections = 0;
        for _ in 0..8 {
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
        assert_eq!(connections, 0);
        assert!(Admission::open(&path)
            .unwrap()
            .record
            .connections
            .is_empty());
        assert!(matches!(
            Admission::open(&path)
                .unwrap()
                .admit(true, Stage::ConnectionAdmission),
            Err(Error::RecoveryRequired)
        ));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn manual_review_is_single_use_and_only_archives_after_verification() {
        let dir = std::env::temp_dir().join(format!("sculk-reviewed-auth-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("device");
        let mut admission = Admission::open(&path).unwrap();
        let now = Admission::now().unwrap();
        admission
            .block(
                Intervention::Rejected,
                Stage::HttpsAuthentication,
                (Some(-997), None),
            )
            .unwrap();
        let initial = admission.review_revision().unwrap().unwrap();
        assert!(matches!(
            admission.admit_at(true, now, Stage::PasswordAdmission),
            Err(Error::RecoveryRequired)
        ));
        assert!(admission
            .admit_reviewed_at("unreviewed", now, Stage::PasswordAdmission)
            .is_err());
        admission
            .admit_reviewed_at(&initial, now, Stage::PasswordAdmission)
            .unwrap();
        admission
            .admit_at(false, now, Stage::ConnectionAdmission)
            .unwrap();
        // Simulate provider rejection, then restart. The first restriction and
        // consumed approval survive, while the next confirmed review is new.
        admission
            .block(
                Intervention::Rejected,
                Stage::PostRegistrationLogin,
                (Some(-997), None),
            )
            .unwrap();
        drop(admission);
        let mut admission = Admission::open(&path).unwrap();
        assert!(matches!(
            admission.admit_at(true, now, Stage::PasswordAdmission),
            Err(Error::RecoveryRequired)
        ));
        assert!(admission
            .admit_reviewed_at(&initial, now, Stage::PasswordAdmission)
            .is_err());
        assert_eq!(admission.record.origin.unwrap().server_status, Some(-997));
        let next = admission.review_revision().unwrap().unwrap();
        assert_ne!(initial, next);
        admission
            .admit_reviewed_at(&next, now + 1, Stage::PasswordAdmission)
            .unwrap();
        admission
            .admit_at(false, now + 1, Stage::ConnectionAdmission)
            .unwrap();
        admission.complete_review().unwrap();
        let closed = serde_json::to_value(Admission::snapshot(&path).unwrap()).unwrap();
        assert_eq!(closed["state"], "available");
        assert_eq!(
            closed["verified_reviews"][0]["origin"]["server_status"],
            -997
        );
        assert_eq!(closed["passwords"]["within_window"], 2);
        assert_eq!(closed["connections"]["within_window"], 2);
        let legacy: serde_json::Value =
            serde_json::from_slice(&fs::read(admission.path).unwrap()).unwrap();
        assert!(legacy["intervention"].is_null());
        assert!(legacy.get("verified_reviews").is_none());
        assert_eq!(
            fs::metadata(admission.review_path).unwrap().mode() & 0o777,
            0o600
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn incorrect_credentials_and_legacy_local_latches_remain_diagnostic() {
        let dir = std::env::temp_dir().join(format!("sculk-local-history-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("device");
        let now = Admission::now().unwrap();
        let expired_lock = serde_json::json!({
            "passwords":[now,now,now],"connections":[now,now,now,now,now],"intervention":"budget",
            "origin":{"stage":"password-admission","recorded_at":now,"budget":"password","server_status":null,"http_status":null},
        });
        let file = sibling(&path, ".recovery.json");
        let mut output = OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&file)
            .unwrap();
        serde_json::to_writer(&mut output, &expired_lock).unwrap();
        drop(output);
        for _ in 0..9 {
            let mut ledger = Admission::open(&path).unwrap();
            ledger
                .admit_at(true, now, Stage::PasswordAdmission)
                .unwrap();
            ledger
                .block(
                    Intervention::Rejected,
                    Stage::HttpsAuthentication,
                    (Some(12), None),
                )
                .unwrap();
        }
        let status = serde_json::to_value(Admission::snapshot(&path).unwrap()).unwrap();
        assert_eq!(status["state"], "available");
        assert_eq!(status["origin"], expired_lock["origin"]);
        assert!(status["review_revision"].is_null());
        assert_eq!(status["last_failure"]["origin"]["server_status"], 12);
        assert_eq!(status["passwords"]["within_window"], PASSWORD_HISTORY);
        assert_eq!(status["connections"]["within_window"], CONNECTION_HISTORY);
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
