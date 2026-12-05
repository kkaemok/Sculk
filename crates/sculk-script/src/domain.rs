//! Immutable event values. Host metadata is ephemeral and excluded from SQLite.
use crate::{Type, Value};
use sculk_bot::{AccountId, Message, MessageId, MessageType, OpenLinkId, RoomId, RoomMemberId};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DomainType {
    Room,
    RoomMember,
    Message,
    MessageReference,
    UserId,
    RoomMemberId,
    RoomId,
    MessageId,
    OpenLinkId,
    MessageKind,
    Timestamp,
    Duration,
    Timer,
    RegularExpression,
    Json,
    Attachment,
    MemberSnapshot,
    Mention,
    MessageBuilder,
}

impl DomainType {
    pub const ALL: &[Self] = &[
        Self::Room,
        Self::RoomMember,
        Self::Message,
        Self::MessageReference,
        Self::UserId,
        Self::RoomMemberId,
        Self::RoomId,
        Self::MessageId,
        Self::OpenLinkId,
        Self::MessageKind,
        Self::Timestamp,
        Self::Duration,
        Self::Timer,
        Self::RegularExpression,
        Self::Json,
        Self::Attachment,
        Self::MemberSnapshot,
        Self::Mention,
        Self::MessageBuilder,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Room => "room",
            Self::RoomMember => "room-member",
            Self::Message => "message",
            Self::MessageReference => "message-reference",
            Self::UserId => "user-id",
            Self::RoomMemberId => "room-member-id",
            Self::RoomId => "room-id",
            Self::MessageId => "message-id",
            Self::OpenLinkId => "openlink-id",
            Self::MessageKind => "message-kind",
            Self::Timestamp => "timestamp",
            Self::Duration => "duration",
            Self::Timer => "timer",
            Self::RegularExpression => "regular-expression",
            Self::Json => "json",
            Self::Attachment => "attachment",
            Self::MemberSnapshot => "member-snapshot",
            Self::Mention => "mention",
            Self::MessageBuilder => "message-builder",
        }
    }

    pub(crate) fn interpolates(self) -> bool {
        matches!(
            self,
            Self::UserId
                | Self::RoomMemberId
                | Self::RoomId
                | Self::MessageId
                | Self::OpenLinkId
                | Self::MessageKind
                | Self::Timestamp
                | Self::Duration
                | Self::Timer
        )
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OptionalType {
    Text,
    Integer,
    Boolean,
    Domain(DomainType),
}

impl OptionalType {
    pub(crate) fn inner(self) -> Type {
        match self {
            Self::Text => Type::String,
            Self::Integer => Type::Integer,
            Self::Boolean => Type::Boolean,
            Self::Domain(domain) => Type::Domain(domain),
        }
    }
}

/// Observed nickname is contextual evidence, not part of identity equality.
#[derive(Clone)]
pub struct RoomMember {
    pub room: RoomId,
    pub id: RoomMemberId,
    pub display_name: Option<Arc<str>>,
}
impl PartialEq for RoomMember {
    fn eq(&self, other: &Self) -> bool {
        (self.room, self.id) == (other.room, other.id)
    }
}
impl Eq for RoomMember {}

#[derive(Clone, Eq, PartialEq)]
pub enum MessagePart {
    Text(Arc<str>),
    Mention(RoomMember),
}

/// Metadata from a validated incoming attachment. This contains no local path
/// or network-fetch capability.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AttachmentMetadata {
    pub file_name: Option<Arc<str>>,
    pub bytes: Option<u64>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub duration_raw: Option<u64>,
}

#[derive(Clone)]
pub enum DomainValue {
    Room(RoomId, Option<OpenLinkId>),
    RoomMember(RoomMember),
    Message(Message),
    MessageReference(sculk_bot::MessageReference),
    UserId(AccountId),
    RoomMemberId(RoomId, RoomMemberId),
    RoomId(RoomId),
    MessageId(MessageId),
    OpenLinkId(OpenLinkId),
    MessageKind(MessageType),
    /// Unix milliseconds on the wall clock.
    Timestamp(i64),
    /// Milliseconds of elapsed time.
    Duration(u64),
    Timer(RoomId, sculk_bot::TimerId),
    RegularExpression(regex::Regex),
    Json(crate::JsonValue),
    Attachment(AttachmentMetadata),
    MemberSnapshot(RoomId, sculk_bot::SnapshotStatus),
    Mention(RoomMember),
    MessageBuilder(Arc<[MessagePart]>),
    Optional(OptionalType, Option<Value>),
}

