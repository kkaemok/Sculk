//! Compile-time names, signatures, capabilities and costs for the standard library.
use crate::{
    Collection, DomainType, DomainValue, OptionalType, RoomMember, RuntimeError, Scalar, Type,
    Value,
};
use rand::Rng;
use sculk_bot::{Context, EventKind, IncomingAttachment, Message, MessageType};
use std::{
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};
use time::{OffsetDateTime, UtcOffset};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SyntaxCategory {
    Event,
    Expression,
    Condition,
    Effect,
    Function,
    Section,
    Type,
}
impl SyntaxCategory {
    pub fn name(self) -> &'static str {
        match self {
            Self::Event => "events",
            Self::Expression => "expressions",
            Self::Condition => "conditions",
            Self::Effect => "effects",
            Self::Function => "functions",
            Self::Section => "sections",
            Self::Type => "types",
        }
    }
}

#[derive(Clone, Debug)]
pub struct SyntaxInfo {
    pub name: &'static str,
    pub category: SyntaxCategory,
    pub group: &'static str,
    pub signature: &'static str,
    pub context: &'static str,
    pub capability: &'static str,
    pub availability: &'static str,
    pub cost: usize,
    pub description: &'static str,
    pub aliases: Vec<&'static str>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Scope {
    Anywhere,
    Message,
    Member,
    Room,
    Command,
    Scheduled,
    MessageChange,
    RoleChange,
}
impl Scope {
    pub(crate) fn permits(self, kind: EventKind, command: bool) -> bool {
        match self {
            Self::Anywhere => true,
            Self::Message => kind.has_message(),
            Self::Member => kind.has_member(),
            Self::Room => kind.has_room(),
            Self::Command => command,
            Self::Scheduled => kind == EventKind::Scheduled,
            Self::MessageChange => {
                matches!(
                    kind,
                    EventKind::MessageDelete
                        | EventKind::MessageHide
                        | EventKind::MessageEdit
                        | EventKind::AdminDelete
                )
            }
            Self::RoleChange => kind == EventKind::MemberRoleChange,
        }
    }
    fn name(self) -> &'static str {
        match self {
            Self::Anywhere => "any",
            Self::Message => "message",
            Self::Member => "membership",
            Self::Room => "room",
            Self::Command => "command",
            Self::Scheduled => "scheduled",
            Self::MessageChange => "message moderation notice",
            Self::RoleChange => "member role notice",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Op {
    EventMessage,
    PreviousMessage,
    LastSentMessage,
    ChangedMessageId,
    ChangedMessageAuthor,
    ChangeActor,
    ChangeRevision,
    ChangedMemberId,
    NewRole,
    SenderMember,
    EventMember,
    EventTimer,
    CurrentRoom,
    Id,
    Text,
    Name,
    Sender,
    Room,
    Kind,
    Timestamp,
    Reference,
    Quoted,
    OpenLink,
    Previous,
    Thread,
    AttachmentCount,
    FirstAttachment,
    FileName,
    FileSize,
    Width,
    Height,
    MentionCount,
    HasAttachments,
    HasMention,
    Available,
    Fallback,
    Empty,
    IsText,
    IsImage,
    IsVideo,
    IsFile,
    IsReply,
    Permission,
    CommandName,
    CommandPrefix,
    ArgumentCount,
    Upper,
    Lower,
    Trim,
    Length,
    Split,
    Join,
    Replace,
    Substring,
    Reverse,
    Repeat,
    Occurrences,
    RemovePrefix,
    RemoveSuffix,
    CaseEqual,
    RegexMatch,
    ParseJson,
    JsonValue,
    JsonItem,
    JsonText,
    JsonInteger,
    JsonBoolean,
    JsonHas,
    JsonString,

    IndexOf,
    Abs,
    Min,
    Max,
    Sum,
    Power,
    Sqrt,
    Random,
    RandomElement,
    Now,
    FromEpoch,
    Milliseconds,
    Elapsed,
    Format,
    Today,
    Yesterday,
    Weekday,
    Year,
    RoomName,
    ActiveMembers,
    Unread,
    MemberNamed,
    MemberWithId,
    Snapshot,
    Complete,
    SnapshotStatus,
    Mention,
    Builder,
    WithPart,
    MessageCount,
    MessagesToday,
    MessagesWeek,
    MessagesMonth,
    ImageCount,
    VideoCount,
    FileCount,
    CommandCount,
    WarningCount,
    JoinCount,
    LeaveCount,
    RejoinCount,
    FirstMessage,
    LastMessage,
    LastJoin,
    LastLeave,
    ActivityStart,
    RoomMessages,
    ActiveToday,
    Rank,
}

pub(crate) struct Spec {
    pub op: Op,
    name: &'static str,
    group: &'static str,
    category: SyntaxCategory,
    pub scope: Scope,
    pub cost: usize,
    signature: &'static str,
    aliases: &'static [&'static str],
    description: &'static str,
}

macro_rules! entry {
    ($op:ident, $name:literal, $group:literal, $category:ident, $scope:ident, $cost:literal, $signature:literal, [$($alias:literal),*], $description:literal) => {
        Spec { op: Op::$op, name: $name, group: $group, category: SyntaxCategory::$category,
            scope: Scope::$scope, cost: $cost, signature: $signature, aliases: &[$($alias),*], description: $description }
    };
}
static LIBRARY: &[Spec] = &[
    entry!(
        EventMessage,
        "event-message",
        "messages",
        Expression,
        Message,
        1,
        "message",
        [],
        "The immutable incoming message."
    ),
    entry!(
        PreviousMessage,
        "previous-message",
        "messages",
        Function,
        Message,
        4,
        "room -> optional message",
        ["previous message of", "last message of"],
        "Last observed message in the current room before this event."
    ),
    entry!(
        LastSentMessage,
        "last-sent-message",
        "messages",
        Expression,
        Message,
        1,
        "optional message-reference",
        ["last sent message"],
        "Latest outbound message acknowledged in this room during the running bot."
    ),
    entry!(
        ChangedMessageId,
        "changed-message-id",
        "moderation",
        Expression,
        MessageChange,
        1,
        "message-id",
        ["changed message id"],
        "Original message affected by the notice."
    ),
    entry!(
        ChangedMessageAuthor,
        "changed-message-author-id",
        "moderation",
        Expression,
        MessageChange,
        1,
        "optional room-member-id",
        ["changed message author id"],
        "Original message author when supplied with an edited log."
    ),
    entry!(
        ChangeActor,
        "moderation-actor-id",
        "moderation",
        Expression,
        MessageChange,
        1,
        "optional room-member-id",
        ["moderation actor id"],
        "Actor from the provider feed where the role is established."
    ),
    entry!(
        ChangeRevision,
        "changed-message-revision",
        "moderation",
        Expression,
        MessageChange,
        1,
        "optional integer",
        ["changed message revision"],
        "Target revision from a matching edit notice."
    ),
    entry!(
        ChangedMemberId,
        "changed-member-id",
        "moderation",
        Expression,
        RoleChange,
        1,
        "room-member-id",
        ["changed member id"],
        "Member affected by an OpenChat role notice."
    ),
    entry!(
        NewRole,
        "new-role",
        "moderation",
        Expression,
        RoleChange,
        1,
        "text",
        ["new role"],
        "New role from the provider notice. Prior role and actor are unavailable."
    ),
    entry!(
        SenderMember,
        "sender-member",
        "members",
        Expression,
        Message,
        1,
        "room-member",
        [],
        "The sender profile scoped to this room."
    ),
    entry!(
        EventMember,
        "event-member",
        "members",
        Expression,
        Member,
        1,
        "room-member",
        [],
        "The member in an admitted membership observation."
    ),
    entry!(
        EventTimer,
        "event-timer",
        "scheduler",
        Expression,
        Scheduled,
        1,
        "timer",
        [],
        "The local timer that emitted the event."
    ),
    entry!(
        CurrentRoom,
        "current-room",
        "rooms",
        Expression,
        Room,
        1,
        "room",
        [],
        "The explicitly bound room."
    ),
    entry!(
        Id,
        "id-of",
        "identity",
        Function,
        Anywhere,
        1,
        "room | room-member | message | message-reference -> exact typed ID",
        ["id of", "member id of"],
        "Read an identifier without changing category or scope."
    ),
    entry!(
        Text,
        "text-of",
        "messages",
        Function,
        Anywhere,
        1,
        "message -> optional text",
        ["text of"],
        "Read delivered text when present."
    ),
    entry!(
        Name,
        "name-of",
        "members",
        Function,
        Anywhere,
        1,
        "room-member -> optional text",
        ["name of", "display name of"],
        "Read a scoped nickname when observed."
    ),
    entry!(
        Sender,
        "sender-of",
        "messages",
        Function,
        Anywhere,
        1,
        "message -> room-member",
        ["sender of"],
        "Read the room-scoped sender from a message."
    ),
    entry!(
        Room,
        "room-of",
        "rooms",
        Function,
        Anywhere,
        1,
        "message | room-member | message-reference -> room",
        ["room of"],
        "Read the room identity associated with a value."
    ),
    entry!(
        Kind,
        "type-of",
        "messages",
        Function,
        Anywhere,
        1,
        "message -> message-kind",
        ["type of"],
        "Read the exact message kind."
    ),
    entry!(
        Timestamp,
        "timestamp-of",
        "messages",
        Function,
        Anywhere,
        1,
        "message -> timestamp",
        ["timestamp of"],
        "Read the source send timestamp."
    ),
    entry!(
        Reference,
        "message-reference",
        "messages",
        Function,
        Anywhere,
        1,
        "message -> message-reference",
        [],
        "Create a reference scoped to the source room."
    ),
    entry!(
        Quoted,
        "quoted-message",
        "messages",
        Function,
        Anywhere,
        4,
        "message -> optional message-reference",
        ["quoted message of"],
        "Read validated quote target metadata."
    ),
    entry!(
        OpenLink,
        "openlink-of",
        "rooms",
        Function,
        Anywhere,
        1,
        "room -> optional openlink-id",
        ["openlink id of"],
        "Read the explicitly supplied OpenChat association."
    ),
    entry!(
        Previous,
        "previous-message-id",
        "messages",
        Function,
        Anywhere,
        1,
        "message -> optional message-id",
        ["previous message id of"],
        "Read a nonzero previous log identifier."
    ),
    entry!(
        Thread,
        "thread-id",
        "messages",
        Function,
        Anywhere,
        4,
        "message -> optional message-id",
        ["thread id of"],
        "Read source thread metadata when present."
    ),
    entry!(
        AttachmentCount,
        "attachment-count",
        "attachments",
        Function,
        Anywhere,
        4,
        "message -> optional integer",
        ["attachment count of"],
        "Count recognized media entries without a download."
    ),
    entry!(
        FirstAttachment,
        "first-attachment",
        "attachments",
        Function,
        Anywhere,
        4,
        "message -> optional attachment",
        ["first attachment of"],
        "Read metadata for the first recognized media attachment."
    ),
    entry!(
        FileName,
        "file-name",
        "attachments",
        Function,
        Anywhere,
        1,
        "attachment -> optional text",
        ["file name of"],
        "Read the source file name."
    ),
    entry!(
        FileSize,
        "file-size",
        "attachments",
        Function,
        Anywhere,
        1,
        "attachment -> optional integer",
        ["file size of"],
        "Read the source file size in bytes."
    ),
    entry!(
        Width,
        "media-width",
        "attachments",
        Function,
        Anywhere,
        1,
        "attachment -> optional integer",
        ["width of"],
        "Read reported pixel width."
    ),
    entry!(
        Height,
        "media-height",
        "attachments",
        Function,
        Anywhere,
        1,
        "attachment -> optional integer",
        ["height of"],
        "Read reported pixel height."
    ),
    entry!(
        MentionCount,
        "mention-count",
        "messages",
        Function,
        Anywhere,
        4,
        "message -> integer",
        ["mention count of"],
        "Count decoded mention targets."
    ),
    entry!(
        HasAttachments,
        "has-attachments",
        "attachments",
        Condition,
        Anywhere,
        4,
        "message -> boolean",
        ["has attachments"],
        "Check for recognized media metadata."
    ),
    entry!(
        HasMention,
        "contains-mention",
        "messages",
        Condition,
        Anywhere,
        4,
        "message -> boolean",
        ["contains a mention"],
        "Check for at least one decoded mention."
    ),
    entry!(
        Available,
        "available",
        "core",
        Condition,
        Anywhere,
        1,
        "optional T -> boolean",
        ["is available", "is not available"],
        "Check whether an optional value is present."
    ),
    entry!(
        Fallback,
        "value-or",
        "core",
        Function,
        Anywhere,
        1,
        "optional T, T -> T",
        [],
        "Use a type-checked fallback only when the optional value is absent."
    ),
    entry!(
        Empty,
        "empty",
        "strings",
        Condition,
        Anywhere,
        1,
        "text -> boolean",
        ["is empty", "is not empty"],
        "Check whether the text is empty."
    ),
    entry!(
        IsText,
        "is-text-message",
        "messages",
        Condition,
        Anywhere,
        1,
        "message -> boolean",
        ["is a text message"],
        "Match the text wire type."
    ),
    entry!(
        IsImage,
        "is-image",
        "messages",
        Condition,
        Anywhere,
        1,
        "message -> boolean",
        ["is an image"],
        "Match an image or multiple photos."
    ),
    entry!(
        IsVideo,
        "is-video",
        "messages",
        Condition,
        Anywhere,
        1,
        "message -> boolean",
        ["is a video"],
        "Match the video wire type."
    ),
    entry!(
        IsFile,
        "is-file",
        "messages",
        Condition,
        Anywhere,
        1,
        "message -> boolean",
        ["is a file"],
        "Match the file wire type."
    ),
    entry!(
        IsReply,
        "is-quoted-reply",
        "messages",
        Condition,
        Anywhere,
        1,
        "message -> boolean",
        ["is a quoted reply"],
        "Match the quoted-reply wire type."
    ),
    entry!(
        Permission,
        "has-permission",
        "permissions",
        Condition,
        Message,
        2,
        "text -> boolean",
        ["sender has permission"],
        "Check the local permission store for this room and sender."
    ),
    entry!(
        CommandName,
        "command-name",
        "commands",
        Expression,
        Command,
        1,
        "text",
        ["command name"],
        "Read the invoked spelling of the command."
    ),
    entry!(
        CommandPrefix,
        "command-prefix",
        "commands",
        Expression,
        Command,
        1,
        "text",
        ["command prefix"],
        "Read the matched prefix exactly."
    ),
    entry!(
        ArgumentCount,
        "argument-count",
        "commands",
        Expression,
        Command,
        1,
        "integer",
        ["argument count"],
        "Count supplied arguments before defaults."
    ),
    entry!(
        Upper,
        "uppercase",
        "strings",
        Function,
        Anywhere,
        2,
        "text -> text",
        ["uppercase version of"],
        "Apply Unicode uppercase mapping."
    ),
    entry!(
        Lower,
        "lowercase",
        "strings",
        Function,
        Anywhere,
        2,
        "text -> text",
        ["lowercase version of"],
        "Apply Unicode lowercase mapping."
    ),
    entry!(
        Trim,
        "trim",
        "strings",
        Function,
        Anywhere,
        2,
        "text -> text",
        [],
        "Trim Unicode whitespace."
    ),
    entry!(
        Length,
        "length",
        "strings",
        Function,
        Anywhere,
        2,
        "text | typed collection -> integer",
        ["length of"],
        "Count Unicode scalar values or collection entries."
    ),
    entry!(
        Split,
        "split",
        "strings",
        Function,
        Anywhere,
        3,
        "text, text -> text-list",
        [],
        "Split text into a bounded list using a nonempty separator."
    ),
    entry!(
        Join,
        "join",
        "strings",
        Function,
        Anywhere,
        3,
        "text-list, text -> text",
        [],
        "Join a bounded list with a separator."
    ),
    entry!(
        Replace,
        "replace",
        "strings",
        Function,
        Anywhere,
        3,
        "text, text, text -> text",
        [],
        "Replace a nonempty substring with bounded output."
    ),
    entry!(
        Substring,
        "substring",
        "strings",
        Function,
        Anywhere,
        2,
        "text, integer, integer -> text",
        [],
        "Take a zero-based Unicode scalar range with an exclusive end."
    ),
    entry!(
        Reverse,
        "reverse-text",
        "strings",
        Function,
        Anywhere,
        2,
        "text -> text",
        [],
        "Reverse Unicode scalar values."
    ),
    entry!(
        Repeat,
        "repeat-text",
        "strings",
        Function,
        Anywhere,
        2,
        "text, integer -> text",
        [],
        "Repeat within the handler string limit."
    ),
    entry!(
        Occurrences,
        "occurrences",
        "strings",
        Function,
        Anywhere,
        2,
        "text, text -> integer",
        [],
        "Count nonoverlapping occurrences of a nonempty substring."
    ),
    entry!(
        RemovePrefix,
        "remove-prefix",
        "strings",
        Function,
        Anywhere,
        1,
        "text, text -> text",
        [],
        "Remove one matching prefix."
    ),
    entry!(
        RemoveSuffix,
        "remove-suffix",
        "strings",
        Function,
        Anywhere,
        1,
        "text, text -> text",
        [],
        "Remove one matching suffix."
    ),
    entry!(
        RegexMatch,
        "matches",
        "strings",
        Condition,
        Anywhere,
        16,
        "text matches <regular-expression> -> boolean",
        [],
        "Search bounded text with a precompiled regular expression."
    ),
    entry!(
        ParseJson,
        "json",
        "json",
        Function,
        Anywhere,
        16,
        "text -> json",
        [],
        "Parse a bounded local JSON document."
    ),
    entry!(
        JsonValue,
        "json-value",
        "json",
        Function,
        Anywhere,
        8,
        "json, text -> optional json",
        [],
        "Read an exact top-level JSON object key."
    ),
    entry!(
        JsonItem,
        "json-item",
        "json",
        Function,
        Anywhere,
        8,
        "json, integer -> optional json",
        [],
        "Read a zero-based JSON array entry."
    ),
    entry!(
        JsonText,
        "json-text",
        "json",
        Function,
        Anywhere,
        4,
        "json, text -> optional text",
        [],
        "Read a JSON key only if its value is text."
    ),
    entry!(
        JsonInteger,
        "json-integer",
        "json",
        Function,
        Anywhere,
        4,
        "json, text -> optional integer",
        [],
        "Read a JSON key as an exact signed integer."
    ),
    entry!(
        JsonBoolean,
        "json-boolean",
        "json",
        Function,
        Anywhere,
        4,
        "json, text -> optional boolean",
        [],
        "Read a JSON key only if its value is boolean."
    ),
    entry!(
        JsonHas,
        "json-has",
        "json",
        Condition,
        Anywhere,
        4,
        "json, text -> boolean",
        [],
        "Check whether a JSON object has the key, including null."
    ),
    entry!(
        JsonString,
        "json-string",
        "json",
        Function,
        Anywhere,
        64,
        "json -> text",
        [],
        "Serialize a bounded JSON value to text."
    ),
    entry!(
        CaseEqual,
        "case-equal",
        "strings",
        Condition,
        Anywhere,
        2,
        "text, text -> boolean",
        [],
        "Compare using Unicode lowercase mapping."
    ),
    entry!(
        IndexOf,
        "index-of",
        "strings",
        Function,
        Anywhere,
        2,
        "text, text -> optional integer",
        [],
        "Find the first Unicode scalar position."
    ),
    entry!(
        Abs,
        "abs",
        "math",
        Function,
        Anywhere,
        1,
        "integer -> integer",
        [],
        "Compute checked absolute value."
    ),
    entry!(
        Min,
        "min",
        "math",
        Function,
        Anywhere,
        1,
        "integer, integer -> integer",
        [],
        "Return the smaller integer."
    ),
    entry!(
        Max,
        "max",
        "math",
        Function,
        Anywhere,
        1,
        "integer, integer -> integer",
        [],
        "Return the larger integer."
    ),
    entry!(
        Sum,
        "sum",
        "math",
        Function,
        Anywhere,
        2,
        "integer-list -> integer",
        [],
        "Sum a bounded list with checked arithmetic."
    ),
    entry!(
        Power,
        "power",
        "math",
        Function,
        Anywhere,
        2,
        "integer, integer -> integer",
        [],
        "Compute a checked integer power with exponent 0 through 63."
    ),
    entry!(
        Sqrt,
        "integer-sqrt",
        "math",
        Function,
        Anywhere,
        2,
        "integer -> integer",
        [],
        "Return the floor of the nonnegative square root."
    ),
    entry!(
        Random,
        "random",
        "random",
        Function,
        Anywhere,
        2,
        "integer, integer -> integer",
        ["random integer between ... and ..."],
        "Sample an inclusive integer range."
    ),
    entry!(
        RandomElement,
        "random-element",
        "random",
        Function,
        Anywhere,
        2,
        "typed list -> scalar",
        ["random element of"],
        "Select an element from a nonempty typed list."
    ),
    entry!(
        Now,
        "now",
        "time",
        Expression,
        Anywhere,
        1,
        "timestamp",
        [],
        "Read the current wall-clock time."
    ),
    entry!(
        FromEpoch,
        "timestamp",
        "time",
        Function,
        Anywhere,
        1,
        "integer -> timestamp",
        [],
        "Convert explicit Unix milliseconds to a timestamp."
    ),
    entry!(
        Milliseconds,
        "milliseconds",
        "time",
        Function,
        Anywhere,
        1,
        "integer -> duration",
        [],
        "Construct a nonnegative duration in milliseconds."
    ),
    entry!(
        Elapsed,
        "difference",
        "time",
        Function,
        Anywhere,
        1,
        "timestamp, timestamp -> duration",
        [],
        "Return the nonnegative distance between timestamps."
    ),
    entry!(
        Format,
        "format",
        "time",
        Function,
        Anywhere,
        3,
        "timestamp, text[, timezone text] -> text",
        [],
        "Format calendar fields in UTC, Asia/Seoul or a fixed UTC offset."
    ),
    entry!(
        Today,
        "today",
        "time",
        Expression,
        Anywhere,
        2,
        "timestamp",
        [],
        "Read the start of the current UTC calendar day."
    ),
    entry!(
        Yesterday,
        "yesterday",
        "time",
        Expression,
        Anywhere,
        2,
        "timestamp",
        [],
        "Read the start of the previous UTC calendar day."
    ),
    entry!(
        Weekday,
        "weekday",
        "time",
        Function,
        Anywhere,
        2,
        "timestamp -> integer",
        ["day of week of"],
        "Return Monday=1 through Sunday=7 in UTC."
    ),
    entry!(
        Year,
        "year",
        "time",
        Function,
        Anywhere,
        2,
        "timestamp -> integer",
        ["year of"],
        "Read the UTC calendar year."
    ),
    entry!(
        RoomName,
        "room-name",
        "rooms",
        Function,
        Anywhere,
        1,
        "room -> optional text",
        [],
        "Read a fresh admitted room title."
    ),
    entry!(
        ActiveMembers,
        "member-count",
        "rooms",
        Function,
        Anywhere,
        1,
        "room -> optional integer",
        ["member count of"],
        "Read the observed active-member count."
    ),
    entry!(
        Unread,
        "unread-count",
        "rooms",
        Function,
        Anywhere,
        1,
        "room -> optional integer",
        ["unread count of"],
        "Read the explicitly supplied account read-state count."
    ),
    entry!(
        MemberNamed,
        "member-named",
        "members",
        Function,
        Anywhere,
        4,
        "text, room -> optional room-member",
        ["member named ... in ..."],
        "Find one exact name in a fresh complete snapshot. Ambiguity is rejected."
    ),
    entry!(
        MemberWithId,
        "member-with-id",
        "members",
        Function,
        Anywhere,
        2,
        "integer, room -> optional room-member",
        ["member with id ... in ..."],
        "Find one exact ID within the admitted room snapshot."
    ),
    entry!(
        Snapshot,
        "member-snapshot",
        "members",
        Function,
        Anywhere,
        1,
        "room -> member-snapshot",
        ["member snapshot of"],
        "Inspect availability and completeness without entering the room."
    ),
    entry!(
        Complete,
        "complete",
        "members",
        Condition,
        Anywhere,
        1,
        "member-snapshot -> boolean",
        ["is complete"],
        "Check for a fresh, complete member observation."
    ),
    entry!(
        SnapshotStatus,
        "snapshot-status",
        "members",
        Function,
        Anywhere,
        1,
        "member-snapshot -> text",
        [],
        "Distinguish unavailable, partial, stale and complete observations."
    ),
    entry!(
        Mention,
        "mention-of",
        "messages",
        Function,
        Anywhere,
        2,
        "room-member -> mention",
        ["mention of"],
        "Create a mention from a current complete room snapshot."
    ),
    entry!(
        Builder,
        "message-builder",
        "messages",
        Expression,
        Anywhere,
        1,
        "message-builder",
        ["message builder"],
        "Begin an empty bounded message builder."
    ),
    entry!(
        WithPart,
        "with-part",
        "messages",
        Function,
        Anywhere,
        2,
        "message-builder, text | mention -> message-builder",
        [],
        "Append structured content without flattening mention metadata."
    ),
    entry!(
        MessageCount,
        "message-count",
        "statistics",
        Function,
        Anywhere,
        2,
        "room-member -> optional integer",
        ["message count of"],
        "Read a bounded local activity count for this room."
    ),
    entry!(
        MessagesToday,
        "messages-today",
        "statistics",
        Function,
        Anywhere,
        2,
        "room-member -> optional integer",
        [],
        "Read a bounded local activity count for this room."
    ),
    entry!(
        MessagesWeek,
        "messages-this-week",
        "statistics",
        Function,
        Anywhere,
        2,
        "room-member -> optional integer",
        [],
        "Read a bounded local activity count for this room."
    ),
    entry!(
        MessagesMonth,
        "messages-this-month",
        "statistics",
        Function,
        Anywhere,
        2,
        "room-member -> optional integer",
        [],
        "Read a bounded local activity count for this room."
    ),
    entry!(
        ImageCount,
        "image-count",
        "statistics",
        Function,
        Anywhere,
        2,
        "room-member -> optional integer",
        ["image count of"],
        "Read a bounded local activity count for this room."
    ),
    entry!(
        VideoCount,
        "video-count",
        "statistics",
        Function,
        Anywhere,
        2,
        "room-member -> optional integer",
        ["video count of"],
        "Read a bounded local activity count for this room."
    ),
    entry!(
        FileCount,
        "file-count",
        "statistics",
        Function,
        Anywhere,
        2,
        "room-member -> optional integer",
        ["file count of"],
        "Read a bounded local activity count for this room."
    ),
    entry!(
        WarningCount,
        "warning-count",
        "moderation",
        Function,
        Message,
        2,
        "room-member -> integer",
        ["warning count of", "warnings of"],
        "Read one's own local warning count. Reading another member requires moderation.warn."
    ),
    entry!(
        CommandCount,
        "command-count",
        "statistics",
        Function,
        Anywhere,
        2,
        "room-member -> optional integer",
        ["command count of"],
        "Read a bounded local activity count for this room."
    ),
    entry!(
        JoinCount,
        "join-count",
        "statistics",
        Function,
        Anywhere,
        2,
        "room-member -> optional integer",
        ["join count of"],
        "Read a bounded local activity count for this room."
    ),
    entry!(
        LeaveCount,
        "leave-count",
        "statistics",
        Function,
        Anywhere,
        2,
        "room-member -> optional integer",
        ["leave count of"],
        "Read a bounded local activity count for this room."
    ),
    entry!(
        RejoinCount,
        "rejoin-count",
        "statistics",
        Function,
        Anywhere,
        2,
        "room-member -> optional integer",
        ["rejoin count of"],
        "Read a bounded local activity count for this room."
    ),
    entry!(
        FirstMessage,
        "first-message-date",
        "statistics",
        Function,
        Anywhere,
        2,
        "room-member -> optional timestamp",
        ["first message date of"],
        "Read a local observation timestamp."
    ),
    entry!(
        LastMessage,
        "last-message-date",
        "statistics",
        Function,
        Anywhere,
        2,
        "room-member -> optional timestamp",
        ["last message date of"],
        "Read a local observation timestamp."
    ),
    entry!(
        LastJoin,
        "last-observed-join",
        "statistics",
        Function,
        Anywhere,
        2,
        "room-member -> optional timestamp",
        ["last observed join of"],
        "Read a local observation timestamp."
    ),
    entry!(
        LastLeave,
        "last-observed-leave",
        "statistics",
        Function,
        Anywhere,
        2,
        "room-member -> optional timestamp",
        ["last observed leave of"],
        "Read a local observation timestamp."
    ),
    entry!(
        ActivityStart,
        "activity-start",
        "statistics",
        Function,
        Anywhere,
        2,
        "room -> optional timestamp",
        ["collection start of"],
        "Read when this local observation process started."
    ),
    entry!(
        RoomMessages,
        "room-messages-today",
        "statistics",
        Function,
        Anywhere,
        2,
        "room -> optional integer",
        [],
        "Count admitted live or synthetic room messages on this configured day."
    ),
    entry!(
        ActiveToday,
        "active-members-today",
        "statistics",
        Function,
        Anywhere,
        2,
        "room -> optional integer",
        [],
        "Count locally observed active members when the retained set is complete."
    ),
    entry!(
        Rank,
        "activity-rank",
        "statistics",
        Function,
        Anywhere,
        2,
        "room-member -> optional integer",
        ["activity rank of"],
        "Rank among retained room members, unavailable after saturation."
    ),
];

pub(crate) fn named(name: &str) -> Option<&'static Spec> {
    LIBRARY.iter().find(|entry| entry.name == name)
}

