//! Bounded bot dispatch over the existing Sculk client with explicit event and
//! outbound adapters for authenticated sessions and offline tests.
//! See `docs/bot.md` for ordering, failure and delivery semantics.
//!
//! ```
//! use sculk_bot::{Bot, Config, Command, PermissionId};
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! let mut bot = Bot::new(Config::default())?;
//! let ping = PermissionId::new("commands.ping")?;
//! bot.permission(ping.clone(), true)?;
//! bot.register(Command::new("ping").alias("p").require(ping), |ctx| async move {
//!     // Configure an explicit Outbound adapter before running this handler.
//!     ctx.reply("Pong!").await?;
//!     Ok(())
//! })?;
//! # Ok(()) }
//! ```
mod activity;
mod blocklist;
mod command;
mod directory;
mod permissions;
mod prefix;
mod runtime;
mod schedule;
mod session;
mod source;

pub use activity::{Activity, ActivitySnapshot, MemberActivity, RoomActivity};
pub use blocklist::Blocklist;
pub use command::valid_name as valid_command_name;
use command::Invocation;
pub use command::{parse, Command, ParseError, Parsed};
pub use directory::{
    Directory, DirectoryError, MemberInformation, RoomInformation, SnapshotStatus,
};
pub use permissions::{Decision, MemoryPermissions, PermissionId, PermissionStore};
pub use prefix::valid_prefix;
pub use runtime::{Bot, Config, Failure, HandlerError, RegistrationError, RunReport, StopReason};
pub use schedule::{Schedule, Scheduled, ScheduledSource, TimerId};
pub use sculk_client::{
    messaging::{
        Attachment as IncomingAttachment, Event as ClientEvent, MembershipChange, MembershipKind,
        Message, MessageBuilder, MessageId, MessageReference, MessageType, OutgoingMessage,
        RoomRole, SenderId, TextReceipt,
    },
    read_only::{
        Member, MemberSnapshot, MemberSnapshotLimit, Members, OpenLinkId, RoomDetails, RoomId,
        RoomMemberId,
    },
    session::{AccountId, AuthError, State as SessionState},
    synchronization::{Cursor, Gap},
};
pub use session::{SelectRoomError, SessionOutbound, SessionSource};
#[cfg(feature = "managed-client")]
pub use source::ManagedSource;
pub use source::{channel, ChannelSource, EventSource, SourceError};
use std::{future::Future, pin::Pin, sync::Arc};
use tokio::sync::watch;

/// Boxed async boundary shared by Rust handlers and a future script host.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;
/// Application/source connection observation; no invented server event schemas.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Connection {
    /// Validated local session state and its explicit reconnect generation.
    State {
        generation: u64,
        state: SessionState,
    },
    /// Underlying session expired or disconnected; no automatic login follows.
    Lost { expired: bool },
}
/// Read-only snapshot of the existing tracker, not a recovered message delivery.
#[derive(Clone, Debug)]
pub struct Synchronization {
    /// Explicitly selected room.
    pub room: RoomId,
    /// Acknowledged cursor, not latest received timestamp.
    pub cursor: Cursor,
    /// Continuity evidence reported by the client tracker.
    pub gap: Gap,
}
/// A deliberately admitted room-scoped observation. Raw pushes do not become
/// membership triggers unless an application supplies this event explicitly.
#[derive(Clone)]
pub struct MemberObservation {
    pub change: MembershipChange,
    pub display_name: Option<Arc<str>>,
    pub rejoined: bool,
}

impl std::fmt::Debug for MemberObservation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MemberObservation")
            .field("change", &self.change)
            .finish_non_exhaustive()
    }
}

/// A verification boundary for applications that can identify their own
/// member profile in the same room. A session transition has no such evidence.
#[derive(Clone, Debug)]
pub struct BotJoin(MemberObservation);

