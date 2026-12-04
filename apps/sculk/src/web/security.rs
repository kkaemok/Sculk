use super::files::Folder;
use crate::{config::WebSettings, Result};
use axum::http::{header, HeaderMap, Uri};
use ring::{
    digest, pbkdf2,
    rand::{SecureRandom, SystemRandom},
};
use serde::{Deserialize, Serialize};
use std::{
    net::IpAddr,
    num::NonZeroU32,
    sync::Mutex,
    time::{Duration, Instant},
};
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

const ROUNDS: NonZeroU32 = NonZeroU32::new(600_000).unwrap();
const BOOT_TTL: Duration = Duration::from_secs(600);
const RECOVERY_TTL: Duration = Duration::from_secs(300);
const ADMIN_FILE: &str = "web-admin.json";
const VERIFIER_LIMIT: usize = 1024;
pub(super) const PASSWORD_MAX_BYTES: usize = 256;

pub(super) fn token() -> Result<String> {
    let mut bytes = Zeroizing::new([0u8; 32]);
    SystemRandom::new()
        .fill(&mut *bytes)
        .map_err(|_| "secure random source unavailable")?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn same(left: &[u8], right: &[u8]) -> bool {
    left.ct_eq(right).into()
}

fn hash(value: &[u8]) -> [u8; 32] {
    digest::digest(&digest::SHA256, value)
        .as_ref()
        .try_into()
        .expect("SHA-256 length")
}

#[derive(Clone)]
pub(super) struct Origin {
    canonical: String,
    authority: String,
    tls: bool,
    proxy: Option<IpAddr>,
}

impl Origin {
    pub fn load(config: &WebSettings) -> Result<Self> {
        let default = format!(
            "http://{}",
            std::net::SocketAddr::new(config.bind, config.port)
        );
        let uri: Uri = config
            .public_origin
            .as_deref()
            .unwrap_or(&default)
            .parse()?;
        let scheme = uri.scheme_str().ok_or("web origin scheme required")?;
        let authority = uri.authority().ok_or("web origin host required")?;
        let tls = scheme == "https";
        let hostname = authority.host();
        let localhost = hostname == "localhost"
            || hostname
                .trim_matches(['[', ']'])
                .parse::<IpAddr>()
                .is_ok_and(|ip| ip.is_loopback());
        if uri.path() != "/"
            || uri.query().is_some()
            || authority.as_str().contains('@')
            || (tls && config.trusted_proxy.is_none())
            || (!tls
                && (scheme != "http"
                    || !localhost
                    || !config.bind.is_loopback()
                    || config.trusted_proxy.is_some()))
        {
            return Err(
                "web requires loopback HTTP or an explicit HTTPS origin and trusted reverse proxy"
                    .into(),
            );
        }
        let canonical = format!("{scheme}://{authority}");
        if config
            .public_origin
            .as_ref()
            .is_some_and(|origin| origin != &canonical)
            || (tls && authority.port_u16() == Some(443))
            || (!tls && authority.port_u16() == Some(80))
        {
            return Err("use a canonical origin without a trailing slash or default port".into());
        }
        Ok(Self {
            canonical,
            authority: authority.to_string(),
            tls,
            proxy: config.trusted_proxy,
        })
    }

    pub fn accepts(&self, peer: IpAddr, headers: &HeaderMap, mutation: bool) -> bool {
        let one = |name: &str, value: &str| {
            let mut matches = headers.get_all(name).iter();
            matches
                .next()
                .is_some_and(|header| header.as_bytes() == value.as_bytes())
                && matches.next().is_none()
        };
        one("host", &self.authority)
            && (if self.tls {
                self.proxy == Some(peer) && one("x-forwarded-proto", "https")
            } else {
                peer.is_loopback() && !headers.contains_key("x-forwarded-proto")
            })
            && (!mutation || one("origin", &self.canonical))
            && (!headers.contains_key("origin") || one("origin", &self.canonical))
            && !headers
                .get("sec-fetch-site")
                .is_some_and(|header| header == "cross-site")
    }

    fn name(&self) -> &'static str {
        if self.tls {
            "__Host-sculk"
        } else {
            "sculk-local"
        }
    }

    pub fn cookie(&self, value: &str, seconds: u64) -> String {
        format!(
            "{}={value}; Path=/; HttpOnly; SameSite=Strict; Max-Age={seconds}{}",
            self.name(),
            if self.tls { "; Secure" } else { "" }
        )
    }

    pub fn session_cookie<'a>(&self, headers: &'a HeaderMap) -> Option<&'a str> {
        let mut all = headers.get_all(header::COOKIE).iter();
        let cookie = all.next()?.to_str().ok()?;
        if all.next().is_some() {
            return None;
        }
        let mut matches = cookie
            .split(';')
            .filter_map(|pair| pair.trim().split_once('='))
            .filter(|(name, _)| *name == self.name());
        let (_, value) = matches.next()?;
        (matches.next().is_none() && value.len() == 64).then_some(value)
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredPassword {
    version: u8,
    salt: String,
    verifier: [u8; 32],
}

