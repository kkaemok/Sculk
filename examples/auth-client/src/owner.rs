use crate::{
    ask, fail, pin_matches,
    session_policy::{lock_account, session_intervention, Admission, Intervention},
    ui, Failure, Progress, Stage,
};
use sculk_client::{
    auth::{self, AndroidProfile, Credentials, DeviceIdentity, Limits, Provider},
    connect::{self, Endpoint},
    dial::{ConnectProxy, DirectTcp},
    profile::{Connector, Profile, Settings},
    read_only::RoomId,
    recovery::{connect_with_retry, AttemptError, RetryPolicy},
    session::{AuthError, Session, State as SessionState},
    tls::{TlsSettings, TrustStore},
    Config,
};
use sculk_protocol::handshake::ServerKey;
use serde::{Deserialize, Serialize};
use std::{
    future::Future,
    io,
    path::{Path, PathBuf},
    pin::Pin,
    time::Duration,
};
use tokio::{net::TcpStream, sync::watch};
use zeroize::Zeroizing;

#[derive(Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
struct Configuration {
    expected_user_id: u64,
    email: String,
    device_file: PathBuf,
    server_key_file: PathBuf,
    server_key_sha256: String,
    connection_mode: ConnectionMode,
    tcp_proxy_host: Option<String>,
    tcp_proxy_port: Option<u16>,
    allowed_endpoints: Vec<Destination>,
    follow_assigned_endpoints: bool,
    app_version: String,
    os_version: String,
    api_level: String,
    device_name: String,
    test_room_id: Option<i64>,
    test_message_file: Option<PathBuf>,
    profile_validated: bool,
    protocol_profile: Option<String>,
    validated_protocol_profile: Option<String>,
    credential_age_seconds: Option<u64>,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
enum ConnectionMode {
    #[default]
    Proxy,
    Direct,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Destination {
    host: String,
    port: u16,
}

enum Route {
    Proxy(ConnectProxy),
    Direct(DirectTcp, bool),
}

impl Route {
    fn configure(config: &Configuration, endpoints: &[Endpoint]) -> Result<Self, Failure> {
        let timeout = Duration::from_secs(10);
        match (
            &config.connection_mode,
            &config.tcp_proxy_host,
            config.tcp_proxy_port,
        ) {
            (ConnectionMode::Proxy, Some(host), Some(port)) => Ok(Self::Proxy(
                ConnectProxy::new(host.clone(), port, endpoints.to_vec(), timeout)
                    .map_err(|_| fail("invalid CONNECT proxy settings"))?,
            )),
            (ConnectionMode::Direct, None, None) => Ok(Self::Direct(
                DirectTcp::new(endpoints.to_vec(), timeout)?,
                config.follow_assigned_endpoints,
            )),
            _ => Err(fail("connection mode and proxy settings disagree")),
        }
    }

    async fn dial(
        &self,
        endpoint: Endpoint,
        cancel: watch::Receiver<bool>,
    ) -> io::Result<TcpStream> {
        match self {
            Self::Proxy(route) => route.dial(endpoint, cancel).await,
            Self::Direct(route, _) => route.dial(endpoint, cancel).await,
        }
    }

    async fn dial_protocol(
        &self,
        stage: connect::Stage,
        endpoint: Endpoint,
        cancel: watch::Receiver<bool>,
    ) -> io::Result<TcpStream> {
        match self {
            Self::Direct(route, true) if stage != connect::Stage::Booking => {
                route.dial_assigned_tablet(stage, endpoint, cancel).await
            }
            _ => self.dial(endpoint, cancel).await,
        }
    }
}

impl Configuration {
    fn read(path: &Path) -> Result<Self, Failure> {
        let bytes = auth::read_private_file(path, 16_384)
            .map_err(|_| fail("private authentication JSON unavailable or unsafe"))?;
        serde_json::from_slice(&bytes).map_err(|_| fail("invalid private authentication JSON"))
    }