pub(crate) fn valid_constant(name: &str) -> bool {
    sculk_bot::valid_command_name(name) && name != "prefixes"
}

pub(crate) fn by_op(op: Op) -> &'static Spec {
    LIBRARY
        .iter()
        .find(|entry| entry.op == op)
        .expect("registered standard operation")
}

pub(crate) fn atomic_aliases() -> impl Iterator<Item = (&'static str, Op)> {
    LIBRARY
        .iter()
        .filter(|entry| entry.category == SyntaxCategory::Expression && entry.result(&[]).is_some())
        .flat_map(|entry| entry.aliases.iter().map(|&alias| (alias, entry.op)))
}

pub(crate) fn unary_aliases() -> impl Iterator<Item = (&'static str, Op)> {
    LIBRARY.iter().flat_map(|spec| {
        spec.aliases.iter().filter_map(move |&alias| {
            (alias.ends_with(" of")
                || matches!(
                    spec.op,
                    Op::Id
                        | Op::Text
                        | Op::Name
                        | Op::Sender
                        | Op::Room
                        | Op::Kind
                        | Op::Timestamp
                        | Op::Quoted
                        | Op::OpenLink
                        | Op::Previous
                        | Op::Thread
                        | Op::AttachmentCount
                        | Op::FirstAttachment
                        | Op::FileName
                        | Op::FileSize
                        | Op::Width
                        | Op::Height
                        | Op::MentionCount
                ))
            .then_some((alias, spec.op))
        })
    })
}

