//! Domain model shared by the sync core and the UI. Keys are server identifiers.

use crate::reactions::{ReactionCode, Reactions};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::num::NonZeroU32;
use std::path::PathBuf;
use std::time::Instant;

/// Server chat id, e.g. `0/0/<guid>` or `1/0/<uuid>`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ChatId(pub String);

/// User guid.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct UserId(pub String);

/// Server message timestamp in microseconds; unique and ordered within a chat.
pub type MessageTs = i64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChatKind {
    Private,
    Group,
    Channel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MediaKind {
    Avatar,
    Thumbnail,
    File,
    /// A playback copy of an original; `MediaRef.id` is the original's id.
    Playback,
}

/// Remote media reference; the client downloads it into the runtime cache on demand.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MediaRef {
    pub id: String,
    pub kind: MediaKind,
}

impl MediaRef {
    /// The handle of the original file behind a preview: same id, kind `File`. Originals go
    /// through `Command::Download`, never through `FetchMedia`.
    pub fn original(&self) -> MediaRef {
        MediaRef {
            id: self.id.clone(),
            kind: MediaKind::File,
        }
    }

    /// The handle of a private playback copy of the original: same id, kind `Playback`.
    /// Played from a file in the playback directory, never saved to Downloads.
    pub fn playback(&self) -> MediaRef {
        MediaRef {
            id: self.id.clone(),
            kind: MediaKind::Playback,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MessagePreview {
    pub author: Option<String>,
    pub text: String,
    pub timestamp: MessageTs,
}

/// The pinned message of a chat. `preview` is resolved lazily (only for the open chat) and is
/// `None` until then, or when it could not be resolved; it is cached with the summary.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PinnedMessage {
    pub timestamp: MessageTs,
    pub preview: Option<MessagePreview>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChatSummary {
    pub id: ChatId,
    pub kind: ChatKind,
    pub title: String,
    pub avatar: Option<MediaRef>,
    pub last_message: Option<MessagePreview>,
    pub unread: u32,
    pub muted: bool,
    /// Lower value sorts first; `None` means not pinned.
    pub pinned_rank: Option<u32>,
    /// The other person of a private chat; `None` for groups and channels. Absent in rows
    /// cached before the field existed, which load as `None` until the next list refresh.
    #[serde(default)]
    pub partner: Option<UserId>,
    /// The message pinned in the chat (not `pinned_rank`, which is the chat's own pin). Absent
    /// in rows cached before the field existed, which load as `None`.
    #[serde(default)]
    pub pinned_message: Option<PinnedMessage>,
    /// The latest pin action timestamp (microseconds) applied for this chat, from a chat-list
    /// entry or a push. Kept when the pin is removed and never decreased; the engine compares
    /// it to discard stale pin updates. Absent in rows cached before the field existed.
    #[serde(default)]
    pub pin_action_ts: Option<i64>,
    /// The chat's own description; `None` when it has none, and in rows cached before the field existed.
    #[serde(default)]
    pub description: Option<String>,
    /// Absent in rows cached before the field existed, which load as "nothing is allowed".
    #[serde(default)]
    pub rights: ChatRights,
    /// The meeting that runs in the chat. A state of the moment: never cached, the engine puts it
    /// on every summary it sends out.
    #[serde(skip)]
    pub meeting: Option<MeetingLink>,
}

/// The address of a running meeting. It grants entry to the meeting, so `Debug` does not show it.
#[derive(Clone, PartialEq, Eq)]
pub struct MeetingLink(String);

impl MeetingLink {
    const BASES: [&str; 2] = [
        "https://telemost.360.yandex.ru/j/",
        "https://telemost.yandex.ru/j/",
    ];

    /// Accepts exactly one of the two service addresses followed by 1 to 64 digits: the server's
    /// text is opened in the browser, so nothing else may pass.
    pub fn parse(address: &str) -> Option<Self> {
        let number = Self::BASES
            .iter()
            .find_map(|base| address.strip_prefix(base))?;
        ((1..=64).contains(&number.len()) && number.bytes().all(|b| b.is_ascii_digit()))
            .then(|| Self(address.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for MeetingLink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MeetingLink")
    }
}

/// What the server lets the account do with a chat from its info panel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatRights {
    /// Change the title and the description (group chats only).
    pub edit: bool,
    pub leave: bool,
}

/// A change of a chat the user asks for in its info panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChatChange {
    Muted(bool),
    /// The texts the user changed; `None` is a text left alone.
    Info {
        title: Option<String>,
        description: Option<String>,
    },
    /// Take the account out of the chat.
    Leave,
}

impl ChatChange {
    /// Whether the chat's list entry shows the change. A chat that was left is in no list.
    pub fn shown_by(&self, entry: &ChatSummary) -> bool {
        match self {
            Self::Muted(muted) => entry.muted == *muted,
            Self::Info { title, description } => {
                title.as_ref().is_none_or(|text| entry.title == *text)
                    && description
                        .as_ref()
                        .is_none_or(|text| entry.description.as_deref().unwrap_or("") == text)
            }
            Self::Leave => false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChangeOutcome {
    Accepted,
    /// Nothing was changed; the text is the reason.
    Refused(String),
    /// Sent, and no answer came.
    Unknown,
}

/// The server's id of a thread, whole: `1PP/<ns>/<parent>_<timestamp>`. Thread messages are
/// stored and paged under it, in the places where a chat id would be, never under the parent
/// chat's id.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ThreadId(pub String);

/// The parent of a thread: the chat and the timestamp of the message the thread hangs from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThreadRef {
    pub parent: ChatId,
    pub parent_ts: MessageTs,
}

/// Prefix `1PP` of the thread of a private chat, which has no namespace to count from.
const PRIVATE_THREAD_PREFIX: u32 = 10;

/// The parts of a thread id (`^1(\d\d)/(\d+)/(.+)_(\d{16})$`), borrowed: the two-digit prefix,
/// the namespace, the parent as the id spells it, and the parent message timestamp.
fn split_thread_id(id: &str) -> Option<(u32, &str, &str, MessageTs)> {
    let (head, rest) = id.split_once('/')?;
    let prefix = head.strip_prefix('1')?;
    if prefix.len() != 2 || !prefix.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let (namespace, tail) = rest.split_once('/')?;
    if namespace.is_empty() || !namespace.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let (parent, stamp) = tail.rsplit_once('_')?;
    if parent.is_empty() || stamp.len() != 16 || !stamp.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some((prefix.parse().ok()?, namespace, parent, stamp.parse().ok()?))
}

/// Whether `id` has the shape of a thread id; a chat id never does. Equal to
/// `parse_thread_id(id).is_some()` without building the parent.
pub fn is_thread_id(id: &str) -> bool {
    split_thread_id(id).is_some()
}

/// The parent chat and message of a thread id. Prefix `10` is a private parent (the id spells
/// it `<guid>_<guid>`); any other prefix `N` (below 100, written as two digits) is the namespace
/// of the parent `N/<ns>/<uuid>`. `None` for what is not a thread id.
pub fn parse_thread_id(id: &str) -> Option<ThreadRef> {
    let (prefix, namespace, parent, parent_ts) = split_thread_id(id)?;
    let parent = if prefix == PRIVATE_THREAD_PREFIX {
        parent.to_owned()
    } else {
        format!("{prefix}/{namespace}/{parent}")
    };
    Some(ThreadRef {
        parent: ChatId(parent),
        parent_ts,
    })
}

/// The id of the thread of message `parent_ts` in `parent`, the inverse of `parse_thread_id`.
/// `None` when no id can be derived that parses back to the same pair: a timestamp that is not
/// 16 digits, a parent namespace above 99, or namespace 10 (its prefix is the private one).
pub fn thread_id_of(parent: &ChatId, parent_ts: MessageTs) -> Option<ThreadId> {
    if !(1_000_000_000_000_000..=9_999_999_999_999_999).contains(&parent_ts) {
        return None;
    }
    let id = match parent.0.split_once('/') {
        None => format!("1{PRIVATE_THREAD_PREFIX}/0/{}_{parent_ts}", parent.0),
        Some((head, rest)) => {
            let namespace: u32 = head.parse().ok().filter(|n: &u32| {
                *n < 100 && *n != PRIVATE_THREAD_PREFIX && n.to_string() == head
            })?;
            format!("{}/{rest}_{parent_ts}", 100 + namespace)
        }
    };
    let derived = parse_thread_id(&id)?;
    (derived.parent == *parent).then_some(ThreadId(id))
}

/// What a chat message says about the thread that hangs from it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadBrief {
    pub replies: u32,
    /// Timestamp of the thread's newest reply.
    pub last_ts: MessageTs,
}

impl ThreadBrief {
    /// The later of two states of one thread, number by number; an absent one says nothing.
    pub fn latest(a: Option<Self>, b: Option<Self>) -> Option<Self> {
        match (a, b) {
            (Some(a), Some(b)) => Some(Self {
                replies: a.replies.max(b.replies),
                last_ts: a.last_ts.max(b.last_ts),
            }),
            (a, b) => a.or(b),
        }
    }
}

/// One row of the thread list. `parent` is `None` while the parent message is unknown (not
/// inline in the entry, or deleted). `unread` and `replies` come from the server's list and move
/// only by the engine's arrival accounting between two reads.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ThreadSummary {
    pub id: ThreadId,
    pub parent_chat: ChatId,
    pub parent_chat_title: String,
    pub parent: Option<Message>,
    pub replies: u32,
    pub unread: u32,
    /// Timestamp of the thread's newest reply; the list is ordered by it, newest first.
    pub last_ts: MessageTs,
    /// The sequence number of the last reply the account has seen.
    pub last_seen_seq: i64,
    pub muted: bool,
}

/// What the thread list shows: every row, or the unread ones (muted included).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThreadFilter {
    All,
    Unread,
}

/// The answer of `Backend::threads`. `complete` is true only when the rows are the whole list:
/// fewer than the server's limit, every entry parsed and mapped. Only a complete list may
/// remove a cached thread; an incomplete one is merged into the cache.
#[derive(Clone, Debug, PartialEq)]
pub struct ThreadList {
    pub rows: Vec<ThreadSummary>,
    pub complete: bool,
}

/// What a member may do in a chat. The server's `role` `"admin"` is `Admin`; every other value,
/// or none, is `Member`. The order of a member list is not relied on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemberRole {
    Member,
    Admin,
}

/// One person of a chat, as the server lists them. `me` is set by the backend, which knows the
/// account's own guid.
#[derive(Clone, Debug, PartialEq)]
pub struct Member {
    pub user: UserId,
    pub name: Option<String>,
    pub avatar: Option<MediaRef>,
    pub role: MemberRole,
    pub me: bool,
}

/// The members of one chat. The server sends no total and no "more" flag, so `partial` is set
/// when the paging bound was reached and more members may exist. Held in memory only.
#[derive(Clone, Debug, PartialEq)]
pub struct ChatMembers {
    pub chat: ChatId,
    pub users: Vec<Member>,
    pub partial: bool,
}

/// One person who reacted to a message, as the server lists them. `name` is `None` when neither
/// the entry nor the users cache has one (the view shows a placeholder); `at` is `None` when the
/// entry carries no time. `me` is set by the backend, which knows the account's own guid.
#[derive(Clone, Debug, PartialEq)]
pub struct Reactor {
    pub user: UserId,
    pub name: Option<String>,
    pub avatar: Option<MediaRef>,
    pub code: ReactionCode,
    pub at: Option<MessageTs>,
    pub me: bool,
}

/// One page of the people who reacted to the message `(chat, timestamp)`, in server order.
/// `request` is the caller's token of the `LoadReactors` that asked, copied in by the engine
/// (the backend leaves it 0); the store matches answers to lists with it. `skipped` counts
/// entries without identity, `raw` the entries the server sent (skipped ones included) and
/// `oldest` is the smallest timestamp among them (`None` when none carried one); the next page
/// is asked with it as `before`. Whether another page exists is the store's decision, never
/// the backend's. Held in memory only, never cached.
#[derive(Clone, Debug, PartialEq)]
pub struct ReactorsPage {
    pub chat: ChatId,
    pub timestamp: MessageTs,
    pub request: u64,
    pub reactors: Vec<Reactor>,
    pub skipped: usize,
    pub raw: usize,
    pub oldest: Option<MessageTs>,
}

/// The signed-in account as `whoami` reports it. `status_text` is set only when the account has
/// a non-blank status text; no availability is inferred.
#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    pub user: UserId,
    pub name: Option<String>,
    pub avatar: Option<MediaRef>,
    pub status_text: Option<String>,
}

