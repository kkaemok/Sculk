use super::{
    body, fields, integer, value, BanEntry, InvalidMessage, MessageId, MessageReference,
    MessageType, OutgoingMessage, SenderId,
};
use crate::{
    read_only::{OpenLinkId, RoomId, RoomMemberId},
    session::{AccountId, State},
};
use sculk_protocol::{Command, Packet};
use tokio::{sync::watch, time::Instant};

/// Encoder for the historical basic text WRITE request.
pub struct TextRequest {
    room: RoomId,
    text: String,
}
/// Text/receipt failures distinguish explicit rejection and ambiguous delivery.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum SendError {
    /// Local input failed before serialization; nothing sent by this builder.
    #[error("invalid text request")]
    InvalidRequest,
    /// Admission/authentication refused before writing.
    #[error("text request was not sent")]
    NotSent,
    /// Cancellation observed before admission.
    #[error("outbound request cancelled before submission")]
    Cancelled,
    /// The profile has no supported submission path for this operation.
    #[error("unsupported outbound operation: {0:?}")]
    Unsupported(Operation),
    /// Nonzero header/BSON status, preserved without speculative interpretation.
    #[error("text request rejected with status {0}")]
    Rejected(i64),
    /// Deadline exceeded after submission. Never automatically resend.
    #[error("text request timed out; delivery unknown; do not automatically resend")]
    TimeoutUnknown,
    /// A matching request had no structurally valid acknowledgment.
    #[error("invalid outbound acknowledgment; delivery unknown")]
    InvalidAcknowledgment,
    /// The connection ended after the request entered the transport queue.
    #[error("outbound transport disconnected; delivery unknown")]
    TransportInterrupted,
    /// Cancellation was observed after local transport admission.
    #[error("outbound cancelled after admission; delivery unknown")]
    CancelledUnknown,
    /// Connection loss, expiry or malformed/mismatched acknowledgment after
    /// submission; absence of evidence is not evidence that nothing was sent.
    #[error("text delivery unknown; do not automatically resend")]
    DeliveryUnknown,
}

/// Non-idempotent messaging operation. Capability checks do not submit a packet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    Text,
    Mention,
    Quote,
    Upload,
    Delete,
    Hide,
    ReadBanList,
    RemoveBan,
    Edit,
    React,
    Typing,
    Forward,
    Thread,
    Kick,
}
impl TextRequest {
    /// Local policy: nonempty text, at most 16 KiB UTF-8, no NUL. This is not a
    /// researched server message-length limit. No splitting or bulk sending.
    pub fn new(room: RoomId, text: String) -> Result<Self, SendError> {
        validate_text(&text)?;
        Ok(Self { room, text })
    }
    /// Encode Agent Messenger's historical basic text profile: chatId:Int64, msg:String,
    /// type:Int32(1), noSeen:false. No synthetic client msgId or attachment.
    pub fn packet(&self) -> Result<Packet, SendError> {
        write_packet(self.room, &self.text, MessageType::Text, None, None)
    }
    /// Interpret one caller-submitted request's result. Acknowledgment is not proof
    /// of recipient delivery/read. Never retries. The correlated flat WRITE
    /// acknowledgment must assign a positive log ID. Echoes, when present, are validated.
    pub fn outcome(
        &self,
        result: Result<Packet, crate::session::RequestError>,
    ) -> Result<TextReceipt, SendError> {
        write_outcome(self.room, None, result)
    }
}

fn write_outcome(
    expected_room: RoomId,
    client_message_id: Option<i64>,
    result: Result<Packet, crate::session::RequestError>,
) -> Result<TextReceipt, SendError> {
    use crate::session::RequestError;
    let packet = result.map_err(|e| match e {
        RequestError::Unauthenticated => SendError::NotSent,
        RequestError::Transport(error) => transport_outcome(error),
        _ => SendError::DeliveryUnknown,
    })?;
    let parse = |doc| -> Result<TextReceipt, InvalidMessage> {
        if optional_integer(doc, "chatId")?.is_some_and(|room| room != expected_room.get()) {
            return Err(InvalidMessage);
        }
        let id = MessageId::new(integer(doc, "logId")?)?;
        let sent_at_seconds = optional_integer(doc, "sendAt")?;
        if sent_at_seconds.is_some_and(|seconds| seconds < 0) {
            return Err(InvalidMessage);
        }
        if let Some(received) = optional_integer(doc, "msgId")? {
            if client_message_id.is_some_and(|expected| expected != received) {
                return Err(InvalidMessage);
            }
        }
        Ok(TextReceipt {
            room: expected_room,
            id,
            sent_at_seconds,
            reference: MessageReference {
                room: expected_room,
                id,
                author: None,
                kind: None,
                link: None,
            },
        })
    };
    let doc = acknowledgement("WRITE", &packet)?;
    parse(doc).map_err(|_| SendError::InvalidAcknowledgment)
}