impl BotJoin {
    pub fn from_membership(
        observation: MemberObservation,
        room: RoomId,
        bot: RoomMemberId,
    ) -> Option<Self> {
        (observation.change.room == room
            && observation.change.member == bot
            && observation.change.kind == MembershipKind::Added)
            .then_some(Self(observation))
    }
}
/// Verified client event subset plus explicit local lifecycle notifications.
#[derive(Clone, Debug)]
pub enum Event {
    /// Real-time message. History must not be submitted as an ordinary command.
    Message(Message),
    /// Local connection observation.
    Connection(Connection),
    /// Explicit history/checkpoint notification, never automatically executed.
    Synchronization(Synchronization),
    /// Unknown or malformed packets preserved in the existing client envelope.
    Unknown(sculk_client::messaging::Event),
    /// Underlying receive ring overwrote this many packets; recovery is incomplete.
    Lagged(u64),
    /// Local scheduled event for an explicitly authorized room.
    Scheduled(Scheduled),
    /// Application-admitted membership observation.
    Member(MemberObservation),
    /// Verified own-membership addition supplied by the host.
    BotJoin(BotJoin),
    /// Explicit application readiness in an authorized room.
    Ready(RoomId),
    /// Source-backed notice about a previously observed or stored message.
    MessageChange(sculk_client::messaging::MessageChange),
    /// Source-backed OpenChat member role observation.
    RoleChange(sculk_client::messaging::RoleChange),
}
impl From<sculk_client::messaging::Event> for Event {
    fn from(event: sculk_client::messaging::Event) -> Self {
        match event {
            sculk_client::messaging::Event::Message(m) => Self::Message(m),
            other => Self::Unknown(other),
        }
    }
}
/// Startup subscription filter. General handlers execute before command handlers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventKind {
    All,
    Message,
    Connection,
    Synchronization,
    Unknown,
    Lagged,
    Scheduled,
    Content(MessageType),
    Image,
    Sticker,
    MemberJoin,
    MemberLeave,
    MemberRejoin,
    BotJoin,
    BotReady,
    Connect,
    Disconnect,
    Reconnect,
    HistoryGap,
    MessageDelete,
    MessageHide,
    MessageEdit,
    AdminDelete,
    MemberRoleChange,
}
impl EventKind {
    pub fn has_message(self) -> bool {
        matches!(
            self,
            Self::Message | Self::Content(_) | Self::Sticker | Self::Image
        )
    }

    pub fn has_member(self) -> bool {
        matches!(
            self,
            Self::MemberJoin | Self::MemberLeave | Self::MemberRejoin | Self::BotJoin
        )
    }

    pub fn has_room(self) -> bool {
        self.has_message()
            || self.has_member()
            || matches!(
                self,
                Self::Scheduled
                    | Self::Synchronization
                    | Self::HistoryGap
                    | Self::BotReady
                    | Self::MessageDelete
                    | Self::MessageHide
                    | Self::MessageEdit
                    | Self::AdminDelete
                    | Self::MemberRoleChange
            )
    }