/// One heartbeat sample for the open card. Times are absolute Unix microseconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presence {
    Online {
        last_seen: i64,
        until: i64,
    },
    LastSeen(i64),
    /// No information, not a claim that the person is offline.
    Unknown,
}

/// Another person (or the account itself) as the server describes them, for the user card.
/// Every line but `user` is optional: a line the server does not carry is `None`. `me` is set by
/// the backend, which knows the account's own guid. Held in memory only, never cached.
#[derive(Clone, Debug, PartialEq)]
pub struct UserCard {
    pub user: UserId,
    pub name: Option<String>,
    pub avatar: Option<MediaRef>,
    pub position: Option<String>,
    pub department: Option<String>,
    pub email: Option<String>,
    pub nickname: Option<String>,
    /// The server marks the account deleted; the other lines may still be present.
    pub deleted: bool,
    pub me: bool,
}

/// A shared group on a user card, not necessarily in the loaded chat list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommonChat {
    pub chat: ChatId,
    pub title: String,
    pub avatar: Option<MediaRef>,
}

/// The quote block of a reply. `partial` is set when the reply carries a fragment `Quote`
/// (not the whole original); it is derived by the adapter, never on the wire, and a row
/// stored without it loads as a whole-message quote.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReplyQuote {
    pub author: Option<String>,
    pub text: String,
    pub timestamp: Option<MessageTs>,
    #[serde(default)]
    pub partial: bool,
}

/// The message a draft or send answers: a loaded message of the same chat. `partial` means
/// `text` is a fragment of it that goes out as the `Quote`; otherwise `text` is only the
/// display line and nothing of it is sent.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReplyTarget {
    pub timestamp: MessageTs,
    pub author: Option<String>,
    pub text: String,
    #[serde(default)]
    pub partial: bool,
}

/// Client-generated id of one send, fixed before the first attempt; the server answers a
/// resend with the same id as a duplicate instead of storing a second copy.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PayloadId(pub String);

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Delivery {
    #[default]
    Sent,
    /// In the outbox; `Message::timestamp` is the local creation time until the server's
    /// copy replaces it.
    Pending(PayloadId),
    /// Rejected for good; waits for `Command::Retry`.
    Failed { payload: PayloadId, reason: String },
}

/// Unsent composer state of one chat. Empty text with no reply means no draft.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Draft {
    pub chat: ChatId,
    pub text: String,
    pub reply_to: Option<ReplyTarget>,
}