fn transport_outcome(error: crate::Error) -> SendError {
    use crate::Error;
    match error {
        Error::Overloaded | Error::Config | Error::AuthenticationUnavailable => SendError::NotSent,
        Error::Rejected(status) => SendError::Rejected(i64::from(status as i16)),
        Error::Timeout => SendError::TimeoutUnknown,
        Error::Mismatch => SendError::InvalidAcknowledgment,
        Error::Closed => SendError::TransportInterrupted,
    }
}

fn optional_integer(
    doc: &bson::raw::RawDocument,
    key: &str,
) -> Result<Option<i64>, InvalidMessage> {
    value(doc, key)?.map(|_| integer(doc, key)).transpose()
}
impl std::fmt::Debug for TextRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("TextRequest([REDACTED])")
    }
}
/// Handle to one authenticated session. The owning session controls
/// shutdown and expiration even when a handle is retained by an application.
pub struct MessageSender {
    client: crate::Client,
    state: watch::Receiver<State>,
    deadline: Option<Instant>,
    mode: WriteMode,
    account: AccountId,
}

/// Compatibility name for the original text-sending handle.
pub type TextSender = MessageSender;

#[derive(Clone)]
pub(crate) enum WriteMode {
    Legacy,
    #[cfg(feature = "protocol-connect")]
    Tablet {
        suffix: i64,
        sequence: std::sync::Arc<std::sync::atomic::AtomicI64>,
    },
}

impl WriteMode {
    #[cfg(feature = "protocol-connect")]
    pub(crate) fn tablet(
        device: &str,
        sequence: std::sync::Arc<std::sync::atomic::AtomicI64>,
    ) -> Self {
        let hash = device.encode_utf16().fold(0_i32, |acc, unit| {
            acc.wrapping_mul(31).wrapping_add(i32::from(unit))
        });
        Self::Tablet {
            suffix: i64::from(hash.rem_euclid(100)),
            sequence,
        }
    }

    fn next_message_id(&self) -> Result<Option<i64>, SendError> {
        match self {
            Self::Legacy => Ok(None),
            #[cfg(feature = "protocol-connect")]
            Self::Tablet { suffix, sequence } => {
                let wall = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_err(|_| SendError::InvalidRequest)?
                    .as_millis();
                Ok(Some(next_tablet_id(sequence, *suffix, wall)))
            }
        }
    }
}

#[cfg(feature = "protocol-connect")]
fn next_tablet_id(sequence: &std::sync::atomic::AtomicI64, suffix: i64, wall_millis: u128) -> i64 {
    use std::sync::atomic::Ordering;
    const WINDOW: u128 = 0x7fff_ff9b;
    const BUCKETS: i64 = (i32::MAX as i64 - 99) / 100 + 1;
    let base = ((wall_millis % WINDOW) / 100) as i64;
    let mut previous = sequence.load(Ordering::Relaxed);
    loop {
        let mut next = base.max(previous + 1);
        let mut id = (next % BUCKETS) * 100 + suffix;
        if id == 0 {
            next += 1;
            id = (next % BUCKETS) * 100 + suffix;
        }
        match sequence.compare_exchange_weak(previous, next, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => return id,
            Err(current) => previous = current,
        }
    }
}

fn write_packet(
    room: RoomId,
    text: &str,
    kind: MessageType,
    extra: Option<&str>,
    client_message_id: Option<i64>,
) -> Result<Packet, SendError> {
    let mut doc =
        bson::doc! {"chatId":room.get(), "msg":text, "type":kind.wire_type(), "noSeen":false};
    if let Some(id) = client_message_id {
        doc.insert("msgId", id);
        doc.insert("scope", 1_i32);
        doc.insert("silence", false);
    }
    if let Some(extra) = extra.or(client_message_id.map(|_| "{}")) {
        doc.insert("extra", extra);
    }
    Packet::from_document(0, Command::new("WRITE").expect("constant command"), &doc)
        .map_err(|_| SendError::InvalidRequest)
}