    fn endpoints(&self) -> Result<Vec<Endpoint>, Failure> {
        if self.allowed_endpoints.is_empty() || self.allowed_endpoints.len() > 128 {
            return Err(fail("configure 1..128 authorized allowed_endpoints"));
        }
        self.allowed_endpoints
            .iter()
            .map(|endpoint| {
                Endpoint::new(&endpoint.host, endpoint.port)
                    .map_err(|_| fail("invalid endpoint in allowed_endpoints"))
            })
            .collect()
    }
}

/// Specific local validation requirements. All entries are static labels.
#[derive(Debug)]
pub struct ConfigurationIssues(pub Vec<&'static str>);
impl std::fmt::Display for ConfigurationIssues {
    fn fmt(&self, output: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        output.write_str("check the listed private configuration settings")
    }
}
impl std::error::Error for ConfigurationIssues {}

/// Build the same private schema for a browser-managed installation. The fixed
/// paths and validated-profile attestation belong to the local host.
pub fn browser_configuration(
    settings: serde_json::Value,
    device: &Path,
    key: &Path,
) -> Result<Vec<u8>, Failure> {
    let settings = settings
        .as_object()
        .ok_or_else(|| fail("profile settings must be an object"))?;
    if [
        "device_file",
        "server_key_file",
        "test_message_file",
        "profile_validated",
        "validated_protocol_profile",
    ]
    .iter()
    .any(|name| settings.contains_key(*name))
    {
        return Err(fail(
            "managed profile paths and live validation are host controlled",
        ));
    }
    let mut config: Configuration =
        serde_json::from_value(serde_json::Value::Object(settings.clone()))
            .map_err(|_| fail("invalid managed profile settings"))?;
    config.device_file = device.to_owned();
    config.server_key_file = key.to_owned();
    Ok(serde_json::to_vec_pretty(&config)?)
}

pub fn browser_profile(path: &Path) -> Result<serde_json::Value, Failure> {
    let config = Configuration::read(path)?;
    let mut view = serde_json::to_value(&config)?;
    let fields = view
        .as_object_mut()
        .ok_or_else(|| fail("invalid managed profile"))?;
    for field in ["device_file", "server_key_file", "test_message_file"] {
        fields.remove(field);
    }
    fields.insert(
        "expected_user_id".into(),
        (config.expected_user_id != 0)
            .then(|| config.expected_user_id.to_string())
            .into(),
    );
    fields.insert(
        "test_room_id".into(),
        config.test_room_id.map(|id| id.to_string()).into(),
    );
    Ok(view)
}

/// Persist an owner attestation only when the caller can prove the complete
/// selected-room compatibility sequence for this very configuration.
pub fn browser_attestation(path: &Path) -> Result<Vec<u8>, Failure> {
    let mut config = Configuration::read(path)?;
    config.profile_validated = true;
    config.validated_protocol_profile = Some(
        config
            .protocol_profile
            .clone()
            .unwrap_or_else(|| "android-legacy".into()),
    );
    Ok(serde_json::to_vec_pretty(&config)?)
}

/// Checked local settings. Loading them does not open a socket or create a device.
pub struct Prepared {
    config: Configuration,
    profile: AndroidProfile,
    connector: Connector,
    route: Route,
    room: Option<RoomId>,
    existing_identity: bool,
}

/// A password supplied through an explicit operator gate for this process.
pub struct Approved {
    password: Zeroizing<String>,
    registered_only: bool,
    recovery_review: Option<String>,
}

impl Approved {
    /// The authenticated frontend confirmed the exact recorded restriction was
    /// reviewed in the official app and authorized one manual account flow.
    pub fn with_recovery_review(mut self, revision: String) -> Self {
        self.recovery_review = Some(revision);
        self
    }
}

/// Local operator decision outcome. A provider does not report these errors.
#[derive(Debug)]
pub enum RegistrationDecision {
    Declined,
    TimedOut,
    Cancelled,
    Unavailable,
}

impl RegistrationDecision {
    pub(crate) fn category(&self) -> &'static str {
        match self {
            Self::Declined => "registration-consent-declined",
            Self::TimedOut => "registration-consent-expired",
            Self::Cancelled => "registration-consent-cancelled",
            Self::Unavailable => "registration-consent-unavailable",
        }
    }
}

impl std::fmt::Display for RegistrationDecision {
    fn fmt(&self, format: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        format.write_str(self.category())
    }
}

impl std::error::Error for RegistrationDecision {}

/// Trusted, private human interaction for the shared account workflow.
/// A challenge must only be delivered to the principal that approved the run.
pub trait RegistrationUi: Sync {
    fn approve(
        &self,
        cancel: watch::Receiver<bool>,
    ) -> Pin<Box<dyn Future<Output = io::Result<bool>> + Send + '_>>;
    fn challenge(&self, code: &str) -> io::Result<()>;
    /// Display the code with the provider/local upper bound when available.
    fn challenge_with_window(&self, code: &str, _window: Duration) -> io::Result<()> {
        self.challenge(code)
    }
    fn clear_challenge(&self);
}

struct Terminal;
impl RegistrationUi for Terminal {
    fn approve(
        &self,
        cancel: watch::Receiver<bool>,
    ) -> Pin<Box<dyn Future<Output = io::Result<bool>> + Send + '_>> {
        Box::pin(ui::registration_approval(cancel))
    }
    fn challenge(&self, code: &str) -> io::Result<()> {
        ui::show_challenge(code)
    }
    fn clear_challenge(&self) {}
}

struct ClearChallenge<'a>(&'a dyn RegistrationUi);
impl Drop for ClearChallenge<'_> {
    fn drop(&mut self) {
        self.0.clear_challenge();
    }
}

/// Account transport state, independent of web and room lifecycles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccountState {
    Disconnected,
    Connecting,
    Authenticated,
    Recovering,
    InterventionRequired,
    Stopped,
}

/// Owner-approved credentials and the exact route/profile bound to their UUID.
pub struct Authorized {
    user_id: u64,
    authorization: tokio::sync::Mutex<(Provider, Credentials)>,
    implicit_token_age: bool,
    device: Zeroizing<String>,
    connector: Connector,
    route: Route,
    lease: std::sync::Arc<AccountLease>,
    attempt: tokio::sync::Mutex<()>,
    automatic_reconnects: std::sync::atomic::AtomicU16,
    admission: std::sync::Mutex<Admission>,
    state: watch::Sender<AccountState>,
}

struct AccountOperation<'a>(&'a Authorized);

impl Drop for AccountOperation<'_> {
    fn drop(&mut self) {
        let state = *self.0.state.borrow();
        if matches!(state, AccountState::Connecting | AccountState::Recovering) {
            self.0.transition(AccountState::Stopped, "operation-ended");
        }
    }
}

struct AccountLease {
    _device: std::fs::File,
    _account: std::fs::File,
    _email: std::fs::File,
}

// Retain the account lock until the driver drops the actual socket, including
// cancellation paths and callers that drop Authorized before the Session.
struct LeasedSocket {
    stream: TcpStream,
    _lease: std::sync::Arc<AccountLease>,
}

impl tokio::io::AsyncRead for LeasedSocket {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_read(cx, buf)
    }
}

impl tokio::io::AsyncWrite for LeasedSocket {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &[u8],
    ) -> std::task::Poll<io::Result<usize>> {
        Pin::new(&mut self.stream).poll_write(cx, buf)
    }

    fn poll_flush(
        mut self: Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_flush(cx)
    }

    fn poll_shutdown(
        mut self: Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_shutdown(cx)
    }
}

impl Prepared {
    pub fn load(path: &Path, progress: &Progress, require_room: bool) -> Result<Self, Failure> {
        Self::load_inner(path, progress, require_room, false)
    }

    /// Allow an unbound identity for browser onboarding, not CLI/service runs.
    pub fn load_web(path: &Path, progress: &Progress, require_room: bool) -> Result<Self, Failure> {
        Self::load_inner(path, progress, require_room, true)
    }