/// One picture of a message: its preview handle (kind `Thumbnail`), pixel size and file name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GalleryItem {
    pub media: MediaRef,
    pub width: u32,
    pub height: u32,
    pub name: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CallOutcome {
    Completed,
    Missed,
    Declined,
    Canceled,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GroupCall {
    Started,
    Ended,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CallEntry {
    Personal {
        video: bool,
        outcome: CallOutcome,
        duration_secs: Option<u64>,
    },
    Group(GroupCall),
}

impl CallEntry {
    pub fn text(&self) -> &'static str {
        match self {
            Self::Group(GroupCall::Started) => "Групповой звонок начался",
            Self::Group(GroupCall::Ended) => "Групповой звонок завершился",
            Self::Personal { video, outcome, .. } => match outcome {
                CallOutcome::Completed => "Звонок завершён",
                CallOutcome::Missed if *video => "Пропущенный видеозвонок",
                CallOutcome::Missed => "Пропущенный звонок",
                CallOutcome::Declined => "Звонок отклонён",
                CallOutcome::Canceled => "Звонок отменён",
                CallOutcome::Unknown if *video => "Видеозвонок",
                CallOutcome::Unknown => "Звонок",
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum MessageBody {
    Text(String),
    Call(CallEntry),
    /// `name` is absent in rows cached before downloads existed.
    Image {
        media: MediaRef,
        width: u32,
        height: u32,
        caption: Option<String>,
        #[serde(default)]
        name: Option<String>,
    },
    /// Several pictures sent as one message.
    Gallery {
        items: Vec<GalleryItem>,
        caption: Option<String>,
    },
    File {
        media: MediaRef,
        name: String,
        size: u64,
    },
    /// A voice message. `media` is the original (kind `File`); `duration_ms` is `None` when
    /// the server sent none, `waveform` holds one byte per bar when it sent one.
    Voice {
        media: MediaRef,
        #[serde(default)]
        duration_ms: Option<u64>,
        size: u64,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        waveform: Option<Vec<u8>>,
    },
    /// A video file. `media` is the original (kind `File`); `width` and `height` are zero and
    /// `duration_ms` is `None` when the server sent no preview hint.
    Video {
        media: MediaRef,
        name: String,
        size: u64,
        width: u32,
        height: u32,
        #[serde(default)]
        duration_ms: Option<u64>,
    },
    Deleted,
    /// A message type this client cannot render yet; holds the server type name.
    Unsupported(String),
}

impl MessageBody {
    /// The pictures of the body in order: one for an image, all for a gallery, none otherwise.
    pub fn gallery_items(&self) -> Vec<GalleryItem> {
        match self {
            MessageBody::Image {
                media,
                width,
                height,
                name,
                ..
            } => {
                vec![GalleryItem {
                    media: media.clone(),
                    width: *width,
                    height: *height,
                    name: name.clone(),
                }]
            }
            MessageBody::Gallery { items, .. } => items.clone(),
            _ => Vec::new(),
        }
    }

    /// The one-line text of the body, as the chat row, search hits and reply quotes show it.
    pub fn preview_text(&self) -> String {
        match self {
            MessageBody::Text(text) => text.clone(),
            MessageBody::Image { caption, .. } | MessageBody::Gallery { caption, .. } => {
                caption.clone().unwrap_or_else(|| "Фото".into())
            }
            MessageBody::File { name, .. } => name.clone(),
            MessageBody::Voice { .. } => "Голосовое сообщение".into(),
            MessageBody::Video { .. } => "Видео".into(),
            MessageBody::Call(entry) => entry.text().into(),
            MessageBody::Deleted => "Сообщение удалено".into(),
            MessageBody::Unsupported(kind) => format!("[{kind}]"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Message {
    pub chat: ChatId,
    pub timestamp: MessageTs,
    pub author: UserId,
    pub author_name: Option<String>,
    pub author_avatar: Option<MediaRef>,
    pub outgoing: bool,
    pub body: MessageBody,
    pub edited: bool,
    pub reply_to: Option<ReplyQuote>,
    pub forwarded_from: Option<String>,
    #[serde(default)]
    pub delivery: Delivery,
    /// Server-confirmed reactions; rows cached before reactions existed have none.
    #[serde(default)]
    pub reactions: Reactions,
    /// The server's importance flag; rows cached before it existed are not important.
    #[serde(default)]
    pub important: bool,
    /// The server's sequence number of the message: `None` for a row cached before it was kept
    /// and for an own message built locally after a send, until a history or push copy arrives.
    #[serde(default)]
    pub seq: Option<i64>,
    /// The thread of this message; `None` without replies and for a row cached before it was kept.
    #[serde(default)]
    pub thread: Option<ThreadBrief>,
}

impl Message {
    /// Merges what this copy says about reactions (`Reactions::merge`) and the thread
    /// (`ThreadBrief::latest`) into the cached state: a copy that carries none (an edit push, a
    /// bare history row) or is older leaves the known state as it is.
    pub fn inherit_known(&mut self, cached: &Message) {
        let mut merged = cached.reactions.clone();
        merged.merge(&self.reactions);
        self.reactions = merged;
        self.thread = ThreadBrief::latest(cached.thread, self.thread);
        self.seq = self.seq.or(cached.seq);
    }
}

/// Messages ordered oldest to newest, all older than `before` when paging. `replaces` is the
/// inclusive timestamp range (`None` bound = open) this chunk authoritatively replaced in the
/// cache; without it a chunk only vouches for the span of its own messages.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HistoryChunk {
    pub chat: ChatId,
    pub messages: Vec<Message>,
    pub reached_start: bool,
    pub replaces: Option<(Option<MessageTs>, Option<MessageTs>)>,
    /// `PayloadId`s carried by own messages of this chunk; a matching outbox entry was
    /// delivered even if its confirmation and echo were lost.
    #[serde(default)]
    pub payloads: Vec<PayloadId>,
}

/// Why a download did not produce a file; closed on purpose, the UI words each case once.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DownloadFailure {
    /// Not online: downloads are refused, not queued.
    Offline,
    /// The server no longer has the file.
    NotFound,
    /// There is no usable Downloads folder.
    Destination,
    /// A local write failed.
    Disk,
    Network,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectionState {
    Connecting,
    Online,
    Offline,
}

/// Identifies one search request. Chosen by the store, increasing; a reply whose id is not
/// the latest issued one is stale.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SearchId(pub u64);

/// A chat found by name.
#[derive(Clone, Debug, PartialEq)]
pub struct ChatHit {
    pub id: ChatId,
    pub kind: ChatKind,
    pub title: String,
    pub avatar: Option<MediaRef>,
}

/// A person found by name. `chat` is the existing private chat with them, when known.
#[derive(Clone, Debug, PartialEq)]
pub struct PersonHit {
    pub user: UserId,
    pub name: String,
    pub avatar: Option<MediaRef>,
    pub chat: Option<ChatId>,
}

/// A message found by text.
#[derive(Clone, Debug, PartialEq)]
pub struct MessageHit {
    pub chat: ChatId,
    pub chat_title: String,
    pub timestamp: MessageTs,
    pub author_name: Option<String>,
    pub text: String,
}

/// The first page of server results per kind. Held in memory only, never cached.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SearchHits {
    pub chats: Vec<ChatHit>,
    pub people: Vec<PersonHit>,
    pub messages: Vec<MessageHit>,
}

/// Maximum number of messages requested in a chat, including the important list.
pub const IN_CHAT_SEARCH_LIMIT: u32 = 100;

/// A single page of message results scoped to one chat.
#[derive(Clone, Debug, PartialEq)]
pub struct InChatHits {
    pub hits: Vec<MessageHit>,
    /// The server returned exactly the requested limit, before filtering invalid hits.
    pub full: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchFailure {
    /// No connection; the request was not made.
    Offline,
    /// The request failed; local filtering is unaffected.
    Failed,
}

/// Number of messages in one page, before filtering or expanding link rows.
pub const MEDIA_PAGE: u32 = 40;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MediaTab {
    Files,
    Links,
    Media,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MediaListItem {
    File {
        timestamp: MessageTs,
        author: Option<String>,
        media: MediaRef,
        name: String,
        size: u64,
    },
    Link {
        timestamp: MessageTs,
        author: Option<String>,
        address: String,
        title: Option<String>,
    },
    /// One row per message, with its pictures in viewer order.
    Picture {
        timestamp: MessageTs,
        author: Option<String>,
        pictures: Vec<GalleryItem>,
    },
}

/// A page in newest-first order. One message can yield zero or several rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaChunk {
    pub items: Vec<MediaListItem>,
    /// Older messages exist and the page has a usable cursor.
    pub more: bool,
    /// Oldest wire timestamp minus one, independent of the visible rows.
    pub next: Option<MessageTs>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaFailure {
    /// The client could not send a request.
    Offline,
    /// The request was sent and failed.
    Failed,
}

/// The account's chosen availability, not a presence signal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Availability {
    Default,
    Away,
    Busy,
    DoNotDisturb,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notifications {
    Enabled,
    Disabled,
}

#[derive(Clone, PartialEq, Eq)]
pub struct CustomStatus {
    pub text: String,
    pub emoji: String,
}

impl std::fmt::Debug for CustomStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CustomStatus").finish_non_exhaustive()
    }
}

/// A saved choice has its own notification mode; duration is chosen when applying it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedStatus {
    pub availability: Availability,
    pub notifications: Notifications,
    pub custom: CustomStatus,
}

/// One edit of the saved choices. The server keeps them as one list, so the edit carries the whole list
/// the user saw and the whole list that replaces it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedStatusEdit {
    pub before: Vec<SavedStatus>,
    pub after: Vec<SavedStatus>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusChange {
    pub availability: Availability,
    pub notifications: Notifications,
    /// Whole seconds, or no end.
    pub duration: Option<NonZeroU32>,
    pub custom: Option<CustomStatus>,
}

impl StatusChange {
    /// Only built-in choices derive their notification mode from the availability.
    pub fn builtin(availability: Availability, duration: Option<NonZeroU32>) -> Self {
        Self {
            availability,
            notifications: match availability {
                Availability::DoNotDisturb => Notifications::Disabled,
                _ => Notifications::Enabled,
            },
            duration,
            custom: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnStatus {
    pub change: StatusChange,
    /// Server time in microseconds of the last change, when known.
    pub set_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnStatusRead {
    pub status: OwnStatus,
    pub server_time_micros: Option<i64>,
}

/// Core to UI.
#[derive(Clone, Debug, PartialEq)]
pub enum ClientEvent {
    /// A snapshot or live change. A failed read is unknown, not the default availability.
    OwnStatus {
        status: Option<OwnStatus>,
        server_time_micros: Option<i64>,
    },
    /// In server order, empty when the read failed or nothing was saved.
    SavedStatuses(Vec<SavedStatus>),
    /// The answer to `EditSavedStatuses`. The list the server holds now comes before it, when it could
    /// be read.
    SavedStatusesEdited(ChangeOutcome),
    StatusSent(OwnStatus),
    StatusFailed {
        reason: String,
        offline: bool,
    },
    ChatsReplaced(Vec<ChatSummary>),
    ChatUpdated(ChatSummary),
    History(HistoryChunk),
    MessageUpserted(Message),
    /// A message of someone else arrived live in `chat` (not an edit, an own echo, a message the
    /// cache already held, or one seen while the chat list was being reloaded after a
    /// reconnect). Sent after the `MessageUpserted` and the `ChatUpdated` of the same message; it
    /// carries the row's wording of the message and nothing else, so the UI decides what to do
    /// with it from the chat row it already holds.
    Incoming {
        chat: ChatId,
        preview: MessagePreview,
    },
    /// The pinned message of `chat` changed (a pin push, or the preview of the pin was
    /// resolved or rebuilt). Carries nothing else on purpose: the row, its preview, unread
    /// counter and position are untouched, and so is the timeline.
    PinChanged {
        chat: ChatId,
        pinned: Option<PinnedMessage>,
    },
    /// The reactions of a loaded message changed (a server update, or the optimistic overlay
    /// of the user's own choice and its rollback). Carries no message body on purpose: it
    /// must not look like a new or edited message.
    ReactionsChanged {
        chat: ChatId,
        timestamp: MessageTs,
        reactions: Reactions,
    },
    /// A new live reply raised the thread state of a cached message. Like `ReactionsChanged` it
    /// carries no message body: it must not look like a new or edited message.
    ThreadBriefChanged {
        chat: ChatId,
        timestamp: MessageTs,
        thread: ThreadBrief,
    },
    MessageDeleted {
        chat: ChatId,
        timestamp: MessageTs,
    },
    MediaReady {
        media: MediaRef,
        path: PathBuf,
    },
    /// Not available now (failed, or missing on the server recently); the UI may ask again later.
    MediaUnavailable(MediaRef),
    Connection(ConnectionState),
    SessionExpired,
    SignedOut,
    /// The server reported another account than the stored session claimed. Everything the UI
    /// holds of the previous account (chats, timelines, files, running transfers) is void; the
    /// chat list of the new account and its drafts follow.
    AccountSwitched,
    /// Persisted drafts, once at startup.
    Drafts(Vec<Draft>),
    /// The pending message `payload` was settled; drop it before the server copy arrives as
    /// `MessageUpserted`.
    PendingSettled {
        chat: ChatId,
        payload: PayloadId,
    },
    /// `user` is typing in `chat` until `until` unless their message arrives first.
    Typing {
        chat: ChatId,
        user: UserId,
        name: Option<String>,
        until: Instant,
    },
    /// A reaction, a deletion or an edit did not happen; the message keeps its state.
    ActionFailed {
        chat: ChatId,
        reason: String,
    },
    /// A send was not accepted into durable storage; nothing was queued. The UI puts the
    /// text and reply target back so the user can try again.
    SendRefused {
        draft: Draft,
        reason: String,
    },
    /// `received` bytes of `total` (when announced) of the original `media` are on disk.
    DownloadProgress {
        media: MediaRef,
        received: u64,
        total: Option<u64>,
    },
    /// The original `media` was saved at `path` (the final name, never an overwrite).
    Downloaded {
        media: MediaRef,
        path: PathBuf,
    },
    DownloadFailed {
        media: MediaRef,
        reason: DownloadFailure,
    },
    /// A `CancelDownload` took effect; nothing was left on disk.
    DownloadCancelled(MediaRef),
    /// Server results for the query `id` asked for.
    SearchResults {
        id: SearchId,
        hits: SearchHits,
    },
    /// The search `id` asked for produced no results.
    SearchFailed {
        id: SearchId,
        reason: SearchFailure,
    },
    InChatSearchResults {
        id: SearchId,
        chat: ChatId,
        hits: Vec<MessageHit>,
        full: bool,
    },
    InChatSearchFailed {
        id: SearchId,
        chat: ChatId,
        reason: SearchFailure,
    },
    MediaLoaded {
        chat: ChatId,
        tab: MediaTab,
        request: u64,
        page: MediaChunk,
    },
    MediaFailed {
        chat: ChatId,
        tab: MediaTab,
        request: u64,
        reason: MediaFailure,
    },
    /// The people of `ChatMembers.chat`, as loaded for a `LoadMembers`. Never cached.
    Members(ChatMembers),
    /// `LoadMembers` for `chat` produced no list. `offline` is set when the client could not ask
    /// at all (nothing was sent); otherwise `reason` is the server's or the network's, to show
    /// with a retry.
    MembersFailed {
        chat: ChatId,
        reason: String,
        offline: bool,
    },
    /// One page of the people who reacted to a message, as loaded for a `LoadReactors`; its
    /// `request` is the command's token. Never cached; the message's `reactions` are untouched.
    Reactors(ReactorsPage),
    /// `LoadReactors` for `(chat, timestamp)` produced no page; `request` is the command's token.
    /// `offline` is set when the client could not reach the server: it was not online and sent
    /// nothing, or the request was sent and failed with a network error; the view then offers a
    /// retry for the connection. Otherwise `reason` is the server's rejection, or the constant
    /// refusal text when the message cannot have a list (nothing was sent), to show with a retry.
    ReactorsFailed {
        chat: ChatId,
        timestamp: MessageTs,
        request: u64,
        reason: String,
        offline: bool,
    },
    /// The signed-in account's own profile, as loaded for a `LoadProfile`. Never cached.
    Profile(Profile),
    /// `LoadProfile` produced no profile; `offline` as for `MembersFailed`.
    ProfileFailed {
        reason: String,
        offline: bool,
    },
    /// The card of a person, as loaded for a `LoadUserCard`; `request` is the command's token,
    /// echoed unchanged. Never cached.
    UserCard {
        request: u64,
        card: UserCard,
    },
    /// `LoadUserCard` for `user`: the server has no record of that person; `request` as above.
    UserCardMissing {
        user: UserId,
        request: u64,
    },
    /// `LoadUserCard` for `user` produced no card; `request` as above. `offline` is set when the
    /// client could not reach the server (it was not online and sent nothing, or the request
    /// failed with a network error); otherwise `reason` is the server's, to show with a retry.
    UserCardFailed {
        user: UserId,
        request: u64,
        reason: String,
        offline: bool,
    },
    /// Card-only sample. A reply echoes the store's token; a push has no token.
    PersonPresence {
        user: UserId,
        request: Option<u64>,
        presence: Presence,
    },
    /// Groups for this card only, in server order. A failed read gives no rows.
    CommonChats {
        user: UserId,
        request: u64,
        items: Vec<CommonChat>,
    },
    /// The chat the user asked for with `CreatePrivateChat`, `CreateGroupChat` or `CreateChannel`.
    /// `existing` is set when no request was needed (the account already had the chat, or the
    /// refreshed list showed it after an unknown result); otherwise the server created it. The
    /// chat list was refreshed before this event, so
    /// `chat` is normally in the list already. `chat` is `None` when neither the reply nor the
    /// refreshed list names it: the chat may exist, the UI cannot open it.
    ChatCreated {
        chat: Option<ChatId>,
        existing: bool,
    },
    /// A `CreatePrivateChat`, `CreateGroupChat` or `CreateChannel` produced no chat. `unknown` is set when the request was sent and its
    /// outcome is not known (the chat may exist; the list was refreshed, did not hold it, and nothing
    /// is retried); otherwise nothing was created and `reason` is the server's, or the offline text
    /// when nothing was sent.
    CreationFailed {
        reason: String,
        unknown: bool,
    },
    /// A creation produced no chat and the chat list could not be read to check: either the
    /// request was sent, its outcome is unknown and the refresh that should have shown whether the
    /// chat exists failed, or the list check that precedes a new attempt after such a result failed
    /// (then no request was sent). A chat may exist unseen. Until a read of the list succeeds, a new
    /// creation reads it first and sends nothing when that fails again.
    CreationUnverified {
        reason: String,
    },
    /// The thread list: every thread the cache holds after the answer was merged in (or the
    /// cache alone, before the request answers), newest reply first. Always the full list, so a
    /// store may replace what it has with it. Not sent for an empty cache that a request is
    /// about to fill.
    Threads(Vec<ThreadSummary>),
    /// One row of the thread list changed by a new live reply (counts, `last_ts`).
    ThreadUpdated(ThreadSummary),
    /// A message of `thread` arrived live or changed (an edit, a deletion as its placeholder
    /// body, new reactions): the place of the same message in a thread's view. Never a
    /// `MessageUpserted`, `ChatUpdated` or `Incoming`.
    ThreadMessage {
        thread: ThreadId,
        message: Message,
    },
    /// `LoadThreads` found nothing to show: the cache holds no thread and no list was read, the
    /// request failed or the client is offline.
    ThreadsFailed,
    /// The threads the account follows, as the server's list just read says: the ones in it. Not
    /// sent for the cached list, which may hold others.
    ThreadsFollowed(HashSet<ThreadId>),
    /// The answer to a `FollowThread`. `accepted` false: the server refused, the outcome is not known
    /// (the list is read again and tells) or the client is offline and nothing was sent.
    ThreadFollowed {
        thread: ThreadId,
        follow: bool,
        accepted: bool,
    },
    /// The answer to a `ChangeChat`, after the `ChatsReplaced` of the list read behind it.
    ChatChanged {
        change: ChatChange,
        chat: ChatId,
        outcome: ChangeOutcome,
    },
    /// The newest page of a thread was read from the server, after its `History`, or could not be
    /// (`loaded` false): then `OpenThread` tries again. A page of the cache or an older one says
    /// nothing here, nor does a failed read that began when nobody had answered in the thread.
    ThreadPage {
        thread: ThreadId,
        loaded: bool,
    },
}

impl ClientEvent {
    pub fn presence_push(user: UserId, presence: Presence) -> Self {
        Self::PersonPresence {
            user,
            request: None,
            presence,
        }
    }
}

/// UI to core. Writes are only the user's own actions: send, edit, delete, react, read, typing,
/// creating a chat, setting the account's status and following a thread.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// Issued by the engine on connection and to resolve an uncertain write.
    LoadOwnStatus,
    SetStatus(StatusChange),
    /// Refused when the saved choices are not `before` any more. One runs at a time.
    EditSavedStatuses(SavedStatusEdit),
    OpenChat(ChatId),
    LoadOlder {
        chat: ChatId,
        before: MessageTs,
    },
    FetchMedia(MediaRef),
    SignOut,
    Send {
        chat: ChatId,
        text: String,
        reply_to: Option<ReplyTarget>,
    },
    Retry(PayloadId),
    Edit {
        chat: ChatId,
        timestamp: MessageTs,
        text: String,
    },
    Delete {
        chat: ChatId,
        timestamp: MessageTs,
    },
    /// The user chose reaction `code` on a message. The core decides from the cached state
    /// whether that adds, replaces or removes the user's reaction.
    ToggleReaction {
        chat: ChatId,
        timestamp: MessageTs,
        code: ReactionCode,
    },
    /// The newest message of `chat` the user has seen in the focused window, named by its
    /// timestamp and the server's sequence number (the pair of one server row).
    MarkRead {
        chat: ChatId,
        timestamp: MessageTs,
        seq: i64,
    },
    /// The user changed the composer text of `chat`.
    Typing(ChatId),
    SaveDraft(Draft),
    /// Save the original `media` (kind `File`) into the Downloads folder under `name`
    /// (sanitized by the core); the user asked for it explicitly.
    Download {
        media: MediaRef,
        name: Option<String>,
    },
    CancelDownload(MediaRef),
    /// Server search by name and text; the reply is `SearchResults` or `SearchFailed` with `id`.
    Search {
        id: SearchId,
        query: String,
    },
    /// Drop the pending global search reply, leaving in-chat searches alone.
    CancelSearch,
    /// Read one page of messages. An empty query with `important_only` lists marked messages.
    SearchInChat {
        id: SearchId,
        chat: ChatId,
        query: String,
        important_only: bool,
    },
    /// Read one page, newest when `before` is absent. Each command gets its own
    /// `MediaLoaded` or `MediaFailed` with the store's unchanged `request` token.
    LoadMedia {
        chat: ChatId,
        tab: MediaTab,
        before: Option<MessageTs>,
        request: u64,
    },
    /// Read the people of `chat` (read-only). The reply is `Members` or `MembersFailed`; a
    /// second request for a chat whose load is still running is dropped.
    LoadMembers(ChatId),
    /// Read one page of the people who reacted to the message `(chat, timestamp)` (read-only),
    /// those older than `before` when set, the newest first page when `None`. `request` is a
    /// token chosen by the store: the reply, `Reactors` or `ReactorsFailed`, carries it back
    /// unchanged and the core never interprets it. Not deduplicated: every command is answered.
    LoadReactors {
        chat: ChatId,
        timestamp: MessageTs,
        before: Option<MessageTs>,
        request: u64,
    },
    /// Read the signed-in account's own profile (read-only). The reply is `Profile` or
    /// `ProfileFailed`; a request while a load is running is dropped.
    LoadProfile,
    /// Read the card of `user` (read-only). The reply is `UserCard`, `UserCardMissing` or
    /// `UserCardFailed`, each carrying `request`, a token chosen by the store and never
    /// interpreted by the core. Not deduplicated, not cached: every command is answered.
    LoadUserCard {
        user: UserId,
        request: u64,
    },
    /// Read one sample. The store owns the lifetime and renewal of the subscription.
    SubscribePresence {
        user: UserId,
        request: u64,
    },
    /// Read shared groups once, echoing the loaded card's token in `CommonChats`.
    LoadCommonChats {
        user: UserId,
        request: u64,
    },
    /// Start a private chat with `user`; the reply is `ChatCreated` or `CreationFailed`. One
    /// creation runs at a time (a command meanwhile is dropped), it is never queued or retried.
    CreatePrivateChat {
        user: UserId,
    },
    /// Start a group chat named `title` with the participants `users` (never the account itself).
    /// The reply and the rules are those of `CreatePrivateChat`, except that no existing chat is
    /// looked for: a group is always created, so the UI must have shown the confirmation first.
    CreateGroupChat {
        title: String,
        users: Vec<UserId>,
    },
    /// Start a channel named `title` with no participants. The reply and the rules are those of
    /// `CreateGroupChat`: no existing chat is looked for, a channel is always created, so the UI
    /// must have shown the confirmation first.
    CreateChannel {
        title: String,
    },
    /// Show the thread list (read-only): the cached rows at once, then the list read from the
    /// server, as `Threads`; `ThreadsFailed` when there is nothing to show.
    LoadThreads,
    /// The user opened a thread: like `OpenChat` with the thread's id. Its pages load through
    /// `LoadOlder` and arrive as `History` with the thread id as the chat.
    OpenThread(ThreadId),
    /// The open thread was closed and no chat takes its place: no conversation is open.
    CloseThread,
    /// Subscribe the account to a thread or, with `follow` false, unsubscribe it. The reply is
    /// `ThreadFollowed`; a request for a thread whose change is still running is dropped. Never
    /// queued or retried.
    FollowThread {
        thread: ThreadId,
        follow: bool,
    },
    /// Change a chat. The reply is `ChatChanged`; a request for a chat whose change is still running is
    /// dropped. Never queued or retried.
    ChangeChat {
        chat: ChatId,
        change: ChatChange,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_meeting_link_is_a_service_address_with_digits_and_nothing_else() {
        for base in [
            "https://telemost.360.yandex.ru/j/",
            "https://telemost.yandex.ru/j/",
        ] {
            for number in ["1".to_owned(), "0".repeat(38), "9".repeat(64)] {
                let address = format!("{base}{number}");
                let link = MeetingLink::parse(&address).unwrap();
                assert_eq!(link.as_str(), address);
                assert!(!format!("{link:?}").contains(&number));
            }
            for number in [
                "", "1/2", "1?a=1", "1#a", "1@a", "1:2", "%31", "1.2", " 1", "1 ", "1\n", "١", "a",
                "../1",
            ] {
                assert_eq!(
                    MeetingLink::parse(&format!("{base}{number}")),
                    None,
                    "{number:?}"
                );
            }
            assert_eq!(
                MeetingLink::parse(&format!("{base}{}", "1".repeat(65))),
                None
            );
        }
        for address in [
            "",
            "1",
            "http://telemost.yandex.ru/j/1",
            "https://telemost.yandex.ru.example/j/1",
            "https://example.org/j/1",
            "https://a@telemost.yandex.ru/j/1",
            "https://telemost.yandex.ru/private-join/1",
            "HTTPS://telemost.yandex.ru/j/1",
            "file:///j/1",
        ] {
            assert_eq!(MeetingLink::parse(address), None, "{address}");
        }
    }
    use crate::reactions::ReactionCount;

    fn thumb(id: &str) -> MediaRef {
        MediaRef {
            id: id.into(),
            kind: MediaKind::Thumbnail,
        }
    }

    fn item(id: &str, name: Option<&str>) -> GalleryItem {
        GalleryItem {
            media: thumb(id),
            width: 4,
            height: 3,
            name: name.map(Into::into),
        }
    }

    fn image() -> MessageBody {
        MessageBody::Image {
            media: thumb("b/1"),
            width: 4,
            height: 3,
            caption: Some("c".into()),
            name: Some("a.jpg".into()),
        }
    }

    #[test]
    fn a_reactors_page_is_told_apart_by_its_request_token() {
        let page = |request| ReactorsPage {
            chat: ChatId("c".into()),
            timestamp: 7,
            request,
            reactors: vec![crate::fixtures::reactor("g1", 1, Some(5))],
            skipped: 0,
            raw: 1,
            oldest: Some(5),
        };
        assert_eq!(page(1), page(1));
        assert_ne!(page(1), page(2));
        assert_eq!(page(1).reactors[0].name.as_deref(), Some("name g1"));
    }

    #[test]
    fn original_keeps_the_id_and_switches_to_the_file_kind() {
        assert_eq!(
            thumb("b/1").original(),
            MediaRef {
                id: "b/1".into(),
                kind: MediaKind::File
            }
        );
    }

    #[test]
    fn playback_keeps_the_id_and_switches_to_the_playback_kind() {
        let original = thumb("b/1").original();
        let playback = original.playback();
        assert_eq!(
            playback,
            MediaRef {
                id: "b/1".into(),
                kind: MediaKind::Playback
            }
        );
        assert_ne!(playback, original);
        assert_eq!(playback.original(), original);
        assert!(voice().gallery_items().is_empty());
    }

    #[test]
    fn gallery_items_lists_the_pictures_of_a_body_in_order() {
        assert_eq!(image().gallery_items(), [item("b/1", Some("a.jpg"))]);
        let gallery = MessageBody::Gallery {
            items: vec![item("b/2", None), item("b/1", Some("a.jpg"))],
            caption: None,
        };
        assert_eq!(
            gallery.gallery_items(),
            [item("b/2", None), item("b/1", Some("a.jpg"))]
        );
        assert!(MessageBody::Text("x".into()).gallery_items().is_empty());
        assert!(MessageBody::Deleted.gallery_items().is_empty());
        let file = MessageBody::File {
            media: thumb("b/3").original(),
            name: "f".into(),
            size: 1,
        };
        assert!(file.gallery_items().is_empty());
    }

    #[test]
    fn image_and_gallery_survive_a_json_round_trip() {
        let gallery = MessageBody::Gallery {
            items: vec![item("b/1", Some("a.jpg")), item("b/2", None)],
            caption: Some("c".into()),
        };
        for body in [image(), gallery] {
            let json = serde_json::to_string(&body).unwrap();
            assert_eq!(serde_json::from_str::<MessageBody>(&json).unwrap(), body);
        }
    }

    #[test]
    fn an_image_cached_before_names_existed_still_decodes() {
        let old = r#"{"Image":{"media":{"id":"b/1","kind":"Thumbnail"},"width":4,"height":3,"caption":null}}"#;
        let MessageBody::Image { name, width, .. } = serde_json::from_str(old).unwrap() else {
            panic!("image")
        };
        assert_eq!((name, width), (None, 4));
    }

    fn voice() -> MessageBody {
        MessageBody::Voice {
            media: thumb("b/4").original(),
            duration_ms: Some(12_000),
            size: 4_000,
            name: Some("v.ogg".into()),
            waveform: Some(vec![0, 7, 255]),
        }
    }

    #[test]
    fn a_voice_survives_a_json_round_trip() {
        let bare = MessageBody::Voice {
            media: thumb("b/4").original(),
            duration_ms: None,
            size: 0,
            name: None,
            waveform: None,
        };
        for body in [voice(), bare] {
            let json = serde_json::to_string(&body).unwrap();
            assert_eq!(serde_json::from_str::<MessageBody>(&json).unwrap(), body);
        }
    }

    #[test]
    fn a_voice_without_the_optional_fields_still_decodes() {
        let old = r#"{"Voice":{"media":{"id":"b/4","kind":"File"},"size":9}}"#;
        let MessageBody::Voice {
            media,
            duration_ms,
            size,
            name,
            waveform,
        } = serde_json::from_str(old).unwrap()
        else {
            panic!("voice")
        };
        assert_eq!(media, thumb("b/4").original());
        assert_eq!((duration_ms, size, name, waveform), (None, 9, None, None));
    }

    fn video() -> MessageBody {
        MessageBody::Video {
            media: thumb("b/5").original(),
            name: "clip.mp4".into(),
            size: 12_000_000,
            width: 1280,
            height: 720,
            duration_ms: Some(42_000),
        }
    }

    #[test]
    fn a_video_survives_a_json_round_trip() {
        let without_duration = MessageBody::Video {
            media: thumb("b/5").original(),
            name: "clip.mov".into(),
            size: 0,
            width: 0,
            height: 0,
            duration_ms: None,
        };
        for body in [video(), without_duration] {
            let json = serde_json::to_string(&body).unwrap();
            assert_eq!(serde_json::from_str::<MessageBody>(&json).unwrap(), body);
        }
    }

    #[test]
    fn a_video_without_a_duration_decodes_to_none() {
        let json = r#"{"Video":{"media":{"id":"b/5","kind":"File"},"name":"a.mp4","size":9,"width":4,"height":3}}"#;
        let MessageBody::Video {
            media,
            name,
            size,
            width,
            height,
            duration_ms,
        } = serde_json::from_str(json).unwrap()
        else {
            panic!("video")
        };
        assert_eq!(media, thumb("b/5").original());
        assert_eq!(
            (name.as_str(), size, width, height, duration_ms),
            ("a.mp4", 9, 4, 3, None)
        );
    }

    #[test]
    fn a_video_has_no_pictures_for_the_gallery() {
        assert!(video().gallery_items().is_empty());
    }

    #[test]
    fn search_contract_types_compare_by_value() {
        let hits = SearchHits {
            chats: vec![ChatHit {
                id: ChatId("0/0/c".into()),
                kind: ChatKind::Group,
                title: "t".into(),
                avatar: None,
            }],
            people: vec![PersonHit {
                user: UserId("u".into()),
                name: "n".into(),
                avatar: None,
                chat: None,
            }],
            messages: vec![MessageHit {
                chat: ChatId("0/0/c".into()),
                chat_title: "t".into(),
                timestamp: 1,
                author_name: None,
                text: "x".into(),
            }],
        };
        assert_eq!(hits.clone(), hits);
        assert_ne!(hits, SearchHits::default());
        let event = ClientEvent::SearchResults {
            id: SearchId(1),
            hits,
        };
        assert_eq!(event.clone(), event);
        let failed = |reason| ClientEvent::SearchFailed {
            id: SearchId(1),
            reason,
        };
        assert_ne!(
            failed(SearchFailure::Offline),
            failed(SearchFailure::Failed)
        );
        let search = Command::Search {
            id: SearchId(2),
            query: "q".into(),
        };
        assert_eq!(search.clone(), search);
        assert_ne!(Command::CancelSearch, search);
    }

    #[test]
    fn a_message_cached_without_reactions_still_decodes() {
        let mut json = serde_json::to_value(crate::fixtures::msg("0/0/c", 1, "hi")).unwrap();
        assert!(json.as_object_mut().unwrap().remove("reactions").is_some());
        let message: Message = serde_json::from_value(json).unwrap();
        assert_eq!(message.reactions, Reactions::default());
        assert_eq!(message.body, MessageBody::Text("hi".into()));
    }

    #[test]
    fn a_message_cached_without_the_importance_flag_is_not_important() {
        let mut json = serde_json::to_value(crate::fixtures::msg("0/0/c", 1, "hi")).unwrap();
        assert!(json.as_object_mut().unwrap().remove("important").is_some());
        let message: Message = serde_json::from_value(json).unwrap();
        assert!(!message.important);
        assert_eq!(message.body, MessageBody::Text("hi".into()));

        let mut important = crate::fixtures::msg("0/0/c", 1, "hi");
        important.important = true;
        let json = serde_json::to_string(&important).unwrap();
        assert_eq!(serde_json::from_str::<Message>(&json).unwrap(), important);
    }

    /// D9: a message or draft stored before `partial` existed loads as a whole-message quote.
    #[test]
    fn a_quote_stored_without_partial_loads_as_whole() {
        let mut quoted = crate::fixtures::msg("0/0/c", 1, "hi");
        quoted.reply_to = Some(ReplyQuote {
            author: Some("Ann".into()),
            text: "q".into(),
            timestamp: Some(1),
            partial: true,
        });
        let mut json = serde_json::to_value(&quoted).unwrap();
        let removed = json["reply_to"].as_object_mut().unwrap().remove("partial");
        assert_eq!(removed, Some(serde_json::Value::Bool(true)));
        let message: Message = serde_json::from_value(json).unwrap();
        assert!(!message.reply_to.unwrap().partial);

        let draft = Draft {
            chat: ChatId("0/0/c".into()),
            text: "x".into(),
            reply_to: Some(ReplyTarget {
                timestamp: 1,
                author: None,
                text: "q".into(),
                partial: true,
            }),
        };
        let json = serde_json::to_string(&draft).unwrap();
        assert_eq!(serde_json::from_str::<Draft>(&json).unwrap(), draft);
        let old = json.replace(",\"partial\":true", "");
        assert_ne!(old, json);
        let loaded: Draft = serde_json::from_str(&old).unwrap();
        assert!(!loaded.reply_to.unwrap().partial);
    }

    #[test]
    fn call_previews_and_cached_bodies() {
        for (outcome, voice, video_text) in [
            (CallOutcome::Completed, "Звонок завершён", "Звонок завершён"),
            (
                CallOutcome::Missed,
                "Пропущенный звонок",
                "Пропущенный видеозвонок",
            ),
            (CallOutcome::Declined, "Звонок отклонён", "Звонок отклонён"),
            (CallOutcome::Canceled, "Звонок отменён", "Звонок отменён"),
            (CallOutcome::Unknown, "Звонок", "Видеозвонок"),
        ] {
            for (video, expected) in [(true, video_text), (false, voice)] {
                let body = MessageBody::Call(CallEntry::Personal {
                    outcome,
                    video,
                    duration_secs: Some(312),
                });
                assert_eq!(body.preview_text(), expected);
                let json = serde_json::to_string(&body).unwrap();
                assert_eq!(serde_json::from_str::<MessageBody>(&json).unwrap(), body);
            }
        }
        for (group, expected) in [
            (GroupCall::Started, "Групповой звонок начался"),
            (GroupCall::Ended, "Групповой звонок завершился"),
        ] {
            assert_eq!(
                MessageBody::Call(CallEntry::Group(group)).preview_text(),
                expected
            );
        }
        for kind in ["PersonalMeetingEndedMessage", "IncrementUnreadCounter"] {
            let old = serde_json::json!({"Unsupported": kind});
            assert_eq!(
                serde_json::from_value::<MessageBody>(old).unwrap(),
                MessageBody::Unsupported(kind.into())
            );
        }
    }

    #[test]
    fn preview_text_strings() {
        let media = || MediaRef {
            id: "b/1".into(),
            kind: MediaKind::Thumbnail,
        };
        let item = GalleryItem {
            media: media(),
            width: 4,
            height: 3,
            name: None,
        };
        let image = |caption: Option<&str>| MessageBody::Image {
            media: media(),
            width: 4,
            height: 3,
            caption: caption.map(Into::into),
            name: None,
        };
        let gallery = |caption: Option<&str>| MessageBody::Gallery {
            items: vec![item.clone()],
            caption: caption.map(Into::into),
        };
        assert_eq!(MessageBody::Text("привет".into()).preview_text(), "привет");
        assert_eq!(image(None).preview_text(), "Фото");
        assert_eq!(image(Some("отпуск")).preview_text(), "отпуск");
        assert_eq!(gallery(None).preview_text(), "Фото");
        assert_eq!(gallery(Some("отпуск")).preview_text(), "отпуск");
        let file = MessageBody::File {
            media: media(),
            name: "a.pdf".into(),
            size: 3,
        };
        assert_eq!(file.preview_text(), "a.pdf");
        assert_eq!(MessageBody::Deleted.preview_text(), "Сообщение удалено");
        assert_eq!(
            MessageBody::Unsupported("Poll".into()).preview_text(),
            "[Poll]"
        );
        let voice = MessageBody::Voice {
            media: media().original(),
            duration_ms: Some(5_000),
            size: 4_000,
            name: Some("voice.ogg".into()),
            waveform: None,
        };
        assert_eq!(voice.preview_text(), "Голосовое сообщение");
        assert_eq!(video().preview_text(), "Видео");
    }

    #[test]
    fn reactions_survive_a_json_round_trip() {
        let mut message = crate::fixtures::msg("0/0/c", 1, "hi");
        message.reactions = Reactions {
            counts: vec![ReactionCount {
                code: ReactionCode(100101),
                count: 2,
            }],
            mine: Some(ReactionCode(100101)),
            version: Some(3),
        };
        let json = serde_json::to_string(&message).unwrap();
        assert_eq!(serde_json::from_str::<Message>(&json).unwrap(), message);
    }

    fn reacted(counts: &[(i64, u32)], mine: Option<i64>, version: Option<i64>) -> Message {
        let mut message = crate::fixtures::msg("0/0/c", 1, "hi");
        message.reactions = Reactions {
            counts: counts
                .iter()
                .map(|&(c, count)| ReactionCount {
                    code: ReactionCode(c),
                    count,
                })
                .collect(),
            mine: mine.map(ReactionCode),
            version,
        };
        message
    }

    #[test]
    fn inherit_known_merges_the_incoming_copy_into_the_cached_state() {
        let cached = reacted(&[(1, 2)], Some(1), Some(4));
        let mut bare = crate::fixtures::msg("0/0/c", 1, "edited");
        bare.inherit_known(&cached);
        assert_eq!(bare.reactions, cached.reactions);

        // A copy without a version never overrides a versioned state; neither does an older or
        // an equal one. A newer one wins and keeps `mine` while its type still has a count.
        for stale in [
            reacted(&[(2, 1)], None, None),
            reacted(&[(2, 1)], None, Some(3)),
            reacted(&[(2, 1)], None, Some(4)),
        ] {
            let mut copy = stale;
            copy.inherit_known(&cached);
            assert_eq!(copy.reactions, cached.reactions);
        }
        let mut newer = reacted(&[(1, 3)], None, Some(5));
        newer.inherit_known(&cached);
        assert_eq!(
            newer.reactions,
            reacted(&[(1, 3)], Some(1), Some(5)).reactions
        );
        let mut emptied = reacted(&[], None, Some(5));
        emptied.inherit_known(&cached);
        assert_eq!(emptied.reactions, reacted(&[], None, Some(5)).reactions);
    }

    const UUID: &str = "9f1c2e44-5b7a-4d0e-8a31-6c2d7e10a001";
    const TS: MessageTs = 1_700_000_000_000_001;

    #[test]
    fn thread_ids_round_trip_for_every_kind_of_parent() {
        for (parent, id) in [
            (format!("0/0/{UUID}"), format!("100/0/{UUID}_{TS}")),
            (format!("1/0/{UUID}"), format!("101/0/{UUID}_{TS}")),
            ("g1_g2".to_owned(), format!("110/0/g1_g2_{TS}")),
            (format!("42/0/{UUID}"), format!("142/0/{UUID}_{TS}")),
            (format!("5/12/{UUID}"), format!("105/12/{UUID}_{TS}")),
        ] {
            let parent = ChatId(parent);
            assert_eq!(
                thread_id_of(&parent, TS),
                Some(ThreadId(id.clone())),
                "{id}"
            );
            let parsed = parse_thread_id(&id).unwrap();
            assert_eq!((parsed.parent, parsed.parent_ts), (parent, TS), "{id}");
            assert!(is_thread_id(&id));
        }
    }

    #[test]
    fn what_is_no_thread_id_is_refused_and_no_id_is_made_for_what_cannot_round_trip() {
        for not_a_thread in [
            "100/0/x_123".to_owned(),
            format!("0/0/{UUID}"),
            "g1_g2".to_owned(),
            format!("1000/0/{UUID}_{TS}"),
            format!("200/0/{UUID}_{TS}"),
            format!("100/0/{UUID}_{TS}0"),
            format!("100/x/{UUID}_{TS}"),
            format!("100/0/_{TS}"),
            format!("100/0/{UUID}{TS}"),
            String::new(),
        ] {
            assert_eq!(parse_thread_id(&not_a_thread), None, "{not_a_thread}");
            assert!(!is_thread_id(&not_a_thread), "{not_a_thread}");
        }
        let group = ChatId(format!("0/0/{UUID}"));
        // A timestamp that is not 16 digits; a parent namespace above 99; namespace 10, whose
        // prefix is the private one; a parent that is itself a thread; an empty private id.
        assert_eq!(thread_id_of(&group, 123), None);
        assert_eq!(thread_id_of(&group, 10_000_000_000_000_000), None);
        assert_eq!(thread_id_of(&ChatId(format!("100/0/{UUID}")), TS), None);
        assert_eq!(thread_id_of(&ChatId(format!("10/0/{UUID}")), TS), None);
        assert_eq!(thread_id_of(&ChatId(format!("007/0/{UUID}")), TS), None);
        assert_eq!(thread_id_of(&ChatId(String::new()), TS), None);
    }
}
