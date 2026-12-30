//! Wire types and parsers for the messenger's JSON payloads.
//!
//! Field names follow the web client's wire format (research: yandex-messenger-mcp
//! `docs/protocol-research.md` §9, §11, §14 and its live captures). Parsers are tolerant: an
//! unknown message type becomes [`WireBody::Other`], never an error, so the timeline can show a
//! placeholder. Only a missing address (timestamp, chat id) rejects a message.

use std::num::NonZeroU32;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::Value as Json;

use crate::error::ProtoError;
use crate::presence::{WirePresence, presence_push};
use crate::rights::Rights;
use crate::write::{Availability, CustomStatus, Notifications};

/// Server timestamp in microseconds (16 digits, fits `i64` and JSON numbers exactly).
pub type Micros = i64;

/// Namespaces the web client hides from the chat list: `hidden_namespaces` `[5, 15]` and
/// `chat_list_excluded_namespaces` `[95]` from the `telemost.yandex.ru` `globalParams`.
pub const DEFAULT_EXCLUDED_NAMESPACES: [u32; 3] = [5, 15, 95];

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WireError {
    #[error("payload has no {0}")]
    Missing(&'static str),
    #[error("{0}")]
    Invalid(String),
}

impl From<WireError> for ProtoError {
    fn from(e: WireError) -> Self {
        Self::Protocol(e.to_string())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WireChatKind {
    Private,
    Group,
    Channel,
}

/// A user from `get_users_data`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WireUser {
    pub guid: String,
    pub display_name: Option<String>,
    pub avatar_id: Option<String>,
    pub uid: Option<String>,
}

/// The lines of one person's card from a `get_users_data` record. Every text is trimmed and a
/// blank one is absent; nothing else of the record is kept (`gender`, `is_connect`, `phone_id`,
/// ... are never read). Memory only: no value of it is logged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WireUserCard {
    pub guid: String,
    /// `display_name`, else `public_name`.
    pub display_name: Option<String>,
    pub avatar_id: Option<String>,
    /// `position` of the employment (`employee_info`, else `employees_info[0]`).
    pub position: Option<String>,
    /// `department.name` of that employment.
    pub department: Option<String>,
    pub email: Option<String>,
    /// The top-level `nickname`.
    pub nickname: Option<String>,
    /// `account_deleted: true`; the other lines are still decoded.
    pub deleted: bool,
}

/// Role of a chat member as `get_chat_members` names it (`admin` and `member` observed).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WireMemberRole {
    Admin,
    /// Also the role of a user that carries none.
    Member,
    /// A role this client does not know, as the server spelled it.
    Other(String),
}

/// A user of `get_chat_members`; the reply carries the display name, so no `get_users_data`
/// round trip is needed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WireMember {
    pub guid: String,
    pub display_name: Option<String>,
    pub avatar_id: Option<String>,
    pub role: WireMemberRole,
    /// `account_deleted: true`.
    pub deleted: bool,
}

/// One page of `get_chat_members`. The reply's `groups` and `departments` are not modelled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WireMembers {
    pub users: Vec<WireMember>,
    /// Users without a guid, dropped from `users`.
    pub skipped: usize,
}

/// One entry of `list_reactions`: who reacted, with what, and when. The identity comes from the
/// entry's own `UserInfo`, so a name usually needs no second request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WireReactorEntry {
    pub guid: String,
    pub display_name: Option<String>,
    pub avatar_id: Option<String>,
    pub code: i64,
    /// When the user reacted; `None` when the entry carries no timestamp.
    pub timestamp: Option<Micros>,
}

/// One page of `list_reactions`, in server order. The reply carries no total and no paging
/// marker; `raw` and `oldest` describe the page as the server sent it, so the caller's cursor and
/// end-of-list test do not depend on which entries could be shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WireReactors {
    pub entries: Vec<WireReactorEntry>,
    /// Entries without a `Type` or without `UserInfo.Guid`, dropped from `entries`.
    pub skipped: usize,
    /// Entries on the wire page before any was dropped: `entries.len() + skipped`.
    pub raw: usize,
    /// Smallest `Timestamp` over all raw entries, malformed ones included.
    pub oldest: Option<Micros>,
}

/// What `whoami` says about the signed-in account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WireProfile {
    pub guid: Option<String>,
    pub name: Option<String>,
    pub avatar_id: Option<String>,
    /// `UserStatusInfo.UserStatus.CustomStatus.Text`; `None` while the status is unset (`{}`).
    pub status_text: Option<String>,
}

/// Author of a message (`ServerMessageInfo.From`, else `CustomFrom`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WireSender {
    pub guid: Option<String>,
    pub display_name: Option<String>,
    pub avatar_id: Option<String>,
}

/// `FileInfo`: `Id2` is `<bucket>/<uuid>` and is the only handle for downloading.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WireFile {
    pub id: String,
    pub name: Option<String>,
    pub size: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WireImage {
    pub file: WireFile,
    pub width: u32,
    pub height: u32,
    pub animated: bool,
}

/// A `MiscFile` that carries `PreviewHint.VideoPreview`. Only the hint makes a video here: a
/// `MiscFile` without it stays [`WireBody::File`] (the adapter recognises a video by the
/// extension of its name, hint or not). A key missing from the hint is 0; `BlurHash` is ignored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WireVideo {
    pub file: WireFile,
    pub width: u32,
    pub height: u32,
    /// `DurationMs`, the container's duration in milliseconds.
    pub duration_ms: u64,
}

/// History events only. Meeting identifiers are not needed to display a call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WireCall {
    Personal {
        reason: Option<i64>,
        duration_secs: Option<u64>,
        video: bool,
    },
    GroupStarted,
    GroupEnded,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WireBody {
    Text(String),
    Image(WireImage),
    File(WireFile),
    /// A `MiscFile` with a `PreviewHint.VideoPreview` object.
    Video(WireVideo),
    /// `Duration` is the raw wire integer (milliseconds per the live data, R3); `waveform` is
    /// the base64 `Waveform` string unpacked to one level per element, 0 (silence) to 15, two
    /// levels per byte with the high nibble first (R3), and `None` when it is absent or not
    /// base64 (never an error).
    Voice {
        file: WireFile,
        duration: Option<u64>,
        waveform: Option<Vec<u8>>,
    },
    Gallery {
        items: Vec<WireImage>,
        text: Option<String>,
    },
    Sticker {
        id: String,
        set_id: Option<String>,
    },
    Poll {
        title: String,
    },
    Call(WireCall),
    /// Chat event; `kind` is the variant key (`ChatCreatedInfo`, `ParticipantsChangedDiffV2`, ...).
    System {
        kind: String,
        text: Option<String>,
    },
    Deleted,
    /// No content of its own, e.g. a forward without a comment.
    Empty,
    /// A content type this client does not know; holds the server's key.
    Other(String),
}

/// Original of a forward or reply (`ForwardedMessages[]`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WireForwarded {
    pub chat: Option<String>,
    pub timestamp: Option<Micros>,
    pub from: Option<WireSender>,
    pub body: WireBody,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WireRef {
    pub chat: Option<String>,
    pub timestamp: Option<Micros>,
}

/// The wire models a reply as a forward with a quote, so the two are told apart by heuristic:
/// a quote style means reply; originals without own content mean forward; originals next to own
/// content mean reply. A forward with a comment is therefore shown as a reply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Relation {
    None,
    Reply {
        quote: Option<String>,
        reference: Option<WireRef>,
        original: Option<WireForwarded>,
    },
    Forward {
        originals: Vec<WireForwarded>,
    },
}

/// One entry of `Reactions`: how many users chose the type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WireReactionCount {
    pub code: i64,
    pub count: u32,
}

/// One entry of `RecentUserReactions`: a user who reacted lately (the server truncates the list).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WireReactor {
    /// `UserInfo.Guid`.
    pub user: Option<String>,
    pub code: i64,
    pub timestamp: Option<Micros>,
}

/// Reaction state of a message, read from the siblings of `ClientMessage` on a `ServerMessage`
/// (`Reactions`, `ReactionsVersion`, `RecentUserReactions`). Entries without `Type` and counts
/// of 0 are dropped; server order is kept. A missing `Reactions` key means no reactions.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WireReactions {
    pub counts: Vec<WireReactionCount>,
    pub version: Option<i64>,
    pub recent: Vec<WireReactor>,
}

/// `Reaction.Action`: 1 removes, 2 replaces (also the first reaction); anything else is kept as is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReactionAction {
    Remove,
    Replace,
    Other(i64),
}

#[derive(Debug, Clone, PartialEq)]
pub struct WireMessage {
    pub chat: String,
    pub timestamp: Micros,
    pub seq_no: Option<i64>,
    /// Grows on every edit or deletion of the same message.
    pub version: Option<i64>,
    /// `Plain.PayloadId`: the id the sending client chose; the echo of an own send carries it.
    pub payload_id: Option<String>,
    pub from: Option<WireSender>,
    pub body: WireBody,
    pub edited: bool,
    /// `Plain`/`Ephemeral.IsImportant` is `true`. Missing, `false`, non-bool, a deleted message
    /// and a non-`Plain` kind all give `false`.
    pub important: bool,
    pub relation: Relation,
    /// `Some` when any of `Reactions`, `ReactionsVersion`, `RecentUserReactions` is present.
    pub reactions: Option<WireReactions>,
    /// `ServerMessageInfo.ThreadState`: the thread that hangs from this message.
    pub thread_state: Option<WireThreadState>,
    /// The `ServerMessage` object as received, for the cache's raw column.
    pub raw: Json,
}

#[derive(Debug, Clone, PartialEq)]
pub struct WireChat {
    pub id: String,
    pub kind: WireChatKind,
    pub title: Option<String>,
    pub avatar_id: Option<String>,
    /// Interlocutor of a private chat.
    pub partner_guid: Option<String>,
    /// `LastTsMcs`: ordering key of the chat list.
    pub last_activity: Option<Micros>,
    /// `LastSeqNo - LastSeenByMeSeqNo`, clamped at zero.
    pub unread: u32,
    pub muted: bool,
    /// The pinned message's timestamp: `PinnedMessageInfo.PinnedMessageTs`, else the first
    /// positive entry of `ChatInfo.PinnedMessageTimestamps`. Zero and negative values are no pin.
    pub pinned: Option<Micros>,
    /// `PinnedMessageInfo.LastActionTsMcs` when positive, also when `pinned` is `None` (an
    /// unpin snapshot keeps its action time).
    pub pin_action_ts: Option<Micros>,
    /// `MyRole.Rights`: what the account may do in the chat, `None` when absent (the server has
    /// not told: nothing may be offered on it).
    pub rights: Option<Rights>,
    /// `ChatInfo.Version`: the version a change of the chat must name. Never `MyRole.Version`
    /// (the relation's own, another number on channels) nor a private chat's
    /// `PrivateChatInfo.Version`, so a private chat has `None`.
    pub version: Option<i64>,
    /// `ChatInfo.Description`, `None` when absent, empty or no string (`raw` tells which).
    pub description: Option<String>,
    /// `MeetingInfo.MeetingId`, the address of the chat's meeting, only while the meeting runs.
    pub meeting: Option<String>,
    pub last_message: Option<WireMessage>,
    /// The chat entry without its `Messages`.
    pub raw: Json,
}

/// One history page, oldest first.
#[derive(Debug, Clone, PartialEq)]
pub struct WireHistory {
    pub chat: String,
    pub messages: Vec<WireMessage>,
    /// The server returned fewer rows than requested: nothing older exists.
    pub reached_start: bool,
    /// Rows without a usable address (timestamp), dropped from `messages`.
    pub skipped: usize,
}

/// The size of every thread-list answer seen until the live check (`research-live.md` R5, R5b:
/// 300 whatever the request was). An answer of this many entries or more is not known to be the
/// whole list and prunes nothing (design D4). It is no hard cap: the same account later answered
/// 302 entries (`research-live.md` App check A). Unknown completeness stays incomplete.
pub const THREAD_LIST_LIMIT: usize = 300;

/// `ServerMessageInfo.ThreadState` of a thread's parent message. The observed object has these
/// two keys and no others (`research-live.md` R5 (a)); an omitted one is 0, the way the server
/// omits a zero elsewhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WireThreadState {
    /// `LastSeqNo`: the thread's last sequence number, its number of replies.
    pub last_seq_no: i64,
    /// `LastTsMcs`: the time of the thread's newest reply.
    pub last_ts_mcs: Micros,
}

/// One entry of the thread list (`history` with `Threads: true`), or of a parent lookup.
/// `HistoryStartTsMcs` and `MentionTsMcs` are on no observed entry and are not read.
#[derive(Debug, Clone, PartialEq)]
pub struct WireThread {
    /// `ChatId`: the thread's own id (a thread is a chat). The pattern of the id is not known
    /// here; the chat core's `parse_thread_id` refuses what is not one.
    pub id: String,
    /// `LastTsMcs`: the time of the thread's newest message.
    pub last_ts: Micros,
    /// `LastSeqNo`: the thread's own last sequence number.
    pub last_seq: i64,
    /// `LastSeenByMeSeqNo`, 0 when absent: the account's read position in the thread.
    pub last_seen_seq: i64,
    /// `Muted`; absent reads as `false`, the rule `parse_chat` applies (not live evidence).
    pub muted: bool,
    /// `MyRole.Rights`: what the account may do in the thread, `None` when absent.
    pub rights: Option<Rights>,
    /// `ThreadParentMessage` through the message parser, when it is on the entry and parses.
    /// It names its own chat (`Plain.ChatId`, the parent chat), never the thread's id: a parent
    /// that names none is `None`.
    pub parent: Option<WireMessage>,
    /// The parent's `ServerMessageInfo.ThreadState`, read from the parent object whether or not
    /// the message itself parses.
    pub parent_state: Option<WireThreadState>,
}

/// Decoded server push.
#[derive(Debug, Clone, PartialEq)]
pub enum PushEvent {
    /// New message or an edit (same chat and timestamp, higher version).
    MessageUpserted(WireMessage),
    MessageDeleted {
        chat: String,
        timestamp: Micros,
    },
    /// Something that changes the chat row or its history without carrying a message:
    /// read state moved on another device, history cleared, state sync, chat approval.
    ChatChanged {
        chat: String,
    },
    /// The chat's message pin changed (`Pin` push): `pinned` is the pinned message's timestamp,
    /// `None` when nothing is pinned now; `at` is the action time, `ServerMessageInfo.
    /// LastEditTimestamp` (else `Version`), which equals the next chat entry's `pin_action_ts`
    /// and orders this push against it. It is present on an unpin too.
    PinChanged {
        chat: String,
        pinned: Option<Micros>,
        at: Option<Micros>,
    },
    /// Someone is typing: `user` is the typist's guid. `timeout_secs` is the lifetime of the
    /// indicator when the push states one.
    Typing {
        chat: String,
        user: String,
        name: Option<String>,
        timeout_secs: Option<u32>,
    },
    /// A reaction was added, replaced or removed on a message. `actor` is who did it
    /// (`ServerMessageInfo.From.Guid`); `action` and `code` come from the `Reaction` body;
    /// `reactions` is the message's state after the change.
    Reaction {
        chat: String,
        timestamp: Micros,
        actor: Option<String>,
        action: Option<ReactionAction>,
        code: Option<i64>,
        reactions: WireReactions,
    },
    /// The sender changed status. An empty `UserStatus` means a reset.
    UserStatus {
        guid: String,
        at: Option<Micros>,
        status: WireOwnStatus,
    },
    /// A heartbeat with an identified sender and an absolute online window.
    Presence {
        user: String,
        presence: WirePresence,
    },
    /// Events this client does not act on, including incomplete pushes.
    Ignored {
        kind: String,
    },
}

fn present<'a>(value: &'a Json, key: &str) -> Option<&'a Json> {
    value.get(key).filter(|v| !v.is_null())
}