    fn load_inner(
        path: &Path,
        progress: &Progress,
        require_room: bool,
        allow_discovery: bool,
    ) -> Result<Self, Failure> {
        let config = Configuration::read(path)?;
        let selected = config
            .protocol_profile
            .as_deref()
            .map(str::parse::<Profile>)
            .transpose()?
            .unwrap_or_default();
        let mut issues = Vec::new();
        if (config.expected_user_id == 0
            && (!allow_discovery
                || require_room
                || config.test_room_id.is_some()
                || config.profile_validated
                || config.validated_protocol_profile.is_some()))
            || config.expected_user_id > i64::MAX as u64
            || config.email.is_empty()
            || config.email.len() > 320
            || config.email.chars().any(char::is_control)
        {
            issues.push("account identity (expected_user_id and email)");
        }
        let profile = AndroidProfile {
            app_version: config.app_version.clone(),
            os_version: config.os_version.clone(),
            api_level: config.api_level.clone(),
            device_name: config.device_name.clone(),
        };
        if profile.validate().is_err() {
            issues.push("client profile (app_version, os_version, api_level and device_name)");
        } else {
            if profile.validate_for(selected).is_err() {
                eprintln!("android-tablet requires the documented app_version 25.9.2, os_version 13 and api_level 33 for the owner-authorized device");
                return Err(sculk_client::profile::UnsupportedProfile.into());
            }
        }
        if config
            .validated_protocol_profile
            .as_deref()
            .map(str::parse::<Profile>)
            .transpose()?
            .is_some_and(|validated| validated != selected)
        {
            issues.push("validated_protocol_profile must match protocol_profile");
        }
        if !config.device_file.is_absolute() {
            issues.push("absolute device_file path");
        }
        if !config.server_key_file.is_absolute() {
            issues.push("absolute server_key_file path to an independently trusted key");
        }
        if config.server_key_sha256.len() != 64
            || !config
                .server_key_sha256
                .bytes()
                .all(|b| b.is_ascii_hexdigit())
        {
            issues.push("independently verified server_key_sha256 fingerprint");
        }
        let room = config
            .test_room_id
            .and_then(|value| RoomId::new(value).ok());
        if room.is_none() && (require_room || config.test_room_id.is_some()) {
            issues.push("positive test_room_id for an operator-authorized room");
        }
        let booking = Endpoint::new("booking-loco.kakao.com", 443)?;
        let endpoints = config.endpoints();
        if !endpoints
            .as_ref()
            .is_ok_and(|endpoints| endpoints.contains(&booking))
        {
            issues.push("authorized allowed_endpoints including Booking");
        }
        if config.follow_assigned_endpoints {
            if selected != Profile::AndroidTablet
                || !matches!(config.connection_mode, ConnectionMode::Direct)
            {
                issues.push("automatic assigned endpoints require Android Tablet and Direct TCP");
            }
        } else if let Some(port) = selected.chat_tls_port() {
            if !endpoints
                .as_ref()
                .is_ok_and(|routes| routes.iter().any(|route| route.port() == port))
            {
                issues.push(
                    "enable automatic assigned endpoints or approve a chat endpoint on port 10009",
                );
            }
        }
        if config
            .credential_age_seconds
            .is_some_and(|sec| !(1..=86400).contains(&sec))
        {
            issues.push("credential_age_seconds must be 1..86400");
        }
        if !issues.is_empty() {
            for issue in &issues {
                eprintln!("configuration missing or invalid: {issue}");
            }
            return Err(Box::new(ConfigurationIssues(issues)));
        }
        let endpoints = endpoints?;
        let route = Route::configure(&config, &endpoints)?;
        progress.completed(Stage::Configuration);
        progress.stage.set(Stage::ServerKey);
        let key = auth::read_private_file(&config.server_key_file, 4096)
            .map_err(|_| fail("independently trusted public key file is missing or unsafe"))?;
        if !pin_matches(&key, &config.server_key_sha256) {
            return Err(fail("RSA public-key fingerprint mismatch"));
        }
        let key = ServerKey::from_pkcs1_der(&key).map_err(|_| fail("invalid RSA public key"))?;
        progress.completed(Stage::ServerKey);
        progress.stage.set(Stage::SystemTrust);
        let mut trust = TrustStore::empty();
        for cert in rustls_native_certs::load_native_certs().certs {
            trust.add(cert).map_err(|_| fail("invalid system CA"))?;
        }
        if trust.is_empty() {
            return Err(fail("system trust store unavailable"));
        }
        progress.stage.set(Stage::DeviceIdentity);
        let existing_identity = match std::fs::symlink_metadata(&config.device_file) {
            Ok(_) => {
                DeviceIdentity::load_existing(&config.device_file).map_err(|_| {
                    fail("existing device identity has invalid contents or permissions")
                })?;
                true
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => false,
            Err(_) => return Err(fail("device identity could not be inspected")),
        };
        let settings = Settings {
            booking,
            tls: TlsSettings::with_roots(trust),
            transport: Config {
                request_timeout: Duration::from_secs(5),
                ..Config::default()
            },
            stage_timeout: Duration::from_secs(15),
            total_timeout: Duration::from_secs(60),
            session_lease: Duration::from_secs(86400),
        };
        let mut connector = Connector::new(selected, profile.loco_profile(), key, settings)?;
        connector.heartbeat(Duration::from_secs(30))?;
        let prepared = Self {
            config,
            profile,
            connector,
            route,
            room,
            existing_identity,
        };
        println!("protocol-profile={selected} device-identity-present={existing_identity} owner-profile-validation-recorded={} room-configured={}", prepared.profile_validated(), room.is_some());
        Ok(prepared)
    }

    pub fn matches_account(&self, email: &str) -> bool {
        self.config.email == email
    }

    pub fn has_device_identity(&self) -> bool {
        self.existing_identity
    }

    /// A previously verified browser profile or existing recovery ledger must
    /// use its original local identity. The CLI still supports genuine enrollment
    /// of a new device with a manually configured account ID.
    pub fn browser_identity_missing(&self) -> bool {
        !self.existing_identity
            && (self.config.expected_user_id != 0 || Admission::exists(&self.config.device_file))
    }

    /// The frontend is responsible for verifying its principal and explicit,
    /// single-run account, room and write consent before calling this method.
    pub fn permit_confirmed_browser(
        &self,
        email: &str,
        password: Zeroizing<String>,
        selected_room: impl Into<Option<RoomId>>,
    ) -> Result<Approved, Failure> {
        if !self.matches_account(email)
            || self.room != selected_room.into()
            || password.is_empty()
            || password.len() > 1024
            || password.contains(['\r', '\n', '\0'])
        {
            return Err(fail(
                "browser authorization does not match the configured account and room",
            ));
        }
        Ok(Approved {
            password,
            registered_only: false,
            recovery_review: None,
        })
    }

    pub fn room(&self) -> Option<RoomId> {
        self.room
    }

    pub fn monitor(&mut self, monitor: sculk_client::monitor::Monitor) {
        self.connector.monitor(monitor);
    }

    fn profile_validated(&self) -> bool {
        self.config.profile_validated
            && (self.connector.profile() == Profile::AndroidLegacy
                || self.config.validated_protocol_profile.is_some())
    }

    pub fn require_validated_profile(&self) -> Result<(), Failure> {
        if self.profile_validated() {
            Ok(())
        } else {
            Err(fail("continuous operation requires an owner-validated client profile and approved room (profile_validated and, for tablet, validated_protocol_profile)"))
        }
    }

    pub fn test_message(&self) -> Result<Zeroizing<String>, Failure> {
        let path = self
            .config
            .test_message_file
            .as_ref()
            .filter(|p| p.is_absolute())
            .ok_or_else(|| fail("send-one requires an absolute test_message_file path"))?;
        let data = auth::read_private_file(path, 16384)?;
        let text = std::str::from_utf8(&data).map_err(|_| fail("invalid UTF-8 test message"))?;
        if text.is_empty() || text.contains('\0') {
            return Err(fail("invalid test message"));
        }
        Ok(Zeroizing::new(text.to_owned()))
    }

    /// Account and room authorization are separate from any permission to send.
    pub fn permit_terminal(
        &self,
        progress: &Progress,
        confirm_room: bool,
        writes: bool,
    ) -> Result<Approved, Failure> {
        progress.stage.set(Stage::AccountAuthorization);
        if !ask(
            "Authorize this configured account for KakaoTalk authentication and connection?",
            "authorize",
        ) {
            return Err(fail("account authorization declined"));
        }
        if confirm_room {
            progress.stage.set(Stage::RoomAuthorization);
            let room = self.room.ok_or_else(|| fail("missing selected room"))?;
            if !ask(
                &format!(
                    "Confirm authorization for the configured room {}.",
                    room.get()
                ),
                "room",
            ) {
                return Err(fail("room authorization declined"));
            }
        }
        if writes {
            progress.stage.set(Stage::RoomAuthorization);
            if !ask(
                "Authorize the loaded scripts to send text in this room during this run?",
                "write",
            ) {
                return Err(fail("script write authorization declined"));
            }
        }
        let recovery = Admission::snapshot(&self.config.device_file)?;
        let recovery_review = if let Some(revision) = recovery.review_revision() {
            if !ask(
                "The provider previously restricted this account or session. Review the recorded reason and verify that the issue has been resolved in the official KakaoTalk app. Authorize one manual recovery using the existing device?",
                "recover",
            ) {
                return Err(fail("account recovery was not approved"));
            }
            Some(revision.to_owned())
        } else {
            None
        };
        progress.stage.set(Stage::PasswordInput);
        let password = rpassword::prompt_password("Account password (hidden): ")
            .map_err(|_| fail("password prompt failed"))?;
        Ok(Approved {
            password: Zeroizing::new(password),
            registered_only: false,
            recovery_review,
        })
    }

    /// Acquire credentials once, with separate human registration approval if needed.
    pub async fn authorize(
        self,
        approval: Approved,
        refresh: bool,
        progress: &Progress,
        cancel: watch::Receiver<bool>,
    ) -> Result<Authorized, Failure> {
        self.authorize_with(approval, refresh, progress, cancel, &Terminal)
            .await
    }

    /// Reuse the same provider, device lock and bounded registration sequence.
    pub async fn authorize_with(
        self,
        approval: Approved,
        refresh: bool,
        progress: &Progress,
        cancel: watch::Receiver<bool>,
        frontend: &dyn RegistrationUi,
    ) -> Result<Authorized, Failure> {
        ensure_active(&cancel)?;
        progress.stage.set(Stage::DeviceIdentity);
        let identity = if approval.registered_only
            || approval.recovery_review.is_some()
            || self.existing_identity
            || Admission::exists(&self.config.device_file)
        {
            if (approval.registered_only || approval.recovery_review.is_some())
                && !self.existing_identity
            {
                return Err(fail(
                    "the service requires a previously approved device identity",
                ));
            }
            DeviceIdentity::load_existing(&self.config.device_file)?
        } else {
            DeviceIdentity::load_or_create(&self.config.device_file)?
        };
        let device_lock = lock_device(&self.config.device_file)?;
        let email_key = Zeroizing::new(format!("email:{}", self.config.email.to_lowercase()));
        let email_lock = lock_account(email_key.as_bytes())?;
        let account_lock = (self.config.expected_user_id != 0)
            .then(|| lock_account(self.config.expected_user_id.to_be_bytes()))
            .transpose()?;
        let mut admission = Admission::open(&self.config.device_file)?;
        let mut limits = Limits::default();
        if let Some(seconds) = self.config.credential_age_seconds {
            limits.token_age = Duration::from_secs(seconds);
        }
        let mut provider = if self.config.expected_user_id == 0 {
            Provider::new_discovery(self.profile, identity, limits)?
        } else {
            Provider::new(self.profile, identity, self.config.expected_user_id, limits)?
        };
        if self.config.credential_age_seconds.is_none() {
            provider.server_age_limit(Duration::from_secs(86400))?;
        }
        let email = Zeroizing::new(self.config.email);
        progress.stage.set(Stage::PasswordAdmission);
        provider.validate_login_submission(&email, &approval.password)?;
        ensure_active(&cancel)?;
        if let Some(revision) = approval.recovery_review.as_deref() {
            admission.admit_reviewed(revision, Stage::PasswordAdmission)?;
        } else {
            admission.admit(true, Stage::PasswordAdmission)?;
        }
        progress.stage.set(Stage::HttpsAuthentication);
        let account_result: Result<Credentials, Failure> = async {
            let mut credentials = match provider
                .login(&email, &approval.password, cancel.clone())
                .await?
            {
                Some(credentials) => credentials,
                None if approval.registered_only => {
                    return Err(fail(
                        "device approval required; use the interactive owner probe",
                    ));
                }
                None => {
                    progress.stage.set(Stage::DeviceRegistrationApproval);
                    match frontend.approve(cancel.clone()).await {
                        Ok(true) => {}
                        Ok(false) => return Err(RegistrationDecision::Declined.into()),
                        Err(err) => {
                            return Err(match err.kind() {
                                io::ErrorKind::TimedOut => RegistrationDecision::TimedOut,
                                io::ErrorKind::Interrupted => RegistrationDecision::Cancelled,
                                _ => RegistrationDecision::Unavailable,
                            }
                            .into())
                        }
                    }
                    ensure_active(&cancel)?;
                    provider.approve_device_registration()?;
                    progress.completed(Stage::DeviceRegistrationApproval);
                    progress.stage.set(Stage::DeviceChallenge);
                    let challenge = provider
                        .request_challenge(&email, &approval.password, cancel.clone())
                        .await?;
                    let clear = ClearChallenge(frontend);
                    frontend
                        .challenge_with_window(
                            challenge.expose_code(),
                            provider.challenge_remaining().unwrap_or_default(),
                        )
                        .map_err(|_| fail("cannot display approval code privately"))?;
                    drop(challenge);
                    progress.stage.set(Stage::DeviceConfirmation);
                    provider
                        .confirm_device(&email, &approval.password, cancel.clone())
                        .await?;
                    drop(clear);
                    progress.stage.set(Stage::PasswordAdmission);
                    provider.validate_login_submission(&email, &approval.password)?;
                    ensure_active(&cancel)?;
                    admission.admit(true, Stage::PasswordAdmission)?;
                    progress.stage.set(Stage::PostRegistrationLogin);
                    provider
                        .login(&email, &approval.password, cancel.clone())
                        .await?
                        .ok_or_else(|| fail("device approval incomplete"))?
                }
            };
            drop(approval);
            drop(email);
            progress.completed(Stage::HttpsAuthentication);
            if refresh {
                progress.stage.set(Stage::ExplicitRefresh);
                credentials = provider.refresh(&credentials, cancel).await?;
            }
            Ok(credentials)
        }
        .await;
        let credentials = match account_result {
            Ok(credentials) => credentials,
            Err(error) => {
                let kind = match error.downcast_ref::<auth::Error>() {
                    Some(
                        auth::Error::InvalidCredentials(_)
                        | auth::Error::Rejected(_)
                        | auth::Error::Http(_)
                        | auth::Error::AccountMismatch,
                    ) => Some(Intervention::Rejected),
                    Some(auth::Error::Timeout | auth::Error::Expired) => {
                        Some(Intervention::Timeout)
                    }
                    Some(auth::Error::Transport | auth::Error::Response) => {
                        Some(Intervention::Credential)
                    }
                    _ if matches!(
                        error.downcast_ref::<RegistrationDecision>(),
                        Some(RegistrationDecision::TimedOut)
                    ) =>
                    {
                        Some(Intervention::Timeout)
                    }
                    _ => None,
                };
                if let Some(kind) = kind {
                    admission.block(kind, progress.stage.get(), crate::status_codes(&error))?;
                }
                return Err(error);
            }
        };
        let account_lock = match account_lock {
            Some(lock) => lock,
            None => lock_account(credentials.user_id().to_be_bytes())?,
        };
        println!(
            "credential-expiry={}",
            if credentials.has_server_expiration() {
                "server-capped"
            } else {
                "local-cap"
            }
        );
        let device = Zeroizing::new(provider.device_uuid().to_owned());
        Ok(Authorized {
            user_id: credentials.user_id(),
            authorization: tokio::sync::Mutex::new((provider, credentials)),
            implicit_token_age: self.config.credential_age_seconds.is_none(),
            device,
            connector: self.connector,
            route: self.route,
            lease: std::sync::Arc::new(AccountLease {
                _device: device_lock,
                _account: account_lock,
                _email: email_lock,
            }),
            attempt: tokio::sync::Mutex::new(()),
            automatic_reconnects: std::sync::atomic::AtomicU16::new(0),
            admission: std::sync::Mutex::new(admission),
            state: watch::channel(AccountState::Disconnected).0,
        })
    }
}

// The validated identity lives in a private owner directory. A kernel lock
// spans HTTP authorization and all LOCO generations, and releases on exit.
#[cfg(unix)]
fn lock_device(device: &Path) -> Result<std::fs::File, Failure> {
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};