const TEXT: Type = Type::String;
const INT: Type = Type::Integer;
const BOOL: Type = Type::Boolean;
const TEXT_LIST: Type = Type::List(Scalar::Text);
const INT_LIST: Type = Type::List(Scalar::Integer);
const MESSAGE: Type = Type::Domain(DomainType::Message);
const MEMBER: Type = Type::Domain(DomainType::RoomMember);
const ROOM: Type = Type::Domain(DomainType::Room);
const REFERENCE: Type = Type::Domain(DomainType::MessageReference);
const ATTACHMENT: Type = Type::Domain(DomainType::Attachment);
const STAMP: Type = Type::Domain(DomainType::Timestamp);
const JSON: Type = Type::Domain(DomainType::Json);

impl Spec {
    pub(crate) fn result(&self, args: &[Type]) -> Option<Type> {
        use Op::*;
        Some(match (self.op, args) {
            (
                MessageCount | MessagesToday | MessagesWeek | MessagesMonth | ImageCount
                | VideoCount | FileCount | CommandCount | JoinCount | LeaveCount | RejoinCount
                | Rank,
                [MEMBER],
            ) => Type::Optional(OptionalType::Integer),
            (FirstMessage | LastMessage | LastJoin | LastLeave, [MEMBER])
            | (ActivityStart, [ROOM]) => {
                Type::Optional(OptionalType::Domain(DomainType::Timestamp))
            }
            (RoomMessages | ActiveToday, [ROOM]) => Type::Optional(OptionalType::Integer),
            (WithPart, [TEXT, TEXT]) => TEXT,
            (Mention, [MEMBER]) => Type::Domain(DomainType::Mention),
            (Builder, []) => Type::Domain(DomainType::MessageBuilder),
            (
                WithPart,
                [Type::Domain(DomainType::MessageBuilder), TEXT | Type::Domain(DomainType::Mention)],
            ) => Type::Domain(DomainType::MessageBuilder),
            (RoomName, [ROOM]) => Type::Optional(OptionalType::Text),
            (ActiveMembers | Unread, [ROOM]) => Type::Optional(OptionalType::Integer),
            (MemberNamed, [TEXT, ROOM]) | (MemberWithId, [INT, ROOM]) => {
                Type::Optional(OptionalType::Domain(DomainType::RoomMember))
            }
            (Snapshot, [ROOM]) => Type::Domain(DomainType::MemberSnapshot),
            (Complete, [Type::Domain(DomainType::MemberSnapshot)]) => BOOL,
            (SnapshotStatus, [Type::Domain(DomainType::MemberSnapshot)]) => TEXT,
            (EventMessage, []) => MESSAGE,
            (PreviousMessage, [ROOM]) => Type::Optional(OptionalType::Domain(DomainType::Message)),
            (LastSentMessage, []) => {
                Type::Optional(OptionalType::Domain(DomainType::MessageReference))
            }
            (ChangedMessageId, []) => Type::Domain(DomainType::MessageId),
            (ChangedMessageAuthor | ChangeActor, []) => {
                Type::Optional(OptionalType::Domain(DomainType::RoomMemberId))
            }
            (ChangeRevision, []) => Type::Optional(OptionalType::Integer),
            (ChangedMemberId, []) => Type::Domain(DomainType::RoomMemberId),
            (NewRole, []) => TEXT,
            (ParseJson, [TEXT]) => JSON,
            (JsonValue, [JSON, TEXT]) | (JsonItem, [JSON, INT]) => {
                Type::Optional(OptionalType::Domain(DomainType::Json))
            }
            (JsonText, [JSON, TEXT]) => Type::Optional(OptionalType::Text),
            (JsonInteger, [JSON, TEXT]) => Type::Optional(OptionalType::Integer),
            (JsonBoolean, [JSON, TEXT]) => Type::Optional(OptionalType::Boolean),
            (JsonHas, [JSON, TEXT]) => BOOL,
            (JsonString, [JSON]) => TEXT,
            (RegexMatch, [TEXT, Type::Domain(DomainType::RegularExpression)]) => BOOL,
            (WarningCount, [MEMBER]) => INT,
            (SenderMember | EventMember, []) => MEMBER,
            (EventTimer, []) => Type::Domain(DomainType::Timer),
            (CurrentRoom, []) => ROOM,
            (Id, [MESSAGE | REFERENCE]) => Type::Domain(DomainType::MessageId),
            (Id, [MEMBER]) => Type::Domain(DomainType::RoomMemberId),
            (Id, [ROOM]) => Type::Domain(DomainType::RoomId),
            (Text, [MESSAGE]) | (Name, [MEMBER | ROOM]) | (FileName, [ATTACHMENT]) => {
                Type::Optional(OptionalType::Text)
            }
            (Sender, [MESSAGE]) => MEMBER,
            (Room, [MESSAGE | MEMBER | REFERENCE]) => ROOM,
            (Kind, [MESSAGE]) => Type::Domain(DomainType::MessageKind),
            (Timestamp, [MESSAGE]) | (Now | Today | Yesterday, []) | (FromEpoch, [INT]) => STAMP,
            (Reference, [MESSAGE]) => REFERENCE,
            (Quoted, [MESSAGE]) => {
                Type::Optional(OptionalType::Domain(DomainType::MessageReference))
            }
            (OpenLink, [ROOM]) => Type::Optional(OptionalType::Domain(DomainType::OpenLinkId)),
            (Previous | Thread, [MESSAGE]) => {
                Type::Optional(OptionalType::Domain(DomainType::MessageId))
            }
            (AttachmentCount, [MESSAGE])
            | (FileSize | Width | Height, [ATTACHMENT])
            | (IndexOf, [TEXT, TEXT]) => Type::Optional(OptionalType::Integer),
            (FirstAttachment, [MESSAGE]) => {
                Type::Optional(OptionalType::Domain(DomainType::Attachment))
            }
            (MentionCount, [MESSAGE]) => INT,
            (
                HasAttachments | HasMention | IsText | IsImage | IsVideo | IsFile | IsReply,
                [MESSAGE],
            )
            | (Available, [Type::Optional(_)])
            | (Permission | Empty, [TEXT])
            | (CaseEqual, [TEXT, TEXT]) => BOOL,
            (Fallback, [Type::Optional(ty), other]) if ty.inner() == *other => *other,
            (CommandName | CommandPrefix, []) => TEXT,
            (ArgumentCount, []) => INT,
            (Upper | Lower | Trim | Reverse, [TEXT])
            | (RemovePrefix | RemoveSuffix, [TEXT, TEXT])
            | (Replace, [TEXT, TEXT, TEXT])
            | (Substring, [TEXT, INT, INT])
            | (Repeat, [TEXT, INT])
            | (Join, [TEXT_LIST, TEXT])
            | (Format, [STAMP, TEXT] | [STAMP, TEXT, TEXT]) => TEXT,
            (Split, [TEXT, TEXT]) => TEXT_LIST,
            (Length, [TEXT | Type::List(_) | Type::Map(_)])
            | (Occurrences, [TEXT, TEXT])
            | (Abs | Sqrt, [INT])
            | (Min | Max | Random | Power, [INT, INT])
            | (Sum, [INT_LIST])
            | (Weekday | Year, [STAMP]) => INT,
            (RandomElement, [Type::List(scalar)]) => scalar.ty(),
            (Milliseconds, [INT]) | (Elapsed, [STAMP, STAMP]) => Type::Domain(DomainType::Duration),
            _ => return None,
        })
    }
}

