use super::{
    body, chat_log, fields, integer, value, Event, InvalidMessage, Message, MessageId, MessageType,
    SenderId, TextReceipt,
};
use crate::read_only::{OpenLinkId, RoomId, RoomMemberId};
use bson::raw::RawBsonRef;

/// Room-scoped reference from a message, a quoted target, or an acknowledged WRITE.
/// Missing type or author evidence stays absent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MessageReference {
    pub(super) room: RoomId,
    pub(super) id: MessageId,
    pub(super) author: Option<SenderId>,
    pub(super) kind: Option<MessageType>,
    pub(super) link: Option<OpenLinkId>,
}

impl MessageReference {
    pub fn room(self) -> RoomId {
        self.room
    }
    pub fn id(self) -> MessageId {
        self.id
    }
    pub fn observed(message: &Message) -> Self {
        Self {
            room: message.room,
            id: message.id,
            author: Some(message.sender),
            kind: Some(message.kind),
            link: message.open_link(),
        }
    }

    pub fn quoted(message: &Message) -> Result<Option<Self>, InvalidMessage> {
        let Some(quote) = message.quote()? else {
            return Ok(None);
        };
        if quote
            .link
            .zip(message.open_link())
            .is_some_and(|(quoted, source)| quoted != source)
        {
            return Err(InvalidMessage);
        }
        Ok(Some(Self {
            room: message.room,
            id: quote.message,
            author: Some(quote.sender),
            kind: Some(quote.kind),
            link: quote.link,
        }))
    }

    /// An ACK from a MessageSender carries its authenticated account binding.
    pub fn acknowledged(receipt: &TextReceipt) -> Self {
        receipt.reference
    }
}

/// An entry returned by a native OpenChat kick list. The original origin
/// room is part of the identity used by KLDELITEM.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BanEntry {
    pub(super) room: RoomId,
    pub(super) member: RoomMemberId,
    pub(super) link: OpenLinkId,
}

impl BanEntry {
    pub fn room(self) -> RoomId {
        self.room
    }
    pub fn member(self) -> RoomMemberId {
        self.member
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MessageChangeKind {
    Deleted,
    Hidden,
    Edited,
}

/// A source-backed notice in an exact room. Supplemental identity and role
/// fields are optional and never inferred from the numeric message IDs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MessageChange {
    pub room: RoomId,
    pub id: MessageId,
    pub kind: MessageChangeKind,
    pub marker: Option<MessageId>,
    pub revision: Option<i64>,
    pub author: Option<SenderId>,
    pub actor: Option<SenderId>,
    /// Set only when the deletion feed carries the explicit `byHost` flag.
    pub deleted_by_host: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoomRole {
    Host,
    Member,
    Manager,
    Bot,
}

/// New role reported by SYNCMEMT. Previous role and initiator are unavailable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoleChange {
    pub room: RoomId,
    pub link: OpenLinkId,
    pub member: RoomMemberId,
    pub role: RoomRole,
}

impl Event {
    /// Match Android-reference feed markers or the independent flat deletion
    /// push. The same raw packet remains inspectable on unknown shapes.
    pub fn message_change(&self) -> Result<Option<MessageChange>, InvalidMessage> {
        let Self::Unknown(packet) = self else {
            return Ok(None);
        };
        let (kind, feed_type) = match packet.command.as_str() {
            "SYNCDLMSG" => (MessageChangeKind::Deleted, 14),
            "SYNCREWR" => (MessageChangeKind::Hidden, 13),
            "SYNCMODMSG" => (MessageChangeKind::Edited, 25),
            _ => return Ok(None),
        };
        let doc = body(packet)?;
        fields(doc)?;
        if packet.status != 0 || (value(doc, "status")?.is_some() && integer(doc, "status")? != 0) {
            return Err(InvalidMessage);
        }
        if value(doc, "chatLog")?.is_some() {
            return parse_feed(doc, kind, feed_type).map(Some);
        }
        if kind != MessageChangeKind::Deleted {
            return Err(InvalidMessage);
        }
        Ok(Some(MessageChange {
            room: RoomId::new(integer(doc, "chatId")?).map_err(|_| InvalidMessage)?,
            id: MessageId::new(integer(doc, "logId")?)?,
            kind,
            marker: None,
            revision: None,
            author: None,
            actor: None,
            deleted_by_host: None,
        }))
    }