    let mut lock_path = device.as_os_str().to_owned();
    lock_path.push(".session.lock");
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(Path::new(&lock_path))
        .map_err(|_| fail("cannot open private device session lock"))?;
    let metadata = file.metadata()?;
    if !metadata.is_file()
        || metadata.mode() & 0o077 != 0
        || metadata.nlink() != 1
        || metadata.uid() != device.symlink_metadata()?.uid()
    {
        return Err(fail("unsafe private device session lock"));
    }
    file.try_lock()
        .map_err(|_| fail("the device identity is already in use by another process"))?;
    Ok(file)
}

#[cfg(not(unix))]
fn lock_device(_: &Path) -> Result<std::fs::File, Failure> {
    Err(fail("device locking requires Unix private state support"))
}

impl Authorized {
    /// Exact identity returned by the HTTPS provider and checked by LOGINLIST.
    pub fn user_id(&self) -> u64 {
        self.user_id
    }

    /// Observe the latest account transport state, independent of the UI.
    pub fn subscribe(&self) -> watch::Receiver<AccountState> {
        self.state.subscribe()
    }

    fn transition(&self, state: AccountState, outcome: &str) {
        self.state.send_replace(state);
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default();
        eprintln!(
            "session timestamp_ms={} state={state:?} outcome={outcome}",
            timestamp.as_millis()
        );
    }