pub(crate) fn domain(value: DomainValue) -> Value {
    Value::Domain(Arc::new(value))
}
fn optional(ty: OptionalType, value: Option<Value>) -> Value {
    domain(DomainValue::Optional(ty, value))
}
fn text(value: impl Into<Arc<str>>) -> Value {
    Value::String(value.into())
}
fn member(message: &Message) -> Result<DomainValue, RuntimeError> {
    Ok(DomainValue::RoomMember(RoomMember {
        id: message.room_member().ok_or(RuntimeError::Context)?,
        room: message.room,
        display_name: message.author_nickname().map(Arc::from),
    }))
}

pub(crate) fn current_member(ctx: &Context) -> Result<Value, RuntimeError> {
    Ok(domain(member(ctx.message().ok_or(RuntimeError::Context)?)?))
}

pub(crate) fn timestamp(ms: i64) -> Option<Value> {
    calendar(ms)
        .ok()
        .map(|_| domain(DomainValue::Timestamp(ms)))
}

pub(crate) fn resolve_argument(text: &str, ctx: &Context) -> Result<Value, RuntimeError> {
    let room = ctx.room().ok_or(RuntimeError::Context)?;
    let now = std::time::Instant::now();
    let source = ctx.message().ok_or(RuntimeError::Context)?;
    let number = text.parse::<i64>().ok();
    if number.is_some_and(|number| source.room_member().is_some_and(|id| id.get() == number)) {
        return current_member(ctx);
    }
    let directory = ctx.directory().ok_or(RuntimeError::MemberSnapshot(
        sculk_bot::SnapshotStatus::Unavailable,
    ))?;
    let status = directory.status(room, now);
    if status != sculk_bot::SnapshotStatus::Complete {
        return Err(RuntimeError::MemberSnapshot(status));
    }
    let candidate = if let Some(number) = number {
        sculk_bot::RoomMemberId::new(number)
            .ok()
            .and_then(|id| directory.member(room, id, now))
    } else {
        directory
            .named(room, text, now)
            .map_err(|error| match error {
                sculk_bot::DirectoryError::Ambiguous => RuntimeError::AmbiguousMember,
                _ => RuntimeError::Unavailable,
            })?
    }
    .ok_or(RuntimeError::MemberNotFound)?;
    Ok(domain(DomainValue::RoomMember(RoomMember {
        room: candidate.room,
        id: candidate.id,
        display_name: candidate.name,
    })))
}

pub(crate) fn work(args: &[Value]) -> usize {
    args.iter()
        .map(|arg| match arg {
            Value::String(text) => text.len().div_ceil(64),
            Value::Collection(items) => items.list().map_or(items.len(), |values| {
                values
                    .iter()
                    .map(|value| {
                        value
                            .as_string()
                            .map_or(1, |text| text.len().div_ceil(64) + 1)
                    })
                    .sum()
            }),
            Value::Domain(value) => match &**value {
                DomainValue::Message(_) => 4,
                DomainValue::Json(json) => json.work(),
                _ => 0,
            },
            _ => 0,
        })
        .sum()
}

pub(crate) fn warning_key(
    value: &DomainValue,
    ctx: &Context,
    write: bool,
) -> Result<String, RuntimeError> {
    let DomainValue::RoomMember(member) = value else {
        return Err(RuntimeError::Invalid);
    };
    if ctx.room() != Some(member.room) {
        return Err(RuntimeError::Context);
    }
    if write || ctx.message().and_then(Message::room_member) != Some(member.id) {
        let grant =
            sculk_bot::PermissionId::new("moderation.warn").map_err(|_| RuntimeError::Invalid)?;
        if !ctx.has_permission(&grant) {
            return Err(RuntimeError::Permission);
        }
    }
    Ok(format!(
        "!warning::{}::{}",
        member.room.get(),
        member.id.get()
    ))
}