impl StoredPassword {
    fn load(folder: &Folder) -> Result<Option<Self>> {
        let bytes = match folder.read(ADMIN_FILE, VERIFIER_LIMIT) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        let password: Self =
            serde_json::from_slice(&bytes).map_err(|_| "invalid private administrator verifier")?;
        if password.version != 1
            || password.salt.len() != 64
            || !password.salt.bytes().all(|byte| byte.is_ascii_hexdigit())
        {
            return Err("unsupported private administrator verifier".into());
        }
        Ok(Some(password))
    }

    fn create(password: &str) -> Result<Self> {
        let salt = token()?;
        let mut verifier = [0u8; 32];
        pbkdf2::derive(
            pbkdf2::PBKDF2_HMAC_SHA256,
            ROUNDS,
            salt.as_bytes(),
            password.as_bytes(),
            &mut verifier,
        );
        Ok(Self {
            version: 1,
            salt,
            verifier,
        })
    }

    fn matches(&self, password: &str) -> bool {
        pbkdf2::verify(
            pbkdf2::PBKDF2_HMAC_SHA256,
            ROUNDS,
            self.salt.as_bytes(),
            password.as_bytes(),
            &self.verifier,
        )
        .is_ok()
    }

    fn store(folder: &Folder, password: &str, replace: bool) -> Result<Self> {
        if !valid_password(password) {
            return Err(
                "administrator password must be 14–256 UTF-8 bytes without control characters"
                    .into(),
            );
        }
        let stored = Self::create(password)?;
        folder.atomic(ADMIN_FILE, &serde_json::to_vec(&stored)?, replace)?;
        Ok(stored)
    }
}

fn valid_password(password: &str) -> bool {
    (14..=PASSWORD_MAX_BYTES).contains(&password.len()) && !password.chars().any(char::is_control)
}

pub(super) fn password_configured(folder: &Folder) -> Result<bool> {
    Ok(StoredPassword::load(folder)?.is_some())
}

// The caller holds the same ownership lock as the web panel. Check existing
// file safety before replacing it, including during recovery from invalid JSON.
pub(super) fn replace_password(folder: &Folder, password: &str) -> Result<()> {
    let replace = match folder.read(ADMIN_FILE, VERIFIER_LIMIT) {
        Ok(_) => true,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
        Err(error) => return Err(error.into()),
    };
    StoredPassword::store(folder, password, replace)?;
    Ok(())
}

struct Session {
    id: [u8; 32],
    csrf: Zeroizing<String>,
    epoch: u64,
    expires: Instant,
}

struct State {
    password: Option<StoredPassword>,
    setup: Option<([u8; 32], Instant)>,
    session: Option<Session>,
    epoch: u64,
    next_attempt: Instant,
    failures: u8,
    pending: bool,
}

pub(super) struct Admin {
    state: Mutex<State>,
    expiry: Duration,
}
pub(super) struct Login {
    pub token: Zeroizing<String>,
    pub seconds: u64,
}
pub(super) struct Principal {
    pub epoch: u64,
    pub csrf: Zeroizing<String>,
}

#[derive(Clone, Copy)]
pub(super) enum Denial {
    Invalid,
    Busy,
    Limited,
    Storage,
}