    fn block(
        &self,
        intervention: Intervention,
        stage: Stage,
        codes: (Option<i64>, Option<u16>),
    ) -> Result<(), connect::Error> {
        let mut admission = self
            .admission
            .lock()
            .map_err(|_| connect::Error::RecoveryStorage)?;
        admission.block(intervention, stage, codes)?;
        let blocked = admission.check_connection().is_err();
        drop(admission);
        if blocked {
            self.transition(AccountState::InterventionRequired, "provider-restriction");
        } else {
            self.transition(AccountState::Stopped, "operation-ended-with-failure");
        }
        Ok(())
    }

    /// Account owners use the actual terminal session state, not a room request
    /// error, to decide whether another connection is admissible.
    pub fn record_loss(&self, reason: &AuthError) -> Result<bool, connect::Error> {
        if let Some(intervention) = session_intervention(reason) {
            self.block(
                intervention,
                Stage::Session,
                (
                    match reason {
                        AuthError::Rejected(code) => Some(*code),
                        _ => None,
                    },
                    None,
                ),
            )?;
            return Ok(false);
        }
        let retry = matches!(
            reason,
            AuthError::Interrupted | AuthError::HeartbeatTimeout | AuthError::Expired
        );
        self.transition(AccountState::Disconnected, reason.category());
        Ok(retry)
    }