impl MessageSender {
    /// Check availability before issuing a mutation, without touching the network.
    pub fn require(&self, operation: Operation) -> Result<(), SendError> {
        match operation {
            Operation::Text
            | Operation::Mention
            | Operation::Quote
            | Operation::Kick
            | Operation::Delete
            | Operation::Edit
            | Operation::Hide
            | Operation::ReadBanList
            | Operation::RemoveBan => Ok(()),
            other => Err(SendError::Unsupported(other)),
        }
    }

    /// Explicit media boundary. A validated plan still requires an independently
    /// verified transport, upload receipt and message submission contract.
    #[cfg(all(feature = "media", unix))]
    pub async fn send_attachments(
        &self,
        _room: RoomId,
        _plan: crate::media::Plan,
        cancel: watch::Receiver<bool>,
    ) -> Result<TextReceipt, SendError> {
        if *cancel.borrow() || cancel.has_changed().is_err() {
            return Err(SendError::Cancelled);
        }
        self.require(Operation::Upload)?;
        Err(SendError::Unsupported(Operation::Upload))
    }
    pub(crate) fn new(
        client: crate::Client,
        state: watch::Receiver<State>,
        deadline: Option<Instant>,
        mode: WriteMode,
        account: AccountId,
    ) -> Self {
        Self {
            client,
            state,
            deadline,
            mode,
            account,
        }
    }

    /// Submit once, correlate the reply and require a room-bound acknowledgment.
    /// Cancelling after admission conservatively returns unknown delivery.
    pub async fn send_text(
        &self,
        room: RoomId,
        text: &str,
        cancel: watch::Receiver<bool>,
    ) -> Result<TextReceipt, SendError> {
        validate_text(text)?;
        self.send(room, text, MessageType::Text, None, cancel).await
    }

    /// Submit a composed message once using this session's profile and the same
    /// receipt and cancellation semantics as plain text.
    pub async fn send_message(
        &self,
        room: RoomId,
        message: &OutgoingMessage,
        cancel: watch::Receiver<bool>,
    ) -> Result<TextReceipt, SendError> {
        let (text, kind, extra) = message.parts(room)?;
        self.send(room, text, kind, extra, cancel).await
    }

    /// One explicitly authorized OpenChat kick. The server validates moderator
    /// authority. The target ID does not have to appear in a member snapshot.
    pub async fn kick_member(
        &self,
        room: RoomId,
        member: RoomMemberId,
        cancel: watch::Receiver<bool>,
    ) -> Result<(), SendError> {
        let link = self.open_link(room, cancel.clone()).await?;
        self.mutation(
            "KICKMEM",
            bson::doc! {"c":room.get(),"li":link.get(),"mid":member.get()},
            cancel,
        )
        .await
    }

    /// Hide a room-bound message through OpenChat REWRITE. The caller authorizes
    /// the action; the server still decides whether the account may hide it.
    pub async fn hide_message(
        &self,
        target: MessageReference,
        cancel: watch::Receiver<bool>,
    ) -> Result<(), SendError> {
        let kind = target
            .kind
            .filter(|kind| kind.wire_type() > 0)
            .ok_or(SendError::InvalidRequest)?;
        let link = self.open_link(target.room, cancel.clone()).await?;
        if target.link.is_some_and(|declared| declared != link) {
            return Err(SendError::InvalidRequest);
        }
        self.mutation(
            "REWRITE",
            bson::doc! {"li":link.get(),"c":target.room.get(),
            "logId":target.id.get(),"t":kind.wire_type()},
            cancel,
        )
        .await
    }

    /// Request deletion of a message authored by the session account. The
    /// server enforces room and deletion-window policy.
    pub async fn delete_message(
        &self,
        target: MessageReference,
        cancel: watch::Receiver<bool>,
    ) -> Result<(), SendError> {
        if !self.owns(target) {
            return Err(SendError::InvalidRequest);
        }
        self.confirm_optional_link(target, cancel.clone()).await?;
        self.mutation(
            "DELETEMSG",
            bson::doc! {"chatId":target.room.get(),"logId":target.id.get()},
            cancel,
        )
        .await
    }