pub(crate) fn run(
    op: Op,
    args: &[Value],
    ctx: &Context,
    limit: usize,
    globals: &crate::GlobalCounters,
) -> Result<Value, RuntimeError> {
    use DomainValue as D;
    use Op::*;
    let string = |i: usize| {
        args.get(i)
            .and_then(Value::as_string)
            .ok_or(RuntimeError::Invalid)
    };
    let integer = |i: usize| {
        args.get(i)
            .and_then(Value::as_integer)
            .ok_or(RuntimeError::Invalid)
    };
    let host = |i| match args.get(i) {
        Some(Value::Domain(value)) => Ok(&**value),
        _ => Err(RuntimeError::Invalid),
    };
    let message = |i| match host(i)? {
        D::Message(value) => Ok(value),
        _ => Err(RuntimeError::Invalid),
    };
    let json = |i| match host(i)? {
        D::Json(json) => Ok(json),
        _ => Err(RuntimeError::Invalid),
    };
    let list = |i| match args.get(i) {
        Some(Value::Collection(list)) => list.list().ok_or(RuntimeError::Invalid),
        _ => Err(RuntimeError::Invalid),
    };
    let stamp = |i| match host(i)? {
        D::Timestamp(value) => Ok(*value),
        _ => Err(RuntimeError::Invalid),
    };
    let authorized_room = |i| match host(i)? {
        D::Room(room, _) if ctx.room() == Some(*room) => Ok(*room),
        D::Room(..) => Err(RuntimeError::Context),
        _ => Err(RuntimeError::Invalid),
    };
    let observed_at = std::time::Instant::now;
    let bounded = |value: String| {
        if value.len() <= limit {
            Ok(text(value))
        } else {
            Err(RuntimeError::StringLimit)
        }
    };
    let current = || ctx.message().ok_or(RuntimeError::Context);
    Ok(match op {
        ParseJson => domain(D::Json(crate::JsonValue::parse(string(0)?)?)),
        JsonValue | JsonItem => optional(
            OptionalType::Domain(DomainType::Json),
            if op == JsonValue {
                json(0)?.get(string(1)?)
            } else {
                json(0)?.item(index(integer(1)?)?)
            }
            .cloned()
            .map(crate::JsonValue::subvalue)
            .map(D::Json)
            .map(domain),
        ),
        JsonText => optional(
            OptionalType::Text,
            json(0)?
                .get(string(1)?)
                .and_then(serde_json::Value::as_str)
                .map(text),
        ),
        JsonInteger => optional(
            OptionalType::Integer,
            json(0)?
                .get(string(1)?)
                .and_then(serde_json::Value::as_i64)
                .map(Value::Integer),
        ),
        JsonBoolean => optional(
            OptionalType::Boolean,
            json(0)?
                .get(string(1)?)
                .and_then(serde_json::Value::as_bool)
                .map(Value::Boolean),
        ),
        JsonHas => Value::Boolean(json(0)?.get(string(1)?).is_some()),
        JsonString => return bounded(json(0)?.serialize()?),
        RegexMatch => {
            let D::RegularExpression(regex) = host(1)? else {
                return Err(RuntimeError::Invalid);
            };
            Value::Boolean(regex.is_match(string(0)?))
        }
        WarningCount => Value::Integer(
            globals
                .get(&warning_key(host(0)?, ctx, false)?)
                .map_err(|_| RuntimeError::State)?,
        ),
        MessageCount | MessagesToday | MessagesWeek | MessagesMonth | ImageCount | VideoCount
        | FileCount | CommandCount | JoinCount | LeaveCount | RejoinCount | Rank => {
            let D::RoomMember(member) = host(0)? else {
                return Err(RuntimeError::Invalid);
            };
            if ctx.room() != Some(member.room) {
                return Err(RuntimeError::Context);
            }
            let value = ctx.activity().and_then(|activity| {
                if op == Rank {
                    return activity.rank(member.room, member.id);
                }
                let record = activity.member(member.room, member.id)?;
                Some(match op {
                    MessageCount => record.messages,
                    MessagesToday => record.messages_today,
                    MessagesWeek => record.messages_week,
                    MessagesMonth => record.messages_month,
                    ImageCount => record.images,
                    VideoCount => record.videos,
                    FileCount => record.files,
                    CommandCount => record.commands,
                    JoinCount => record.joins,
                    LeaveCount => record.leaves,
                    RejoinCount => record.rejoins,
                    _ => return None,
                })
            });
            optional(
                OptionalType::Integer,
                value
                    .and_then(|value| i64::try_from(value).ok())
                    .map(Value::Integer),
            )
        }
        FirstMessage | LastMessage | LastJoin | LastLeave => {
            let D::RoomMember(member) = host(0)? else {
                return Err(RuntimeError::Invalid);
            };
            if ctx.room() != Some(member.room) {
                return Err(RuntimeError::Context);
            }
            let value = ctx
                .activity()
                .and_then(|activity| activity.member(member.room, member.id))
                .and_then(|record| match op {
                    FirstMessage => record.first_message_ms,
                    LastMessage => record.last_message_ms,
                    LastJoin => record.last_join_ms,
                    LastLeave => record.last_leave_ms,
                    _ => None,
                });
            optional(
                OptionalType::Domain(DomainType::Timestamp),
                value.map(|value| domain(D::Timestamp(value))),
            )
        }
        ActivityStart | RoomMessages | ActiveToday => {
            let room = authorized_room(0)?;
            let activity = ctx.activity().and_then(|activity| activity.room(room));
            if op == ActivityStart {
                optional(
                    OptionalType::Domain(DomainType::Timestamp),
                    activity.map(|activity| domain(D::Timestamp(activity.started_ms))),
                )
            } else {
                let count = activity.and_then(|activity| match op {
                    RoomMessages => Some(activity.messages_today),
                    ActiveToday if !activity.saturated => Some(activity.active_today),
                    _ => None,
                });
                optional(
                    OptionalType::Integer,
                    count
                        .and_then(|value| i64::try_from(value).ok())
                        .map(Value::Integer),
                )
            }
        }
        Mention => {
            let D::RoomMember(member) = host(0)? else {
                return Err(RuntimeError::Invalid);
            };
            if ctx.room() != Some(member.room) {
                return Err(RuntimeError::Context);
            }
            let target = ctx
                .directory()
                .and_then(|directory| directory.member(member.room, member.id, observed_at()))
                .filter(|target| target.name.is_some())
                .ok_or(RuntimeError::Unavailable)?;
            domain(D::Mention(RoomMember {
                room: target.room,
                id: target.id,
                display_name: target.name,
            }))
        }
        Builder => domain(D::MessageBuilder(Arc::from([]))),
        WithPart if args[0].as_string().is_some() => {
            let (left, right) = (string(0)?, string(1)?);
            if left.len().saturating_add(right.len()) > limit {
                return Err(RuntimeError::StringLimit);
            }
            text(format!("{left}{right}"))
        }
        WithPart => {
            let D::MessageBuilder(parts) = host(0)? else {
                return Err(RuntimeError::Invalid);
            };
            if parts.len() == 32 {
                return Err(RuntimeError::CollectionLimit);
            }
            let part = match &args[1] {
                Value::String(text) => crate::MessagePart::Text(text.clone()),
                Value::Domain(value) => match &**value {
                    D::Mention(member) => crate::MessagePart::Mention(member.clone()),
                    _ => return Err(RuntimeError::Invalid),
                },
                _ => return Err(RuntimeError::Invalid),
            };
            let mut parts = parts.to_vec();
            parts.push(part);
            domain(D::MessageBuilder(parts.into()))
        }
        RoomName | ActiveMembers | Unread => {
            let room = authorized_room(0)?;
            let info = ctx
                .directory()
                .and_then(|directory| directory.room(room, observed_at()));
            if op == RoomName {
                optional(
                    OptionalType::Text,
                    info.and_then(|info| info.name.map(Value::String)),
                )
            } else {
                let value = info.and_then(|info| {
                    if op == ActiveMembers {
                        info.active_members
                    } else {
                        info.unread
                    }
                });
                optional(
                    OptionalType::Integer,
                    value.map(|value| Value::Integer(i64::from(value))),
                )
            }
        }
        MemberNamed | MemberWithId => {
            let room = authorized_room(1)?;
            let found = if let Some(directory) = ctx.directory() {
                if op == MemberNamed {
                    directory.named(room, string(0)?, observed_at()).map_err(
                        |error| match error {
                            sculk_bot::DirectoryError::Ambiguous => RuntimeError::AmbiguousMember,
                            _ => RuntimeError::Unavailable,
                        },
                    )?
                } else {
                    let id = sculk_bot::RoomMemberId::new(integer(0)?)
                        .map_err(|_| RuntimeError::Argument)?;
                    directory.member(room, id, observed_at())
                }
            } else {
                None
            };
            optional(
                OptionalType::Domain(DomainType::RoomMember),
                found.map(|member| {
                    domain(D::RoomMember(RoomMember {
                        room: member.room,
                        id: member.id,
                        display_name: member.name,
                    }))
                }),
            )
        }
        Snapshot => {
            let room = authorized_room(0)?;
            let status = ctx
                .directory()
                .map_or(sculk_bot::SnapshotStatus::Unavailable, |dir| {
                    dir.status(room, observed_at())
                });
            domain(D::MemberSnapshot(room, status))
        }
        Complete | SnapshotStatus => {
            let D::MemberSnapshot(_, status) = host(0)? else {
                return Err(RuntimeError::Invalid);
            };
            if op == Complete {
                Value::Boolean(*status == sculk_bot::SnapshotStatus::Complete)
            } else {
                text(match status {
                    sculk_bot::SnapshotStatus::Unavailable => "unavailable",
                    sculk_bot::SnapshotStatus::Partial => "partial",
                    sculk_bot::SnapshotStatus::Stale => "stale",
                    sculk_bot::SnapshotStatus::Complete => "complete",
                })
            }
        }
        EventMessage => domain(D::Message(current()?.clone())),
        PreviousMessage => {
            let room = authorized_room(0)?;
            optional(
                OptionalType::Domain(DomainType::Message),
                ctx.previous_message()
                    .filter(|m| m.room == room)
                    .map(|m| domain(D::Message(m.clone()))),
            )
        }
        SenderMember => domain(member(current()?)?),
        EventTimer => {
            let sculk_bot::Event::Scheduled(event) = ctx.event() else {
                return Err(RuntimeError::Context);
            };
            domain(D::Timer(event.room, event.timer))
        }
        EventMember => {
            let event = ctx.member_observation().ok_or(RuntimeError::Context)?;
            domain(D::RoomMember(RoomMember {
                room: event.change.room,
                id: event.change.member,
                display_name: event
                    .display_name
                    .as_ref()
                    .filter(|name| !name.is_empty() && name.len() <= 1024)
                    .cloned(),
            }))
        }
        CurrentRoom => domain(D::Room(
            ctx.room().ok_or(RuntimeError::Context)?,
            ctx.message().and_then(Message::open_link),
        )),
        Id => domain(match host(0)? {
            D::Room(id, _) => D::RoomId(*id),
            D::RoomMember(member) => D::RoomMemberId(member.room, member.id),
            D::Message(message) => D::MessageId(message.id),
            D::MessageReference(reference) => D::MessageId(reference.id()),
            _ => return Err(RuntimeError::Invalid),
        }),
        Text => optional(OptionalType::Text, message(0)?.text().map(text)),
        Name if matches!(host(0)?, D::Room(..)) => {
            let room = authorized_room(0)?;
            optional(
                OptionalType::Text,
                ctx.directory()
                    .and_then(|directory| directory.room(room, observed_at()))
                    .and_then(|room| room.name.map(Value::String)),
            )
        }
        Name => {
            let D::RoomMember(member) = host(0)? else {
                return Err(RuntimeError::Invalid);
            };
            optional(
                OptionalType::Text,
                member.display_name.clone().map(Value::String),
            )
        }
        Sender => domain(member(message(0)?)?),
        Room => domain(match host(0)? {
            D::Message(message) => D::Room(message.room, message.open_link()),
            D::RoomMember(member) => D::Room(member.room, None),
            D::MessageReference(reference) => D::Room(reference.room(), None),
            _ => return Err(RuntimeError::Invalid),
        }),
        Kind => domain(D::MessageKind(message(0)?.kind)),
        Timestamp => domain(D::Timestamp(
            message(0)?
                .sent_at_seconds
                .checked_mul(1000)
                .ok_or(RuntimeError::Arithmetic)?,
        )),
        Reference => domain(D::MessageReference(sculk_bot::MessageReference::observed(
            message(0)?,
        ))),
        LastSentMessage => optional(
            OptionalType::Domain(DomainType::MessageReference),
            ctx.last_sent_message()
                .map(|reference| domain(D::MessageReference(reference))),
        ),
        ChangedMessageId | ChangedMessageAuthor | ChangeActor | ChangeRevision => {
            let sculk_bot::Event::MessageChange(change) = ctx.event() else {
                return Err(RuntimeError::Context);
            };
            match op {
                ChangedMessageId => domain(D::MessageId(change.id)),
                ChangeRevision => {
                    optional(OptionalType::Integer, change.revision.map(Value::Integer))
                }
                _ => {
                    let member = if op == ChangeActor {
                        change.actor
                    } else {
                        change.author
                    };
                    optional(
                        OptionalType::Domain(DomainType::RoomMemberId),
                        member
                            .and_then(|id| sculk_bot::RoomMemberId::new(id.get()).ok())
                            .map(|id| domain(D::RoomMemberId(change.room, id))),
                    )
                }
            }
        }
        ChangedMemberId | NewRole => match ctx.event() {
            sculk_bot::Event::RoleChange(change) if op == ChangedMemberId => {
                domain(D::RoomMemberId(change.room, change.member))
            }
            sculk_bot::Event::RoleChange(change) => text(match change.role {
                sculk_bot::RoomRole::Host => "host",
                sculk_bot::RoomRole::Member => "member",
                sculk_bot::RoomRole::Manager => "manager",
                sculk_bot::RoomRole::Bot => "bot",
            }),
            _ => return Err(RuntimeError::Context),
        },
        Quoted => {
            let message = message(0)?;
            optional(
                OptionalType::Domain(DomainType::MessageReference),
                sculk_bot::MessageReference::quoted(message)
                    .ok()
                    .flatten()
                    .map(|reference| domain(D::MessageReference(reference))),
            )
        }
        OpenLink => {
            let D::Room(_, link) = host(0)? else {
                return Err(RuntimeError::Invalid);
            };
            optional(
                OptionalType::Domain(DomainType::OpenLinkId),
                link.map(|id| domain(D::OpenLinkId(id))),
            )
        }
        Previous => optional(
            OptionalType::Domain(DomainType::MessageId),
            message(0)?
                .previous_id()
                .and_then(|id| sculk_bot::MessageId::new(id).ok())
                .map(|id| domain(D::MessageId(id))),
        ),
        Thread => optional(
            OptionalType::Domain(DomainType::MessageId),
            message(0)?
                .content()
                .thread
                .thread
                .map(|id| domain(D::MessageId(id))),
        ),
        AttachmentCount | FirstAttachment | HasAttachments => {
            let content = message(0)?.content();
            let (count, first) = match content.attachment {
                Some(IncomingAttachment::Media(media)) => (Some(1), Some(media)),
                Some(IncomingAttachment::Photos(photos)) => {
                    (Some(photos.len() as i64), photos.into_iter().next())
                }
                Some(IncomingAttachment::Opaque) => (None, None),
                _ => (Some(0), None),
            };
            match op {
                AttachmentCount => optional(OptionalType::Integer, count.map(Value::Integer)),
                HasAttachments => Value::Boolean(count.is_some_and(|n| n > 0)),
                _ => optional(
                    OptionalType::Domain(DomainType::Attachment),
                    first.map(|attachment| {
                        domain(D::Attachment(crate::AttachmentMetadata {
                            file_name: attachment.file_name.map(Arc::from),
                            bytes: attachment.bytes,
                            width: attachment.width,
                            height: attachment.height,
                            duration_raw: attachment.duration,
                        }))
                    }),
                ),
            }
        }
        FileName | FileSize | Width | Height => {
            let D::Attachment(attachment) = host(0)? else {
                return Err(RuntimeError::Invalid);
            };
            if op == FileName {
                optional(
                    OptionalType::Text,
                    attachment.file_name.clone().map(Value::String),
                )
            } else {
                let value = match op {
                    FileSize => attachment.bytes.and_then(|value| i64::try_from(value).ok()),
                    Width => attachment.width.map(i64::from),
                    _ => attachment.height.map(i64::from),
                };
                optional(OptionalType::Integer, value.map(Value::Integer))
            }
        }
        MentionCount => Value::Integer(message(0)?.content().mentions.len() as i64),
        HasMention => Value::Boolean(!message(0)?.content().mentions.is_empty()),
        Available => Value::Boolean(matches!(host(0)?, D::Optional(_, Some(_)))),
        Fallback => return Err(RuntimeError::Invalid), // the compiler emits a lazy operation
        Empty => Value::Boolean(string(0)?.is_empty()),
        IsText | IsImage | IsVideo | IsFile | IsReply => {
            let kind = message(0)?.kind;
            Value::Boolean(match op {
                IsText => kind == MessageType::Text,
                IsImage => matches!(kind, MessageType::Photo | MessageType::MultiPhoto),
                IsVideo => kind == MessageType::Video,
                IsFile => kind == MessageType::File,
                _ => kind == MessageType::Reply,
            })
        }
        Permission => {
            let permission =
                sculk_bot::PermissionId::new(string(0)?).map_err(|_| RuntimeError::Argument)?;
            Value::Boolean(ctx.has_permission(&permission))
        }
        CommandName => text(ctx.command_name().ok_or(RuntimeError::Context)?),
        CommandPrefix => text(ctx.command_prefix().ok_or(RuntimeError::Context)?),
        ArgumentCount => Value::Integer(ctx.arguments().count() as i64),
        Upper => return bounded(string(0)?.to_uppercase()),
        Lower => return bounded(string(0)?.to_lowercase()),
        Trim => text(string(0)?.trim()),
        Length => Value::Integer(match args.first() {
            Some(Value::Collection(collection)) => collection.len(),
            _ => string(0)?.chars().count(),
        } as i64),
        Split => {
            let delimiter = string(1)?;
            if delimiter.is_empty() {
                return Err(RuntimeError::Argument);
            }
            return Collection::text_list(
                string(0)?.split(delimiter).take(129).map(text).collect(),
            );
        }
        Join => {
            let mut result = String::new();
            for (i, item) in list(0)?.iter().enumerate() {
                let item = item.as_string().ok_or(RuntimeError::Invalid)?;
                let separator = if i == 0 { "" } else { string(1)? };
                if result
                    .len()
                    .saturating_add(separator.len())
                    .saturating_add(item.len())
                    > limit
                {
                    return Err(RuntimeError::StringLimit);
                }
                result.push_str(separator);
                result.push_str(item);
            }
            text(result)
        }
        Replace => {
            let (haystack, needle, replacement) = (string(0)?, string(1)?, string(2)?);
            if needle.is_empty() {
                return Err(RuntimeError::Argument);
            }
            if haystack.len().saturating_add(
                haystack
                    .matches(needle)
                    .count()
                    .saturating_mul(replacement.len().saturating_sub(needle.len())),
            ) > limit
            {
                return Err(RuntimeError::StringLimit);
            }
            return bounded(haystack.replace(needle, replacement));
        }
        Substring => {
            let (start, end) = (index(integer(1)?)?, index(integer(2)?)?);
            let words = string(0)?;
            if start > end || end > words.chars().count() {
                return Err(RuntimeError::Argument);
            }
            return bounded(words.chars().skip(start).take(end - start).collect());
        }
        Reverse => return bounded(string(0)?.chars().rev().collect()),
        Repeat => {
            let length = index(integer(1)?)?;
            let original = string(0)?;
            if original.len().saturating_mul(length) > limit {
                return Err(RuntimeError::StringLimit);
            }
            text(original.repeat(length))
        }
        Occurrences => {
            let needle = string(1)?;
            if needle.is_empty() {
                return Err(RuntimeError::Argument);
            }
            Value::Integer(string(0)?.matches(needle).count() as i64)
        }
        RemovePrefix => text(string(0)?.strip_prefix(string(1)?).unwrap_or(string(0)?)),
        RemoveSuffix => text(string(0)?.strip_suffix(string(1)?).unwrap_or(string(0)?)),
        CaseEqual => Value::Boolean(string(0)?.to_lowercase() == string(1)?.to_lowercase()),
        IndexOf => {
            let haystack = string(0)?;
            optional(
                OptionalType::Integer,
                haystack
                    .find(string(1)?)
                    .map(|index| Value::Integer(haystack[..index].chars().count() as i64)),
            )
        }
        Abs => Value::Integer(integer(0)?.checked_abs().ok_or(RuntimeError::Arithmetic)?),
        Min => Value::Integer(integer(0)?.min(integer(1)?)),
        Max => Value::Integer(integer(0)?.max(integer(1)?)),
        Sum => Value::Integer(list(0)?.iter().try_fold(0_i64, |sum, value| {
            sum.checked_add(value.as_integer().ok_or(RuntimeError::Invalid)?)
                .ok_or(RuntimeError::Arithmetic)
        })?),
        Power => Value::Integer(
            integer(0)?
                .checked_pow(
                    u32::try_from(integer(1)?)
                        .ok()
                        .filter(|n| *n <= 63)
                        .ok_or(RuntimeError::Argument)?,
                )
                .ok_or(RuntimeError::Arithmetic)?,
        ),
        Sqrt => {
            let n = integer(0)?;
            if n < 0 {
                return Err(RuntimeError::Argument);
            }
            Value::Integer(n.isqrt())
        }
        Random => {
            let (low, high) = (integer(0)?, integer(1)?);
            if low > high {
                return Err(RuntimeError::Argument);
            }
            Value::Integer(rand::thread_rng().gen_range(low..=high))
        }
        RandomElement => {
            let values = list(0)?;
            if values.is_empty() {
                return Err(RuntimeError::Unavailable);
            }
            values[rand::thread_rng().gen_range(0..values.len())].clone()
        }
        Now => domain(D::Timestamp(now()?)),
        Today | Yesterday => domain(D::Timestamp(
            now()?.div_euclid(86_400_000) * 86_400_000
                - if op == Yesterday { 86_400_000 } else { 0 },
        )),
        FromEpoch => {
            let ms = integer(0)?;
            calendar(ms)?;
            domain(D::Timestamp(ms))
        }
        Milliseconds => domain(D::Duration(
            u64::try_from(integer(0)?).map_err(|_| RuntimeError::Argument)?,
        )),
        Elapsed => domain(D::Duration(stamp(0)?.abs_diff(stamp(1)?))),
        Format => {
            let zone = args.get(2).and_then(Value::as_string).unwrap_or("UTC");
            return bounded(format_time(
                calendar(stamp(0)?)?
                    .checked_to_offset(offset(zone)?)
                    .ok_or(RuntimeError::Argument)?,
                string(1)?,
            )?);
        }
        Weekday => Value::Integer(i64::from(
            calendar(stamp(0)?)?.weekday().number_from_monday(),
        )),
        Year => Value::Integer(i64::from(calendar(stamp(0)?)?.year())),
    })
}