    /// Record a terminal outcome observed during one-shot validation or cleanup.
    pub fn record_session_failure(
        &self,
        session: &Session,
    ) -> Result<Option<AuthError>, connect::Error> {
        let SessionState::Failed(reason) = session.state() else {
            return Ok(None);
        };
        self.record_loss(&reason)?;
        Ok(Some(reason))
    }

    /// Open one verified session with the exact approved route and credential.
    /// The probe never refreshes implicitly.
    pub async fn connect(
        &self,
        progress: &Progress,
        cancel: watch::Receiver<bool>,
    ) -> Result<Session, connect::Error> {
        let _owner = self.claim_operation()?;
        let _state = AccountOperation(self);
        self.connect_once(progress, cancel, false).await
    }

    fn claim_operation(&self) -> Result<tokio::sync::MutexGuard<'_, ()>, connect::Error> {
        let guard = self
            .attempt
            .try_lock()
            .map_err(|_| connect::Error::SessionOwned)?;
        if self.connector.is_owned() {
            return Err(connect::Error::SessionOwned);
        }
        Ok(guard)
    }

    async fn connect_once(
        &self,
        progress: &Progress,
        cancel: watch::Receiver<bool>,
        renew: bool,
    ) -> Result<Session, connect::Error> {
        if *cancel.borrow() || cancel.has_changed().is_err() {
            return Err(connect::Error::Cancelled);
        }
        let login = progress.begin_connection();
        self.transition(AccountState::Connecting, "admission");
        let admission = self
            .admission
            .lock()
            .map_err(|_| connect::Error::RecoveryStorage)?
            .check_connection();
        if let Err(error) = admission {
            self.transition(AccountState::InterventionRequired, "admission-denied");
            return Err(error);
        }
        let token = {
            let mut authorization = self.authorization.lock().await;
            let (provider, credentials) = &mut *authorization;
            if renew && credentials.expires_at() <= tokio::time::Instant::now() {
                progress.stage.set(Stage::ExplicitRefresh);
                if !credentials.has_server_expiration() {
                    self.transition(
                        AccountState::InterventionRequired,
                        "local-admission-expired",
                    );
                    return Err(connect::Error::Expired);
                }
                match provider.renew_expired(credentials, cancel.clone()).await {
                    Ok(rotated) => *credentials = rotated,
                    Err(auth::Error::Cancelled) => return Err(connect::Error::Cancelled),
                    Err(auth::Error::RefreshUnavailable) => {
                        self.transition(AccountState::InterventionRequired, "refresh-unavailable");
                        return Err(connect::Error::Renewal(auth::Error::RefreshUnavailable));
                    }
                    Err(error) => {
                        let failure: Failure = Box::new(error.clone());
                        if !matches!(
                            error,
                            auth::Error::Config | auth::Error::State | auth::Error::Expired
                        ) {
                            let reason = if matches!(
                                error,
                                auth::Error::InvalidCredentials(_)
                                    | auth::Error::Rejected(_)
                                    | auth::Error::Http(401 | 403 | 429)
                                    | auth::Error::AccountMismatch
                            ) {
                                Intervention::Rejected
                            } else {
                                Intervention::Credential
                            };
                            self.block(
                                reason,
                                Stage::ExplicitRefresh,
                                crate::status_codes(&failure),
                            )?;
                        }
                        return Err(connect::Error::Renewal(error));
                    }
                }
            }
            let token = if self.implicit_token_age {
                credentials.protocol_login_token()
            } else {
                credentials.protocol_token()
            };
            token.map_err(|error| match error {
                auth::Error::Expired => connect::Error::Expired,
                _ => connect::Error::Config,
            })?
        };
        if *cancel.borrow() || cancel.has_changed().is_err() {
            return Err(connect::Error::Cancelled);
        }
        self.connector.validate_admission(&token, &self.device)?;
        progress.stage.set(Stage::ConnectionAdmission);
        self.admission
            .lock()
            .map_err(|_| connect::Error::RecoveryStorage)?
            .admit(false, Stage::ConnectionAdmission)?;
        let result = self
            .connector
            .connect_observed(
                token,
                &self.device,
                cancel.clone(),
                |stage, endpoint| {
                    progress.protocol_enter(stage);
                    let cancel = cancel.clone();
                    let lease = self.lease.clone();
                    async move {
                        self.route
                            .dial_protocol(stage, endpoint, cancel)
                            .await
                            .map(|stream| LeasedSocket {
                                stream,
                                _lease: lease,
                            })
                    }
                },
                login.clone(),
            )
            .await
            .and_then(|session| match session.state() {
                SessionState::Failed(reason) => Err(connect::Error::Auth(reason)),
                _ => Ok(session),
            });
        let submission = login.submission();
        if submission != connect::LoginSubmission::NotStarted
            && progress.stage.get() == Stage::ChatTransport
        {
            progress.stage.set(Stage::Loginlist);
        }
        match &result {
            Ok(_) => {
                self.admission
                    .lock()
                    .map_err(|_| connect::Error::RecoveryStorage)?
                    .complete_review()?;
                progress.completed(Stage::Loginlist);
                self.transition(AccountState::Authenticated, "identity-verified");
            }
            Err(connect::Error::Cancelled) => self.transition(AccountState::Stopped, "cancelled"),
            Err(error) if error.is_retryable() => {
                self.transition(AccountState::Disconnected, "retryable-transport")
            }
            Err(error) => {
                if let Some(reason) = connection_intervention(error, submission) {
                    let server_status = match error {
                        connect::Error::Rejected(_, code)
                        | connect::Error::Auth(AuthError::Rejected(code)) => Some(*code),
                        _ => None,
                    };
                    self.block(reason, progress.stage.get(), (server_status, None))?;
                } else {
                    self.transition(AccountState::Stopped, "connection-ended-before-restriction");
                }
            }
        }
        result
    }

    /// Single bounded recovery policy shared by all native runtime frontends.
    /// The durable account-operation ledger is charged per actual attempt.
    pub async fn recover(
        &self,
        progress: &Progress,
        mut cancel: watch::Receiver<bool>,
    ) -> Result<Session, connect::Error> {
        let _owner = self.claim_operation()?;
        let _state = AccountOperation(self);
        use std::sync::atomic::Ordering::Relaxed;
        // Shared across all recover() calls within one owner-approved session,
        // including reconnects split by a temporarily successful transport.
        const MAX_AUTOMATIC_RECONNECTS: u16 = 5;
        let attempts =
            MAX_AUTOMATIC_RECONNECTS.saturating_sub(self.automatic_reconnects.load(Relaxed));
        if attempts == 0 {
            self.block(Intervention::Budget, Stage::Recovery, (None, None))?;
            return Err(connect::Error::RecoveryRequired);
        }
        self.transition(AccountState::Recovering, "backoff");
        progress.stage.set(Stage::Recovery);
        tokio::select! { biased;
            _ = ui::cancelled(&mut cancel) => return Err(connect::Error::Cancelled),
            _ = tokio::time::sleep(Duration::from_secs(2)) => {},
        }
        match connect_with_retry(
            RetryPolicy {
                attempts,
                initial: Duration::from_secs(2),
                maximum: Duration::from_secs(16),
            },
            cancel.clone(),
            || async {
                self.automatic_reconnects.fetch_add(1, Relaxed);
                self.connect_once(progress, cancel.clone(), true)
                    .await
                    .map_err(|error| {
                        if matches!(error, connect::Error::Cancelled) {
                            AttemptError::Cancelled
                        } else if error.is_retryable() {
                            AttemptError::Transient(error)
                        } else {
                            AttemptError::Permanent(error)
                        }
                    })
            },
        )
        .await
        {
            Ok(session) => Ok(session),
            Err(AttemptError::Cancelled) => {
                self.transition(AccountState::Stopped, "cancelled");
                Err(connect::Error::Cancelled)
            }
            Err(AttemptError::Permanent(error)) => Err(error),
            Err(_) => {
                self.block(Intervention::Budget, Stage::Recovery, (None, None))?;
                Err(connect::Error::RecoveryRequired)
            }
        }
    }
}

