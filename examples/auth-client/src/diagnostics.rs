//! Fixed diagnostic labels and evidence bits; no user/peer strings are serializable.
use sculk_client::connect::{LoginSubmission, LoginTrace};
use serde::{Deserialize, Serialize};
use std::sync::Mutex;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Stage {
    Configuration,
    ServerKey,
    SystemTrust,
    LocalValidationComplete,
    NetworkPreflight,
    Synchronization,
    Checkpoint,
    BotDispatch,
    Recovery,
    AccountAuthorization,
    RoomAuthorization,
    DeviceIdentity,
    PasswordInput,
    PasswordAdmission,
    HttpsAuthentication,
    DeviceRegistrationApproval,
    DeviceChallenge,
    DeviceConfirmation,
    PostRegistrationLogin,
    ExplicitRefresh,
    Getconf,
    Checkin,
    ConnectionAdmission,
    ChatTransport,
    Session,
    Loginlist,
    RoomSelection,
    MessageReception,
    MessageSend,
    RoomPage,
    Shutdown,
    Complete,
}
impl Stage {
    pub fn label(self) -> &'static str {
        match self {
            Self::Configuration => "configuration",
            Self::ServerKey => "server-key",
            Self::SystemTrust => "system-trust",
            Self::LocalValidationComplete => "local-validation-complete",
            Self::NetworkPreflight => "network-preflight",
            Self::Synchronization => "synchronization",
            Self::Checkpoint => "checkpoint",
            Self::BotDispatch => "bot-dispatch",
            Self::Recovery => "recovery",
            Self::AccountAuthorization => "account-authorization",
            Self::RoomAuthorization => "room-authorization",
            Self::DeviceIdentity => "device-identity",
            Self::PasswordInput => "password-input",
            Self::PasswordAdmission => "password-admission",
            Self::HttpsAuthentication => "https-authentication",
            Self::DeviceRegistrationApproval => "device-registration-approval",
            Self::DeviceChallenge => "device-challenge",
            Self::DeviceConfirmation => "device-confirmation",
            Self::PostRegistrationLogin => "post-registration-login",
            Self::ExplicitRefresh => "explicit-refresh",
            Self::Getconf => "getconf",
            Self::Checkin => "checkin",
            Self::ConnectionAdmission => "connection-admission",
            Self::ChatTransport => "chat-transport",
            Self::Session => "session",
            Self::Loginlist => "loginlist",
            Self::RoomSelection => "room-selection",
            Self::MessageReception => "message-reception",
            Self::MessageSend => "message-send",
            Self::RoomPage => "room-page",
            Self::Shutdown => "shutdown",
            Self::Complete => "complete",
        }
    }
}
#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct Milestones {
    pub configuration: bool,
    pub server_key: bool,
    pub https_authentication: bool,
    pub network_preflight: bool,
    pub synchronized: bool,
    pub checkpoint_committed: bool,
    pub bot_command_dispatched: bool,
    pub device_registration_approved: bool,
    pub getconf: bool,
    pub checkin: bool,
    pub loginlist: bool,
    pub selected_room: bool,
    pub controlled_message: bool,
    pub write_acknowledged: bool,
    pub shutdown: bool,
}
pub struct StageState(Mutex<Stage>);
impl StageState {
    pub fn get(&self) -> Stage {
        *self.0.lock().unwrap_or_else(|poison| poison.into_inner())
    }
    pub fn replace(&self, stage: Stage) -> Stage {
        let mut value = self.0.lock().unwrap_or_else(|poison| poison.into_inner());
        std::mem::replace(&mut *value, stage)
    }

    pub fn set(&self, stage: Stage) {
        *self.0.lock().unwrap_or_else(|poison| poison.into_inner()) = stage;
    }
}
pub struct Progress {
    pub stage: StageState,
    milestones: Mutex<Milestones>,
    login: Mutex<LoginTrace>,
}
impl Default for Progress {
    fn default() -> Self {
        Self {
            stage: StageState(Mutex::new(Stage::Configuration)),
            milestones: Mutex::new(Milestones::default()),
            login: Mutex::new(LoginTrace::default()),
        }
    }
}
impl Progress {
    pub(crate) fn begin_connection(&self) -> LoginTrace {
        let trace = LoginTrace::default();
        *self.login.lock().unwrap_or_else(|error| error.into_inner()) = trace.clone();
        self.stage.set(Stage::ConnectionAdmission);
        trace
    }
    pub fn login_submission(&self) -> &'static str {
        match self
            .login
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .submission()
        {
            LoginSubmission::NotStarted => "not-submitted",
            LoginSubmission::WriteUnconfirmed => "write-unconfirmed",
            LoginSubmission::Written => "written",
        }
    }
    pub fn milestones(&self) -> Milestones {
        *self
            .milestones
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
    }
    pub fn completed(&self, stage: Stage) {
        let mut m = self
            .milestones
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        match stage {
            Stage::Configuration => m.configuration = true,
            Stage::ServerKey => m.server_key = true,
            Stage::HttpsAuthentication => m.https_authentication = true,
            Stage::NetworkPreflight => m.network_preflight = true,
            Stage::Synchronization => m.synchronized = true,
            Stage::Checkpoint => m.checkpoint_committed = true,
            Stage::BotDispatch => m.bot_command_dispatched = true,
            Stage::DeviceRegistrationApproval => m.device_registration_approved = true,
            Stage::Getconf => m.getconf = true,
            Stage::Checkin => m.checkin = true,
            Stage::Loginlist => m.loginlist = true,
            Stage::RoomSelection => m.selected_room = true,
            Stage::MessageReception => m.controlled_message = true,
            Stage::MessageSend => m.write_acknowledged = true,
            Stage::Shutdown => m.shutdown = true,
            _ => {}
        }
    }
    // The existing connector calls its dialer for the next stage only AFTER the
    // prior command's reply and endpoint schema were validated.
    pub fn protocol_enter(&self, stage: sculk_client::connect::Stage) {
        let stage = match stage {
            sculk_client::connect::Stage::Booking => Stage::Getconf,
            sculk_client::connect::Stage::Checkin => {
                self.completed(Stage::Getconf);
                Stage::Checkin
            }
            sculk_client::connect::Stage::Login => {
                self.completed(Stage::Checkin);
                Stage::ChatTransport
            }
        };
        self.stage.set(stage);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn milestones_never_infer_loco_login_or_reception_from_http_success() {
        let progress = Progress::default();
        progress.completed(Stage::HttpsAuthentication);
        let m = progress.milestones();
        assert!(m.https_authentication);
        assert!(!m.getconf && !m.loginlist && !m.controlled_message);
        progress.protocol_enter(sculk_client::connect::Stage::Booking);
        assert!(!progress.milestones().getconf);
        progress.protocol_enter(sculk_client::connect::Stage::Checkin);
        assert!(progress.milestones().getconf);
        assert!(!progress.milestones().checkin);
        progress.protocol_enter(sculk_client::connect::Stage::Login);
        assert!(progress.milestones().checkin);
        assert!(!progress.milestones().loginlist);
        progress.completed(Stage::Loginlist);
        assert!(progress.milestones().loginlist);
        assert!(!progress.milestones().controlled_message);
        let json = serde_json::to_string(&progress.milestones()).unwrap();
        for private in [
            "token",
            "password",
            "userId",
            "chatId",
            "approval_code",
            "message_content",
        ] {
            assert!(!json.contains(private));
        }
    }
}