impl Admin {
    pub fn open(folder: &Folder, minutes: u64) -> Result<(Self, Option<Zeroizing<String>>)> {
        let (password, setup, reveal) = if let Some(password) = StoredPassword::load(folder)? {
            (Some(password), None, None)
        } else {
            let token = Zeroizing::new(token()?);
            (
                None,
                Some((hash(token.as_bytes()), Instant::now() + BOOT_TTL)),
                Some(token),
            )
        };
        Ok((
            Self {
                state: Mutex::new(State {
                    password,
                    setup,
                    session: None,
                    epoch: 0,
                    next_attempt: Instant::now(),
                    failures: 0,
                    pending: false,
                }),
                expiry: Duration::from_secs(minutes * 60),
            },
            reveal,
        ))
    }

    pub fn bootstrap_required(&self) -> bool {
        self.state
            .lock()
            .is_ok_and(|state| state.password.is_none())
    }

    pub(super) fn recovery_available(&self) -> bool {
        self.state.lock().is_ok_and(|state| {
            state.password.is_some()
                && state
                    .setup
                    .is_some_and(|(_, expires)| expires > Instant::now())
        })
    }

    pub(super) fn issue_setup(&self) -> Result<Zeroizing<String>> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| "administrator state unavailable")?;
        if state.pending {
            return Err("another administrator operation is in progress".into());
        }
        let token = Zeroizing::new(token()?);
        state.setup = Some((hash(token.as_bytes()), Instant::now() + RECOVERY_TTL));
        Ok(token)
    }

    pub fn authenticate(
        &self,
        folder: &Folder,
        password: &str,
        setup: Option<&str>,
    ) -> std::result::Result<Login, Denial> {
        let (stored, bootstrap) = {
            let mut state = self.state.lock().map_err(|_| Denial::Storage)?;
            let now = Instant::now();
            if state.pending {
                return Err(Denial::Busy);
            }
            if now < state.next_attempt {
                return Err(Denial::Limited);
            }
            state.next_attempt = now + Duration::from_secs(1);
            state.pending = true;
            let bootstrap = match (state.setup, setup) {
                (Some((expected, expires)), Some(token)) => {
                    token.len() == 64 && expires > now && same(&expected, &hash(token.as_bytes()))
                }
                _ => false,
            };
            (state.password.clone(), bootstrap)
        };
        let result = if !valid_password(password) {
            Err(Denial::Invalid)
        } else if bootstrap {
            StoredPassword::store(folder, password, stored.is_some())
                .map(Some)
                .map_err(|_| Denial::Storage)
        } else if let (Some(stored), None) = (&stored, setup) {
            if stored.matches(password) {
                Ok(None)
            } else {
                Err(Denial::Invalid)
            }
        } else {
            Err(Denial::Invalid)
        };
        let mut state = self.state.lock().map_err(|_| Denial::Storage)?;
        state.pending = false;
        match result {
            Ok(new) => {
                if let Some(password) = new {
                    state.password = Some(password);
                    state.setup = None;
                    state.session = None;
                }
                let token = Zeroizing::new(token().map_err(|_| Denial::Storage)?);
                let csrf = Zeroizing::new(token_for_csrf()?);
                state.failures = 0;
                state.epoch = state.epoch.checked_add(1).ok_or(Denial::Storage)?;
                state.session = Some(Session {
                    id: hash(token.as_bytes()),
                    csrf,
                    epoch: state.epoch,
                    expires: Instant::now() + self.expiry,
                });
                Ok(Login {
                    token,
                    seconds: self.expiry.as_secs(),
                })
            }
            Err(error) => {
                if matches!(error, Denial::Storage) {
                    state.reload_after_failed_write(folder);
                }
                state.failed_attempt();
                Err(error)
            }
        }
    }

    pub(super) fn change_password(
        &self,
        folder: &Folder,
        epoch: u64,
        current: &str,
        new: &str,
    ) -> std::result::Result<(), Denial> {
        let old = {
            let mut state = self.state.lock().map_err(|_| Denial::Storage)?;
            let now = Instant::now();
            if state.pending {
                return Err(Denial::Busy);
            }
            if now < state.next_attempt {
                return Err(Denial::Limited);
            }
            if state
                .session
                .as_ref()
                .is_none_or(|s| s.epoch != epoch || s.expires <= now)
            {
                return Err(Denial::Invalid);
            }
            let old = state.password.clone().ok_or(Denial::Invalid)?;
            state.next_attempt = now + Duration::from_secs(1);
            state.pending = true;
            old
        };
        let result = if valid_password(current) && valid_password(new) && old.matches(current) {
            StoredPassword::store(folder, new, true).map_err(|_| Denial::Storage)
        } else {
            Err(Denial::Invalid)
        };
        let mut state = self.state.lock().map_err(|_| Denial::Storage)?;
        state.pending = false;
        match result {
            Ok(replacement) => {
                state.password = Some(replacement);
                state.session = None;
                state.setup = None;
                state.failures = 0;
                Ok(())
            }
            Err(error) => {
                if matches!(error, Denial::Storage) {
                    state.reload_after_failed_write(folder);
                }
                state.failed_attempt();
                Err(error)
            }
        }
    }

    pub fn check(&self, token: &str, csrf: Option<&str>) -> Option<Principal> {
        let mut state = self.state.lock().ok()?;
        if state
            .session
            .as_ref()
            .is_some_and(|session| session.expires <= Instant::now())
        {
            state.session = None;
        }
        let session = state.session.as_ref()?;
        if same(&session.id, &hash(token.as_bytes()))
            && csrf.is_none_or(|presented| same(session.csrf.as_bytes(), presented.as_bytes()))
        {
            Some(Principal {
                epoch: session.epoch,
                csrf: session.csrf.clone(),
            })
        } else {
            None
        }
    }

    pub fn revoke(&self, epoch: u64) {
        if let Ok(mut state) = self.state.lock() {
            if state
                .session
                .as_ref()
                .is_some_and(|session| session.epoch == epoch)
            {
                state.session = None;
            }
        }
    }

    pub fn active(&self, epoch: u64) -> bool {
        self.state.lock().is_ok_and(|state| {
            state
                .session
                .as_ref()
                .is_some_and(|session| session.epoch == epoch && session.expires > Instant::now())
        })
    }
}