fn index(value: i64) -> Result<usize, RuntimeError> {
    usize::try_from(value).map_err(|_| RuntimeError::Argument)
}

fn now() -> Result<i64, RuntimeError> {
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| RuntimeError::Unavailable)?
        .as_millis();
    i64::try_from(ms).map_err(|_| RuntimeError::Arithmetic)
}

fn calendar(ms: i64) -> Result<OffsetDateTime, RuntimeError> {
    OffsetDateTime::from_unix_timestamp_nanos(i128::from(ms) * 1_000_000)
        .map_err(|_| RuntimeError::Argument)
}

fn offset(zone: &str) -> Result<UtcOffset, RuntimeError> {
    if zone == "UTC" {
        return Ok(UtcOffset::UTC);
    }
    if zone == "Asia/Seoul" {
        return UtcOffset::from_hms(9, 0, 0).map_err(|_| RuntimeError::Argument);
    }
    let [sign @ (b'+' | b'-'), hour_a, hour_b, b':', min_a, min_b] = zone.as_bytes() else {
        return Err(RuntimeError::Argument);
    };
    let pair = |first: u8, second: u8| {
        (first.is_ascii_digit() && second.is_ascii_digit())
            .then(|| ((first - b'0') * 10 + second - b'0') as i8)
    };
    let direction = if *sign == b'-' { -1 } else { 1 };
    UtcOffset::from_hms(
        direction * pair(*hour_a, *hour_b).ok_or(RuntimeError::Argument)?,
        direction * pair(*min_a, *min_b).ok_or(RuntimeError::Argument)?,
        0,
    )
    .map_err(|_| RuntimeError::Argument)
}