    pub(crate) fn matches(self, event: &Event) -> bool {
        self == Self::All
            || matches!(
                (self, event),
                (Self::Message, Event::Message(_))
                    | (Self::Connection, Event::Connection(_))
                    | (Self::Synchronization, Event::Synchronization(_))
                    | (Self::Unknown, Event::Unknown(_))
                    | (Self::Lagged, Event::Lagged(_))
                    | (Self::Scheduled, Event::Scheduled(_))
                    | (Self::BotJoin, Event::BotJoin(_))
                    | (Self::BotReady, Event::Ready(_))
                    | (
                        Self::Connect,
                        Event::Connection(Connection::State {
                            generation: 1,
                            state: SessionState::Authenticated
                        })
                    )
                    | (Self::Disconnect, Event::Connection(Connection::Lost { .. }))
            )
            || match (self, event) {
                (Self::Content(kind), Event::Message(message)) => kind == message.kind,
                (Self::Image, Event::Message(message)) => {
                    matches!(message.kind, MessageType::Photo | MessageType::MultiPhoto)
                }
                (Self::Sticker, Event::Message(message)) => matches!(
                    message.kind,
                    MessageType::Emoticon
                        | MessageType::Sticker
                        | MessageType::AnimatedSticker
                        | MessageType::Actioncon
                        | MessageType::GifSticker
                ),
                (Self::MemberJoin, Event::Member(member)) => {
                    member.change.kind == MembershipKind::Added
                }
                (Self::MemberLeave, Event::Member(member)) => {
                    member.change.kind == MembershipKind::Departed
                }
                (Self::MemberRejoin, Event::Member(member)) => {
                    member.change.kind == MembershipKind::Added && member.rejoined
                }
                (Self::MessageDelete, Event::MessageChange(change)) => {
                    change.kind == sculk_client::messaging::MessageChangeKind::Deleted
                }
                (Self::MessageHide, Event::MessageChange(change)) => {
                    change.kind == sculk_client::messaging::MessageChangeKind::Hidden
                }
                (Self::MessageEdit, Event::MessageChange(change)) => {
                    change.kind == sculk_client::messaging::MessageChangeKind::Edited
                }
                (Self::AdminDelete, Event::MessageChange(change)) => {
                    change.kind == sculk_client::messaging::MessageChangeKind::Deleted
                        && change.deleted_by_host == Some(true)
                }
                (Self::MemberRoleChange, Event::RoleChange(_)) => true,
                (
                    Self::Reconnect,
                    Event::Connection(Connection::State {
                        generation,
                        state: SessionState::Authenticated,
                    }),
                ) => *generation > 1,
                (Self::HistoryGap, Event::Synchronization(sync)) => sync.gap != Gap::None,
                _ => false,
            }
    }
}
/// Outbound evidence must distinguish an offline operation from acknowledgment.
#[derive(Debug, PartialEq, Eq)]
pub enum OutboundReceipt {
    /// Only a mock adapter accepted the text. Nothing reached KakaoTalk.
    MockAccepted,
    /// The authenticated peer acknowledged one WRITE with room-bound evidence.
    ServerAcknowledged(TextReceipt),
    /// A correlated KICKMEM acknowledgment, not a message/log receipt.
    ModerationAcknowledged,
}
/// Explicit room-scoped native moderation action. The server independently
/// enforces the authenticated account's permissions.
#[derive(Clone, Copy, Debug)]
pub enum Moderation {
    Hide(sculk_client::messaging::MessageReference),
    Delete(sculk_client::messaging::MessageReference),
    Unban(RoomId, RoomMemberId),
}