impl State {
    fn reload_after_failed_write(&mut self, folder: &Folder) {
        // A rename can succeed before directory fsync fails. Never keep an
        // old session or verifier cached when persistence is uncertain.
        self.session = None;
        self.setup = None;
        self.password = StoredPassword::load(folder).ok().flatten();
    }

    fn failed_attempt(&mut self) {
        self.failures = self.failures.saturating_add(1);
        if self.failures >= 5 {
            self.next_attempt = Instant::now() + Duration::from_secs(60);
        }
    }
}
fn token_for_csrf() -> std::result::Result<String, Denial> {
    token().map_err(|_| Denial::Storage)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::web::files::Files;

    #[test]
    fn existing_verifier_accepts_its_password_and_replacement_revokes_the_session() {
        let root = tempfile::tempdir().unwrap();
        let folder = Folder::private(root.path(), true).unwrap().unwrap();
        let owner = folder.lock_web().unwrap();
        let legacy = br#"{"version":1,"salt":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef","verifier":[42,182,185,168,247,27,227,165,51,76,138,151,65,217,183,208,62,230,109,228,175,69,133,192,174,245,251,138,126,252,19,132]}"#;
        folder.atomic(ADMIN_FILE, legacy, false).unwrap();
        let (admin, setup) = Admin::open(&folder, 5).unwrap();
        assert!(setup.is_none());
        assert!(matches!(
            admin.authenticate(&folder, "incorrect fixture password", None),
            Err(Denial::Invalid)
        ));
        admin.state.lock().unwrap().next_attempt = Instant::now();
        let session = admin
            .authenticate(&folder, "legacy fixture password", None)
            .ok()
            .unwrap();
        assert!(admin.check(&session.token, None).is_some());
        drop(admin);
        drop(owner);

        let owner = folder.lock_web().unwrap();
        replace_password(&folder, "replacement fixture password").unwrap();
        drop(owner);
        let _owner = folder.lock_web().unwrap();
        let (admin, setup) = Admin::open(&folder, 5).unwrap();
        assert!(setup.is_none());
        assert!(admin.check(&session.token, None).is_none());
        assert!(matches!(
            admin.authenticate(&folder, "legacy fixture password", None),
            Err(Denial::Invalid)
        ));
        admin.state.lock().unwrap().next_attempt = Instant::now();
        assert!(admin
            .authenticate(&folder, "replacement fixture password", None)
            .is_ok());
    }

    #[test]
    fn initial_password_from_disk_invalidates_an_outstanding_setup_token() {
        let root = tempfile::tempdir().unwrap();
        let folder = Folder::private(root.path(), true).unwrap().unwrap();
        let owner = folder.lock_web().unwrap();
        let (admin, token) = Admin::open(&folder, 5).unwrap();
        assert!(admin.bootstrap_required());
        let token = token.unwrap();
        drop(admin);
        drop(owner);

        let owner = folder.lock_web().unwrap();
        replace_password(&folder, "initial fixture password").unwrap();
        drop(owner);
        let _owner = folder.lock_web().unwrap();
        let (admin, setup) = Admin::open(&folder, 5).unwrap();
        assert!(setup.is_none());
        assert!(!admin.bootstrap_required());
        assert!(matches!(
            admin.authenticate(&folder, "initial fixture password", Some(&token)),
            Err(Denial::Invalid)
        ));
        admin.state.lock().unwrap().next_attempt = Instant::now();
        assert!(admin
            .authenticate(&folder, "initial fixture password", None)
            .is_ok());
    }

    #[test]
    fn only_exact_https_proxy_host_and_origin_are_admitted() {
        let origin = Origin::load(&WebSettings {
            enabled: true,
            bind: "0.0.0.0".parse().unwrap(),
            port: 8080,
            public_origin: Some("https://bot.example.test".to_owned()),
            trusted_proxy: Some("192.0.2.4".parse().unwrap()),
            ..WebSettings::default()
        })
        .unwrap();
        let mut headers = HeaderMap::new();
        headers.insert("host", "bot.example.test".parse().unwrap());
        headers.insert("origin", "https://bot.example.test".parse().unwrap());
        headers.insert("x-forwarded-proto", "https".parse().unwrap());
        assert!(!origin.accepts("192.0.2.9".parse().unwrap(), &headers, true));
        assert!(origin.accepts("192.0.2.4".parse().unwrap(), &headers, true));
        assert!(origin
            .cookie("fixture", 30)
            .contains("HttpOnly; SameSite=Strict; Max-Age=30; Secure"));
        assert!(origin.cookie("fixture", 30).starts_with("__Host-sculk="));
        headers.append("x-forwarded-proto", "http".parse().unwrap());
        assert!(!origin.accepts("192.0.2.4".parse().unwrap(), &headers, true));
        let insecure = WebSettings {
            bind: "0.0.0.0".parse().unwrap(),
            public_origin: Some("http://bot.example.test".into()),
            ..WebSettings::default()
        };
        assert!(Origin::load(&insecure).is_err());
    }

    #[test]
    fn expired_setup_and_session_and_simultaneous_redemption_fail_closed() {
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir(root.path().join("scripts")).unwrap();
        let files = Files::open(root.path(), std::path::Path::new("scripts")).unwrap();
        let (mut admin, setup) = Admin::open(&files.private, 5).unwrap();
        let setup = setup.unwrap();
        admin.state.lock().unwrap().setup.as_mut().unwrap().1 = Instant::now();
        assert!(matches!(
            admin.authenticate(&files.private, "fixture-password", Some(&setup)),
            Err(Denial::Invalid)
        ));
        {
            let mut state = admin.state.lock().unwrap();
            state.next_attempt = Instant::now();
            state.setup.as_mut().unwrap().1 = Instant::now() + Duration::from_secs(10);
        }
        admin.expiry = Duration::ZERO;
        let (a, b) = std::thread::scope(|scope| {
            let left = scope
                .spawn(|| admin.authenticate(&files.private, "fixture-password", Some(&setup)));
            let right = scope
                .spawn(|| admin.authenticate(&files.private, "fixture-password", Some(&setup)));
            (left.join().unwrap(), right.join().unwrap())
        });
        assert_ne!(a.is_ok(), b.is_ok());
        let login = a.ok().or_else(|| b.ok()).unwrap();
        assert!(admin.check(&login.token, None).is_none());
        assert!(!admin.bootstrap_required());
    }
}