fn string(value: &Json, key: &str) -> Option<String> {
    present(value, key)?
        .as_str()
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

/// A timestamp that is positive: zero and negative values read as "none".
fn positive_micros(value: &Json) -> Option<Micros> {
    micros(value).filter(|&t| t > 0)
}

/// Accepts a JSON integer, an integral float and a digit string.
fn micros(value: &Json) -> Option<i64> {
    match value {
        Json::Number(n) => n.as_i64().or_else(|| {
            n.as_f64()
                .filter(|f| f.fract() == 0.0 && f.abs() < 9.0e15)
                .map(|f| f as i64)
        }),
        Json::String(s) => s.parse().ok(),
        _ => None,
    }
}

pub(crate) fn int_field(value: &Json, key: &str) -> Option<i64> {
    micros(present(value, key)?)
}

fn id_string(value: &Json, key: &str) -> Option<String> {
    match present(value, key)? {
        Json::String(s) if !s.is_empty() => Some(s.clone()),
        Json::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// Standard-alphabet base64 with canonical padding and zero trailing bits (what the server
/// sends, R3) to bytes; anything else and an empty result are `None`.
fn decode_base64(text: &str) -> Option<Vec<u8>> {
    STANDARD.decode(text).ok().filter(|bytes| !bytes.is_empty())
}

/// A packed waveform (two 4-bit levels per byte, high nibble first) as one level per element.
fn unpack_levels(bytes: &[u8]) -> Vec<u8> {
    bytes.iter().flat_map(|b| [b >> 4, b & 15]).collect()
}

/// `UserInfo` has `DisplayName` and `PublicName`; the former is what the web client shows.
fn display_name(value: &Json) -> Option<String> {
    string(value, "DisplayName").or_else(|| string(value, "PublicName"))
}

/// Chat namespace: the leading numeric segment of `0/0/<guid>`; private chat ids
/// (`<guid>_<guid>`) have none.
pub fn namespace_of(chat_id: &str) -> Option<u32> {
    let (head, _) = chat_id.split_once('/')?;
    head.parse().ok()
}

/// Whether `id` is in a thread's namespace, `1PP` (`100/0/<uuid>_<micros>`): a thread is listed
/// like a chat, but no request that changes a chat takes one. A malformed thread id counts too.
pub fn is_thread_id(id: &str) -> bool {
    namespace_of(id).is_some_and(|namespace| (100..200).contains(&namespace))
}

/// Application-layer status of a reply (`ResponseStatus`): absent or 0 is success.
///
/// A refusal carries its reason as `Details` (older replies) or as `ErrorInfo.Message` (what the
/// server answers for `list_reactions`, observed live 2026-11-27); either one ends the error text
/// as `status 4 ENTITY_NOT_FOUND: <reason>`, which [`refusal_reason`] reads back. The reason is
/// the user's to see only where a caller maps it on purpose (the reactor list); every other
/// consumer drops it with [`without_refusal_reason`] before it is shown or logged. An overload
/// keeps only `Details`, as before.
pub fn check_status(body: &Json) -> Result<(), ProtoError> {
    let Some(status) = body
        .get("Status")
        .and_then(Json::as_i64)
        .filter(|s| *s != 0)
    else {
        return Ok(());
    };
    if status == 6 {
        return Err(ProtoError::SessionExpired);
    }
    let name = match status {
        1 => "INTERNAL_ERROR",
        2 => "ACCESS_DENIED",
        3 => "MISCONFIGURATION",
        4 => "ENTITY_NOT_FOUND",
        5 => "OVERLOAD",
        _ => "unknown",
    };
    let details = |reason: Option<String>| reason.map(|d| format!(": {d}")).unwrap_or_default();
    if status == 5 {
        // OVERLOAD clears by itself.
        return Err(ProtoError::Network(format!(
            "server overloaded{}",
            details(string(body, "Details"))
        )));
    }
    let reason = string(body, "Details").or_else(|| {
        let message = present(body, "ErrorInfo").and_then(|i| string(i, "Message"))?;
        Some(message.trim().to_owned()).filter(|m| !m.is_empty())
    });
    // Everything else is a request the server will keep refusing.
    Err(ProtoError::Protocol(format!(
        "status {status} {name}{}",
        details(reason)
    )))
}

/// The server's reason in the text of a refused status (`status 4 ENTITY_NOT_FOUND: <reason>`),
/// `None` for any other text and for a refusal that came without a reason.
pub fn refusal_reason(text: &str) -> Option<&str> {
    let rest = text.strip_prefix("status ")?;
    let (status, rest) = rest.split_once(' ')?;
    status.parse::<i64>().ok()?;
    let (_name, reason) = rest.split_once(": ")?;
    Some(reason).filter(|r| !r.is_empty())
}

/// A refused status's text without the server's reason (`status 4 ENTITY_NOT_FOUND`), for logs;
/// any other text is returned unchanged.
pub fn without_refusal_reason(text: &str) -> &str {
    match refusal_reason(text) {
        Some(reason) => &text[..text.len() - reason.len() - ": ".len()],
        None => text,
    }
}

fn sender(info: &Json) -> Option<WireSender> {
    let from = present(info, "From").filter(|f| f.is_object());
    if let Some(from) = from {
        let guid = string(from, "Guid");
        if guid.is_some() {
            return Some(WireSender {
                guid,
                display_name: display_name(from),
                avatar_id: string(from, "AvatarId"),
            });
        }
    }
    let custom = present(info, "CustomFrom").filter(|f| f.is_object())?;
    Some(WireSender {
        guid: None,
        display_name: display_name(custom),
        avatar_id: string(custom, "AvatarId"),
    })
}

fn file_info(holder: &Json) -> Option<WireFile> {
    let info = present(holder, "FileInfo")?;
    Some(WireFile {
        id: string(info, "Id2")?,
        name: string(info, "Name"),
        size: info.get("Size").and_then(Json::as_u64),
    })
}

fn image(holder: &Json) -> Option<WireImage> {
    let dimension = |key| {
        int_field(holder, key)
            .and_then(|v| u32::try_from(v).ok())
            .unwrap_or(0)
    };
    Some(WireImage {
        file: file_info(holder)?,
        width: dimension("Width"),
        height: dimension("Height"),
        animated: holder
            .get("Animated")
            .and_then(Json::as_bool)
            .unwrap_or(false),
    })
}

/// `PreviewHint.VideoPreview` of a `MiscFile`, when it is an object.
fn video_preview(holder: &Json) -> Option<&Json> {
    present(present(holder, "PreviewHint")?, "VideoPreview").filter(|p| p.is_object())
}

/// The hint's numbers are JSON integers on the wire (R1); a string, a float or a negative number
/// is a missing key (0), unlike `image`, whose existing reader is lenient.
fn video(file: WireFile, preview: &Json) -> WireVideo {
    let number = |key: &str| preview.get(key).and_then(Json::as_u64).unwrap_or(0);
    let dimension = |key: &str| u32::try_from(number(key)).unwrap_or(0);
    WireVideo {
        file,
        width: dimension("Width"),
        height: dimension("Height"),
        duration_ms: number("DurationMs"),
    }
}

/// Keys of a `Plain` body that are not content: anything else is an unknown content type.
const PLAIN_META_KEYS: [&str; 14] = [
    "ChatId",
    "PayloadId",
    "Timestamp",
    "MentionedUserIds",
    "ForwardedMessageRefs",
    "ForwardedMessageStyles",
    "UrlPreviewDisabled",
    "IsImportant",
    "CustomPayload",
    "SuggestButtonsHolder",
    "LogData",
    "NotificationBehaviour",
    "IsSilent",
    "PersistentInlineButtons",
];

/// Content of a `Plain`/`Ephemeral`/forwarded-`Payload` body.
fn plain_body(plain: &Json) -> WireBody {
    if let Some(text) = present(plain, "Text") {
        return WireBody::Text(
            text.get("MessageText")
                .and_then(Json::as_str)
                .unwrap_or_default()
                .to_owned(),
        );
    }
    if let Some(sticker) = present(plain, "Sticker") {
        return match string(sticker, "Id") {
            Some(id) => WireBody::Sticker {
                id,
                set_id: string(sticker, "SetId"),
            },
            None => WireBody::Other("Sticker".into()),
        };
    }
    if let Some(holder) = present(plain, "Image") {
        return image(holder).map_or_else(|| WireBody::Other("Image".into()), WireBody::Image);
    }
    if let Some(holder) = present(plain, "MiscFile") {
        return file_info(holder).map_or_else(
            || WireBody::Other("MiscFile".into()),
            |file| match video_preview(holder) {
                Some(preview) => WireBody::Video(video(file, preview)),
                None => WireBody::File(file),
            },
        );
    }
    if present(plain, "Card").is_some() {
        return WireBody::Other("Card".into());
    }
    if let Some(gallery) = present(plain, "Gallery") {
        let items = gallery
            .get("Items")
            .and_then(Json::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| image(present(item, "Image")?))
                    .collect()
            })
            .unwrap_or_default();
        return WireBody::Gallery {
            items,
            text: string(gallery, "Text"),
        };
    }
    if let Some(voice) = present(plain, "Voice") {
        return match file_info(voice) {
            Some(file) => WireBody::Voice {
                file,
                duration: voice.get("Duration").and_then(Json::as_u64),
                waveform: voice
                    .get("Waveform")
                    .and_then(Json::as_str)
                    .and_then(decode_base64)
                    .map(|bytes| unpack_levels(&bytes)),
            },
            None => WireBody::Other("Voice".into()),
        };
    }
    if let Some(poll) = present(plain, "Poll") {
        return WireBody::Poll {
            title: string(poll, "Title").unwrap_or_default(),
        };
    }
    plain
        .as_object()
        .and_then(|o| o.keys().find(|k| !PLAIN_META_KEYS.contains(&k.as_str())))
        .map_or(WireBody::Empty, |key| WireBody::Other(key.clone()))
}

// A sibling such as IncrementUnreadCounter can precede the body key.
fn call_body(system: &Json) -> Option<WireCall> {
    if let Some(call) = system.get("PersonalMeetingEndedMessage") {
        return Some(WireCall::Personal {
            reason: call.get("Reason").and_then(Json::as_i64),
            duration_secs: call.get("DurationSeconds").and_then(Json::as_u64),
            video: call.get("CallType").is_none_or(|v| v.as_f64() == Some(0.0)),
        });
    }
    if system.get("MeetingStartedMessage").is_some() {
        return Some(WireCall::GroupStarted);
    }
    system
        .get("MeetingEndedMessage")
        .map(|_| WireCall::GroupEnded)
}

fn system_body(system: &Json) -> WireBody {
    let kind = system
        .as_object()
        .and_then(|o| o.keys().find(|k| *k != "ChatId" && *k != "PayloadId"))
        .cloned()
        .unwrap_or_else(|| "SystemMessage".into());
    let text = system
        .get("GenericMessage")
        .and_then(|g| string(g, "MessageText"));
    WireBody::System { kind, text }
}

fn forwarded(items: &Json) -> Vec<WireForwarded> {
    let Some(items) = items.as_array() else {
        return Vec::new();
    };
    items
        .iter()
        .map(|item| {
            let payload = present(item, "Payload");
            let info = present(item, "ServerMessageInfo");
            WireForwarded {
                chat: payload.and_then(|p| string(p, "ChatId")),
                timestamp: info.and_then(|i| int_field(i, "Timestamp")),
                from: info.and_then(sender),
                body: payload.map_or(WireBody::Empty, plain_body),
            }
        })
        .collect()
}

fn relation(
    plain: Option<&Json>,
    originals: Vec<WireForwarded>,
    has_own_content: bool,
) -> Relation {
    let quote = plain
        .and_then(|p| p.get("ForwardedMessageStyles")?.as_array())
        .and_then(|styles| styles.iter().find_map(|s| string(s, "Quote")));
    let reference = plain
        .and_then(|p| p.get("ForwardedMessageRefs")?.as_array())
        .and_then(|refs| refs.first())
        .map(|r| WireRef {
            chat: string(r, "ChatId"),
            timestamp: int_field(r, "Timestamp").filter(|t| *t != 0),
        });

    let is_reply =
        quote.is_some() || ((!originals.is_empty() || reference.is_some()) && has_own_content);
    if is_reply {
        return Relation::Reply {
            quote,
            reference,
            original: originals.into_iter().next(),
        };
    }
    if !originals.is_empty() || reference.is_some() {
        return Relation::Forward { originals };
    }
    Relation::None
}

/// Reaction siblings of `ClientMessage`; `None` when none of the three keys is present.
fn reactions(raw: &Json) -> Option<WireReactions> {
    let counts = present(raw, "Reactions");
    let recent = present(raw, "RecentUserReactions");
    let version = int_field(raw, "ReactionsVersion");
    if counts.is_none() && recent.is_none() && version.is_none() {
        return None;
    }
    fn items(value: Option<&Json>) -> &[Json] {
        value.and_then(Json::as_array).map_or(&[], Vec::as_slice)
    }
    Some(WireReactions {
        counts: items(counts)
            .iter()
            .filter_map(|entry| {
                let code = int_field(entry, "Type")?;
                let count = u32::try_from(int_field(entry, "Count")?)
                    .ok()
                    .filter(|&c| c > 0)?;
                Some(WireReactionCount { code, count })
            })
            .collect(),
        version,
        recent: items(recent)
            .iter()
            .filter_map(|entry| {
                let code = int_field(entry, "Type")?;
                let user = present(entry, "UserInfo").and_then(|u| string(u, "Guid"));
                Some(WireReactor {
                    user,
                    code,
                    timestamp: int_field(entry, "Timestamp"),
                })
            })
            .collect(),
    })
}

/// Parses a `ServerMessage`: `{ClientMessage, ServerMessageInfo, ForwardedMessages?, ...}`.
/// History rows (`Messages[].ServerMessage`) and push bodies share this shape.
pub fn parse_server_message(raw: &Json, chat_hint: Option<&str>) -> Result<WireMessage, WireError> {
    let info = present(raw, "ServerMessageInfo").ok_or(WireError::Missing("ServerMessageInfo"))?;
    let timestamp = int_field(info, "Timestamp").ok_or(WireError::Missing("Timestamp"))?;
    let client = present(raw, "ClientMessage");
    let plain = client.and_then(|c| present(c, "Plain").or_else(|| present(c, "Ephemeral")));
    let system = client.and_then(|c| present(c, "SystemMessage"));

    let chat = plain
        .and_then(|p| string(p, "ChatId"))
        .or_else(|| system.and_then(|s| string(s, "ChatId")))
        .or_else(|| chat_hint.map(str::to_owned))
        .ok_or(WireError::Missing("ChatId"))?;

    let deleted = info.get("Deleted").and_then(Json::as_bool).unwrap_or(false);
    let edited = int_field(info, "LastEditTimestamp").is_some_and(|t| t > 0);
    let originals = raw
        .get("ForwardedMessages")
        .map(forwarded)
        .unwrap_or_default();

    let (body, relation) = if deleted {
        (WireBody::Deleted, Relation::None)
    } else if let Some(plain) = plain {
        let body = plain_body(plain);
        let own = !matches!(body, WireBody::Empty);
        (body, relation(Some(plain), originals, own))
    } else if let Some(system) = system {
        let body = call_body(system).map_or_else(|| system_body(system), WireBody::Call);
        (body, Relation::None)
    } else {
        let kind = client
            .and_then(|c| c.as_object()?.keys().next().cloned())
            .unwrap_or_else(|| "ClientMessage".into());
        (WireBody::Other(kind), Relation::None)
    };

    Ok(WireMessage {
        chat,
        timestamp,
        seq_no: int_field(info, "SeqNo"),
        version: int_field(info, "Version"),
        payload_id: plain.and_then(|p| string(p, "PayloadId")),
        from: sender(info),
        body,
        edited,
        important: !deleted
            && plain.is_some_and(|p| p.get("IsImportant").and_then(Json::as_bool) == Some(true)),
        relation,
        reactions: reactions(raw),
        thread_state: thread_state(raw),
        raw: raw.clone(),
    })
}

/// `MyRole.Rights` of a chat or thread list entry.
fn my_rights(entry: &Json) -> Option<Rights> {
    int_field(present(entry, "MyRole")?, "Rights").map(Rights::from_mask)
}

fn parse_chat(entry: &Json) -> Option<WireChat> {
    let id = string(entry, "ChatId")?;
    // Per-chat failure (`Status` != 0): the row has no usable metadata.
    if entry
        .get("Status")
        .and_then(Json::as_i64)
        .is_some_and(|s| s != 0)
    {
        return None;
    }
    let private = present(entry, "PrivateChatInfo").is_some();
    let kind = if private {
        WireChatKind::Private
    } else if namespace_of(&id) == Some(1) {
        WireChatKind::Channel
    } else {
        WireChatKind::Group
    };
    let partner = present(entry, "PartnerInfo");
    let info = present(entry, "ChatInfo");
    let title = partner
        .and_then(display_name)
        .or_else(|| info.and_then(|i| string(i, "Name")));
    let avatar_id = partner
        .and_then(|p| string(p, "AvatarId"))
        .or_else(|| info.and_then(|i| string(i, "AvatarId")));

    let last_seq = int_field(entry, "LastSeqNo").unwrap_or(0);
    let seen = int_field(entry, "LastSeenByMeSeqNo").unwrap_or(0);
    let last_message = entry
        .get("Messages")
        .and_then(Json::as_array)
        .and_then(|rows| {
            rows.iter()
                .filter_map(|r| present(r, "ServerMessage"))
                .next_back()
        })
        .and_then(|m| parse_server_message(m, Some(&id)).ok());

    let mut raw = entry.clone();
    if let Some(o) = raw.as_object_mut() {
        o.remove("Messages");
    }
    // `PinnedMessageInfo` is the server's current pin and wins; the array's first positive entry
    // is the fallback. The action time is read whenever the info is there, also without a pin.
    let pin_info = present(entry, "PinnedMessageInfo");
    let pinned = pin_info
        .and_then(|p| p.get("PinnedMessageTs"))
        .and_then(positive_micros)
        .or_else(|| {
            info.and_then(|i| i.get("PinnedMessageTimestamps"))
                .and_then(Json::as_array)
                .and_then(|stamps| stamps.iter().find_map(positive_micros))
        });
    let pin_action_ts = pin_info
        .and_then(|p| p.get("LastActionTsMcs"))
        .and_then(positive_micros);
    Some(WireChat {
        pinned,
        pin_action_ts,
        rights: my_rights(entry),
        version: info.and_then(|i| int_field(i, "Version")),
        description: info.and_then(|i| string(i, "Description")),
        kind,
        title,
        avatar_id,
        partner_guid: if private {
            partner.and_then(|p| string(p, "Guid"))
        } else {
            None
        },
        last_activity: int_field(entry, "LastTsMcs"),
        unread: u32::try_from((last_seq - seen).max(0)).unwrap_or(u32::MAX),
        muted: entry.get("Muted").and_then(Json::as_bool).unwrap_or(false),
        last_message,
        meeting: running_meeting(entry),
        raw,
        id,
    })
}

/// The address of the meeting of a chat entry while it runs, by the web client's rule: created
/// (`Status` 0, which the server leaves out), or active (1) with somebody in it. An ended meeting
/// (2) and a status that is not known are no running meeting.
fn running_meeting(entry: &Json) -> Option<String> {
    let info = present(entry, "MeetingInfo")?;
    let runs = match present(info, "Status").map(Json::as_i64) {
        None | Some(Some(0)) => true,
        Some(Some(1)) => int_field(info, "ParticipantsCount").is_some_and(|count| count > 0),
        Some(_) => false,
    };
    runs.then(|| string(info, "MeetingId")).flatten()
}

/// Chat list from the `history` reply to [`ReadRequest::ChatList`](crate::request::ReadRequest::ChatList),
/// without chats in `excluded` namespaces. Server order is kept.
pub fn parse_chat_list(body: &Json, excluded: &[u32]) -> Result<Vec<WireChat>, ProtoError> {
    check_status(body)?;
    // An account without chats may answer without a `Chats` key at all.
    let Some(entries) = body.get("Chats") else {
        return Ok(Vec::new());
    };
    let entries = entries
        .as_array()
        .ok_or_else(|| ProtoError::Protocol("Chats is not an array".into()))?;
    Ok(entries
        .iter()
        .filter_map(parse_chat)
        .filter(|chat| namespace_of(&chat.id).is_none_or(|ns| !excluded.contains(&ns)))
        .collect())
}

/// One history page from the reply to [`ReadRequest::History`](crate::request::ReadRequest::History).
pub fn parse_history(body: &Json, chat: &str, limit: u32) -> Result<WireHistory, ProtoError> {
    check_status(body)?;
    let entries = body
        .get("Chats")
        .and_then(Json::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let entry = entries
        .iter()
        .find(|e| string(e, "ChatId").as_deref() == Some(chat));
    let Some(entry) = entry else {
        // A chat without messages may be omitted entirely.
        return Ok(WireHistory {
            chat: chat.to_owned(),
            messages: Vec::new(),
            reached_start: true,
            skipped: 0,
        });
    };
    check_status(entry)?;

    let rows = entry
        .get("Messages")
        .and_then(Json::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let mut messages = Vec::with_capacity(rows.len());
    let mut skipped = 0;
    for row in rows {
        match present(row, "ServerMessage").map(|m| parse_server_message(m, Some(chat))) {
            Some(Ok(message)) => messages.push(message),
            _ => skipped += 1,
        }
    }
    messages.sort_by_key(|m| m.timestamp);
    messages.dedup_by_key(|m| m.timestamp);
    Ok(WireHistory {
        chat: chat.to_owned(),
        reached_start: rows.len() < limit as usize,
        messages,
        skipped,
    })
}

/// `ServerMessageInfo.ThreadState` of a message object: `Some` for an object (an omitted
/// key is 0), `None` when there is none or it is not an object.
fn thread_state(message: &Json) -> Option<WireThreadState> {
    let state = present(present(message, "ServerMessageInfo")?, "ThreadState")?;
    state.is_object().then(|| WireThreadState {
        last_seq_no: int_field(state, "LastSeqNo").unwrap_or(0),
        last_ts_mcs: int_field(state, "LastTsMcs").unwrap_or(0),
    })
}

/// `None` for an entry that is not an object, that the server refused (`Status` other than 0) or
/// that lacks a `ChatId` string, a `LastTsMcs` or a `LastSeqNo` number.
fn parse_thread(entry: &Json) -> Option<WireThread> {
    if entry
        .get("Status")
        .and_then(Json::as_i64)
        .is_some_and(|s| s != 0)
    {
        return None;
    }
    let id = string(entry, "ChatId")?;
    let last_ts = int_field(entry, "LastTsMcs")?;
    let last_seq = int_field(entry, "LastSeqNo")?;
    let parent = present(entry, "ThreadParentMessage");
    Some(WireThread {
        id,
        last_ts,
        last_seq,
        last_seen_seq: int_field(entry, "LastSeenByMeSeqNo").unwrap_or(0),
        muted: entry.get("Muted").and_then(Json::as_bool).unwrap_or(false),
        rights: my_rights(entry),
        parent: parent.and_then(|p| parse_server_message(p, None).ok()),
        parent_state: parent.and_then(thread_state),
    })
}

/// The entries of a thread-list or parent-lookup answer, in server order, and the number of
/// entries left out because they are malformed (see [`parse_thread`]): a bad entry is skipped
/// and counted, never a failure of the list, so the caller can tell a complete list from a
/// partial one. A missing or non-array `Chats` reads as no entries; `Client::threads` refuses a
/// non-array before it gets here.
pub fn parse_threads(body: &Json) -> (Vec<WireThread>, usize) {
    let entries = body
        .get("Chats")
        .and_then(Json::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let rows: Vec<WireThread> = entries.iter().filter_map(parse_thread).collect();
    let skipped = entries.len() - rows.len();
    (rows, skipped)
}

/// Users from the `data` object of a `get_users_data` reply (`{users: [...]}`, or a bare array).
/// Keys are `snake_case` over HTTP; the socket's `UserInfo` casing is accepted too.
pub fn parse_users(data: &Json) -> Result<Vec<WireUser>, ProtoError> {
    let list = data
        .get("users")
        .and_then(Json::as_array)
        .or_else(|| data.as_array())
        .ok_or_else(|| ProtoError::Protocol("get_users_data reply has no users".into()))?;
    let pick = |u: &Json, snake: &str, pascal: &str| string(u, snake).or_else(|| string(u, pascal));
    Ok(list
        .iter()
        .filter_map(|u| {
            Some(WireUser {
                guid: pick(u, "guid", "Guid")?,
                display_name: pick(u, "display_name", "DisplayName")
                    .or_else(|| pick(u, "public_name", "PublicName")),
                avatar_id: pick(u, "avatar_id", "AvatarId"),
                uid: id_string(u, "uid").or_else(|| id_string(u, "Uid")),
            })
        })
        .collect())
}

/// A non-blank string value, trimmed.
fn text(value: &Json, key: &str) -> Option<String> {
    let text = value.get(key)?.as_str()?.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

/// The email of a `get_users_data` record: among the `contacts[]` entries of type `email` with a
/// non-blank `value`, the `default` one, else the first; else the top-level `email`. Entries of
/// any other type are not read.
fn card_email(user: &Json) -> Option<String> {
    let emails: Vec<(bool, String)> = user
        .get("contacts")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
        .filter(|c| c.get("type").and_then(Json::as_str) == Some("email"))
        .filter_map(|c| {
            let default = c.get("default").and_then(Json::as_bool).unwrap_or(false);
            Some((default, text(c, "value")?))
        })
        .collect();
    emails
        .iter()
        .find(|(default, _)| *default)
        .or_else(|| emails.first())
        .map(|(_, email)| email.clone())
        .or_else(|| text(user, "email"))
}

/// The card of `guid` from the `data` object of a `get_users_data` reply asked for that guid
/// alone: the entry whose `guid` is the asked one (an entry for another guid never fills the
/// card; the server sends one entry), `None` when there is none or `users` is empty. `Err` only
/// when the reply has no `users` array. Keys are `snake_case` over HTTP; the socket's `PascalCase`
/// is not accepted.
///
/// The employment is the object `employee_info`, else the first of `employees_info[]` (they agree
/// on every observed record); `employee_info.deleted` is a per-organisation flag and does not make
/// an account deleted, only `account_deleted` does.
pub fn parse_user_card(data: &Json, guid: &str) -> Result<Option<WireUserCard>, ProtoError> {
    let users = data
        .get("users")
        .and_then(Json::as_array)
        .ok_or_else(|| ProtoError::Protocol("get_users_data reply has no users".into()))?;
    let Some(user) = users
        .iter()
        .find(|u| u.get("guid").and_then(Json::as_str) == Some(guid))
    else {
        return Ok(None);
    };
    let employment = user
        .get("employee_info")
        .filter(|e| e.is_object())
        .or_else(|| {
            user.get("employees_info")
                .and_then(Json::as_array)
                .and_then(|list| list.first())
                .filter(|e| e.is_object())
        });
    Ok(Some(WireUserCard {
        guid: guid.to_owned(),
        display_name: text(user, "display_name").or_else(|| text(user, "public_name")),
        avatar_id: text(user, "avatar_id"),
        position: employment.and_then(|e| text(e, "position")),
        department: employment
            .and_then(|e| e.get("department"))
            .and_then(|d| text(d, "name")),
        email: card_email(user),
        nickname: text(user, "nickname"),
        deleted: user
            .get("account_deleted")
            .and_then(Json::as_bool)
            .unwrap_or(false),
    }))
}

/// Members of a chat from the `data` object of a `get_chat_members` reply
/// (`{users, groups, departments}`; the server sends no paging marker and no total, so a page
/// shorter than the requested `limit` is the last one). `users` is required. `groups` and
/// `departments` are never read: their element shape was not observed (empty in every group
/// probed), so whatever they hold is ignored. A user without a guid is dropped and counted in
/// `skipped`.
pub fn parse_members(data: &Json) -> Result<WireMembers, ProtoError> {
    let users = data
        .get("users")
        .and_then(Json::as_array)
        .ok_or_else(|| ProtoError::Protocol("get_chat_members reply has no users".into()))?;
    let mut skipped = 0;
    let mut members = Vec::with_capacity(users.len());
    for user in users {
        let Some(guid) = string(user, "guid") else {
            skipped += 1;
            continue;
        };
        members.push(WireMember {
            guid,
            display_name: string(user, "display_name").or_else(|| string(user, "public_name")),
            avatar_id: string(user, "avatar_id"),
            role: match string(user, "role").as_deref() {
                Some("admin") => WireMemberRole::Admin,
                None | Some("member") => WireMemberRole::Member,
                Some(other) => WireMemberRole::Other(other.to_owned()),
            },
            deleted: user
                .get("account_deleted")
                .and_then(Json::as_bool)
                .unwrap_or(false),
        });
    }
    Ok(WireMembers {
        users: members,
        skipped,
    })
}

/// One page from the reply to [`ReadRequest::ListReactions`](crate::request::ReadRequest::ListReactions):
/// `{UserReactions: [{Type, Timestamp, UserInfo{Guid, DisplayName, AvatarId, ...}}]}`. The key is
/// absent when the list is empty (an empty page). Server order is kept. An entry without `Type`
/// or without `UserInfo.Guid` has no identity or glyph to show: it is counted in `skipped` and
/// not returned, but it still counts in `raw` and its `Timestamp` still counts in `oldest`.
pub fn parse_reactors(body: &Json) -> Result<WireReactors, ProtoError> {
    if !body.is_object() {
        return Err(ProtoError::Protocol(
            "list_reactions reply is not an object".into(),
        ));
    }
    check_status(body)?;
    let rows = match present(body, "UserReactions") {
        None => &[],
        Some(rows) => rows
            .as_array()
            .map(Vec::as_slice)
            .ok_or_else(|| ProtoError::Protocol("UserReactions is not an array".into()))?,
    };
    let mut entries = Vec::with_capacity(rows.len());
    let mut oldest: Option<Micros> = None;
    for row in rows {
        let timestamp = int_field(row, "Timestamp");
        if let Some(at) = timestamp {
            oldest = Some(oldest.map_or(at, |o| o.min(at)));
        }
        let info = present(row, "UserInfo");
        let (Some(code), Some(guid)) =
            (int_field(row, "Type"), info.and_then(|u| string(u, "Guid")))
        else {
            continue;
        };
        entries.push(WireReactorEntry {
            guid,
            display_name: info.and_then(display_name),
            avatar_id: info.and_then(|u| string(u, "AvatarId")),
            code,
            timestamp,
        });
    }
    Ok(WireReactors {
        skipped: rows.len() - entries.len(),
        raw: rows.len(),
        entries,
        oldest,
    })
}

/// The signed-in account's profile from a `whoami` reply (`{UserInfo, UserStatusInfo,
/// CurrentTime}`). `UserStatusInfo.UserStatus` is `{}` while no status is set; a status counts
/// only when `UserStatus.CustomStatus.Text` is a non-blank string (the PascalCase path the web
/// client's `whoami` normalizer reads; the populated shape was never seen live). No
/// availability is inferred from the rest of it.
pub fn parse_profile(body: &Json) -> Result<WireProfile, ProtoError> {
    check_status(body)?;
    let info = present(body, "UserInfo")
        .filter(|v| v.is_object())
        .ok_or_else(|| ProtoError::Protocol("whoami reply has no UserInfo".into()))?;
    let status_text = body
        .pointer("/UserStatusInfo/UserStatus/CustomStatus")
        .and_then(|custom| string(custom, "Text"))
        .filter(|text| !text.trim().is_empty());
    Ok(WireProfile {
        guid: string(info, "Guid"),
        name: display_name(info),
        avatar_id: string(info, "AvatarId"),
        status_text,
    })
}

/// One user's status as the wire carries it (`UserStatus`): what `whoami` gives for the account
/// itself and a status subscription's `LastMessages[]` for the others. The custom status's text
/// and emoji are the user's own words, so `Debug` names neither.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WireOwnStatus {
    pub availability: Availability,
    pub notifications: Notifications,
    /// The length of the status in whole seconds; `None` (`0` or absent) is no end.
    pub duration_secs: Option<NonZeroU32>,
    /// Present only for a non-blank text; an emoji alone is no custom status.
    pub custom: Option<CustomStatus>,
    /// When the status was set, microseconds: `UserStatusInfo.Timestamp` of `whoami`, the entry's
    /// `ServerMessageInfo.Timestamp` in a subscription reply.
    pub set_at_micros: Option<Micros>,
    /// The server's clock when the reply was made, microseconds: the `CurrentTime` of the
    /// `whoami` or subscription reply, the clock `set_at_micros` is on. `None` when the reply has
    /// no integer `CurrentTime`. Every entry of one subscription reply carries the reply's.
    pub server_time_micros: Option<Micros>,
}

/// A status subscription entry: whose status it is and what it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WireUserStatus {
    pub guid: String,
    pub status: WireOwnStatus,
}

/// Reads one `UserStatus` object. Tolerant by field: an availability that is not a JSON integer
/// from 0 to 3 is `Default`, a notification mode other than 1 is `Enabled`, an unusable duration
/// is no end, and a blank or missing custom text is no custom status.
fn read_user_status(
    user_status: &Json,
    set_at_micros: Option<Micros>,
    server_time_micros: Option<Micros>,
) -> WireOwnStatus {
    let availability = match present(user_status, "Availability").and_then(Json::as_i64) {
        Some(1) => Availability::Away,
        Some(2) => Availability::Busy,
        Some(3) => Availability::DoNotDisturb,
        _ => Availability::Default,
    };
    let notifications = match present(user_status, "NotificationMode").and_then(Json::as_i64) {
        Some(1) => Notifications::Disabled,
        _ => Notifications::Enabled,
    };
    let duration_secs = present(user_status, "Duration")
        .and_then(Json::as_u64)
        .and_then(|secs| u32::try_from(secs).ok())
        .and_then(NonZeroU32::new);
    let custom = present(user_status, "CustomStatus").and_then(|custom| {
        let text = string(custom, "Text").filter(|text| !text.trim().is_empty())?;
        Some(CustomStatus {
            text,
            emoji: string(custom, "Emoji").unwrap_or_default(),
        })
    });
    WireOwnStatus {
        availability,
        notifications,
        duration_secs,
        custom,
        set_at_micros,
        server_time_micros,
    }
}

/// A reply's `CurrentTime`: a JSON integer only (a digit string or a whole float is no clock),
/// unlike the time fields of a message, which the micros reader is lenient about.
fn reply_clock(body: &Json) -> Option<Micros> {
    present(body, "CurrentTime").and_then(Json::as_i64)
}

/// The account's own status from a `whoami` reply. `UserStatusInfo.UserStatus` is `{}` while no
/// status is set, which reads as the default availability with nothing else; a reply without
/// `UserStatusInfo` or without its `UserStatus` object is an error, not "no status".
pub fn parse_own_status(body: &Json) -> Result<WireOwnStatus, ProtoError> {
    check_status(body)?;
    let info = present(body, "UserStatusInfo")
        .filter(|v| v.is_object())
        .ok_or_else(|| ProtoError::Protocol("whoami reply has no UserStatusInfo".into()))?;
    let user_status = present(info, "UserStatus")
        .filter(|v| v.is_object())
        .ok_or_else(|| ProtoError::Protocol("UserStatusInfo has no UserStatus".into()))?;
    Ok(read_user_status(
        user_status,
        int_field(info, "Timestamp"),
        reply_clock(body),
    ))
}

/// A status push has the same envelope as one `LastMessages` entry, but no reply clock.
fn status_entry(message: &Json, server_time_micros: Option<Micros>) -> Option<WireUserStatus> {
    let user_status = message
        .pointer("/ClientMessage/UserStatus")
        .filter(|v| v.is_object())?;
    let info = present(message, "ServerMessageInfo")?;
    Some(WireUserStatus {
        guid: string(present(info, "From")?, "Guid")?,
        status: read_user_status(
            user_status,
            int_field(info, "Timestamp"),
            server_time_micros,
        ),
    })
}

/// The reply of a status subscription: `LastMessages[]`, each `{ClientMessage: {UserStatus},
/// ServerMessageInfo: {From: {Guid}, Timestamp}}`. An entry that is not a status or has no author
/// is skipped; no `LastMessages` is an empty list.
pub fn parse_status_subscription(body: &Json) -> Result<Vec<WireUserStatus>, ProtoError> {
    check_status(body)?;
    let Some(messages) = present(body, "LastMessages") else {
        return Ok(Vec::new());
    };
    let messages = messages.as_array().ok_or_else(|| {
        ProtoError::Protocol("status subscription reply: LastMessages is not an array".into())
    })?;
    let server_time_micros = reply_clock(body);
    Ok(messages
        .iter()
        .filter_map(|message| status_entry(message, server_time_micros))
        .collect())
}

/// The most saved statuses the web client keeps (R3). The server's list is read up to this many:
/// an entry from the sixth on is skipped, not shown.
pub const SAVED_STATUS_LIMIT: usize = 5;

/// One entry of the account's saved statuses (the bucket `custom_user_statuses`): the text and
/// emoji of a custom status and the availability and notification mode it is applied with. The
/// text and emoji are the user's own words, so `Debug` names neither.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WireSavedStatus {
    pub availability: Availability,
    pub notifications: Notifications,
    pub custom: CustomStatus,
}

/// The saved statuses of a bucket reply, in the server's order, and how many entries were left
/// out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WireSavedStatuses {
    pub statuses: Vec<WireSavedStatus>,
    /// Entries not returned: the ones the reader cannot use whole, and every one past
    /// [`SAVED_STATUS_LIMIT`]. With the entries returned they add up to the length of the list.
    pub skipped: usize,
}

/// One saved status entry `{text, emoji, availability, notification_mode}`; `None` for one that
/// is not usable whole: a blank text, a missing or empty emoji, an availability that is not an
/// integer from 0 to 3, a notification mode that is not the integer 0 or 1 (R7 observed numbers
/// only: a string is not accepted). The text is kept as sent.
fn read_saved_status(entry: &Json) -> Option<WireSavedStatus> {
    let text = string(entry, "text").filter(|text| !text.trim().is_empty())?;
    let emoji = string(entry, "emoji")?;
    let availability = match present(entry, "availability")?.as_i64()? {
        0 => Availability::Default,
        1 => Availability::Away,
        2 => Availability::Busy,
        3 => Availability::DoNotDisturb,
        _ => return None,
    };
    let notifications = match present(entry, "notification_mode")?.as_i64()? {
        0 => Notifications::Enabled,
        1 => Notifications::Disabled,
        _ => return None,
    };
    Some(WireSavedStatus {
        availability,
        notifications,
        custom: CustomStatus { text, emoji },
    })
}

/// The saved statuses of a `get_buckets` reply (`data` = `{buckets: [...]}`): the record named
/// `custom_user_statuses`, found by name and read from `bucket_value.statuses[]` (R7); every other
/// bucket is skipped without being looked into. No such record, or no list in it, is an empty
/// list (an account that never saved a status may not have the record). A reply that is not an
/// object with a `buckets` array, or whose list (or `bucket_value`) has the wrong type, is a
/// protocol error: "none" is not guessed from a shape that changed.
pub fn parse_saved_statuses(data: &Json) -> Result<WireSavedStatuses, ProtoError> {
    let records = data
        .get("buckets")
        .and_then(Json::as_array)
        .ok_or_else(|| ProtoError::Protocol("buckets reply has no buckets array".into()))?;
    let record = records.iter().find(|record| {
        record.get("bucket_name").and_then(Json::as_str) == Some("custom_user_statuses")
    });
    let value = record.and_then(|record| present(record, "bucket_value"));
    let list = match value {
        None => None,
        Some(value) if value.is_object() => present(value, "statuses"),
        Some(_) => {
            return Err(ProtoError::Protocol(
                "custom_user_statuses bucket_value is not an object".into(),
            ));
        }
    };
    let entries = match list {
        None => &[],
        Some(list) => list.as_array().map(Vec::as_slice).ok_or_else(|| {
            ProtoError::Protocol("custom_user_statuses statuses is not an array".into())
        })?,
    };
    let statuses: Vec<_> = entries
        .iter()
        .take(SAVED_STATUS_LIMIT)
        .filter_map(read_saved_status)
        .collect();
    Ok(WireSavedStatuses {
        skipped: entries.len() - statuses.len(),
        statuses,
    })
}

/// Decodes a server push body: a flat `{ClientMessage, ServerMessageInfo, ...}`.
/// Edits and deletions are `Plain` pushes distinguished by `LastEditTimestamp` and `Deleted`.
pub fn decode_push(body: &Json) -> Result<PushEvent, WireError> {
    let client = present(body, "ClientMessage").ok_or(WireError::Missing("ClientMessage"))?;
    if present(client, "Plain").is_some()
        || present(client, "Ephemeral").is_some()
        || present(client, "SystemMessage").is_some()
    {
        let message = parse_server_message(body, None)?;
        return Ok(if matches!(message.body, WireBody::Deleted) {
            PushEvent::MessageDeleted {
                chat: message.chat,
                timestamp: message.timestamp,
            }
        } else {
            PushEvent::MessageUpserted(message)
        });
    }
    if let Some(WireUserStatus { guid, status }) = status_entry(body, None) {
        return Ok(PushEvent::UserStatus {
            guid,
            at: status.set_at_micros,
            status,
        });
    }
    if let Some(typing) = present(client, "Typing") {
        let from = present(body, "ServerMessageInfo").and_then(sender);
        if let (
            Some(chat),
            Some(WireSender {
                guid: Some(user),
                display_name: name,
                ..
            }),
        ) = (string(typing, "ChatId"), from)
        {
            let timeout_secs =
                int_field(typing, "TimeoutSeconds").and_then(|s| u32::try_from(s).ok());
            return Ok(PushEvent::Typing {
                chat,
                user,
                name,
                timeout_secs,
            });
        }
    }
    if let Some(reaction) = present(client, "Reaction") {
        let info = present(body, "ServerMessageInfo");
        let address = string(reaction, "ChatId").zip(
            int_field(reaction, "Timestamp")
                .or_else(|| info.and_then(|i| int_field(i, "Timestamp"))),
        );
        if let Some((chat, timestamp)) = address {
            return Ok(PushEvent::Reaction {
                chat,
                timestamp,
                actor: info.and_then(sender).and_then(|s| s.guid),
                action: int_field(reaction, "Action").map(|a| match a {
                    1 => ReactionAction::Remove,
                    2 => ReactionAction::Replace,
                    other => ReactionAction::Other(other),
                }),
                code: int_field(reaction, "Type"),
                reactions: reactions(body).unwrap_or_default(),
            });
        }
    }
    // `Pin` is a snapshot of the chat's pin: a `Timestamp` means that message is pinned now, no
    // `Timestamp` means nothing is. `ServerMessageInfo.Timestamp` is NOT the action time: it is the
    // pinned message's own timestamp (absent on unpin). The action time is `LastEditTimestamp`
    // (equal to `Version`), the value the next chat entry carries as `LastActionTsMcs` (research
    // 0.2). A `Pin` without a `ChatId` falls through to `Ignored`.
    if let Some((pin, chat)) = present(client, "Pin").and_then(|p| Some((p, string(p, "ChatId")?)))
    {
        return Ok(PushEvent::PinChanged {
            chat,
            pinned: pin.get("Timestamp").and_then(positive_micros),
            at: present(body, "ServerMessageInfo").and_then(|i| {
                int_field(i, "LastEditTimestamp").or_else(|| int_field(i, "Version"))
            }),
        });
    }
    // `NotificationBehaviour` rides along with real kinds (seen markers, bot requests): a
    // modifier, not the event.
    const MODIFIERS: [&str; 1] = ["NotificationBehaviour"];
    let chat_changing = [
        "SeenMarker",
        "ClearUserHistory",
        "StateSync",
        "ChatApproval",
    ];
    if let Some(chat) = chat_changing
        .iter()
        .find_map(|kind| string(present(client, kind)?, "ChatId"))
    {
        return Ok(PushEvent::ChatChanged { chat });
    }
    if let Some((user, presence)) = presence_push(body) {
        return Ok(PushEvent::Presence {
            user: user.to_owned(),
            presence,
        });
    }
    let keys = client.as_object().into_iter().flat_map(|o| o.keys());
    let kind = keys
        .clone()
        .find(|k| !MODIFIERS.contains(&k.as_str()))
        .or_else(|| keys.clone().next())
        .cloned()
        .unwrap_or_default();
    Ok(PushEvent::Ignored { kind })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn msg(plain: Json, info: Json) -> Json {
        json!({ "ClientMessage": { "Plain": plain }, "ServerMessageInfo": info })
    }

    #[test]
    fn micros_accepts_ints_floats_and_digit_strings() {
        assert_eq!(
            micros(&json!(1784117592261029_i64)),
            Some(1_784_117_592_261_029)
        );
        assert_eq!(
            micros(&json!(1784117592261029.0)),
            Some(1_784_117_592_261_029)
        );
        assert_eq!(
            micros(&json!("1784117592261029")),
            Some(1_784_117_592_261_029)
        );
        assert_eq!(micros(&json!(1.5)), None);
        assert_eq!(micros(&json!(true)), None);
    }

    #[test]
    fn namespace_is_the_leading_numeric_segment() {
        assert_eq!(namespace_of("0/0/abc"), Some(0));
        assert_eq!(namespace_of("95/0/abc"), Some(95));
        assert_eq!(namespace_of("100/0/abc_1784"), Some(100));
        assert_eq!(namespace_of("aaa_bbb"), None);
        assert_eq!(namespace_of("x/0/abc"), None);
    }

    fn voice(extra: Json) -> WireBody {
        let mut voice = json!({
            "FileInfo": { "Id2": "bucket/id", "Name": "voice.ogg", "Size": 4031 },
            "Duration": 2494
        });
        voice
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        plain_body(&json!({ "Voice": voice }))
    }

    fn waveform(body: WireBody) -> Option<Vec<u8>> {
        let WireBody::Voice { duration, .. } = &body else {
            panic!("not a voice: {body:?}")
        };
        assert_eq!(*duration, Some(2494), "Duration stays the raw integer");
        let WireBody::Voice { waveform, .. } = body else {
            unreachable!()
        };
        waveform
    }

    #[test]
    fn a_voice_waveform_is_base64_of_packed_four_bit_levels() {
        // "AAEC/f7/" is 00 01 02 fd fe ff: high nibble first, two levels per byte.
        assert_eq!(
            waveform(voice(json!({ "Waveform": "AAEC/f7/" }))),
            Some(vec![0, 0, 0, 1, 0, 2, 15, 13, 15, 14, 15, 15])
        );
        // The live strings are padded: 100 bytes -> "==", 101 bytes -> "=".
        assert_eq!(
            waveform(voice(json!({ "Waveform": "AAE=" }))),
            Some(vec![0, 0, 0, 1])
        );
        assert_eq!(
            waveform(voice(json!({ "Waveform": "AA==" }))),
            Some(vec![0, 0])
        );
        // 100 and 101 bytes give 200 and 202 levels, none above 15.
        for bytes in [100_usize, 101] {
            let pad = if bytes == 100 { "==" } else { "=" };
            let digits = bytes.div_ceil(3) * 4 - pad.len();
            let text = format!("{}A{pad}", "/".repeat(digits - 1));
            let levels = waveform(voice(json!({ "Waveform": text }))).unwrap();
            assert_eq!(levels.len(), bytes * 2);
            assert!(levels.iter().all(|&l| l <= 15));
        }
    }

    #[test]
    fn every_byte_unpacks_to_its_high_then_low_nibble() {
        let bytes: Vec<u8> = (0..=255).collect();
        let levels = unpack_levels(&bytes);
        assert_eq!(levels.len(), 512);
        for (byte, pair) in bytes.iter().zip(levels.chunks(2)) {
            assert_eq!(pair, [byte >> 4, byte & 15]);
        }
    }

    #[test]
    fn a_voice_waveform_that_is_absent_or_unknown_is_none() {
        assert_eq!(waveform(voice(json!({}))), None);
        for unknown in [
            json!(null),
            json!(""),
            json!("A"),
            json!("AAE=A"),
            json!("AA==="),
            json!("QUJD="),
            json!("QUJD=="),
            json!("QQ="),
            json!("QR=="),
            json!("AAF="),
            json!("AA=A"),
            json!("AA E="),
            json!("-_8="),
            json!([0, 1, 2]),
            json!(12),
            json!({ "bars": "AAE=" }),
        ] {
            assert_eq!(
                waveform(voice(json!({ "Waveform": unknown.clone() }))),
                None,
                "{unknown}"
            );
        }
        // A malformed waveform does not hide the message: file and duration are kept.
        let WireBody::Voice { file, .. } = voice(json!({ "Waveform": "!!" })) else {
            panic!("voice")
        };
        assert_eq!(file.id, "bucket/id");
    }

    #[test]
    fn base64_follows_the_standard_alphabet() {
        assert_eq!(decode_base64("QUJD"), Some(b"ABC".to_vec()));
        assert_eq!(decode_base64("QUI="), Some(b"AB".to_vec()));
        assert_eq!(decode_base64("QQ=="), Some(b"A".to_vec()));
        // The server always pads (R3, 17 of 17), so padding is required and canonical, and the
        // unused bits must be zero.
        assert_eq!(decode_base64("+/8="), Some(vec![0xfb, 0xff]));
        assert_eq!(decode_base64("QUJDRA=="), Some(b"ABCD".to_vec()));
        for bad in [
            "QQ", "QUJD=", "QUJD==", "QQ=", "QUI==", "QQ===", "QR==", "AAF=",
        ] {
            assert_eq!(decode_base64(bad), None, "{bad}");
        }
        // An odd number of bytes is fine: every byte is two levels.
        assert_eq!(unpack_levels(&decode_base64("QUJD").unwrap()).len(), 6);
    }

    fn misc_file(extra: Json) -> WireBody {
        let mut file = json!({
            "FileInfo": { "Id2": "bucket/vid", "Name": "clip.mp4", "Size": 5_000_000, "Source": 1 }
        });
        file.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        plain_body(&json!({ "MiscFile": file }))
    }

    fn clip() -> WireFile {
        WireFile {
            id: "bucket/vid".into(),
            name: Some("clip.mp4".into()),
            size: Some(5_000_000),
        }
    }

    #[test]
    fn a_misc_file_with_the_video_hint_is_a_video() {
        let hint = json!({ "PreviewHint": { "VideoPreview": {
            "Width": 1080, "Height": 1920, "DurationMs": 42_000, "BlurHash": "LEHV6nWB2yk8pyo0adR*" } } });
        assert_eq!(
            misc_file(hint),
            WireBody::Video(WireVideo {
                file: clip(),
                width: 1080,
                height: 1920,
                duration_ms: 42_000
            })
        );
    }

    #[test]
    fn a_misc_file_without_the_video_hint_stays_a_file() {
        assert_eq!(misc_file(json!({})), WireBody::File(clip()));
        // The hint is not what the name says: the extension is the adapter's business.
        for hint in [
            json!({ "PreviewHint": {} }),
            json!({ "PreviewHint": null }),
            json!({ "PreviewHint": { "VideoPreview": null } }),
            json!({ "PreviewHint": { "VideoPreview": "x" } }),
            json!({ "PreviewHint": { "VideoPreview": [] } }),
            json!({ "PreviewHint": { "OtherPreview": { "Width": 1 } } }),
            json!({ "PreviewHint": "VideoPreview" }),
        ] {
            assert_eq!(misc_file(hint.clone()), WireBody::File(clip()), "{hint}");
        }
    }

    #[test]
    fn a_partial_video_hint_gives_zeros_for_the_missing_keys() {
        let video = |preview: Json| {
            let WireBody::Video(video) =
                misc_file(json!({ "PreviewHint": { "VideoPreview": preview } }))
            else {
                panic!("not a video")
            };
            (video.width, video.height, video.duration_ms)
        };
        assert_eq!(video(json!({})), (0, 0, 0));
        assert_eq!(video(json!({ "Width": 640 })), (640, 0, 0));
        assert_eq!(video(json!({ "DurationMs": 7408 })), (0, 0, 7408));
        assert_eq!(
            video(json!({ "Width": 640, "Height": 480, "BlurHash": 7 })),
            (640, 480, 0)
        );
        // A value of the wrong type or sign is a missing key, not an error.
        assert_eq!(
            video(json!({ "Width": "wide", "Height": -1, "DurationMs": -5 })),
            (0, 0, 0)
        );
        // Numbers that are strings or floats on the wire are not integers: zeros too (R1 shows
        // integers only), and a dimension beyond `u32` is 0, not a wrapped value.
        assert_eq!(
            video(json!({ "Width": "640", "Height": 360.0, "DurationMs": "9000" })),
            (0, 0, 0)
        );
        assert_eq!(
            video(json!({ "Width": 640.0, "DurationMs": 9000.0 })),
            (0, 0, 0)
        );
        assert_eq!(
            video(
                json!({ "Width": 4_294_967_296_u64, "Height": 4_294_967_295_u64, "DurationMs": 4_294_967_296_u64 })
            ),
            (0, u32::MAX, 4_294_967_296)
        );
        // The file keeps its own fields whatever the hint holds.
        let WireBody::Video(v) = misc_file(json!({ "PreviewHint": { "VideoPreview": {} } })) else {
            panic!("not a video")
        };
        assert_eq!(v.file, clip());
    }

    #[test]
    fn a_misc_file_without_a_file_id_is_still_a_placeholder() {
        let body = plain_body(&json!({ "MiscFile": {
            "FileInfo": { "Name": "clip.mp4" },
            "PreviewHint": { "VideoPreview": { "Width": 1, "Height": 1, "DurationMs": 1 } }
        } }));
        assert_eq!(body, WireBody::Other("MiscFile".into()));
    }

    #[test]
    fn a_forwarded_video_original_decodes_through_the_same_path() {
        let original = json!({
            "Payload": { "ChatId": "src", "MiscFile": {
                "FileInfo": { "Id2": "bucket/vid", "Name": "clip.mp4", "Size": 5_000_000 },
                "PreviewHint": { "VideoPreview": { "Width": 640, "Height": 360, "DurationMs": 9000 } }
            } },
            "ServerMessageInfo": { "Timestamp": 3, "From": { "Guid": "g", "DisplayName": "Anna" } }
        });
        let mut forward = msg(json!({ "ChatId": "c" }), json!({ "Timestamp": 9 }));
        forward["ForwardedMessages"] = json!([original]);
        let m = parse_server_message(&forward, None).unwrap();
        let Relation::Forward { originals } = m.relation else {
            panic!("not a forward")
        };
        assert_eq!(
            originals[0].body,
            WireBody::Video(WireVideo {
                file: clip(),
                width: 640,
                height: 360,
                duration_ms: 9000
            })
        );
        // Without the hint the same original is a plain file.
        forward["ForwardedMessages"][0]["Payload"]["MiscFile"]
            .as_object_mut()
            .unwrap()
            .remove("PreviewHint");
        let m = parse_server_message(&forward, None).unwrap();
        let Relation::Forward { originals } = m.relation else {
            panic!("not a forward")
        };
        assert_eq!(originals[0].body, WireBody::File(clip()));
    }

    #[test]
    fn status_mapping() {
        assert!(check_status(&json!({})).is_ok());
        assert!(check_status(&json!({ "Status": 0 })).is_ok());
        assert_eq!(
            check_status(&json!({ "Status": 6 })),
            Err(ProtoError::SessionExpired)
        );
        assert!(
            matches!(check_status(&json!({ "Status": 4, "Details": "no chat" })), Err(ProtoError::Protocol(m)) if m.contains("ENTITY_NOT_FOUND") && m.contains("no chat"))
        );
        assert!(matches!(
            check_status(&json!({ "Status": 5 })),
            Err(ProtoError::Network(_))
        ));
    }

    #[test]
    fn a_refusal_carries_the_servers_error_info_message() {
        // The live `list_reactions` refusal for a channel: no `Details`, an `ErrorInfo` object.
        let live = json!({
            "ErrorInfo": { "Message": " reactions are anonymous ", "WorkerId": 137 },
            "Status": 4
        });
        assert_eq!(
            check_status(&live),
            Err(ProtoError::Protocol(
                "status 4 ENTITY_NOT_FOUND: reactions are anonymous".into()
            ))
        );
        // `Details` wins when both are there; a blank or missing message adds nothing.
        let both = json!({ "Status": 4, "Details": "d", "ErrorInfo": { "Message": "m" } });
        assert_eq!(
            check_status(&both),
            Err(ProtoError::Protocol("status 4 ENTITY_NOT_FOUND: d".into()))
        );
        for info in [
            json!({ "Message": "  " }),
            json!({ "WorkerId": 1 }),
            json!("x"),
        ] {
            assert_eq!(
                check_status(&json!({ "Status": 4, "ErrorInfo": info })),
                Err(ProtoError::Protocol("status 4 ENTITY_NOT_FOUND".into()))
            );
        }
        // Overload keeps its class and does not take `ErrorInfo`.
        assert_eq!(
            check_status(&json!({ "Status": 5, "ErrorInfo": { "Message": "busy" } })),
            Err(ProtoError::Network("server overloaded".into()))
        );
    }

    #[test]
    fn the_refusal_reason_is_read_back_from_the_error_text() {
        let text = |body| match check_status(&body) {
            Err(ProtoError::Protocol(t)) => t,
            other => panic!("not a protocol refusal: {other:?}"),
        };
        let live = text(json!({ "Status": 4, "ErrorInfo": { "Message": "message: not found" } }));
        assert_eq!(refusal_reason(&live), Some("message: not found"));
        assert_eq!(
            refusal_reason(&text(json!({ "Status": 9, "Details": "odd" }))),
            Some("odd")
        );
        // No reason, and texts that are not a refused status, give none.
        assert_eq!(refusal_reason(&text(json!({ "Status": 4 }))), None);
        assert_eq!(refusal_reason("get_chat_members failed: bad_request"), None);
        assert_eq!(refusal_reason("status x NAME: why"), None);
        assert_eq!(refusal_reason("status 4 NAME: "), None);
        // The log form drops the reason and nothing else.
        assert_eq!(without_refusal_reason(&live), "status 4 ENTITY_NOT_FOUND");
        assert_eq!(without_refusal_reason("status 4 NAME"), "status 4 NAME");
        assert_eq!(without_refusal_reason("bad: reply"), "bad: reply");
    }

    #[test]
    fn message_requires_an_address() {
        let no_ts = msg(json!({ "ChatId": "c" }), json!({}));
        assert_eq!(
            parse_server_message(&no_ts, None),
            Err(WireError::Missing("Timestamp"))
        );
        let no_chat = msg(json!({}), json!({ "Timestamp": 5 }));
        assert_eq!(
            parse_server_message(&no_chat, None),
            Err(WireError::Missing("ChatId"))
        );
        assert_eq!(
            parse_server_message(&no_chat, Some("hint")).unwrap().chat,
            "hint"
        );
        assert!(parse_server_message(&json!({ "ClientMessage": {} }), None).is_err());
    }

    #[test]
    fn deleted_flag_overrides_the_body() {
        let m = msg(
            json!({ "ChatId": "c", "Text": { "MessageText": "x" } }),
            json!({ "Timestamp": 5, "Deleted": true }),
        );
        let m = parse_server_message(&m, None).unwrap();
        assert_eq!(m.body, WireBody::Deleted);
        assert_eq!(m.relation, Relation::None);
    }

    #[test]
    fn reply_and_forward_heuristic() {
        let original = json!({
            "Payload": { "ChatId": "src", "Text": { "MessageText": "orig" } },
            "ServerMessageInfo": { "Timestamp": 3, "From": { "Guid": "g", "DisplayName": "Anna" } }
        });
        // Quote style: reply even without originals.
        let quoted = msg(
            json!({ "ChatId": "c", "Text": { "MessageText": "re" }, "ForwardedMessageStyles": [{ "Quote": "orig" }] }),
            json!({ "Timestamp": 9 }),
        );
        let m = parse_server_message(&quoted, None).unwrap();
        assert!(matches!(&m.relation, Relation::Reply { quote: Some(q), .. } if q == "orig"));

        // Originals and no own content: forward.
        let mut pure = msg(json!({ "ChatId": "c" }), json!({ "Timestamp": 9 }));
        pure["ForwardedMessages"] = json!([original]);
        let m = parse_server_message(&pure, None).unwrap();
        assert_eq!(m.body, WireBody::Empty);
        let Relation::Forward { originals } = m.relation else {
            panic!("not a forward")
        };
        assert_eq!(
            originals[0].from.as_ref().unwrap().display_name.as_deref(),
            Some("Anna")
        );
        assert_eq!(originals[0].timestamp, Some(3));
        assert_eq!(originals[0].chat.as_deref(), Some("src"));

        // Originals next to own text: reply.
        let mut commented = msg(
            json!({ "ChatId": "c", "Text": { "MessageText": "hm" } }),
            json!({ "Timestamp": 9 }),
        );
        commented["ForwardedMessages"] = json!([original]);
        let m = parse_server_message(&commented, None).unwrap();
        assert!(matches!(
            m.relation,
            Relation::Reply {
                original: Some(_),
                ..
            }
        ));
    }

    #[test]
    fn unknown_content_is_a_placeholder_not_an_error() {
        let m = msg(
            json!({ "ChatId": "c", "Hologram": {} }),
            json!({ "Timestamp": 5 }),
        );
        assert_eq!(
            parse_server_message(&m, None).unwrap().body,
            WireBody::Other("Hologram".into())
        );
        let m =
            json!({ "ClientMessage": { "Reaction": {} }, "ServerMessageInfo": { "Timestamp": 5 } });
        assert_eq!(
            parse_server_message(&m, Some("c")).unwrap().body,
            WireBody::Other("Reaction".into())
        );
        // An image without a file id cannot be fetched: placeholder, not a broken thumbnail.
        let m = msg(
            json!({ "ChatId": "c", "Image": { "Width": 1, "Height": 1 } }),
            json!({ "Timestamp": 5 }),
        );
        assert_eq!(
            parse_server_message(&m, None).unwrap().body,
            WireBody::Other("Image".into())
        );
    }

    #[test]
    fn importance_flag_is_read_from_plain_and_ephemeral() {
        let important = |plain: Json, info: Json| {
            parse_server_message(&msg(plain, info), None)
                .unwrap()
                .important
        };
        let text = || json!({ "MessageText": "x" });
        let info = || json!({ "Timestamp": 5 });

        assert!(important(
            json!({ "ChatId": "c", "Text": text(), "IsImportant": true }),
            info()
        ));
        assert!(!important(
            json!({ "ChatId": "c", "Text": text(), "IsImportant": false }),
            info()
        ));
        assert!(!important(json!({ "ChatId": "c", "Text": text() }), info()));
        assert!(!important(
            json!({ "ChatId": "c", "Text": text(), "IsImportant": null }),
            info()
        ));
        for junk in [json!("true"), json!(1), json!([true]), json!({})] {
            assert!(
                !important(
                    json!({ "ChatId": "c", "Text": text(), "IsImportant": junk }),
                    info()
                ),
                "{junk}"
            );
        }

        // The flag is meta, not content: a body made of the flag alone stays empty.
        let m = parse_server_message(
            &msg(json!({ "ChatId": "c", "IsImportant": true }), info()),
            None,
        )
        .unwrap();
        assert!(m.important);
        assert_eq!(m.body, WireBody::Empty);

        // `Ephemeral` is read like `Plain`.
        let ephemeral = json!({
            "ClientMessage": { "Ephemeral": { "ChatId": "c", "Text": text(), "IsImportant": true } },
            "ServerMessageInfo": info()
        });
        assert!(parse_server_message(&ephemeral, None).unwrap().important);

        // A deleted message and a non-`Plain` kind are never important.
        assert!(!important(
            json!({ "ChatId": "c", "IsImportant": true }),
            json!({ "Timestamp": 5, "Version": 2, "Deleted": true })
        ));
        let system = json!({
            "ClientMessage": { "SystemMessage": { "ChatId": "c", "IsImportant": true } },
            "ServerMessageInfo": info()
        });
        assert!(!parse_server_message(&system, None).unwrap().important);
    }

    #[test]
    fn importance_flag_survives_a_push() {
        let pushed = |flag: Json| {
            let body = msg(
                json!({ "ChatId": "c", "Text": { "MessageText": "x" }, "IsImportant": flag }),
                json!({ "Timestamp": 5, "Version": 2 }),
            );
            let Ok(PushEvent::MessageUpserted(m)) = decode_push(&body) else {
                panic!("not an upsert")
            };
            m
        };
        assert!(pushed(json!(true)).important);
        assert!(!pushed(json!(false)).important);

        let gone = msg(
            json!({ "ChatId": "c", "IsImportant": true }),
            json!({ "Timestamp": 5, "Version": 3, "Deleted": true }),
        );
        assert!(matches!(
            decode_push(&gone),
            Ok(PushEvent::MessageDeleted { .. })
        ));
    }

    #[test]
    fn push_decoding() {
        let upsert = msg(
            json!({ "ChatId": "c", "Text": { "MessageText": "hi" } }),
            json!({ "Timestamp": 5, "Version": 1 }),
        );
        assert!(
            matches!(decode_push(&upsert), Ok(PushEvent::MessageUpserted(m)) if m.timestamp == 5)
        );

        let edit = msg(
            json!({ "ChatId": "c", "Text": { "MessageText": "hi!" } }),
            json!({ "Timestamp": 5, "Version": 2, "LastEditTimestamp": 77 }),
        );
        let Ok(PushEvent::MessageUpserted(m)) = decode_push(&edit) else {
            panic!("edit")
        };
        assert!(m.edited);
        assert_eq!(m.version, Some(2));

        let gone = msg(
            json!({ "ChatId": "c" }),
            json!({ "Timestamp": 5, "Version": 3, "Deleted": true }),
        );
        assert_eq!(
            decode_push(&gone),
            Ok(PushEvent::MessageDeleted {
                chat: "c".into(),
                timestamp: 5
            })
        );

        let seen = json!({ "ClientMessage": { "SeenMarker": { "ChatId": "c" } }, "ServerMessageInfo": {} });
        assert_eq!(
            decode_push(&seen),
            Ok(PushEvent::ChatChanged { chat: "c".into() })
        );

        let typing = json!({ "ClientMessage": { "Typing": { "ChatId": "c" } } });
        assert_eq!(
            decode_push(&typing),
            Ok(PushEvent::Ignored {
                kind: "Typing".into()
            })
        );
        let seen_without_chat = json!({ "ClientMessage": { "SeenMarker": {} } });
        assert_eq!(
            decode_push(&seen_without_chat),
            Ok(PushEvent::Ignored {
                kind: "SeenMarker".into()
            })
        );

        assert_eq!(
            decode_push(&json!({})),
            Err(WireError::Missing("ClientMessage"))
        );
    }

    fn pinned_chat(entry: Json) -> (Option<Micros>, Option<Micros>) {
        let mut chat = json!({ "ChatId": "c" });
        for (key, value) in entry.as_object().unwrap() {
            chat[key] = value.clone();
        }
        let chat = parse_chat(&chat).unwrap();
        (chat.pinned, chat.pin_action_ts)
    }

    #[test]
    fn chat_pin_forms() {
        // `PinnedMessageInfo` wins over the array, whose first entry is only a fallback.
        let both = json!({
            "PinnedMessageInfo": { "PinnedMessageTs": 30, "LastActionTsMcs": 40 },
            "ChatInfo": { "PinnedMessageTimestamps": [10, 20] }
        });
        assert_eq!(pinned_chat(both), (Some(30), Some(40)));

        let array = json!({ "ChatInfo": { "PinnedMessageTimestamps": [20, 10] } });
        assert_eq!(pinned_chat(array), (Some(20), None));
        let skipping = json!({ "ChatInfo": { "PinnedMessageTimestamps": [0, -3, "x", "70", 80] } });
        assert_eq!(
            pinned_chat(skipping),
            (Some(70), None),
            "first positive entry"
        );

        assert_eq!(pinned_chat(json!({})), (None, None));
        assert_eq!(
            pinned_chat(json!({ "ChatInfo": { "Name": "n" } })),
            (None, None)
        );
        assert_eq!(
            pinned_chat(json!({ "ChatInfo": { "PinnedMessageTimestamps": [] } })),
            (None, None)
        );
        assert_eq!(
            pinned_chat(json!({ "ChatInfo": { "PinnedMessageTimestamps": "5" } })),
            (None, None),
            "not an array"
        );

        // The shared timestamp reader: integral floats and digit strings.
        let float =
            json!({ "PinnedMessageInfo": { "PinnedMessageTs": 3.0e15, "LastActionTsMcs": "41" } });
        assert_eq!(pinned_chat(float), (Some(3_000_000_000_000_000), Some(41)));
    }

    #[test]
    fn chat_pin_zero_and_negative_values_mean_none() {
        let zero = json!({ "PinnedMessageInfo": { "PinnedMessageTs": 0, "LastActionTsMcs": 0 } });
        assert_eq!(pinned_chat(zero), (None, None));
        let negative =
            json!({ "PinnedMessageInfo": { "PinnedMessageTs": -1, "LastActionTsMcs": -2 } });
        assert_eq!(pinned_chat(negative), (None, None));
        // A non-positive `PinnedMessageTs` falls back to the array.
        let fallback = json!({
            "PinnedMessageInfo": { "PinnedMessageTs": 0, "LastActionTsMcs": 9 },
            "ChatInfo": { "PinnedMessageTimestamps": [7] }
        });
        assert_eq!(pinned_chat(fallback), (Some(7), Some(9)));
    }

    #[test]
    fn chat_unpin_snapshot_keeps_the_action_timestamp() {
        let absent = json!({ "PinnedMessageInfo": { "LastActionTsMcs": 50 } });
        assert_eq!(pinned_chat(absent), (None, Some(50)));
        let zero = json!({ "PinnedMessageInfo": { "PinnedMessageTs": 0, "LastActionTsMcs": 50 } });
        assert_eq!(pinned_chat(zero), (None, Some(50)));
        let null =
            json!({ "PinnedMessageInfo": { "PinnedMessageTs": null, "LastActionTsMcs": 50 } });
        assert_eq!(pinned_chat(null), (None, Some(50)));
        // The action time belongs to `PinnedMessageInfo` only.
        let array_only =
            json!({ "ChatInfo": { "PinnedMessageTimestamps": [5], "LastActionTsMcs": 50 } });
        assert_eq!(pinned_chat(array_only), (Some(5), None));
    }

    #[test]
    fn chat_entry_keeps_the_pin_keys_in_raw() {
        let entry = json!({
            "ChatId": "c",
            "PinnedMessageInfo": { "PinnedMessageTs": 30, "LastActionTsMcs": 40 },
            "Messages": []
        });
        let chat = parse_chat(&entry).unwrap();
        assert_eq!(chat.raw["PinnedMessageInfo"]["PinnedMessageTs"], 30);
        assert!(chat.raw.get("Messages").is_none());
    }

    fn pin_push(pin: Json, info: Json) -> Json {
        json!({ "ClientMessage": { "Pin": pin }, "ServerMessageInfo": info })
    }

    #[test]
    fn pin_push_is_a_snapshot_of_the_pin() {
        let set = pin_push(
            json!({ "ChatId": "c", "Timestamp": 7 }),
            json!({ "Timestamp": 7, "LastEditTimestamp": 90, "Version": 90 }),
        );
        assert_eq!(
            decode_push(&set),
            Ok(PushEvent::PinChanged {
                chat: "c".into(),
                pinned: Some(7),
                at: Some(90)
            })
        );
        // A missing `Timestamp` means nothing is pinned; the action time still travels.
        let removed = pin_push(
            json!({ "ChatId": "c" }),
            json!({ "LastEditTimestamp": 91, "Version": 91 }),
        );
        assert_eq!(
            decode_push(&removed),
            Ok(PushEvent::PinChanged {
                chat: "c".into(),
                pinned: None,
                at: Some(91)
            })
        );
        for zero in [json!(0), json!(-4), json!(null), json!("x")] {
            let push = pin_push(
                json!({ "ChatId": "c", "Timestamp": zero }),
                json!({ "LastEditTimestamp": 92 }),
            );
            assert_eq!(
                decode_push(&push),
                Ok(PushEvent::PinChanged {
                    chat: "c".into(),
                    pinned: None,
                    at: Some(92)
                }),
                "{zero}"
            );
        }
        // Digit strings are read as every other timestamp.
        let string = pin_push(
            json!({ "ChatId": "c", "Timestamp": "7" }),
            json!({ "LastEditTimestamp": "90" }),
        );
        assert_eq!(
            decode_push(&string),
            Ok(PushEvent::PinChanged {
                chat: "c".into(),
                pinned: Some(7),
                at: Some(90)
            })
        );
    }

    #[test]
    fn pin_push_without_an_action_time_has_none() {
        let no_info = json!({ "ClientMessage": { "Pin": { "ChatId": "c", "Timestamp": 7 } } });
        assert_eq!(
            decode_push(&no_info),
            Ok(PushEvent::PinChanged {
                chat: "c".into(),
                pinned: Some(7),
                at: None
            })
        );
        // `Timestamp` is the pinned message's own timestamp, never the action time.
        for info in [
            json!({}),
            json!({ "Timestamp": 7 }),
            json!({ "Timestamp": 7, "LastEditTimestamp": null }),
            json!({ "LastEditTimestamp": "x", "Version": null }),
        ] {
            let push = pin_push(json!({ "ChatId": "c", "Timestamp": 7 }), info.clone());
            assert_eq!(
                decode_push(&push),
                Ok(PushEvent::PinChanged {
                    chat: "c".into(),
                    pinned: Some(7),
                    at: None
                }),
                "{info}"
            );
        }
        // A present action time is passed through as is (D1: "when present"); the engine compares it.
        for at in [0, -1] {
            let push = pin_push(
                json!({ "ChatId": "c", "Timestamp": 7 }),
                json!({ "LastEditTimestamp": at }),
            );
            assert_eq!(
                decode_push(&push),
                Ok(PushEvent::PinChanged {
                    chat: "c".into(),
                    pinned: Some(7),
                    at: Some(at)
                })
            );
        }
    }

    #[test]
    fn pin_push_action_time_is_last_edit_timestamp_not_the_message_timestamp() {
        // Research 0.2: `Timestamp` is the pinned message's own (older) timestamp.
        let set = pin_push(
            json!({ "ChatId": "c", "Timestamp": 7 }),
            json!({ "Timestamp": 7, "LastEditTimestamp": 900, "Version": 901 }),
        );
        assert_eq!(
            decode_push(&set),
            Ok(PushEvent::PinChanged {
                chat: "c".into(),
                pinned: Some(7),
                at: Some(900)
            })
        );
        // `Version` stands in only when `LastEditTimestamp` is missing.
        let version_only = pin_push(
            json!({ "ChatId": "c", "Timestamp": 7 }),
            json!({ "Timestamp": 7, "Version": 901 }),
        );
        assert_eq!(
            decode_push(&version_only),
            Ok(PushEvent::PinChanged {
                chat: "c".into(),
                pinned: Some(7),
                at: Some(901)
            })
        );
        // The unpin push has no `Timestamp` anywhere and still has the action time.
        let unpin = pin_push(
            json!({ "ChatId": "c" }),
            json!({ "LastEditTimestamp": 902, "Version": 902 }),
        );
        assert_eq!(
            decode_push(&unpin),
            Ok(PushEvent::PinChanged {
                chat: "c".into(),
                pinned: None,
                at: Some(902)
            })
        );
    }

    #[test]
    fn pin_push_without_a_chat_is_ignored() {
        for pin in [
            json!({}),
            json!({ "Timestamp": 7 }),
            json!({ "ChatId": "" }),
        ] {
            let push = pin_push(pin.clone(), json!({ "Timestamp": 90 }));
            assert_eq!(
                decode_push(&push),
                Ok(PushEvent::Ignored { kind: "Pin".into() }),
                "{pin}"
            );
        }
    }

    #[test]
    fn other_chat_changing_pushes_stay_chat_changed() {
        for kind in [
            "SeenMarker",
            "ClearUserHistory",
            "StateSync",
            "ChatApproval",
        ] {
            let mut client = json!({});
            client[kind] = json!({ "ChatId": "c" });
            let push = json!({ "ClientMessage": client, "ServerMessageInfo": {} });
            assert_eq!(
                decode_push(&push),
                Ok(PushEvent::ChatChanged { chat: "c".into() }),
                "{kind}"
            );
        }
    }

    #[test]
    fn history_page_is_sorted_and_flags_the_start() {
        let row = |ts: i64| json!({ "ServerMessage": msg(json!({ "ChatId": "c", "Text": { "MessageText": "m" } }), json!({ "Timestamp": ts })) });
        let body = json!({ "Chats": [{ "ChatId": "c", "Messages": [row(30), row(10), row(20), row(20), { "ServerMessage": {} }] }] });
        let page = parse_history(&body, "c", 50).unwrap();
        assert_eq!(
            page.messages
                .iter()
                .map(|m| m.timestamp)
                .collect::<Vec<_>>(),
            [10, 20, 30]
        );
        assert_eq!(page.skipped, 1);
        assert!(page.reached_start);
        // A full page does not prove the start was reached.
        assert!(!parse_history(&body, "c", 5).unwrap().reached_start);
        // Chat omitted from the reply: empty history.
        let empty = parse_history(&json!({ "Chats": [] }), "c", 50).unwrap();
        assert!(empty.messages.is_empty() && empty.reached_start);
    }

    #[test]
    fn history_errors_follow_the_status() {
        assert!(matches!(
            parse_history(&json!({ "Status": 4 }), "c", 50),
            Err(ProtoError::Protocol(_))
        ));
        let entry = json!({ "Chats": [{ "ChatId": "c", "Status": 4 }] });
        assert!(matches!(
            parse_history(&entry, "c", 50),
            Err(ProtoError::Protocol(_))
        ));
        assert_eq!(
            parse_history(&json!({ "Status": 6 }), "c", 50),
            Err(ProtoError::SessionExpired)
        );
    }

    #[test]
    fn chat_list_filters_namespaces_and_clamps_unread() {
        let body = json!({ "Chats": [
            { "ChatId": "a_b", "PrivateChatInfo": {}, "PartnerInfo": { "Guid": "b", "DisplayName": "Boris" }, "LastSeqNo": 3, "LastSeenByMeSeqNo": 5 },
            { "ChatId": "95/0/x", "ChatInfo": { "Name": "hidden" } },
            { "ChatId": "5/0/x", "ChatInfo": { "Name": "hidden too" } },
            { "ChatId": "22/0/x", "ChatInfo": { "Name": "meeting" } },
            { "ChatId": "0/0/broken", "Status": 4 },
            { "Chats": "no id" },
        ] });
        let chats = parse_chat_list(&body, &DEFAULT_EXCLUDED_NAMESPACES).unwrap();
        assert_eq!(
            chats.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
            ["a_b", "22/0/x"]
        );
        assert_eq!(chats[0].unread, 0);
        assert_eq!(chats[0].partner_guid.as_deref(), Some("b"));
        assert_eq!(parse_chat_list(&json!({}), &[]).unwrap(), vec![]);
        assert!(parse_chat_list(&json!({ "Chats": 1 }), &[]).is_err());
    }

    #[test]
    fn users_accept_both_casings_and_numeric_uids() {
        let data = json!({ "users": [
            { "guid": "g1", "display_name": "Ivan", "avatar_id": "a1", "uid": 4001 },
            { "Guid": "g2", "PublicName": "Olga", "Uid": "7" },
            { "display_name": "no guid" },
        ] });
        let users = parse_users(&data).unwrap();
        assert_eq!(users.len(), 2);
        assert_eq!(
            users[0],
            WireUser {
                guid: "g1".into(),
                display_name: Some("Ivan".into()),
                avatar_id: Some("a1".into()),
                uid: Some("4001".into())
            }
        );
        assert_eq!(users[1].display_name.as_deref(), Some("Olga"));
        assert_eq!(users[1].uid.as_deref(), Some("7"));
        assert_eq!(parse_users(&json!([{ "guid": "g" }])).unwrap().len(), 1);
        assert!(parse_users(&json!({})).is_err());
    }

    fn card(user: Json) -> Option<WireUserCard> {
        parse_user_card(&json!({ "users": [user] }), "g").unwrap()
    }

    #[test]
    fn a_card_with_only_a_name_and_a_guid_has_every_other_line_absent() {
        assert_eq!(
            card(json!({ "guid": "g", "display_name": "<name>" })),
            Some(WireUserCard {
                guid: "g".into(),
                display_name: Some("<name>".into()),
                avatar_id: None,
                position: None,
                department: None,
                email: None,
                nickname: None,
                deleted: false,
            })
        );
    }

    #[test]
    fn card_blank_strings_are_absent_and_the_name_falls_back_to_the_public_name() {
        let found = card(json!({
            "guid": "g", "display_name": "  ", "public_name": " <name> ", "avatar_id": "",
            "nickname": " \t", "email": "",
            "employee_info": { "position": " ", "department": { "name": "" } },
            "contacts": [{ "type": "email", "value": " ", "default": true }],
        }))
        .unwrap();
        assert_eq!(found.display_name.as_deref(), Some("<name>"));
        assert_eq!(
            (
                found.avatar_id,
                found.position,
                found.department,
                found.email,
                found.nickname
            ),
            (None, None, None, None, None)
        );
    }

    #[test]
    fn card_email_takes_the_default_contact_else_the_first_ignores_other_types_else_the_top_level()
    {
        let email = |user: Json| card(user).unwrap().email;
        let both = json!([
            { "type": "email", "value": "<first>" },
            { "type": "email", "value": "<second>", "default": true },
        ]);
        assert_eq!(
            email(json!({ "guid": "g", "contacts": both, "email": "<top>" })).as_deref(),
            Some("<second>")
        );
        let none_default = json!([
            { "type": "email", "value": "<first>", "default": false },
            { "type": "email", "value": "<second>" },
        ]);
        assert_eq!(
            email(json!({ "guid": "g", "contacts": none_default })).as_deref(),
            Some("<first>")
        );
        let phone_first = json!([
            { "type": "phone", "value": "<phone>", "default": true },
            { "type": "email", "value": "<email>" },
        ]);
        assert_eq!(
            email(json!({ "guid": "g", "contacts": phone_first })).as_deref(),
            Some("<email>")
        );
        let phone_only = json!([{ "type": "phone", "value": "<phone>", "default": true }]);
        assert_eq!(
            email(json!({ "guid": "g", "contacts": phone_only, "email": " <top> " })).as_deref(),
            Some("<top>")
        );
        assert_eq!(email(json!({ "guid": "g", "contacts": [] })), None);
    }

    #[test]
    fn card_employment_prefers_employee_info_then_the_first_employees_info() {
        let employment = |position: &str, department: &str| json!({ "position": position, "department": { "name": department } });
        let both = card(json!({
            "guid": "g",
            "employee_info": employment("<a>", "<dept-a>"),
            "employees_info": [employment("<b>", "<dept-b>"), employment("<c>", "<dept-c>")],
        }))
        .unwrap();
        assert_eq!(
            (both.position.as_deref(), both.department.as_deref()),
            (Some("<a>"), Some("<dept-a>"))
        );
        let list_only = card(json!({
            "guid": "g",
            "employees_info": [employment("<b>", "<dept-b>"), employment("<c>", "<dept-c>")],
        }))
        .unwrap();
        assert_eq!(
            (
                list_only.position.as_deref(),
                list_only.department.as_deref()
            ),
            (Some("<b>"), Some("<dept-b>"))
        );
        let neither = card(json!({ "guid": "g", "employees_info": [] })).unwrap();
        assert_eq!((neither.position, neither.department), (None, None));
    }

    #[test]
    fn card_deleted_is_the_account_flag_only_and_the_lines_are_still_decoded() {
        let employment_removed = card(json!({
            "guid": "g",
            "employee_info": { "deleted": true, "position": "<position>" },
        }))
        .unwrap();
        assert!(!employment_removed.deleted);
        assert_eq!(employment_removed.position.as_deref(), Some("<position>"));

        let deleted = card(json!({
            "guid": "g", "account_deleted": true, "display_name": "<name>", "public_name": "",
            "employee_info": { "deleted": true, "position": "<position>" },
            "contacts": [{ "type": "email", "value": "<email>", "default": true }],
        }))
        .unwrap();
        assert!(deleted.deleted);
        assert_eq!(deleted.display_name.as_deref(), Some("<name>"));
        assert_eq!(deleted.position.as_deref(), Some("<position>"));
        assert_eq!(deleted.email.as_deref(), Some("<email>"));
        assert!(
            !card(json!({ "guid": "g", "account_deleted": false }))
                .unwrap()
                .deleted
        );
    }

    #[test]
    fn card_nickname_is_read_from_the_top_level_only() {
        let nested = card(json!({
            "guid": "g",
            "employees_info": [{ "nickname": "<nested>" }],
            "employee_info": { "nickname": "<nested>" },
        }))
        .unwrap();
        assert_eq!(nested.nickname, None);
        let top = card(json!({ "guid": "g", "nickname": "<nickname>" })).unwrap();
        assert_eq!(top.nickname.as_deref(), Some("<nickname>"));
    }

    #[test]
    fn card_picks_the_entry_of_the_asked_guid_and_reads_a_missing_one_as_none() {
        let data = json!({ "users": [
            { "guid": "other", "display_name": "<other>" },
            { "guid": "g", "display_name": "<name>" },
        ] });
        let found = parse_user_card(&data, "g").unwrap().unwrap();
        assert_eq!(found.display_name.as_deref(), Some("<name>"));
        let only_other = json!({ "users": [{ "guid": "other", "display_name": "<other>" }] });
        assert_eq!(parse_user_card(&only_other, "g"), Ok(None));
        assert_eq!(parse_user_card(&json!({ "users": [] }), "g"), Ok(None));
    }

    #[test]
    fn card_needs_a_users_array_and_snake_case_keys() {
        assert!(matches!(
            parse_user_card(&json!({}), "g"),
            Err(ProtoError::Protocol(_))
        ));
        assert!(parse_user_card(&json!({ "users": "x" }), "g").is_err());
        // A bare array is not the shape of this reply (unlike `parse_users`).
        assert!(parse_user_card(&json!([{ "guid": "g" }]), "g").is_err());
        // PascalCase (the socket's casing) is not accepted: no entry has a `guid`.
        let pascal = json!({ "users": [{ "Guid": "g", "DisplayName": "<name>" }] });
        assert_eq!(parse_user_card(&pascal, "g"), Ok(None));
        let mixed = card(json!({ "guid": "g", "DisplayName": "<name>", "AvatarId": "a" })).unwrap();
        assert_eq!((mixed.display_name, mixed.avatar_id), (None, None));
    }

    #[test]
    fn members_default_to_the_member_role_and_keep_unknown_roles_and_ignore_groups_and_departments()
    {
        let data = json!({
            "users": [
                { "guid": "g1", "display_name": "Ivan", "role": "admin", "avatar_id": "a1" },
                { "guid": "g2", "public_name": "Olga" },
                { "guid": "g3", "role": "subscriber", "account_deleted": true },
                { "guid": "g4", "role": "member", "account_deleted": false },
                { "display_name": "no guid" },
                "not an object",
            ],
            "groups": [{ "anything": 1 }, "any shape"],
            "departments": { "not": "an array" },
        });
        let members = parse_members(&data).unwrap();
        assert_eq!(members.skipped, 2);
        let roles: Vec<_> = members
            .users
            .iter()
            .map(|u| (u.guid.as_str(), u.role.clone(), u.deleted))
            .collect();
        assert_eq!(
            roles,
            [
                ("g1", WireMemberRole::Admin, false),
                ("g2", WireMemberRole::Member, false),
                ("g3", WireMemberRole::Other("subscriber".into()), true),
                ("g4", WireMemberRole::Member, false),
            ]
        );
        assert_eq!(members.users[1].display_name.as_deref(), Some("Olga"));
        assert_eq!(members.users[0].avatar_id.as_deref(), Some("a1"));
        let bare = parse_members(&json!({ "users": [] })).unwrap();
        assert_eq!((bare.users.len(), bare.skipped), (0, 0));
        assert!(parse_members(&json!({})).is_err());
        assert!(parse_members(&json!({ "users": 1 })).is_err());
    }

    #[test]
    fn profile_reads_the_name_the_avatar_and_a_non_blank_status_text() {
        let reply = |status: Json| {
            json!({
                "UserInfo": { "Guid": "g", "DisplayName": "Ivan", "PublicName": "ivan", "AvatarId": "av" },
                "UserStatusInfo": { "Timestamp": 1, "UserStatus": status },
            })
        };
        let unset = parse_profile(&reply(json!({}))).unwrap();
        assert_eq!(
            unset,
            WireProfile {
                guid: Some("g".into()),
                name: Some("Ivan".into()),
                avatar_id: Some("av".into()),
                status_text: None
            }
        );
        let custom = |text: Json| json!({ "Availability": "Away", "CustomStatus": { "Emoji": "x", "Text": text } });
        let set = parse_profile(&reply(custom(json!("On leave")))).unwrap();
        assert_eq!(set.status_text.as_deref(), Some("On leave"));
        assert_eq!(
            parse_profile(&reply(custom(json!("  "))))
                .unwrap()
                .status_text,
            None
        );
        assert_eq!(
            parse_profile(&reply(custom(json!(5)))).unwrap().status_text,
            None
        );
        assert_eq!(
            parse_profile(&reply(json!({ "Availability": "Away" })))
                .unwrap()
                .status_text,
            None,
            "no CustomStatus is no status"
        );
        assert_eq!(
            parse_profile(&reply(json!({ "CustomStatus": "text" })))
                .unwrap()
                .status_text,
            None
        );
        for wrong in [
            json!({ "text": "On leave" }),
            json!({ "Text": "Pascal" }),
            json!({ "CustomStatus": { "text": "lower" } }),
        ] {
            assert_eq!(
                parse_profile(&reply(wrong)).unwrap().status_text,
                None,
                "only CustomStatus.Text is a status"
            );
        }

        let bare = parse_profile(&json!({ "UserInfo": { "PublicName": "ivan" } })).unwrap();
        assert_eq!(
            (
                bare.name.as_deref(),
                bare.guid,
                bare.avatar_id,
                bare.status_text
            ),
            (Some("ivan"), None, None, None)
        );
        assert!(parse_profile(&json!({})).is_err());
        assert!(parse_profile(&json!({ "UserInfo": null })).is_err());
        assert_eq!(
            parse_profile(&json!({ "Status": 6 })),
            Err(ProtoError::SessionExpired)
        );
    }

    fn status_reply(user_status: Json) -> Json {
        json!({
            "UserInfo": { "Guid": "g" },
            "UserStatusInfo": { "Timestamp": 1_795_000_000_000_000_i64, "UserStatus": user_status },
            "CurrentTime": 1_795_000_001_000_000_i64,
        })
    }

    #[test]
    fn an_unset_own_status_is_no_status() {
        use crate::write::{Availability, Notifications};
        let body =
            json!({ "UserStatusInfo": { "Timestamp": 5, "UserStatus": {} }, "CurrentTime": 9 });
        assert_eq!(
            parse_own_status(&body).unwrap(),
            WireOwnStatus {
                availability: Availability::Default,
                notifications: Notifications::Enabled,
                duration_secs: None,
                custom: None,
                set_at_micros: Some(5),
                server_time_micros: Some(9),
            }
        );
    }

    #[test]
    fn a_set_own_status_is_read_field_by_field() {
        use crate::write::{Availability, CustomStatus, Notifications};
        use std::num::NonZeroU32;
        let set = parse_own_status(&status_reply(json!({
            "Availability": 1,
            "NotificationMode": 1,
            "Duration": 1800,
            "CustomStatus": { "Text": "On leave", "Emoji": "x", "IconName": "i", "Localizations": [] },
        })))
        .unwrap();
        assert_eq!(
            set,
            WireOwnStatus {
                availability: Availability::Away,
                notifications: Notifications::Disabled,
                duration_secs: NonZeroU32::new(1800),
                custom: Some(CustomStatus {
                    text: "On leave".into(),
                    emoji: "x".into()
                }),
                set_at_micros: Some(1_795_000_000_000_000),
                server_time_micros: Some(1_795_000_001_000_000),
            }
        );
        for (code, availability) in [
            (0, Availability::Default),
            (1, Availability::Away),
            (2, Availability::Busy),
            (3, Availability::DoNotDisturb),
        ] {
            let status = parse_own_status(&status_reply(json!({ "Availability": code }))).unwrap();
            assert_eq!(status.availability, availability, "{code}");
        }
    }

    #[test]
    fn an_availability_outside_zero_to_three_or_of_another_kind_is_default() {
        use crate::write::Availability;
        for availability in [
            json!(4),
            json!(-1),
            json!(99),
            json!("Away"),
            json!("1"),
            json!(1.5),
            json!(null),
            json!([1]),
        ] {
            let status =
                parse_own_status(&status_reply(json!({ "Availability": availability }))).unwrap();
            assert_eq!(status.availability, Availability::Default, "{availability}");
        }
        let missing = parse_own_status(&status_reply(json!({ "Duration": 60 }))).unwrap();
        assert_eq!(missing.availability, Availability::Default);
    }

    #[test]
    fn only_a_non_blank_text_makes_a_custom_status() {
        use crate::write::CustomStatus;
        for custom in [
            json!({ "Text": "", "Emoji": "x" }),
            json!({ "Text": "   ", "Emoji": "x" }),
            json!({ "Emoji": "x" }),
            json!({ "Text": 5, "Emoji": "x" }),
            json!({ "Text": null }),
            json!("text"),
            json!(null),
            json!({}),
        ] {
            let status =
                parse_own_status(&status_reply(json!({ "CustomStatus": custom }))).unwrap();
            assert_eq!(status.custom, None, "{custom}");
        }
        let without_emoji = parse_own_status(&status_reply(
            json!({ "CustomStatus": { "Text": " Lunch " } }),
        ))
        .unwrap();
        assert_eq!(
            without_emoji.custom,
            Some(CustomStatus {
                text: " Lunch ".into(),
                emoji: String::new()
            }),
            "the text is kept as the server sent it"
        );
        let none = parse_own_status(&status_reply(json!({ "Availability": 2 }))).unwrap();
        assert_eq!(none.custom, None);
    }

    #[test]
    fn the_duration_is_whole_seconds_and_zero_or_unusable_is_no_end() {
        use std::num::NonZeroU32;
        let duration = |value: Json| {
            parse_own_status(&status_reply(json!({ "Duration": value })))
                .unwrap()
                .duration_secs
        };
        assert_eq!(duration(json!(1800)), NonZeroU32::new(1800));
        assert_eq!(duration(json!(1)), NonZeroU32::new(1));
        assert_eq!(
            duration(json!(4_294_967_295_u64)),
            NonZeroU32::new(u32::MAX)
        );
        for none in [
            json!(0),
            json!(-60),
            json!(null),
            json!("x"),
            json!(4_294_967_296_u64),
        ] {
            assert_eq!(duration(none.clone()), None, "{none}");
        }
        let absent = parse_own_status(&status_reply(json!({}))).unwrap();
        assert_eq!(absent.duration_secs, None);
    }

    #[test]
    fn notifications_are_off_only_for_mode_one() {
        use crate::write::Notifications;
        let mode = |value: Json| {
            parse_own_status(&status_reply(json!({ "NotificationMode": value })))
                .unwrap()
                .notifications
        };
        assert_eq!(mode(json!(1)), Notifications::Disabled);
        for on in [json!(0), json!(2), json!("1"), json!(null)] {
            assert_eq!(mode(on.clone()), Notifications::Enabled, "{on}");
        }
        let absent = parse_own_status(&status_reply(json!({}))).unwrap();
        assert_eq!(absent.notifications, Notifications::Enabled);
    }

    #[test]
    fn an_own_status_reply_without_its_status_object_is_an_error_not_no_status() {
        let no_timestamp = parse_own_status(&json!({ "UserStatusInfo": { "UserStatus": {} } }));
        assert_eq!(no_timestamp.unwrap().set_at_micros, None);
        for body in [
            json!({}),
            json!({ "UserInfo": { "Guid": "g" } }),
            json!({ "UserStatusInfo": null }),
            json!({ "UserStatusInfo": [] }),
            json!({ "UserStatusInfo": { "Timestamp": 1 } }),
            json!({ "UserStatusInfo": { "UserStatus": null } }),
            json!({ "UserStatusInfo": { "UserStatus": [] } }),
            json!({ "UserStatusInfo": { "UserStatus": "away" } }),
        ] {
            assert!(
                matches!(parse_own_status(&body), Err(ProtoError::Protocol(_))),
                "{body}"
            );
        }
        assert_eq!(
            parse_own_status(&json!({ "Status": 6 })),
            Err(ProtoError::SessionExpired)
        );
        assert!(matches!(
            parse_own_status(&json!({ "Status": 4, "Details": "no" })),
            Err(ProtoError::Protocol(m)) if m.contains("ENTITY_NOT_FOUND")
        ));
    }

    #[test]
    fn own_status_debug_names_neither_text_nor_emoji() {
        let status = parse_own_status(&status_reply(json!({
            "CustomStatus": { "Text": "sentinel-text", "Emoji": "sentinel-emoji" }
        })))
        .unwrap();
        let debug = format!("{status:?}");
        assert!(!debug.contains("sentinel"), "{debug}");
    }

    fn status_entry(guid: Option<&str>, timestamp: i64, client: Json) -> Json {
        let mut info = json!({ "Timestamp": timestamp });
        if let Some(guid) = guid {
            info["From"] = json!({ "Guid": guid });
        }
        json!({ "ServerMessageInfo": info, "ClientMessage": client })
    }

    #[test]
    fn the_status_subscription_reply_is_read_with_the_same_reader_as_whoami() {
        use crate::write::{Availability, Notifications};
        let user_status = json!({
            "Availability": 2,
            "NotificationMode": 1,
            "Duration": 600,
            "CustomStatus": { "Text": "Focus", "Emoji": "x" },
        });
        let reply = json!({
            "LastMessages": [
                status_entry(Some("g1"), 10, json!({ "UserStatus": user_status })),
                // A cleared status is `{}`: an entry, and "no status".
                status_entry(Some("g2"), 20, json!({ "UserStatus": {} })),
                // Other kinds of message are not statuses.
                status_entry(Some("g3"), 30, json!({ "Heartbeat": { "Type": 2 } })),
                // No author: nothing to attribute it to.
                status_entry(None, 40, json!({ "UserStatus": { "Availability": 1 } })),
            ],
            "CurrentTime": 99,
        });
        let entries = parse_status_subscription(&reply).unwrap();
        assert_eq!(
            entries.iter().map(|e| e.guid.as_str()).collect::<Vec<_>>(),
            ["g1", "g2"]
        );
        // The same reader: a whoami with that status, timestamp and clock gives the same value.
        let mut whoami = status_reply(user_status);
        whoami["UserStatusInfo"]["Timestamp"] = json!(10);
        whoami["CurrentTime"] = json!(99);
        assert_eq!(entries[0].status, parse_own_status(&whoami).unwrap());
        assert_eq!(entries[0].status.availability, Availability::Busy);
        assert_eq!(entries[0].status.notifications, Notifications::Disabled);
        assert_eq!(entries[0].status.set_at_micros, Some(10));
        assert_eq!(entries[1].status.availability, Availability::Default);
        assert_eq!(entries[1].status.custom, None);
        assert_eq!(entries[1].status.set_at_micros, Some(20));
        assert!(
            entries
                .iter()
                .all(|e| e.status.server_time_micros == Some(99))
        );
    }

    #[test]
    fn the_reply_clock_is_kept_when_it_is_an_integer_and_is_none_otherwise() {
        let own = |clock: Option<Json>| {
            let mut body = status_reply(json!({ "Availability": 1 }));
            match clock {
                Some(value) => body["CurrentTime"] = value,
                None => {
                    body.as_object_mut().unwrap().remove("CurrentTime");
                }
            }
            parse_own_status(&body).unwrap()
        };
        let subscription = |clock: Option<Json>| {
            let mut body = json!({
                "LastMessages": [
                    status_entry(Some("g1"), 10, json!({ "UserStatus": { "Availability": 1 } })),
                    status_entry(Some("g2"), 20, json!({ "UserStatus": {} })),
                ],
            });
            if let Some(value) = clock {
                body["CurrentTime"] = value;
            }
            parse_status_subscription(&body).unwrap()
        };
        assert_eq!(
            own(Some(json!(1_795_000_001_000_000_i64))).server_time_micros,
            Some(1_795_000_001_000_000)
        );
        assert!(
            subscription(Some(json!(77)))
                .iter()
                .all(|e| e.status.server_time_micros == Some(77))
        );
        for unusable in [
            json!("x"),
            json!("77"),
            json!(1.5),
            json!(77.0),
            json!(null),
            json!([1]),
            json!({}),
        ] {
            assert_eq!(
                own(Some(unusable.clone())).server_time_micros,
                None,
                "{unusable}"
            );
            assert!(
                subscription(Some(unusable.clone()))
                    .iter()
                    .all(|e| e.status.server_time_micros.is_none()),
                "{unusable}"
            );
        }
        assert_eq!(own(None).server_time_micros, None);
        assert!(
            subscription(None)
                .iter()
                .all(|e| e.status.server_time_micros.is_none())
        );
        // The clock is not the status's own time: both stay as the reply gave them.
        assert_eq!(
            own(Some(json!(5))).set_at_micros,
            Some(1_795_000_000_000_000)
        );
    }

    #[test]
    fn a_status_subscription_without_entries_is_empty_and_a_malformed_one_is_an_error() {
        for body in [
            json!({}),
            json!({ "CurrentTime": 1 }),
            json!({ "LastMessages": [], "CurrentTime": 1 }),
            json!({ "LastMessages": null }),
        ] {
            assert_eq!(parse_status_subscription(&body).unwrap(), vec![], "{body}");
        }
        assert!(matches!(
            parse_status_subscription(&json!({ "LastMessages": 7 })),
            Err(ProtoError::Protocol(m)) if m.contains("LastMessages")
        ));
        assert_eq!(
            parse_status_subscription(&json!({ "Status": 6 })),
            Err(ProtoError::SessionExpired)
        );
    }

    #[test]
    fn sender_falls_back_to_custom_from() {
        let m = msg(
            json!({ "ChatId": "c" }),
            json!({ "Timestamp": 1, "CustomFrom": { "DisplayName": "Channel", "AvatarId": "av" } }),
        );
        let from = parse_server_message(&m, None).unwrap().from.unwrap();
        assert_eq!(
            (
                from.guid,
                from.display_name.as_deref(),
                from.avatar_id.as_deref()
            ),
            (None, Some("Channel"), Some("av"))
        );
    }

    #[test]
    fn payload_id_of_an_own_send_survives_decoding() {
        let echo = msg(
            json!({ "ChatId": "c", "PayloadId": "f2e6b568-c3ce-489d-e28c8f1d", "Text": { "MessageText": "hi" } }),
            json!({ "Timestamp": 5, "From": { "Guid": "me" } }),
        );
        let Ok(PushEvent::MessageUpserted(m)) = decode_push(&echo) else {
            panic!("echo")
        };
        assert_eq!(m.payload_id.as_deref(), Some("f2e6b568-c3ce-489d-e28c8f1d"));
        let plain = msg(json!({ "ChatId": "c" }), json!({ "Timestamp": 5 }));
        assert_eq!(parse_server_message(&plain, None).unwrap().payload_id, None);
        // A system message has no `Plain` and therefore no payload id.
        let system = json!({ "ClientMessage": { "SystemMessage": { "ChatId": "c" } }, "ServerMessageInfo": { "Timestamp": 5 } });
        assert_eq!(
            parse_server_message(&system, None).unwrap().payload_id,
            None
        );
    }

    #[test]
    fn typing_push_names_the_typist_and_may_carry_a_timeout() {
        let info = json!({ "From": { "Guid": "g1", "DisplayName": "Anna" }, "Timestamp": 7 });
        let typing = |inner: Json| json!({ "ClientMessage": { "Typing": inner }, "ServerMessageInfo": info });
        assert_eq!(
            decode_push(&typing(json!({ "ChatId": "c" }))),
            Ok(PushEvent::Typing {
                chat: "c".into(),
                user: "g1".into(),
                name: Some("Anna".into()),
                timeout_secs: None
            })
        );
        assert_eq!(
            decode_push(&typing(json!({ "ChatId": "c", "TimeoutSeconds": 6 }))),
            Ok(PushEvent::Typing {
                chat: "c".into(),
                user: "g1".into(),
                name: Some("Anna".into()),
                timeout_secs: Some(6)
            })
        );
        // Without a typist there is nobody to show.
        let anonymous = json!({ "ClientMessage": { "Typing": { "ChatId": "c" } }, "ServerMessageInfo": { "Timestamp": 7 } });
        assert_eq!(
            decode_push(&anonymous),
            Ok(PushEvent::Ignored {
                kind: "Typing".into()
            })
        );
    }

    #[test]
    fn history_row_siblings_fill_the_reactions() {
        let mut row = msg(
            json!({ "ChatId": "c", "Text": { "MessageText": "hi" } }),
            json!({ "Timestamp": 5 }),
        );
        assert_eq!(
            parse_server_message(&row, None).unwrap().reactions,
            None,
            "no sibling: no reaction state"
        );

        row["Reactions"] = json!([{ "Type": 100101, "Count": 2 }, { "Type": 7, "Count": 1 }]);
        row["ReactionsVersion"] = json!(4);
        row["RecentUserReactions"] =
            json!([{ "Timestamp": 9, "Type": 100101, "UserInfo": { "Guid": "g1" } }]);
        let reactions = parse_server_message(&row, None).unwrap().reactions.unwrap();
        assert_eq!(
            reactions,
            WireReactions {
                counts: vec![
                    WireReactionCount {
                        code: 100101,
                        count: 2
                    },
                    WireReactionCount { code: 7, count: 1 }
                ],
                version: Some(4),
                recent: vec![WireReactor {
                    user: Some("g1".into()),
                    code: 100101,
                    timestamp: Some(9)
                }],
            }
        );

        // Any single sibling is enough to carry state; a version alone means "all removed".
        let mut only_version = msg(json!({ "ChatId": "c" }), json!({ "Timestamp": 5 }));
        only_version["ReactionsVersion"] = json!(6);
        let reactions = parse_server_message(&only_version, None)
            .unwrap()
            .reactions
            .unwrap();
        assert_eq!(
            (
                reactions.counts.len(),
                reactions.version,
                reactions.recent.len()
            ),
            (0, Some(6), 0)
        );

        // The same rows come out of a history page.
        let body = json!({ "Chats": [{ "ChatId": "c", "Messages": [{ "ServerMessage": row }] }] });
        assert_eq!(
            parse_history(&body, "c", 50).unwrap().messages[0]
                .reactions
                .as_ref()
                .unwrap()
                .version,
            Some(4)
        );
    }

    #[test]
    fn zero_counts_and_untyped_entries_are_dropped() {
        let mut row = msg(json!({ "ChatId": "c" }), json!({ "Timestamp": 5 }));
        row["Reactions"] = json!([
            { "Type": 1, "Count": 0 },
            { "Count": 3 },
            { "Type": 2 },
            { "Type": 3, "Count": -1 },
            { "Type": 4, "Count": 5 },
        ]);
        row["RecentUserReactions"] = json!([
            { "Timestamp": 1, "UserInfo": { "Guid": "g" } },
            { "Type": 4, "UserInfo": {} },
        ]);
        let reactions = parse_server_message(&row, None).unwrap().reactions.unwrap();
        assert_eq!(
            reactions.counts,
            vec![WireReactionCount { code: 4, count: 5 }]
        );
        assert_eq!(
            reactions.recent,
            vec![WireReactor {
                user: None,
                code: 4,
                timestamp: None
            }]
        );
    }

    #[test]
    fn reaction_push_names_the_target_actor_and_action() {
        let push = |reaction: Json, info: Json| {
            json!({
                "ClientMessage": { "Reaction": reaction },
                "Reactions": [{ "Type": 9, "Count": 1 }],
                "ReactionsVersion": 2,
                "ServerMessageInfo": info,
            })
        };
        let reactions = WireReactions {
            counts: vec![WireReactionCount { code: 9, count: 1 }],
            version: Some(2),
            recent: vec![],
        };
        let event = |action, code| PushEvent::Reaction {
            chat: "c".into(),
            timestamp: 5,
            actor: Some("g1".into()),
            action,
            code,
            reactions: reactions.clone(),
        };
        let from = json!({ "From": { "Guid": "g1" }, "Timestamp": 8 });
        assert_eq!(
            decode_push(&push(
                json!({ "ChatId": "c", "Timestamp": 5, "Type": 9, "Action": 2 }),
                from.clone()
            )),
            Ok(event(Some(ReactionAction::Replace), Some(9)))
        );
        assert_eq!(
            decode_push(&push(
                json!({ "ChatId": "c", "Timestamp": 5, "Action": 1 }),
                from.clone()
            )),
            Ok(event(Some(ReactionAction::Remove), None))
        );
        assert_eq!(
            decode_push(&push(
                json!({ "ChatId": "c", "Timestamp": 5, "Type": 9, "Action": 7 }),
                from.clone()
            )),
            Ok(event(Some(ReactionAction::Other(7)), Some(9)))
        );
        assert_eq!(
            decode_push(&push(json!({ "ChatId": "c", "Timestamp": 5 }), from)),
            Ok(event(None, None))
        );

        // The target falls back to the push's own timestamp; the actor may be unknown.
        let anonymous = push(json!({ "ChatId": "c" }), json!({ "Timestamp": 5 }));
        assert!(matches!(
            decode_push(&anonymous),
            Ok(PushEvent::Reaction {
                timestamp: 5,
                actor: None,
                ..
            })
        ));
    }

    #[test]
    fn reaction_push_without_an_address_is_ignored() {
        let info = json!({ "From": { "Guid": "g1" } });
        let ignored = || {
            Ok(PushEvent::Ignored {
                kind: "Reaction".into(),
            })
        };
        let no_chat = json!({ "ClientMessage": { "Reaction": { "Timestamp": 5, "Action": 2, "Type": 9 } }, "ServerMessageInfo": info });
        assert_eq!(decode_push(&no_chat), ignored());
        let no_timestamp = json!({ "ClientMessage": { "Reaction": { "ChatId": "c", "Action": 2, "Type": 9 } }, "ServerMessageInfo": info });
        assert_eq!(decode_push(&no_timestamp), ignored());
        assert_eq!(
            decode_push(&json!({ "ClientMessage": { "Reaction": {} } })),
            ignored()
        );
    }

    fn reactor_entry(guid: &str, code: i64, at: i64) -> Json {
        json!({
            "Type": code,
            "Timestamp": at,
            "UserInfo": { "Guid": guid, "DisplayName": format!("name-{guid}"), "AvatarId": format!("av/{guid}") },
        })
    }

    #[test]
    fn reactors_page_keeps_server_order_and_every_field() {
        let body = json!({ "UserReactions": [
            reactor_entry("g2", 100101, 30),
            reactor_entry("g1", 7, 20),
            { "Type": 9, "Timestamp": 10, "UserInfo": { "Guid": "g3", "PublicName": "pub" } },
        ] });
        let page = parse_reactors(&body).unwrap();
        assert_eq!(
            page,
            WireReactors {
                entries: vec![
                    WireReactorEntry {
                        guid: "g2".into(),
                        display_name: Some("name-g2".into()),
                        avatar_id: Some("av/g2".into()),
                        code: 100101,
                        timestamp: Some(30),
                    },
                    WireReactorEntry {
                        guid: "g1".into(),
                        display_name: Some("name-g1".into()),
                        avatar_id: Some("av/g1".into()),
                        code: 7,
                        timestamp: Some(20),
                    },
                    WireReactorEntry {
                        guid: "g3".into(),
                        display_name: Some("pub".into()),
                        avatar_id: None,
                        code: 9,
                        timestamp: Some(10),
                    },
                ],
                skipped: 0,
                raw: 3,
                oldest: Some(10),
            }
        );
    }

    #[test]
    fn reactors_page_without_the_key_is_empty() {
        for body in [
            json!({}),
            json!({ "UserReactions": null }),
            json!({ "UserReactions": [] }),
        ] {
            assert_eq!(
                parse_reactors(&body).unwrap(),
                WireReactors {
                    entries: vec![],
                    skipped: 0,
                    raw: 0,
                    oldest: None,
                }
            );
        }
    }

    #[test]
    fn reactors_without_identity_are_skipped_but_still_bound_the_page() {
        // The oldest entry is the malformed one: the cursor must still move to its timestamp.
        let body = json!({ "UserReactions": [
            reactor_entry("g1", 1, 30),
            { "Timestamp": 20, "UserInfo": { "Guid": "g2" } },
            { "Type": 1, "Timestamp": 10, "UserInfo": { "DisplayName": "x" } },
            { "Type": 1, "Timestamp": 15 },
            "garbage",
        ] });
        let page = parse_reactors(&body).unwrap();
        assert_eq!(
            page.entries
                .iter()
                .map(|e| e.guid.as_str())
                .collect::<Vec<_>>(),
            ["g1"]
        );
        assert_eq!((page.skipped, page.raw, page.oldest), (4, 5, Some(10)));
        assert_eq!(page.raw, page.entries.len() + page.skipped);
    }

    #[test]
    fn reactor_without_a_timestamp_keeps_none_and_does_not_bound_the_page() {
        let body = json!({ "UserReactions": [
            reactor_entry("g1", 1, 30),
            { "Type": 1, "UserInfo": { "Guid": "g2" } },
        ] });
        let page = parse_reactors(&body).unwrap();
        assert_eq!(page.entries[1].timestamp, None);
        assert_eq!((page.skipped, page.raw, page.oldest), (0, 2, Some(30)));

        let none = parse_reactors(&json!({ "UserReactions": [
            { "Type": 1, "UserInfo": { "Guid": "g" } },
        ] }))
        .unwrap();
        assert_eq!((none.raw, none.oldest), (1, None));
    }

    #[test]
    fn reactors_reply_that_is_not_a_page_is_a_protocol_error() {
        for body in [json!([]), json!("x"), json!(null), json!(5)] {
            assert!(
                matches!(parse_reactors(&body), Err(ProtoError::Protocol(_))),
                "{body}"
            );
        }
        assert!(matches!(
            parse_reactors(&json!({ "UserReactions": {} })),
            Err(ProtoError::Protocol(_))
        ));
        assert!(matches!(
            parse_reactors(&json!({ "Status": 4, "Details": "no message" })),
            Err(ProtoError::Protocol(m)) if m.contains("ENTITY_NOT_FOUND")
        ));
        assert_eq!(
            parse_reactors(&json!({ "Status": 6 })),
            Err(ProtoError::SessionExpired)
        );
    }

    fn thread_entry() -> serde_json::Value {
        json!({ "ChatId": "100/0/x_1784000000000001", "LastTsMcs": 9, "LastSeqNo": 2 })
    }

    fn parent_with(state: serde_json::Value) -> serde_json::Value {
        json!({
            "ClientMessage": { "Plain": { "ChatId": "0/0/x", "Text": { "MessageText": "p" } } },
            "ServerMessageInfo": { "Timestamp": 5, "ThreadState": state },
        })
    }

    #[test]
    fn a_thread_list_without_entries_is_empty() {
        for body in [json!({}), json!({ "Chats": [] }), json!({ "Chats": null })] {
            assert_eq!(parse_threads(&body), (Vec::new(), 0), "{body}");
        }
    }

    #[test]
    fn a_thread_entry_is_skipped_when_it_is_not_an_object_or_the_server_refused_it() {
        let mut refused = thread_entry();
        refused["Status"] = json!(4);
        let body =
            json!({ "Chats": [thread_entry(), refused, json!("x"), json!(null), json!([1])] });
        let (rows, skipped) = parse_threads(&body);
        assert_eq!((rows.len(), skipped), (1, 4));
    }

    #[test]
    fn a_thread_entry_needs_a_nonempty_string_id_and_numbers_for_both_counters() {
        let mut empty_id = thread_entry();
        empty_id["ChatId"] = json!("");
        let mut numeric_id = thread_entry();
        numeric_id["ChatId"] = json!(7);
        let mut text_time = thread_entry();
        text_time["LastTsMcs"] = json!("soon");
        let body = json!({ "Chats": [thread_entry(), empty_id, numeric_id, text_time] });
        let (rows, skipped) = parse_threads(&body);
        assert_eq!((rows.len(), skipped), (1, 3));
        assert_eq!(rows[0].last_seq, 2);
    }

    #[test]
    fn thread_state_reads_both_keys_and_zeroes_the_omitted_one() {
        let mut with_state = thread_entry();
        with_state["ThreadParentMessage"] = parent_with(json!({ "LastSeqNo": 4, "LastTsMcs": 77 }));
        let mut empty_state = thread_entry();
        empty_state["ThreadParentMessage"] = parent_with(json!({}));
        let mut no_state = thread_entry();
        no_state["ThreadParentMessage"] = json!({
            "ClientMessage": { "Plain": { "ChatId": "0/0/x" } },
            "ServerMessageInfo": { "Timestamp": 5 },
        });
        let mut odd_state = thread_entry();
        odd_state["ThreadParentMessage"] = parent_with(json!("replies"));
        let (rows, skipped) =
            parse_threads(&json!({ "Chats": [with_state, empty_state, no_state, odd_state] }));
        assert_eq!(skipped, 0);
        assert_eq!(
            rows.iter().map(|r| r.parent_state).collect::<Vec<_>>(),
            [
                Some(WireThreadState {
                    last_seq_no: 4,
                    last_ts_mcs: 77
                }),
                Some(WireThreadState {
                    last_seq_no: 0,
                    last_ts_mcs: 0
                }),
                None,
                None,
            ]
        );
        assert!(rows.iter().all(|r| r.parent.is_some()));
    }

    #[test]
    fn a_message_row_carries_its_thread_state_when_the_server_sends_one() {
        let row = parent_with(json!({ "LastSeqNo": 4, "LastTsMcs": 77 }));
        let state = |raw: &serde_json::Value| parse_server_message(raw, None).unwrap().thread_state;
        assert_eq!(
            state(&row),
            Some(WireThreadState {
                last_seq_no: 4,
                last_ts_mcs: 77
            })
        );
        let mut bare = row;
        bare["ServerMessageInfo"]
            .as_object_mut()
            .unwrap()
            .remove("ThreadState");
        assert_eq!(state(&bare), None);
        assert_eq!(state(&parent_with(json!("replies"))), None);
    }

    #[test]
    fn a_parent_that_does_not_parse_leaves_the_row_without_one() {
        let mut no_time = thread_entry();
        no_time["ThreadParentMessage"] = json!({
            "ClientMessage": { "Plain": { "ChatId": "0/0/x" } },
            "ServerMessageInfo": { "ThreadState": { "LastSeqNo": 3, "LastTsMcs": 8 } },
        });
        // A parent that names no chat is not given the thread's id as its chat.
        let mut no_chat = thread_entry();
        no_chat["ThreadParentMessage"] = json!({
            "ClientMessage": { "Plain": { "Text": { "MessageText": "p" } } },
            "ServerMessageInfo": { "Timestamp": 5 },
        });
        let mut not_an_object = thread_entry();
        not_an_object["ThreadParentMessage"] = json!("parent");
        let (rows, skipped) = parse_threads(&json!({ "Chats": [no_time, no_chat, not_an_object] }));
        assert_eq!(
            (rows.len(), skipped),
            (3, 0),
            "the row is never dropped for its parent"
        );
        assert!(rows.iter().all(|r| r.parent.is_none()));
        assert_eq!(rows[2].parent_state, None);
    }
}