impl Moderation {
    pub fn room(self) -> RoomId {
        match self {
            Self::Hide(target) | Self::Delete(target) => target.room(),
            Self::Unban(room, _) => room,
        }
    }
    fn permission(self) -> &'static str {
        match self {
            Self::Hide(_) => "moderation.hide",
            Self::Delete(_) => "moderation.delete-own",
            Self::Unban(..) => "moderation.unban",
        }
    }
}
/// No raw payload/error source is included in default diagnostics.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum OutboundError {
    /// Default adapter: live text sending is intentionally unavailable.
    #[error("no outbound adapter configured; live WRITE is unverified")]
    Unavailable,
    /// Local adapter capacity/policy refusal before submission.
    #[error("outbound request not submitted")]
    NotSent,
    /// Cancellation observed before adapter submission.
    #[error("outbound request cancelled before submission")]
    Cancelled,
    /// The peer explicitly rejected the request with a protocol status.
    #[error("outbound request rejected with status {0}")]
    Rejected(i64),
    /// Acknowledgment deadline elapsed after admission.
    #[error("outbound deadline elapsed; delivery unknown; do not automatically resend")]
    TimeoutUnknown,
    /// The correlated packet did not contain valid acknowledgment evidence.
    #[error("invalid outbound acknowledgment; delivery unknown")]
    InvalidAcknowledgment,
    /// The session transport did not survive until acknowledgment.
    #[error("outbound transport disconnected; delivery unknown")]
    TransportInterrupted,
    /// Cancellation after transport admission leaves delivery unknown.
    #[error("outbound cancelled after admission; delivery unknown")]
    CancelledUnknown,
    /// Cancellation, connection loss or an invalid acknowledgment can leave delivery unknown.
    #[error("outbound delivery unknown; do not automatically resend")]
    DeliveryUnknown,
}
/// Explicit application-configured send boundary.
/// Adapters must not retry non-idempotent requests and must be drop-safe.
pub trait Outbound: Send + Sync {
    /// Submit once; mock acceptance is never a real server acknowledgment.
    fn send<'a>(
        &'a self,
        room: RoomId,
        text: &'a str,
        cancel: watch::Receiver<bool>,
    ) -> BoxFuture<'a, Result<OutboundReceipt, OutboundError>>;

    /// Submit one room-scoped moderation request. Default adapters refuse it.
    fn kick_member<'a>(
        &'a self,
        _room: RoomId,
        _member: RoomMemberId,
        _cancel: watch::Receiver<bool>,
    ) -> BoxFuture<'a, Result<OutboundReceipt, OutboundError>> {
        Box::pin(async { Err(OutboundError::Unavailable) })
    }

    /// Submit one native moderation action through the same mutation boundary.
    fn moderate(
        &self,
        _action: Moderation,
        _cancel: watch::Receiver<bool>,
    ) -> BoxFuture<'_, Result<OutboundReceipt, OutboundError>> {
        Box::pin(async { Err(OutboundError::Unavailable) })
    }

    /// Read the native list restricted to the authorized room.
    fn native_bans(
        &self,
        _room: RoomId,
        _cancel: watch::Receiver<bool>,
    ) -> BoxFuture<'_, Result<Vec<RoomMemberId>, OutboundError>> {
        Box::pin(async { Err(OutboundError::Unavailable) })
    }

    /// Submit validated structured content. Older text-only adapters refuse it.
    fn send_message<'a>(
        &'a self,
        _room: RoomId,
        _message: &'a OutgoingMessage,
        _cancel: watch::Receiver<bool>,
    ) -> BoxFuture<'a, Result<OutboundReceipt, OutboundError>> {
        Box::pin(async { Err(OutboundError::Unavailable) })
    }
}
pub(crate) struct DisabledOutbound;
impl Outbound for DisabledOutbound {
    fn send<'a>(
        &'a self,
        _: RoomId,
        _: &'a str,
        _: watch::Receiver<bool>,
    ) -> BoxFuture<'a, Result<OutboundReceipt, OutboundError>> {
        Box::pin(async { Err(OutboundError::Unavailable) })
    }
}
/// Source-level failure of one invocation. Values come from the compiled
/// program and typed errors, never from an invocation's arguments or secrets.
#[derive(Clone, Debug, serde::Serialize)]
pub struct InvocationDiagnostic {
    pub filename: String,
    pub line: usize,
    pub column: usize,
    pub handler: String,
    pub category: &'static str,
    pub reason: String,
    pub elapsed_ms: u64,
    pub deadline_ms: u64,
}

type DiagnosticSink = Arc<dyn Fn(InvocationDiagnostic) + Send + Sync>;

/// Shared event and application facilities. Message bytes remain in the client's
/// reference-counted packet; handlers do not copy content to obtain a Context.
#[derive(Clone)]
pub struct Context {
    pub(crate) event: Arc<Event>,
    pub(crate) previous_message: Option<Message>,
    pub(crate) last_sent: Option<sculk_client::messaging::MessageReference>,
    pub(crate) invocation: Option<Arc<Invocation>>,
    pub(crate) failure: Option<Failure>,
    pub(crate) permissions: Arc<permissions::Permissions>,
    pub(crate) outbound: Arc<dyn Outbound>,
    pub(crate) cancel: watch::Receiver<bool>,
    pub(crate) directory: Option<Arc<Directory>>,
    pub(crate) activity: Option<Arc<Activity>>,
    pub(crate) diagnostics: Option<DiagnosticSink>,
}
impl Context {
    /// Publish sanitized invocation diagnostics to the host, if configured.
    pub fn report_invocation_failure(&self, diagnostic: InvocationDiagnostic) {
        if let Some(sink) = &self.diagnostics {
            sink(diagnostic);
        }
    }