    /// Modify the session account's own plain-text message once. Return the
    /// new revision only after a correlated acknowledgment identifying the target.
    pub async fn edit_text(
        &self,
        target: MessageReference,
        text: &str,
        cancel: watch::Receiver<bool>,
    ) -> Result<i64, SendError> {
        validate_text(text)?;
        if !self.owns(target) || target.kind != Some(MessageType::Text) {
            return Err(SendError::InvalidRequest);
        }
        self.confirm_optional_link(target, cancel.clone()).await?;
        let response = self
            .submit_mutation(
                "MODIFYMSG",
                bson::doc! {"chatId":target.room.get(),
                "logId":target.id.get(),"type":1,"msg":text,"extra":"{}"},
                cancel,
            )
            .await?;
        let doc = acknowledgement("MODIFYMSG", &response)?;
        let modified = super::moderation::modified_log(doc, target.room, target.id)
            .map_err(|_| SendError::InvalidAcknowledgment)?;
        let revision =
            integer(modified, "revision").map_err(|_| SendError::InvalidAcknowledgment)?;
        if revision <= 0 {
            return Err(SendError::InvalidAcknowledgment);
        }
        Ok(revision)
    }

    fn owns(&self, target: MessageReference) -> bool {
        target
            .author
            .is_some_and(|author| u64::try_from(author.get()) == Ok(self.account.get()))
    }

    async fn confirm_optional_link(
        &self,
        target: MessageReference,
        cancel: watch::Receiver<bool>,
    ) -> Result<(), SendError> {
        if let Some(link) = target.link {
            if self.open_link(target.room, cancel).await? != link {
                return Err(SendError::InvalidRequest);
            }
        }
        Ok(())
    }

    /// Retrieve a bounded room-scoped subset of the native link kick list.
    /// An absent or invalid list is an error, never an empty successful list.
    pub async fn ban_list(
        &self,
        room: RoomId,
        cancel: watch::Receiver<bool>,
    ) -> Result<Vec<BanEntry>, SendError> {
        let link = self.open_link(room, cancel.clone()).await?;
        let response = self
            .query("KLSYNC", bson::doc! {"li":link.get()}, cancel)
            .await?;
        ban_entries(&response, room, link)
    }

    /// Remove an existing native ban-list entry without joining the room or
    /// looking the target up in the active member snapshot.
    pub async fn remove_ban(
        &self,
        entry: BanEntry,
        cancel: watch::Receiver<bool>,
    ) -> Result<(), SendError> {
        let link = self.open_link(entry.room, cancel.clone()).await?;
        if entry.link != link {
            return Err(SendError::InvalidRequest);
        }
        self.mutation(
            "KLDELITEM",
            bson::doc! {"li":link.get(),"c":entry.room.get(),
            "kid":entry.member.get()},
            cancel,
        )
        .await
    }

    async fn open_link(
        &self,
        room: RoomId,
        cancel: watch::Receiver<bool>,
    ) -> Result<OpenLinkId, SendError> {
        let packet = self
            .query("CHATINFO", bson::doc! {"chatId":room.get()}, cancel)
            .await?;
        kick_link(room, &packet)
    }

    fn check(&self, cancel: &watch::Receiver<bool>) -> Result<(), SendError> {
        if *cancel.borrow() || cancel.has_changed().is_err() {
            return Err(SendError::Cancelled);
        }
        if *self.state.borrow() != State::Authenticated
            || self
                .deadline
                .is_some_and(|deadline| deadline <= Instant::now())
            || self.client.state() != crate::ConnectionState::Connected
        {
            return Err(SendError::NotSent);
        }
        Ok(())
    }

    async fn query(
        &self,
        command: &str,
        doc: bson::Document,
        mut cancel: watch::Receiver<bool>,
    ) -> Result<Packet, SendError> {
        self.check(&cancel)?;
        let packet = request(command, &doc)?;
        tokio::select! {
            biased;
            _ = crate::recovery::cancelled(&mut cancel) => Err(SendError::Cancelled),
            result = crate::session::within_deadline(self.deadline, self.client.request(packet)) => match result {
                Ok(Ok(packet)) => Ok(packet),
                Ok(Err(crate::Error::Rejected(status))) => Err(SendError::Rejected(i64::from(status as i16))),
                _ => Err(SendError::NotSent),
            },
        }
    }