    /// Validate the paired, bounded role lists reported by SYNCMEMT.
    pub fn role_changes(&self) -> Result<Option<Vec<RoleChange>>, InvalidMessage> {
        let Self::Unknown(packet) = self else {
            return Ok(None);
        };
        if packet.command.as_str() != "SYNCMEMT" {
            return Ok(None);
        }
        let doc = body(packet)?;
        fields(doc)?;
        if packet.status != 0 || (value(doc, "status")?.is_some() && integer(doc, "status")? != 0) {
            return Err(InvalidMessage);
        }
        let room = RoomId::new(integer(doc, "c")?).map_err(|_| InvalidMessage)?;
        let link = OpenLinkId::new(integer(doc, "li")?).map_err(|_| InvalidMessage)?;
        let Some(RawBsonRef::Array(members)) = value(doc, "mids")? else {
            return Err(InvalidMessage);
        };
        let Some(RawBsonRef::Array(roles)) = value(doc, "mts")? else {
            return Err(InvalidMessage);
        };
        let mut members = members.into_iter();
        let mut roles = roles.into_iter();
        let mut seen = std::collections::HashSet::new();
        let mut result = Vec::new();
        loop {
            let (member, role) = match (members.next(), roles.next()) {
                (Some(Ok(member)), Some(Ok(role))) if result.len() < 128 => (member, role),
                (None, None) if !result.is_empty() => return Ok(Some(result)),
                _ => return Err(InvalidMessage),
            };
            let number = |value| match value {
                RawBsonRef::Int32(n) => Ok(i64::from(n)),
                RawBsonRef::Int64(n) => Ok(n),
                _ => Err(InvalidMessage),
            };
            let member = RoomMemberId::new(number(member)?).map_err(|_| InvalidMessage)?;
            let role = match number(role)? {
                1 => RoomRole::Host,
                2 => RoomRole::Member,
                4 => RoomRole::Manager,
                8 => RoomRole::Bot,
                _ => return Err(InvalidMessage),
            };
            if !seen.insert(member) {
                return Err(InvalidMessage);
            }
            result.push(RoleChange {
                room,
                link,
                member,
                role,
            });
        }
    }
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Feed {
    feed_type: i32,
    log_id: serde_json::Value,
    target_revision: Option<serde_json::Value>,
    by_host: Option<bool>,
}

fn json_integer(value: &serde_json::Value) -> Result<i64, InvalidMessage> {
    value
        .as_i64()
        .or_else(|| value.as_str()?.parse().ok())
        .ok_or(InvalidMessage)
}

fn sender(doc: &bson::raw::RawDocument) -> Result<Option<SenderId>, InvalidMessage> {
    value(doc, "authorId")?
        .map(|_| SenderId::new(integer(doc, "authorId")?))
        .transpose()
}

fn parse_feed(
    doc: &bson::raw::RawDocument,
    kind: MessageChangeKind,
    feed_type: i32,
) -> Result<MessageChange, InvalidMessage> {
    let log = chat_log(doc)?;
    fields(log)?;
    let room = RoomId::new(integer(log, "chatId")?).map_err(|_| InvalidMessage)?;
    if integer(log, "type")? != 0
        || (value(doc, "chatId")?.is_some() && integer(doc, "chatId")? != room.get())
    {
        return Err(InvalidMessage);
    }
    let Some(RawBsonRef::String(message)) = value(log, "message")? else {
        return Err(InvalidMessage);
    };
    if message.len() > 16_384 {
        return Err(InvalidMessage);
    }
    let feed: Feed = serde_json::from_str(message).map_err(|_| InvalidMessage)?;
    if feed.feed_type != feed_type {
        return Err(InvalidMessage);
    }
    let id = MessageId::new(json_integer(&feed.log_id)?)?;
    let marker = MessageId::new(integer(log, "logId")?)?;
    if marker == id || (value(doc, "logId")?.is_some() && integer(doc, "logId")? != id.get()) {
        return Err(InvalidMessage);
    }
    let mut change = MessageChange {
        room,
        id,
        kind,
        marker: Some(marker),
        revision: None,
        author: None,
        actor: None,
        deleted_by_host: None,
    };
    match kind {
        MessageChangeKind::Hidden => {}
        MessageChangeKind::Deleted => {
            change.actor = sender(log)?;
            change.deleted_by_host = feed.by_host;
        }
        MessageChangeKind::Edited => {
            let revision = json_integer(feed.target_revision.as_ref().ok_or(InvalidMessage)?)?;
            let modified = modified_log(doc, room, id)?;
            if revision <= 0
                || integer(modified, "revision")? != revision
                || integer(modified, "type")? <= 0
            {
                return Err(InvalidMessage);
            }
            change.author = sender(modified)?;
            change.actor = sender(log)?;
            if change
                .author
                .zip(change.actor)
                .is_some_and(|(author, actor)| author != actor)
            {
                return Err(InvalidMessage);
            }
            change.revision = Some(revision);
        }
    }
    Ok(change)
}

pub(super) fn modified_log(
    doc: &bson::raw::RawDocument,
    room: RoomId,
    id: MessageId,
) -> Result<&bson::raw::RawDocument, InvalidMessage> {
    let Some(RawBsonRef::Document(modified)) = value(doc, "modifiedChatLog")? else {
        return Err(InvalidMessage);
    };
    fields(modified)?;
    if integer(modified, "logId")? != id.get() || integer(modified, "chatId")? != room.get() {
        return Err(InvalidMessage);
    }
    Ok(modified)
}