    pub fn directory(&self) -> Option<&Directory> {
        self.directory.as_deref()
    }

    pub fn activity(&self) -> Option<&Activity> {
        self.activity.as_deref()
    }
    /// Current typed event, including preserved unknown metadata.
    pub fn event(&self) -> &Event {
        &self.event
    }
    /// Validated real-time message, if present.
    pub fn message(&self) -> Option<&Message> {
        if let Event::Message(m) = self.event() {
            Some(m)
        } else {
            None
        }
    }
    /// Last observed message in this event room, excluding the current message.
    pub fn previous_message(&self) -> Option<&Message> {
        self.previous_message.as_ref()
    }
    /// Latest acknowledged outbound message this host observed in the event room.
    pub fn last_sent_message(&self) -> Option<sculk_client::messaging::MessageReference> {
        self.last_sent
            .filter(|target| Some(target.room()) == self.room())
    }
    /// Exact room when provided by the event.
    pub fn room(&self) -> Option<RoomId> {
        match self.event() {
            Event::Message(m) => Some(m.room),
            Event::Synchronization(s) => Some(s.room),
            Event::Scheduled(event) => Some(event.room),
            Event::Member(event) => Some(event.change.room),
            Event::BotJoin(event) => Some(event.0.change.room),
            Event::Ready(room) => Some(*room),
            Event::MessageChange(change) => Some(change.room),
            Event::RoleChange(change) => Some(change.room),
            _ => None,
        }
    }
    /// Source room-scoped sender, without invented administrative roles.
    pub fn sender(&self) -> Option<SenderId> {
        self.message().map(|m| m.sender)
    }
    /// A room-scoped membership observation, when admitted by the application.
    pub fn member_observation(&self) -> Option<&MemberObservation> {
        match self.event() {
            Event::Member(member) => Some(member),
            Event::BotJoin(member) => Some(&member.0),
            _ => None,
        }
    }
    /// Borrow message text from the original packet.
    pub fn content(&self) -> Option<&str> {
        self.message().and_then(Message::text)
    }
    /// Arguments bound to this message. Only command/error contexts have arguments.
    pub fn arguments(&self) -> impl Iterator<Item = &str> {
        self.invocation
            .iter()
            .flat_map(move |i| i.arguments(self.content().unwrap_or("")))
    }
    /// Decode quoting and preserve the whitespace between remaining arguments.
    pub fn remaining_arguments(&self, first: usize) -> Option<String> {
        self.invocation.as_ref()?.remainder(self.content()?, first)
    }
    /// Name as entered, without prefix. Aliases resolve before command invocation.
    pub fn command_name(&self) -> Option<&str> {
        self.invocation
            .as_ref()
            .map(|i| i.name(self.content().unwrap_or("")))
    }
    /// Prefix selected by the centralized longest-prefix matcher.
    pub fn command_prefix(&self) -> Option<&str> {
        let invocation = self.invocation.as_ref()?;
        Some(invocation.prefix(self.content()?))
    }
    /// Current failure for registered error handlers.
    pub fn failure(&self) -> Option<Failure> {
        self.failure
    }
    /// Fail closed for unregistered permissions or events without a sender.
    pub fn has_permission(&self, permission: &PermissionId) -> bool {
        self.room()
            .zip(self.sender())
            .is_some_and(|(r, s)| self.permissions.allows(permission, r, s))
    }
    /// Shared cancellation signal; a disconnected sender is also cancellation.
    pub fn cancellation(&self) -> watch::Receiver<bool> {
        self.cancel.clone()
    }
    /// Level-triggered cancellation state.
    pub fn is_cancelled(&self) -> bool {
        *self.cancel.borrow() || self.cancel.has_changed().is_err()
    }
    /// Wait without polling. The dispatcher also cancels a pending handler future.
    pub async fn cancelled(&self) {
        let mut rx = self.cancel.clone();
        runtime::cancelled(&mut rx).await;
    }
    /// Use the explicitly configured adapter once. Cancellation after submission
    /// returns unknown delivery; neither this method nor the dispatcher retries.
    pub async fn reply(&self, text: &str) -> Result<OutboundReceipt, OutboundError> {
        if self.is_cancelled() {
            return Err(OutboundError::Cancelled);
        }
        let room = self.room().ok_or(OutboundError::NotSent)?;
        if text.is_empty() || text.len() > 16384 || text.contains('\0') {
            return Err(OutboundError::NotSent);
        }
        let mut cancel = self.cancel.clone();
        tokio::select! { biased;
            _=runtime::cancelled(&mut cancel)=>Err(OutboundError::DeliveryUnknown),
            result=self.outbound.send(room,text,self.cancel.clone())=>result,
        }
    }