    async fn mutation(
        &self,
        command: &str,
        doc: bson::Document,
        cancel: watch::Receiver<bool>,
    ) -> Result<(), SendError> {
        let packet = self.submit_mutation(command, doc, cancel).await?;
        acknowledgement(command, &packet).map(|_| ())
    }

    async fn submit_mutation(
        &self,
        command: &str,
        doc: bson::Document,
        mut cancel: watch::Receiver<bool>,
    ) -> Result<Packet, SendError> {
        self.check(&cancel)?;
        let packet = request(command, &doc)?;
        let response = self.client.submit(packet).map_err(|_| SendError::NotSent)?;
        tokio::select! {
            biased;
            _ = crate::recovery::cancelled(&mut cancel) => Err(SendError::CancelledUnknown),
            result = crate::session::within_deadline(self.deadline, response) => {
                result.map_err(|_| SendError::TimeoutUnknown)?.map_err(transport_outcome)
            }
        }
    }

    async fn send(
        &self,
        room: RoomId,
        text: &str,
        kind: MessageType,
        extra: Option<&str>,
        mut cancel: watch::Receiver<bool>,
    ) -> Result<TextReceipt, SendError> {
        self.check(&cancel)?;
        let client_message_id = self.mode.next_message_id()?;
        let packet = write_packet(room, text, kind, extra, client_message_id)?;
        if *cancel.borrow() || cancel.has_changed().is_err() {
            return Err(SendError::Cancelled);
        }
        let response = self.client.submit(packet).map_err(|_| SendError::NotSent)?;
        tokio::select! { biased;
            _ = crate::recovery::cancelled(&mut cancel) => Err(SendError::CancelledUnknown),
            result = crate::session::within_deadline(self.deadline, response) => {
                let mut receipt = write_outcome(room, client_message_id,
                    result.unwrap_or(Err(crate::Error::Timeout))
                        .map_err(crate::session::RequestError::Transport),
                )?;
                receipt.reference.author = i64::try_from(self.account.get()).ok().and_then(|id| SenderId::new(id).ok());
                receipt.reference.kind = Some(kind);
                Ok(receipt)
            }
        }
    }
}

// KICKMEM fields are corroborated by node-kakao stable and Agent Messenger.
fn kick_link(room: RoomId, packet: &Packet) -> Result<OpenLinkId, SendError> {
    if packet.command.as_str() != "CHATINFO" || packet.status != 0 {
        return Err(SendError::NotSent);
    }
    let doc = body(packet).map_err(|_| SendError::NotSent)?;
    fields(doc).map_err(|_| SendError::NotSent)?;
    if value(doc, "status")
        .map_err(|_| SendError::NotSent)?
        .is_some()
        && integer(doc, "status").map_err(|_| SendError::NotSent)? != 0
    {
        return Err(SendError::NotSent);
    }
    let info = doc
        .get_document("chatInfo")
        .map_err(|_| SendError::NotSent)?;
    fields(info).map_err(|_| SendError::NotSent)?;
    if integer(info, "chatId").map_err(|_| SendError::NotSent)? != room.get() {
        return Err(SendError::NotSent);
    }
    let link = integer(info, "li").map_err(|_| SendError::NotSent)?;
    OpenLinkId::new(link).map_err(|_| SendError::NotSent)
}

fn request(command: &str, body: &bson::Document) -> Result<Packet, SendError> {
    let name = Command::new(command).expect("constant command");
    Packet::from_document(0, name, body).map_err(|_| SendError::InvalidRequest)
}

fn acknowledgement<'a>(
    expected: &str,
    packet: &'a Packet,
) -> Result<&'a bson::raw::RawDocument, SendError> {
    if packet.command.as_str() != expected {
        return Err(SendError::InvalidAcknowledgment);
    }
    if packet.status != 0 {
        return Err(SendError::Rejected(i64::from(packet.status as i16)));
    }
    let invalid = |_| SendError::InvalidAcknowledgment;
    let doc = body(packet).map_err(invalid)?;
    fields(doc).map_err(invalid)?;
    if let Some(status) = optional_integer(doc, "status").map_err(invalid)? {
        if status != 0 {
            return Err(SendError::Rejected(status));
        }
    }
    Ok(doc)
}