impl Drop for Authorized {
    fn drop(&mut self) {
        if *self.state.borrow() != AccountState::InterventionRequired {
            self.transition(AccountState::Stopped, "owner-released");
        }
    }
}

fn connection_intervention(
    error: &connect::Error,
    submission: connect::LoginSubmission,
) -> Option<Intervention> {
    use connect::Error;
    use connect::LoginSubmission::NotStarted;
    match error {
        Error::Auth(AuthError::Revoked) => Some(Intervention::Revoked),
        Error::Rejected(..) | Error::Auth(AuthError::Rejected(_)) => Some(Intervention::Rejected),
        Error::Response(_)
        | Error::Auth(AuthError::Protocol | AuthError::InvalidResponse | AuthError::InvalidGrant) => {
            Some(Intervention::Protocol)
        }
        Error::Timeout
        | Error::Auth(AuthError::Timeout | AuthError::Interrupted | AuthError::Expired)
            if submission != NotStarted =>
        {
            Some(Intervention::Protocol)
        }
        _ => None,
    }
}

#[cfg(test)]
mod admission_tests {
    use super::*;
    use connect::{Error, LoginSubmission::*};

    #[test]
    fn pre_submission_connection_errors_do_not_latch_and_post_write_ambiguity_does() {
        for error in [
            Error::Config,
            Error::Timeout,
            Error::Auth(AuthError::Interrupted),
            Error::Auth(AuthError::Expired),
            Error::Auth(AuthError::State),
            Error::Auth(AuthError::Credential),
            Error::Auth(AuthError::Cancelled),
        ] {
            assert!(
                connection_intervention(&error, NotStarted).is_none(),
                "{error}"
            );
            assert!(!error.is_retryable());
        }
        for submission in [WriteUnconfirmed, Written] {
            assert!(matches!(
                connection_intervention(&Error::Timeout, submission),
                Some(Intervention::Protocol)
            ));
            assert!(matches!(
                connection_intervention(&Error::Auth(AuthError::Interrupted), submission),
                Some(Intervention::Protocol)
            ));
        }
        assert!(matches!(
            connection_intervention(&Error::Auth(AuthError::Revoked), NotStarted),
            Some(Intervention::Revoked)
        ));
        assert!(matches!(
            connection_intervention(&Error::Rejected(connect::Stage::Checkin, -329), NotStarted),
            Some(Intervention::Rejected)
        ));
        assert!(matches!(
            connection_intervention(&Error::Response(connect::Stage::Booking), NotStarted),
            Some(Intervention::Protocol)
        ));
    }
}

fn ensure_active(cancel: &watch::Receiver<bool>) -> Result<(), auth::Error> {
    if *cancel.borrow() || cancel.has_changed().is_err() {
        Err(auth::Error::Cancelled)
    } else {
        Ok(())
    }
}