impl DomainValue {
    pub fn ty(&self) -> Type {
        use DomainType::*;
        Type::Domain(match self {
            Self::Room(..) => Room,
            Self::RoomMember(_) => RoomMember,
            Self::Message(_) => Message,
            Self::MessageReference(..) => MessageReference,
            Self::UserId(_) => UserId,
            Self::RoomMemberId(..) => RoomMemberId,
            Self::RoomId(_) => RoomId,
            Self::MessageId(_) => MessageId,
            Self::OpenLinkId(_) => OpenLinkId,
            Self::MessageKind(_) => MessageKind,
            Self::Timestamp(_) => Timestamp,
            Self::Duration(_) => Duration,
            Self::Timer(..) => Timer,
            Self::RegularExpression(_) => RegularExpression,
            Self::Json(_) => Json,
            Self::Attachment(_) => Attachment,
            Self::MemberSnapshot(..) => MemberSnapshot,
            Self::Mention(_) => Mention,
            Self::MessageBuilder(_) => MessageBuilder,
            Self::Optional(ty, _) => return Type::Optional(*ty),
        })
    }

    pub(crate) fn render(&self) -> Result<String, crate::RuntimeError> {
        let integer = match self {
            Self::UserId(id) => return Ok(id.get().to_string()),
            Self::RoomMemberId(_, id) => id.get(),
            Self::RoomId(id) => id.get(),
            Self::MessageId(id) => id.get(),
            Self::OpenLinkId(id) => id.get(),
            Self::Timestamp(ms) => *ms,
            Self::Duration(ms) => return Ok(ms.to_string()),
            Self::Timer(_, id) => return Ok(id.get().to_string()),
            Self::MessageKind(kind) => i64::from(kind.wire_type()),
            Self::Optional(_, Some(Value::String(text))) => return Ok(text.to_string()),
            Self::Optional(_, Some(Value::Integer(value))) => *value,
            Self::Optional(_, Some(Value::Boolean(value))) => return Ok(value.to_string()),
            Self::Optional(_, Some(Value::Domain(value))) => return value.render(),
            Self::Optional(..) => return Err(crate::RuntimeError::Unavailable),
            _ => return Err(crate::RuntimeError::Invalid),
        };
        Ok(integer.to_string())
    }
}

impl std::fmt::Debug for DomainValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("DomainValue").field(&self.ty()).finish()
    }
}

impl PartialEq for DomainValue {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Room(a, _), Self::Room(b, _)) => a == b,
            (Self::RoomMember(a), Self::RoomMember(b)) => (a.room, a.id) == (b.room, b.id),
            (Self::Message(a), Self::Message(b)) => (a.room, a.id) == (b.room, b.id),
            (Self::MessageReference(a), Self::MessageReference(b)) => {
                (a.room(), a.id()) == (b.room(), b.id())
            }
            (Self::UserId(a), Self::UserId(b)) => a == b,
            (Self::RoomMemberId(a, b), Self::RoomMemberId(c, d)) => (a, b) == (c, d),
            (Self::RoomId(a), Self::RoomId(b)) => a == b,
            (Self::MessageId(a), Self::MessageId(b)) => a == b,
            (Self::OpenLinkId(a), Self::OpenLinkId(b)) => a == b,
            (Self::MessageKind(a), Self::MessageKind(b)) => a == b,
            (Self::Timestamp(a), Self::Timestamp(b)) => a == b,
            (Self::Duration(a), Self::Duration(b)) => a == b,
            (Self::Timer(a, b), Self::Timer(c, d)) => (a, b) == (c, d),
            (Self::RegularExpression(a), Self::RegularExpression(b)) => a.as_str() == b.as_str(),
            (Self::Json(a), Self::Json(b)) => a == b,
            (Self::Attachment(a), Self::Attachment(b)) => a == b,
            (Self::MemberSnapshot(a, b), Self::MemberSnapshot(c, d)) => (a, b) == (c, d),
            (Self::Mention(a), Self::Mention(b)) => a == b,
            (Self::MessageBuilder(a), Self::MessageBuilder(b)) => a == b,
            (Self::Optional(a, b), Self::Optional(c, d)) => (a, b) == (c, d),
            _ => false,
        }
    }
}
impl Eq for DomainValue {}