fn ban_entries(
    packet: &Packet,
    room: RoomId,
    link: OpenLinkId,
) -> Result<Vec<BanEntry>, SendError> {
    use bson::raw::RawBsonRef;
    let doc = acknowledgement("KLSYNC", packet)?;
    let parse = || -> Result<_, InvalidMessage> {
        if optional_integer(doc, "li")?.is_some_and(|echo| echo != link.get()) {
            return Err(InvalidMessage);
        }
        let Some(RawBsonRef::Array(entries)) = value(doc, "kickMembers")? else {
            return Err(InvalidMessage);
        };
        let pair = |doc, first, second| {
            let first = optional_integer(doc, first)?;
            let second = optional_integer(doc, second)?;
            match (first, second) {
                (Some(a), Some(b)) if a != b => Err(InvalidMessage),
                _ => first.or(second).ok_or(InvalidMessage),
            }
        };
        let mut seen = std::collections::HashSet::new();
        let mut result = Vec::new();
        for (index, entry) in entries.into_iter().enumerate() {
            let Ok(RawBsonRef::Document(entry)) = entry else {
                return Err(InvalidMessage);
            };
            if index == 256 {
                return Err(InvalidMessage);
            }
            fields(entry)?;
            let origin =
                RoomId::new(pair(entry, "c", "kickedChannelId")?).map_err(|_| InvalidMessage)?;
            let member =
                RoomMemberId::new(pair(entry, "userId", "kid")?).map_err(|_| InvalidMessage)?;
            if origin == room && seen.insert(member) {
                result.push(BanEntry { room, member, link });
            }
        }
        Ok(result)
    };
    parse().map_err(|_| SendError::InvalidAcknowledgment)
}

pub(super) fn validate_text(text: &str) -> Result<(), SendError> {
    if text.is_empty() || text.len() > 16384 || text.contains('\0') {
        return Err(SendError::InvalidRequest);
    }
    Ok(())
}

/// Server acknowledgment subset; no end-to-end receipt or exactly-once guarantee.
#[derive(Debug, PartialEq, Eq)]
pub struct TextReceipt {
    /// Room of the correlated request. A room echoed by the peer must match.
    pub room: RoomId,
    /// Assigned server log ID.
    pub id: MessageId,
    /// Optional server timestamp in Unix seconds. Some acknowledgments omit it.
    pub sent_at_seconds: Option<i64>,
    pub(super) reference: MessageReference,
}

#[cfg(all(test, feature = "protocol-connect"))]
mod tests {
    use super::*;
    use std::{collections::HashSet, sync::atomic::AtomicI64};

    #[test]
    fn kick_requires_room_link_and_correlated_status() {
        let room = RoomId::new(42).unwrap();
        let packet =
            |name, doc| Packet::from_document(0, Command::new(name).unwrap(), &doc).unwrap();
        assert_eq!(
            kick_link(
                room,
                &packet(
                    "CHATINFO",
                    bson::doc! {"chatInfo":{"chatId":42_i64,"li":99_i64}}
                )
            ),
            OpenLinkId::new(99).map_err(|_| SendError::NotSent)
        );
        assert!(kick_link(
            room,
            &packet(
                "CHATINFO",
                bson::doc! {"chatInfo":{"chatId":43_i64,"li":99_i64}}
            )
        )
        .is_err());
        assert!(kick_link(
            room,
            &packet("CHATINFO", bson::doc! {"chatInfo":{"chatId":42_i64}})
        )
        .is_err());
        assert!(acknowledgement("KICKMEM", &packet("KICKMEM", bson::doc! {})).is_ok());
        assert_eq!(
            acknowledgement("KICKMEM", &packet("KICKMEM", bson::doc! {"status":-1_i32})),
            Err(SendError::Rejected(-1))
        );
        assert_eq!(
            acknowledgement("KICKMEM", &packet("WRITE", bson::doc! {})),
            Err(SendError::InvalidAcknowledgment)
        );
    }

    #[test]
    fn tablet_ids_stay_positive_across_a_clock_fold_and_skip_zero() {
        let sequence = AtomicI64::new(-1);
        let before = 0x7fff_ff9a;
        let mut ids = HashSet::from([next_tablet_id(&sequence, 0, before)]);
        for wall in [before + 1, before - 1000, 0] {
            let id = next_tablet_id(&sequence, 0, wall);
            assert!((1..=i64::from(i32::MAX)).contains(&id));
            assert!(ids.insert(id));
        }
        assert_eq!(next_tablet_id(&AtomicI64::new(-1), 0, 0), 100);
    }
}