    /// Quote the active message through the same authorized outbound adapter.
    pub async fn quote_reply(&self, text: &str) -> Result<OutboundReceipt, OutboundError> {
        if self.is_cancelled() {
            return Err(OutboundError::Cancelled);
        }
        let source = self.message().ok_or(OutboundError::NotSent)?;
        self.quote_message(source, text).await
    }

    /// Quote a full message only in the authorized event room.
    pub async fn quote_message(
        &self,
        source: &Message,
        text: &str,
    ) -> Result<OutboundReceipt, OutboundError> {
        if self.room() != Some(source.room) {
            return Err(OutboundError::NotSent);
        }
        let message = MessageBuilder::new()
            .text(text)
            .reply_to(source, None)
            .build()
            .map_err(|_| OutboundError::NotSent)?;
        self.send_structured(source.room, &message).await
    }

    /// Script actor must have the explicitly configured room-local permission.
    /// The peer independently enforces the bot account's moderation role.
    pub async fn kick_member(
        &self,
        room: RoomId,
        member: RoomMemberId,
    ) -> Result<OutboundReceipt, OutboundError> {
        if self.is_cancelled() {
            return Err(OutboundError::Cancelled);
        }
        if self.room() != Some(room)
            || !self
                .has_permission(&PermissionId::new("moderation.kick").expect("constant permission"))
        {
            return Err(OutboundError::NotSent);
        }
        let mut cancel = self.cancel.clone();
        tokio::select! {
            biased;
            _ = runtime::cancelled(&mut cancel) => Err(OutboundError::DeliveryUnknown),
            result = self.outbound.kick_member(room, member, self.cancel.clone()) => result,
        }
    }

    /// Verify delegated permission and event room before the outbound adapter runs.
    pub async fn moderate(&self, action: Moderation) -> Result<OutboundReceipt, OutboundError> {
        if self.is_cancelled() {
            return Err(OutboundError::Cancelled);
        }
        if self.room() != Some(action.room())
            || !self.has_permission(
                &PermissionId::new(action.permission()).expect("constant permission"),
            )
        {
            return Err(OutboundError::NotSent);
        }
        self.outbound.moderate(action, self.cancel.clone()).await
    }

    /// Read native ban IDs only for the current room and an authorized actor.
    pub async fn native_bans(&self) -> Result<Vec<RoomMemberId>, OutboundError> {
        if self.is_cancelled() {
            return Err(OutboundError::Cancelled);
        }
        let room = self.room().ok_or(OutboundError::NotSent)?;
        if !self.has_permission(
            &PermissionId::new("moderation.banlist.read").expect("constant permission"),
        ) {
            return Err(OutboundError::NotSent);
        }
        self.outbound.native_bans(room, self.cancel.clone()).await
    }

    /// Send a structured message through the same attempt fence as plain text.
    pub async fn send_structured(
        &self,
        room: RoomId,
        message: &OutgoingMessage,
    ) -> Result<OutboundReceipt, OutboundError> {
        if self.is_cancelled() {
            return Err(OutboundError::Cancelled);
        }
        if self.room() != Some(room) {
            return Err(OutboundError::NotSent);
        }
        let mut cancel = self.cancel.clone();
        tokio::select! { biased;
            _ = runtime::cancelled(&mut cancel) => Err(OutboundError::DeliveryUnknown),
            result = self.outbound.send_message(room, message, self.cancel.clone()) => result,
        }
    }
}