fn format_time(time: OffsetDateTime, mut pattern: &str) -> Result<String, RuntimeError> {
    if pattern.len() > 256 {
        return Err(RuntimeError::StringLimit);
    }
    let mut output = String::new();
    let fields = [
        ("yyyy", time.year(), 4),
        ("MM", i32::from(u8::from(time.month())), 2),
        ("dd", i32::from(time.day()), 2),
        ("HH", i32::from(time.hour()), 2),
        ("mm", i32::from(time.minute()), 2),
        ("ss", i32::from(time.second()), 2),
    ];
    while !pattern.is_empty() {
        if let Some(&(token, value, width)) = fields
            .iter()
            .find(|(token, _, _)| pattern.starts_with(token))
        {
            use std::fmt::Write;
            write!(output, "{value:0width$}").map_err(|_| RuntimeError::Invalid)?;
            pattern = &pattern[token.len()..];
        } else {
            let ch = pattern.chars().next().expect("nonempty pattern");
            output.push(ch);
            pattern = &pattern[ch.len_utf8()..];
        }
    }
    Ok(output)
}

struct EventSpec {
    name: &'static str,
    kind: EventKind,
    context: &'static str,
    availability: &'static str,
    description: &'static str,
    aliases: &'static [&'static str],
}

macro_rules! event {
    ($name:literal, $kind:expr, $ctx:literal, $availability:literal, $description:literal $(,$alias:literal)*) => {
        EventSpec { name: $name, kind: $kind, context: $ctx, availability: $availability,
            description: $description, aliases: &[$($alias),*] }
    };
}

static EVENTS: &[EventSpec] = &[
    event!(
        "message",
        EventKind::Message,
        "message",
        "session or fixture",
        "An incoming message on the admitted event stream.",
        "메시지를 받았을 때"
    ),
    event!(
        "text message",
        EventKind::Content(MessageType::Text),
        "message",
        "session or fixture",
        "Filter for the text wire type."
    ),
    event!(
        "image",
        EventKind::Image,
        "message",
        "session or fixture",
        "Filter for an image or photo group."
    ),
    event!(
        "video",
        EventKind::Content(MessageType::Video),
        "message",
        "session or fixture",
        "Filter for video."
    ),
    event!(
        "audio",
        EventKind::Content(MessageType::Audio),
        "message",
        "session or fixture",
        "Filter for audio."
    ),
    event!(
        "file",
        EventKind::Content(MessageType::File),
        "message",
        "session or fixture",
        "Filter for a generic file."
    ),
    event!(
        "emoticon",
        EventKind::Content(MessageType::Emoticon),
        "message",
        "session or fixture",
        "Filter for digital-item emoticons."
    ),
    event!(
        "sticker",
        EventKind::Sticker,
        "message",
        "session or fixture",
        "Filter for a sticker or emoticon subtype."
    ),
    event!(
        "reply",
        EventKind::Content(MessageType::Reply),
        "message",
        "session or fixture",
        "Filter for an incoming quote.",
        "quoted reply"
    ),
    event!(
        "message delete",
        EventKind::MessageDelete,
        "room and changed message ID",
        "source-backed, local peer tested",
        "A matching SYNCDLMSG deletion notice."
    ),
    event!(
        "message hide",
        EventKind::MessageHide,
        "room and changed message ID",
        "source-backed, local peer tested",
        "A SYNCREWR notice carrying a type 13 OpenChat hide marker."
    ),
    event!(
        "message edit",
        EventKind::MessageEdit,
        "room, message ID and revision",
        "source-backed, local peer tested",
        "SYNCMODMSG with a corroborated and consistent edited log."
    ),
    event!(
        "administrator message delete",
        EventKind::AdminDelete,
        "room and changed message ID",
        "source-backed, local peer tested",
        "A deletion marker explicitly carrying byHost=true.",
        "admin delete"
    ),
    event!(
        "member role change",
        EventKind::MemberRoleChange,
        "room, member ID and new role",
        "source-backed, local peer tested",
        "A SYNCMEMT role notice without inferred prior role or initiator."
    ),
    event!(
        "member join",
        EventKind::MemberJoin,
        "room-member",
        "explicit host or fixture",
        "Application-admitted membership addition.",
        "멤버가 입장했을 때"
    ),
    event!(
        "member leave",
        EventKind::MemberLeave,
        "room-member",
        "explicit host or fixture",
        "Application-admitted departure with unknown cause.",
        "멤버가 퇴장했을 때"
    ),
    event!(
        "member rejoin",
        EventKind::MemberRejoin,
        "room-member",
        "explicit host or fixture",
        "Membership addition classified as a rejoin by a scoped host observation."
    ),
    event!(
        "bot join",
        EventKind::BotJoin,
        "room-member",
        "explicit host or fixture",
        "Admission with addition evidence and verified own member profile.",
        "봇이 입장했을 때"
    ),
    event!(
        "bot ready",
        EventKind::BotReady,
        "room",
        "explicit host or fixture",
        "Deliberately admitted application readiness in a room."
    ),
    event!(
        "connection",
        EventKind::Connection,
        "none",
        "local lifecycle",
        "Connection transition from the host."
    ),
    event!(
        "connect",
        EventKind::Connect,
        "none",
        "local lifecycle",
        "First locally observed authenticated generation."
    ),
    event!(
        "disconnect",
        EventKind::Disconnect,
        "none",
        "local lifecycle",
        "Local session-loss observation."
    ),
    event!(
        "reconnect",
        EventKind::Reconnect,
        "none",
        "local lifecycle",
        "Later authenticated generation."
    ),
    event!(
        "synchronization",
        EventKind::Synchronization,
        "room",
        "local lifecycle",
        "Read-side checkpoint observation."
    ),
    event!(
        "history gap",
        EventKind::HistoryGap,
        "room",
        "local lifecycle",
        "Synchronization reports a remaining gap."
    ),
    event!(
        "lag",
        EventKind::Lagged,
        "none",
        "local lifecycle",
        "Bounded receiver lost buffered events."
    ),
    event!(
        "unknown",
        EventKind::Unknown,
        "none",
        "SDK source or fixture",
        "Raw unknown or malformed event."
    ),
    event!(
        "scheduled",
        EventKind::Scheduled,
        "room",
        "authorized host timer",
        "Event from the bounded monotonic scheduler."
    ),
];

pub(crate) fn event_kind(words: &[&str]) -> Option<EventKind> {
    EVENTS
        .iter()
        .find(|spec| {
            std::iter::Iterator::eq(spec.name.split_whitespace(), words.iter().copied())
                || spec.aliases.iter().any(|alias| {
                    std::iter::Iterator::eq(alias.split_whitespace(), words.iter().copied())
                })
        })
        .map(|spec| spec.kind)
}

macro_rules! grammar {
    ($category:ident, $name:literal, $group:literal, $signature:literal, $context:literal,
        $capability:literal, $description:literal, [$($alias:literal),*]) => {
        SyntaxInfo { name: $name, category: SyntaxCategory::$category, group: $group,
            signature: $signature, context: $context, capability: $capability,
            availability: "implemented", cost: 1, description: $description,
            aliases: vec![$($alias),*] }
    };
}