/// Read the configured ledger atomically. This never needs credentials, takes
/// ownership, contacts a provider, advances counters or clears restrictions.
pub fn recovery_status(profile: &Path) -> Result<crate::RecoveryStatus, Failure> {
    let config = Configuration::read(profile)?;
    if !config.device_file.is_absolute() {
        return Err(fail("private device path must be absolute"));
    }
    Ok(Admission::snapshot(&config.device_file)?)
}

/// Probe only the configured routes. No account, device, certificate or key
/// is needed, and no LOCO or account packet is transmitted.
pub async fn preflight(
    path: &Path,
    progress: &Progress,
    cancel: watch::Receiver<bool>,
) -> Result<(), Failure> {
    let config = Configuration::read(path)?;
    let endpoints = config.endpoints()?;
    let route = Route::configure(&config, &endpoints)?;
    progress.stage.set(Stage::NetworkPreflight);
    let operation = async {
        for (index, endpoint) in endpoints.into_iter().enumerate() {
            let socket = match route.dial(endpoint, cancel.clone()).await {
                Ok(socket) => socket,
                Err(error) => {
                    eprintln!("preflight target={} result={:?}", index + 1, error.kind());
                    return Err(fail("authorized route did not open"));
                }
            };
            drop(socket);
            println!("preflight target={} result=open", index + 1);
        }
        Ok(())
    };
    tokio::time::timeout(Duration::from_secs(60), operation)
        .await
        .map_err(|_| fail("overall network preflight deadline elapsed"))??;
    progress.completed(Stage::NetworkPreflight);
    Ok(())
}

/// Local signal watcher shared by the owner probe and the live executable.
pub fn signal_channel() -> io::Result<(tokio::task::JoinHandle<()>, watch::Receiver<bool>)> {
    let (sender, receiver) = watch::channel(false);
    #[cfg(unix)]
    let mut terminate = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    let task = tokio::spawn(async move {
        #[cfg(unix)]
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {},
            _ = terminate.recv() => {},
        }
        #[cfg(not(unix))]
        let _ = tokio::signal::ctrl_c().await;
        sender.send_replace(true);
    });
    Ok((task, receiver))
}

/// Consume a systemd credential staged by the operator for one explicit start.
/// The application never stores account passwords.
#[cfg(target_os = "linux")]
pub fn permit_service(
    prepared: &Prepared,
    writes: bool,
    progress: &Progress,
) -> Result<Approved, Failure> {
    if !prepared.existing_identity {
        return Err(fail(
            "the service requires a previously approved device identity",
        ));
    }
    progress.stage.set(Stage::AccountAuthorization);
    let directory = std::env::var_os("CREDENTIALS_DIRECTORY")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .ok_or_else(|| fail("start the service with a fresh operator credential"))?;
    let bytes = auth::read_private_file(&directory.join("sculk-approval"), 4096)
        .map_err(|_| fail("private systemd approval credential unavailable"))?;
    let content = std::str::from_utf8(&bytes).map_err(|_| fail("invalid approval credential"))?;
    let (scope, remainder) = content
        .split_once('\n')
        .ok_or_else(|| fail("invalid approval credential"))?;
    let (issued, password) = remainder
        .split_once('\n')
        .ok_or_else(|| fail("invalid approval credential"))?;
    let issued = issued
        .parse::<u64>()
        .map_err(|_| fail("invalid approval credential timestamp"))?;
    if !std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .and_then(|now| now.as_secs().checked_sub(issued))
        .is_some_and(|age| age <= 120)
    {
        return Err(fail(
            "systemd approval is stale; request a new operator credential",
        ));
    }
    let expected = if writes {
        "sculk-write"
    } else {
        "sculk-read-only"
    };
    if scope != expected {
        return Err(fail(
            "operator approval scope differs from service configuration",
        ));
    }
    let password = password.strip_suffix('\n').unwrap_or(password);
    if password.is_empty() || password.contains(['\n', '\r', '\0']) {
        return Err(fail("invalid approval credential"));
    }
    Ok(Approved {
        password: Zeroizing::new(password.to_owned()),
        registered_only: true,
        recovery_review: None,
    })
}

#[cfg(not(target_os = "linux"))]
pub fn permit_service(_: &Prepared, _: bool, _: &Progress) -> Result<Approved, Failure> {
    Err(fail("systemd authorization is available on Linux"))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::{io::Write, os::unix::fs::OpenOptionsExt};
    use tokio::io::AsyncReadExt;

    #[test]
    fn a_device_session_lock_refuses_another_owner_until_released() {
        let root = std::env::temp_dir().join(format!("sculk-session-lock-{}", std::process::id()));
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&root)
            .unwrap();
        let path = root.join("device");
        DeviceIdentity::load_or_create(&path).unwrap();
        let lock = lock_device(&path).unwrap();
        assert!(lock_device(&path).is_err());
        drop(lock);
        assert!(lock_device(&path).is_ok());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn network_preflight_uses_only_an_approved_local_route_and_sends_no_auth_data() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let directory =
            std::env::temp_dir().join(format!("sculk-preflight-{}", std::process::id()));
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("routing.json");
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
            .unwrap();
        let config = serde_json::json!({"connection_mode":"direct", "allowed_endpoints":[
            {"host":"localhost","port":listener.local_addr().unwrap().port()}
        ]});
        serde_json::to_writer(&mut file, &config).unwrap();
        file.flush().unwrap();
        drop(file);
        let (_stop, cancel) = watch::channel(false);
        let progress = Progress::default();
        let (result, ()) = tokio::time::timeout(Duration::from_secs(5), async {
            tokio::join!(preflight(&path, &progress, cancel), async {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut byte = [0];
                assert_eq!(socket.read(&mut byte).await.unwrap(), 0);
            })
        })
        .await
        .unwrap();
        result.unwrap();
        let m = progress.milestones();
        assert!(m.network_preflight);
        assert!(!m.https_authentication && !m.loginlist);
        std::fs::remove_dir_all(directory).unwrap();
    }
}