fn grammar_catalog() -> Vec<SyntaxInfo> {
    vec![
        grammar!(
            Effect,
            "reply",
            "messages",
            "reply <text>",
            "room",
            "send-text",
            "Send ordinary text to the current room.",
            ["<text>라고 답장"]
        ),
        grammar!(
            Effect,
            "quoted-reply",
            "messages",
            "reply to <message> with <text>",
            "room",
            "send-quote",
            "Build a quote with the original author, message and room.",
            []
        ),
        grammar!(
            Effect,
            "send",
            "messages",
            "send <text | mention | message-builder> to <room>",
            "room",
            "send-text or send-mention",
            "Send text or a structured message to the current authorized room.",
            []
        ),
        grammar!(
            Effect,
            "append",
            "messages",
            "append <text | mention> to <local>",
            "any",
            "none",
            "Append to a local text value or message builder.",
            []
        ),
        grammar!(
            Effect,
            "set",
            "variables",
            "set <variable> to <value>",
            "any",
            "local state",
            "Set a typed local or persistent value.",
            []
        ),
        grammar!(
            Effect,
            "add",
            "variables",
            "add <integer> to <counter>",
            "room for room-scoped keys",
            "local state",
            "Add to a named counter with checked arithmetic.",
            []
        ),
        grammar!(
            Effect,
            "warn",
            "moderation",
            "warn <room-member>",
            "message",
            "moderation.warn",
            "Increment a room-scoped local warning counter by one.",
            []
        ),
        grammar!(
            Effect,
            "add-warnings",
            "moderation",
            "add <integer> to warnings of <room-member>",
            "message",
            "moderation.warn",
            "Add a positive integer to a local warning counter.",
            []
        ),
        grammar!(
            Effect,
            "clear-warnings",
            "moderation",
            "clear warnings of <room-member>",
            "message",
            "moderation.warn",
            "Delete the scoped local warning counter.",
            []
        ),
        grammar!(
            Effect,
            "delete",
            "variables",
            "delete <persistent variable>",
            "any",
            "local state",
            "Delete a declared persistent value.",
            []
        ),
        grammar!(
            Effect,
            "hide-message",
            "moderation",
            "hide <message or message-reference>",
            "message",
            "moderation.hide",
            "Request native OpenChat hiding once.",
            []
        ),
        grammar!(
            Effect,
            "delete-message",
            "moderation",
            "delete <message or message-reference>",
            "message",
            "moderation.delete-own",
            "Request deletion of an authenticated account's own message.",
            []
        ),
        grammar!(
            Effect,
            "native-ban-list",
            "moderation",
            "read native ban list into <local>",
            "message",
            "moderation.banlist.read",
            "Read bounded native ban IDs scoped to the current room.",
            []
        ),
        grammar!(
            Effect,
            "unban",
            "moderation",
            "unban <exact integer member ID>",
            "message",
            "moderation.unban",
            "Find and remove one native ban-list entry for this room.",
            []
        ),
        grammar!(
            Effect,
            "wait",
            "time",
            "wait <duration | integer>",
            "handler",
            "none",
            "Suspend the current invocation for bounded elapsed time.",
            []
        ),
        grammar!(
            Effect,
            "log",
            "diagnostics",
            "log [info | warning | error] <constant text>",
            "handler",
            "none",
            "Emit a bounded static message with source coordinates.",
            []
        ),
        grammar!(
            Effect,
            "stop",
            "core",
            "stop",
            "handler",
            "none",
            "End the current invocation.",
            []
        ),
        grammar!(
            Effect,
            "call",
            "core",
            "call <name>(<arguments>)",
            "any",
            "none",
            "Call a compiled function and ignore its result.",
            []
        ),
        grammar!(
            Effect,
            "return",
            "core",
            "return [<value>]",
            "function",
            "none",
            "Return from the current function.",
            []
        ),
        grammar!(
            Effect,
            "break",
            "core",
            "break",
            "loop",
            "none",
            "Leave the innermost loop.",
            []
        ),
        grammar!(
            Effect,
            "continue",
            "core",
            "continue",
            "loop",
            "none",
            "Advance the innermost loop.",
            []
        ),
        grammar!(
            Section,
            "command",
            "commands",
            "command <name> [<args>]:",
            "file",
            "none",
            "Declare a command in the shared bot dispatcher.",
            []
        ),
        grammar!(
            Section,
            "trigger",
            "commands",
            "trigger:",
            "command",
            "none",
            "Declare the body of a command.",
            []
        ),
        grammar!(
            Section,
            "options",
            "core",
            "options:",
            "file",
            "none",
            "Define file prefixes and typed literal constants.",
            []
        ),
        grammar!(
            Section,
            "function",
            "core",
            "function <name>(<parameters>) [-> <type>]:",
            "file",
            "none",
            "Declare a statically typed function.",
            []
        ),
        grammar!(
            Section,
            "if",
            "core",
            "if <condition>: [else:]",
            "body",
            "none",
            "Run one branch of a typed condition.",
            []
        ),
        grammar!(
            Section,
            "repeat",
            "core",
            "repeat <integer> times:",
            "body",
            "none",
            "Repeat within one shared instruction budget.",
            []
        ),
        grammar!(
            Section,
            "loop",
            "collections",
            "loop <list | map>:",
            "body",
            "none",
            "Iterate over a bounded snapshot in list or sorted-key order.",
            []
        ),
        grammar!(
            Expression,
            "loop-value",
            "collections",
            "loop-value",
            "collection loop",
            "none",
            "Value of the innermost iteration.",
            []
        ),
        grammar!(
            Expression,
            "loop-index",
            "collections",
            "loop-index",
            "collection loop",
            "none",
            "One-based index of the innermost iteration.",
            []
        ),
        grammar!(
            Expression,
            "loop-key",
            "collections",
            "loop-key",
            "map loop",
            "none",
            "String key of the innermost map iteration.",
            []
        ),
        grammar!(
            Section,
            "while",
            "core",
            "while <condition>:",
            "body",
            "none",
            "Repeat while a typed condition remains true.",
            []
        ),
        grammar!(
            Expression,
            "regex",
            "strings",
            "regex <constant text> -> regular-expression",
            "any",
            "none",
            "Compile a bounded regular expression from static source.",
            []
        ),
        grammar!(
            Expression,
            "message",
            "messages",
            "message",
            "message",
            "event-source",
            "Read the legacy message text expression.",
            []
        ),
        grammar!(
            Expression,
            "sender-id",
            "identity",
            "sender-id",
            "message",
            "event-source",
            "Read the legacy exact integer account identifier.",
            []
        ),
        grammar!(
            Expression,
            "room-id",
            "rooms",
            "room-id",
            "room",
            "event-source",
            "Read the legacy exact integer room identifier.",
            []
        ),
        grammar!(
            Expression,
            "event-room",
            "rooms",
            "event-room",
            "room",
            "event-source",
            "Read the legacy exact integer room identifier.",
            []
        ),
        grammar!(
            Function,
            "state-or",
            "variables",
            "state-or(<typed state>, <fallback>)",
            "any",
            "local state",
            "Read persistent state with a typed fallback.",
            []
        ),
        grammar!(
            Function,
            "state-exists",
            "variables",
            "state-exists(<typed state>)",
            "any",
            "local state",
            "Check whether a persistent value exists.",
            []
        ),
        grammar!(
            Function,
            "text-list",
            "collections",
            "text… -> text-list",
            "any",
            "none",
            "Build a typed list of text.",
            []
        ),
        grammar!(
            Function,
            "integer-list",
            "collections",
            "integer… -> integer-list",
            "any",
            "none",
            "Build a typed list of exact integers.",
            []
        ),
        grammar!(
            Function,
            "boolean-list",
            "collections",
            "boolean… -> boolean-list",
            "any",
            "none",
            "Build a typed list of booleans.",
            []
        ),
        grammar!(
            Function,
            "text-map",
            "collections",
            "-> text-map",
            "any",
            "none",
            "Build a string-keyed map of text.",
            []
        ),
        grammar!(
            Function,
            "integer-map",
            "collections",
            "-> integer-map",
            "any",
            "none",
            "Build a string-keyed map of integers.",
            []
        ),
        grammar!(
            Function,
            "boolean-map",
            "collections",
            "-> boolean-map",
            "any",
            "none",
            "Build a string-keyed map of booleans.",
            []
        ),
        grammar!(
            Function,
            "item",
            "collections",
            "list, integer -> element",
            "any",
            "none",
            "Read a list element with a zero-based index.",
            []
        ),
        grammar!(
            Function,
            "contains",
            "collections",
            "list, element -> boolean",
            "any",
            "none",
            "Check for a matching list value.",
            []
        ),
        grammar!(
            Function,
            "append",
            "collections",
            "list, element -> list",
            "any",
            "none",
            "Copy a list with one value appended.",
            []
        ),
        grammar!(
            Function,
            "remove",
            "collections",
            "list, integer -> list",
            "any",
            "none",
            "Copy a list with the indexed element removed.",
            []
        ),
        grammar!(
            Function,
            "get",
            "collections",
            "map, text -> element",
            "any",
            "none",
            "Read a map entry by key.",
            []
        ),
        grammar!(
            Function,
            "has-key",
            "collections",
            "map, text -> boolean",
            "any",
            "none",
            "Check for a key in a map.",
            []
        ),
        grammar!(
            Function,
            "put",
            "collections",
            "map, text, element -> map",
            "any",
            "none",
            "Copy a map with one entry set.",
            []
        ),
        grammar!(
            Function,
            "remove-key",
            "collections",
            "map, text -> map",
            "any",
            "none",
            "Copy a map with one entry removed.",
            []
        ),
        grammar!(
            Function,
            "key-at",
            "collections",
            "map, integer -> text",
            "any",
            "none",
            "Read the key by zero-based sorted index.",
            []
        ),
        grammar!(
            Function,
            "value-at",
            "collections",
            "map, integer -> element",
            "any",
            "none",
            "Read the value by zero-based sorted key index.",
            []
        ),
    ]
}

/// One row per canonical form. Equivalent aliases appear on that row.
pub fn syntax_catalog() -> Vec<SyntaxInfo> {
    let mut catalog: Vec<_> = EVENTS
        .iter()
        .map(|spec| SyntaxInfo {
            name: spec.name,
            category: SyntaxCategory::Event,
            group: "events",
            signature: "on <event>:",
            context: spec.context,
            capability: "event-source",
            availability: spec.availability,
            cost: 0,
            description: spec.description,
            aliases: spec.aliases.to_vec(),
        })
        .collect();
    catalog.extend(LIBRARY.iter().map(|spec| SyntaxInfo {
        name: spec.name,
        category: spec.category,
        group: spec.group,
        signature: spec.signature,
        context: spec.scope.name(),
        capability: "local or admitted event",
        availability: "implemented",
        cost: spec.cost,
        description: spec.description,
        aliases: spec.aliases.to_vec(),
    }));
    catalog.extend(DomainType::ALL.iter().map(|ty| SyntaxInfo {
        name: ty.name(),
        category: SyntaxCategory::Type,
        group: "domain",
        signature: ty.name(),
        context: "typed values",
        capability: "none",
        availability: "ephemeral",
        cost: 0,
        description: "Typed value without implicit identity conversion.",
        aliases: Vec::new(),
    }));
    catalog.push(SyntaxInfo {
        name: "optional",
        category: SyntaxCategory::Type,
        group: "domain",
        signature: "optional T",
        context: "typed values",
        capability: "none",
        availability: "ephemeral",
        cost: 0,
        description: "Present or unavailable value with a known inner type.",
        aliases: Vec::new(),
    });
    catalog.extend(grammar_catalog());
    catalog
}
