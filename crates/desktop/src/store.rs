//! UI-side state: the single place where `ClientEvent`s land and `Command`s leave.

use crate::format::{Clock, day_key};
use async_channel::{Receiver, Sender};
use bt_chat_core::client::REACTORS_PAGE;
use bt_chat_core::model::{
    Availability, ChangeOutcome, ChatChange, ChatId, ChatKind, ChatMembers, ChatSummary,
    ClientEvent, Command, CommonChat, ConnectionState, Delivery, DownloadFailure, Draft,
    GalleryItem, HistoryChunk, MediaFailure, MediaKind, MediaListItem, MediaRef, MediaTab, Message,
    MessageBody, MessageHit, MessagePreview, MessageTs, Notifications, OwnStatus, PayloadId,
    PinnedMessage, Presence, Profile, Reactor, ReactorsPage, ReplyTarget, SavedStatus,
    SavedStatusEdit, SearchFailure, SearchHits, SearchId, StatusChange, ThreadBrief, ThreadFilter,
    ThreadId, ThreadRef, ThreadSummary, UserCard, UserId, parse_thread_id,
};
use bt_chat_core::reactions::{ReactionCode, Reactions};
use gpui::{Context, EventEmitter, Task};
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// How long the search field must stay unchanged before its text is sent to the server.
pub const SEARCH_DEBOUNCE: Duration = Duration::from_millis(300);
/// Shortest query (in `char`s, after `trim()`) that is sent to the server.
pub const SEARCH_MIN_CHARS: usize = 2;
/// How long the open reactor list waits after a change of its message's reactions before it reads
/// again from the first page; a burst of changes inside it causes one read.
pub const REACTORS_REFRESH_DELAY: Duration = Duration::from_secs(1);
/// The failure of an open reactor list whose message was deleted; there is nothing to retry.
pub const MESSAGE_GONE: &str = "Сообщение удалено";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionState {
    Active,
    Expired,
    SignedOut,
}

/// Sidebar filter: one of the kinds or unread.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChatFilter {
    #[default]
    All,
    Private,
    Groups,
    Channels,
    Unread,
}

impl ChatFilter {
    pub fn accepts(self, chat: &ChatSummary) -> bool {
        match self {
            Self::All => true,
            Self::Private => chat.kind == ChatKind::Private,
            Self::Groups => chat.kind == ChatKind::Group,
            Self::Channels => chat.kind == ChatKind::Channel,
            Self::Unread => chat.unread > 0,
        }
    }
}

/// The thread list as the store holds it (design D5), newest reply first. A thread's own
/// messages are a `Timeline` in the store's timeline map under the thread's id, like a chat's.
#[derive(Debug, Default)]
pub struct ThreadsState {
    /// A list has arrived, from the cache or from the server.
    pub loaded: bool,
    pub rows: Vec<ThreadSummary>,
    /// `LoadThreads` found nothing to show; cleared by the next list and by a new request. Rows
    /// already held stay.
    pub error: bool,
    /// The threads the account follows; `None` until the server's list was read.
    followed: Option<HashSet<ThreadId>>,
    /// Threads whose follow change has not answered.
    following: HashSet<ThreadId>,
}

impl ThreadsState {
    /// The unread replies of the threads that are not muted, summed: what the sidebar entry
    /// shows (a muted thread keeps its own unread mark but is not counted).
    pub fn unread_total(&self) -> u32 {
        (self.rows.iter().filter(|row| !row.muted))
            .fold(0, |total, row| total.saturating_add(row.unread))
    }

    /// Rows matching the filter and the query (case-insensitive substring of the parent chat's
    /// name, the parent's author or the parent's text), in list order. `Unread` keeps every
    /// unread row, muted ones included.
    pub fn visible(&self, query: &str, filter: ThreadFilter) -> Vec<&ThreadSummary> {
        let query = query.trim().to_lowercase();
        let has = |text: &str| text.to_lowercase().contains(&query);
        let matches = |row: &ThreadSummary| {
            query.is_empty()
                || has(&row.parent_chat_title)
                || row.parent.as_ref().is_some_and(|parent| {
                    (parent.author_name.as_deref()).is_some_and(has)
                        || has(&parent.body.preview_text())
                })
        };
        (self.rows.iter())
            .filter(|row| (filter == ThreadFilter::All || row.unread > 0) && matches(row))
            .collect()
    }

    /// The list the core holds: the whole of it, so it replaces what is shown.
    fn replace(&mut self, rows: Vec<ThreadSummary>) {
        self.rows = rows;
        self.sort();
        self.loaded = true;
        self.error = false;
    }

    /// One row changed: it replaces the held one in place, or joins the list (the core only
    /// reports rows its cache holds), and the list is ordered again.
    fn update(&mut self, row: ThreadSummary) {
        match self.rows.iter_mut().find(|held| held.id == row.id) {
            Some(held) => *held = row,
            None => self.rows.push(row),
        }
        self.sort();
    }

    fn sort(&mut self) {
        self.rows
            .sort_by(|a, b| (Reverse(a.last_ts), &a.id).cmp(&(Reverse(b.last_ts), &b.id)));
    }
}

/// Loaded messages of one chat, oldest first.
#[derive(Debug, Default)]
pub struct Timeline {
    pub messages: Vec<Message>,
    pub loaded: bool,
    pub reached_start: bool,
    pub loading_older: bool,
}

/// A chat member whose typing is shown until `until`.
#[derive(Debug)]
struct Typist {
    user: UserId,
    name: Option<String>,
    until: Instant,
}

/// How a timeline changed; lets a list view splice instead of rebuilding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TimelineChange {
    /// Contents replaced wholesale; list indexes are no longer meaningful.
    Reset,
    /// `prepended` messages added in front, `appended` at the end, and the (post-change) indexes in `touched` replaced in place.
    Delta {
        prepended: usize,
        appended: usize,
        touched: Vec<usize>,
    },
    /// The message at this (pre-removal) index is gone.
    Removed { at: usize },
    /// Only loading flags changed.
    Status,
}

/// Where a download stands, keyed by the `MediaRef` of the original (kind `File`) or of its private
/// playback copy (kind `Playback`); the two are independent entries.
/// No entry means "not started" (or cancelled).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DownloadState {
    Running {
        received: u64,
        total: Option<u64>,
    },
    /// Saved at this final path.
    Saved(PathBuf),
    Failed(DownloadFailure),
}

/// Where the server search of the sidebar stands. `hits` are those of the last successful reply and
/// stay until the next one replaces them or the search is cancelled, so a new query never blanks the list.
#[derive(Clone, Debug, PartialEq)]
pub struct SearchState {
    pub id: SearchId,
    pub query: String,
    pub status: SearchStatus,
    pub hits: SearchHits,
}

/// Search and the important list share the panel, never the sidebar's results.
#[derive(Clone, Debug, PartialEq)]
pub struct InChatSearchState {
    pub chat: ChatId,
    pub important: bool,
    pub id: SearchId,
    pub query: String,
    pub status: SearchStatus,
    pub hits: Vec<MessageHit>,
    pub full: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchStatus {
    Loading,
    Ready,
    Failed(SearchFailure),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaStatus {
    Loading,
    Ready,
    Failed(MediaFailure),
}

/// `next` stays at the last successful page's pivot during a read and on failure.
#[derive(Debug)]
pub struct MediaTabState {
    request: u64,
    pub status: MediaStatus,
    pub items: Vec<MediaListItem>,
    pub more: bool,
    pub next: Option<MessageTs>,
}

fn media_timestamp(item: &MediaListItem) -> MessageTs {
    match item {
        MediaListItem::File { timestamp, .. }
        | MediaListItem::Link { timestamp, .. }
        | MediaListItem::Picture { timestamp, .. } => *timestamp,
    }
}

/// Only the open panel owns lists. Switching tabs keeps them; leaving drops them.
struct MediaLists {
    chat: ChatId,
    files: Option<MediaTabState>,
    links: Option<MediaTabState>,
    media: Option<MediaTabState>,
    // A page already in flight must not resurrect a deleted message.
    deleted: HashSet<MessageTs>,
}

impl MediaLists {
    fn remove(&mut self, ts: MessageTs) {
        if self.deleted.insert(ts) {
            for state in [&mut self.files, &mut self.links, &mut self.media]
                .into_iter()
                .flatten()
            {
                state.items.retain(|item| media_timestamp(item) != ts);
            }
        }
    }

    fn slot(&mut self, tab: MediaTab) -> &mut Option<MediaTabState> {
        match tab {
            MediaTab::Files => &mut self.files,
            MediaTab::Links => &mut self.links,
            MediaTab::Media => &mut self.media,
        }
    }
}

/// Where a plain read (the members of a chat, the own profile) stands. There is no entry before the
/// first request; a request always starts at `Loading`, so a list or profile from an earlier request
/// is never shown as current. `offline` is set when the core could not ask at all.
#[derive(Clone, Debug, PartialEq)]
pub enum LoadState<T> {
    Loading,
    Ready(T),
    Failed { reason: String, offline: bool },
}

pub type MembersState = LoadState<ChatMembers>;
pub type ProfileState = LoadState<Profile>;

/// Which request the open reactor list's outstanding `LoadReactors` is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RequestKind {
    /// The first page: its answer replaces the rows (open, retry, refresh).
    First,
    /// The page after the loaded rows: its answer is appended.
    More,
}

/// The one open list of the people who reacted to a message, held in memory only and dropped on close.
/// `generation` is the token of the request the list last sent; an answer is applied only when it
/// carries it, so an answer to a closed list, an earlier opening of the same message or a superseded
/// page is dropped. `base_version` is the message's reaction version when the first page was last
/// asked for.
#[derive(Clone, Debug, PartialEq)]
pub struct ReactorsView {
    pub chat: ChatId,
    pub timestamp: MessageTs,
    pub base_version: Option<i64>,
    pub generation: u64,
    pub kind: RequestKind,
    pub state: ReactorsState,
}

/// Where the open reactor list stands. `exhausted` comes from the server's pages (see
/// `page_exhausted`), never from the message's known counts.
#[derive(Clone, Debug, PartialEq)]
pub enum ReactorsState {
    Loading,
    Ready {
        rows: Vec<Reactor>,
        /// Entries without an identity, summed over the loaded pages.
        skipped: usize,
        /// The smallest timestamp seen; the next page is asked with it as `before`.
        oldest: Option<MessageTs>,
        exhausted: bool,
        /// A request that gates the next page is out: that page itself, or a read of the first page
        /// (refresh, retry) that will replace the rows. Nothing else is asked meanwhile.
        loading_more: bool,
        more_failed: Option<String>,
    },
    Failed {
        reason: String,
        offline: bool,
    },
}

/// What the surface that opened a user card already knew of the person: drawn in every state, so
/// the card is never anonymous while it loads or fails. Memory only.
#[derive(Clone, Debug, PartialEq)]
pub struct UserCardSeed {
    pub user: UserId,
    pub name: Option<String>,
    pub avatar: Option<MediaRef>,
}

/// Where the open user card stands. A request always starts at `Loading`, so a card of an earlier
/// request is never shown as current.
#[derive(Clone, Debug, PartialEq)]
pub enum UserCardState {
    Loading,
    Ready(UserCard),
    /// The server has no record of the person.
    Missing,
    /// No card was produced; `offline` is set when the server could not be asked.
    Failed {
        reason: String,
        offline: bool,
    },
}

/// The one open user card, held in memory only and dropped on close. `generation` is the token of
/// the request it last sent; an outcome is applied only when it names the same person, carries that
/// token and the card is `Loading`, so an answer to a closed card, an earlier opening of the same
/// person or a superseded read is dropped.
#[derive(Clone, Debug, PartialEq)]
pub struct UserCardView {
    pub seed: UserCardSeed,
    pub state: UserCardState,
    pub generation: u64,
}

/// Lives only while the open card is eligible. Dropping it cancels both local timers;
/// the server subscription lapses on its own.
struct CardActivity {
    /// None until the first answer, including an empty answer on failure.
    common_chats: Option<Vec<CommonChat>>,
    request: Option<u64>,
    sample: Presence,
    _renewal: Task<()>,
    tick: Option<Task<()>>,
}

fn heartbeat_time(sample: Presence) -> Option<i64> {
    match sample {
        Presence::Online { last_seen, .. } | Presence::LastSeen(last_seen) => Some(last_seen),
        Presence::Unknown => None,
    }
}

/// The debounce of the open list's refresh as pure state, so tests drive it without a clock. Each
/// `schedule` hands out a ticket and disarms every earlier one; the timer holding the latest ticket
/// fires once, unless the schedule was cancelled meanwhile.
#[derive(Debug, Default)]
struct RefreshSchedule {
    last: u64,
    armed: Option<u64>,
}

impl RefreshSchedule {
    fn schedule(&mut self) -> u64 {
        self.last += 1;
        self.armed = Some(self.last);
        self.last
    }

    fn cancel(&mut self) {
        self.armed = None;
    }

    /// Whether the timer with `ticket` is the armed one; it disarms the schedule.
    fn fire(&mut self, ticket: u64) -> bool {
        if self.armed == Some(ticket) {
            self.armed = None;
            true
        } else {
            false
        }
    }
}

/// Where the one chat creation the store lets run stands. There is no state while none was started or
/// the last one ended in a chat; the dialog that started it keeps its own data, so a failure leaves
/// everything for another attempt.
#[derive(Clone, Debug, PartialEq)]
pub enum CreationState {
    /// A request is out (or the core is answering from the list); a second one is not sent.
    InFlight,
    /// Nothing was created (`unknown` false) or the result is not known and the chat may exist
    /// (`unknown` true); `reason` is ready to show. The core refreshed the list when `unknown` and it
    /// did not hold the chat.
    Failed { reason: String, unknown: bool },
    /// The chat may exist and the core could not read the chat list to tell (after an unknown result,
    /// or in the check before a new attempt). Another attempt is allowed: the core reads the list first.
    Unverified { reason: String },
}

/// A created chat the store selects as soon as the chat list holds it.
#[derive(Clone, Debug, PartialEq)]
enum PendingOpen {
    /// The chat the creation reply or the refreshed list named.
    Chat(ChatId),
    /// Nothing named it: the private chat with this person, whenever the list shows one.
    Partner(UserId),
}

#[derive(Clone, Debug, PartialEq)]
pub enum StoreEvent {
    Chats,
    Timeline {
        chat: ChatId,
        change: TimelineChange,
    },
    Media(MediaRef),
    /// The download state of this original changed (or was cleared).
    Download(MediaRef),
    /// Select this saved file in the platform file manager (emitted by `reveal_download`; the
    /// app-level subscription in `main.rs` makes the platform call).
    Reveal(PathBuf),
    Connection,
    Session,
    /// The account behind the session changed; `forget_account` ran. Whatever played for the
    /// previous account must stop.
    Account,
    /// The persisted drafts arrived.
    Drafts,
    /// An edit or deletion did not happen.
    ActionFailed {
        chat: ChatId,
        reason: String,
    },
    /// The answer to `toggle_follow`; `accepted` false: nothing changed as far as is known.
    ThreadFollowed {
        follow: bool,
        accepted: bool,
    },
    /// The answer to `change_chat`.
    ChatChanged {
        chat: ChatId,
        change: ChatChange,
        outcome: ChangeOutcome,
    },
    /// The answer to `edit_saved_statuses`; the list is already the server's when it could be read.
    SavedStatusesEdited(ChangeOutcome),
    /// A send was not queued; the UI puts the text and reply target back.
    SendRefused {
        draft: Draft,
        reason: String,
    },
    /// The server search state changed (issued, answered, failed or cancelled).
    Search,
    /// The member list state of this chat changed (requested, loaded or failed).
    Members(ChatId),
    /// The profile state changed (requested, loaded or failed).
    Profile,
    /// The open reactor list changed (opened, answered, failed, requested again or closed).
    Reactors,
    /// The open user card changed (opened, answered, failed, read again or closed).
    UserCard,
    /// The creation state changed (started, failed, ended or dismissed).
    Creation,
    /// A creation ended in a chat: `existing` when none had to be created, `chat` is `None` when it
    /// cannot be opened (the reply and the refreshed list do not name it). The chat is selected as
    /// soon as it is in the list (at once when the list already holds it).
    ChatCreated {
        chat: Option<ChatId>,
        existing: bool,
    },
    /// A message of someone else arrived live in `chat` (the core's `ClientEvent::Incoming`),
    /// emitted after the `Chats` of the same message. It changes nothing in the store: `Alerts`
    /// reads the chat's row for what to do with it.
    Incoming {
        chat: ChatId,
        preview: MessagePreview,
    },
}

/// The total of the unread counters of the chats that are not muted, as the chat list shows them
/// (the Dock badge, design D2). Muted chats are left out; the sum saturates.
pub fn badge_total(chats: &HashMap<ChatId, ChatSummary>) -> u32 {
    (chats.values())
        .filter(|chat| !chat.muted)
        .fold(0, |sum, chat| sum.saturating_add(chat.unread))
}

#[derive(Debug, Default)]
enum StatusState {
    #[default]
    Unknown,
    Loading,
    Known(OwnStatus),
    Sending {
        previous: Option<OwnStatus>,
        held: Option<OwnStatus>,
    },
}

impl StatusState {
    fn shown(&self) -> Option<&OwnStatus> {
        match self {
            Self::Known(status) => Some(status),
            Self::Sending { previous, .. } => previous.as_ref(),
            Self::Unknown | Self::Loading => None,
        }
    }

    fn receive(&mut self, incoming: OwnStatus) {
        // The engine resolves read/push races, including resets with no timestamp.
        // Only a pending write needs a separate observation to compare with its reply.
        if let Self::Sending { previous, held } = self {
            let latest = held.as_ref().or(previous.as_ref());
            if latest.is_none_or(|status| incoming.set_at > status.set_at) {
                *held = Some(incoming);
            }
        } else {
            *self = Self::Known(incoming);
        }
    }
}

struct StatusControl {
    state: StatusState,
    /// `None` until this connection's list was read.
    saved: Option<Vec<SavedStatus>>,
    /// An edit of `saved` is running.
    saved_editing: bool,
    error: Option<String>,
    clock: Clock,
    server_offset_ms: i64,
    expiry: Option<Task<()>>,
}

impl Default for StatusControl {
    fn default() -> Self {
        Self {
            state: StatusState::Unknown,
            saved: None,
            saved_editing: false,
            error: None,
            clock: Clock::system(),
            server_offset_ms: 0,
            expiry: None,
        }
    }
}

impl StatusControl {
    fn server_now_ms(&self) -> i64 {
        self.clock.now_us() / 1000 + self.server_offset_ms
    }

    fn schedule_expiry(&mut self, cx: &mut Context<ChatStore>) {
        self.expiry = None;
        let Some(end) = self.state.shown().and_then(status_end_ms) else {
            return;
        };
        let remaining = end - self.server_now_ms();
        if remaining > 0 {
            let timer = cx
                .background_executor()
                .timer(Duration::from_millis(remaining as u64));
            self.expiry = Some(cx.spawn(async move |this, cx| {
                timer.await;
                // Expiry is presentation only. Keep the original timestamp for ordering.
                this.update(cx, |_, cx| cx.notify()).ok();
            }));
        }
    }
}

fn status_end_ms(status: &OwnStatus) -> Option<i64> {
    Some(status.set_at? / 1000 + i64::from(status.change.duration?.get()) * 1000)
}

/// Borrow the server value rather than copying a custom status on every redraw.
fn effective(status: &OwnStatus, now_server_ms: i64) -> &OwnStatus {
    static EXPIRED: OwnStatus = OwnStatus {
        change: StatusChange {
            availability: Availability::Default,
            notifications: Notifications::Enabled,
            duration: None,
            custom: None,
        },
        set_at: None,
    };
    if status_end_ms(status).is_some_and(|end| now_server_ms >= end) {
        &EXPIRED
    } else {
        status
    }
}

pub struct StatusView<'a> {
    pub dot: Option<Availability>,
    pub title: &'static str,
    pub emoji: Option<&'a str>,
    pub text: Option<&'a str>,
    pub notifications_off: bool,
    pub pending: bool,
}

pub fn status_title(availability: Availability) -> &'static str {
    match availability {
        Availability::Default => "В сети",
        Availability::Away => "Нет на месте",
        Availability::Busy => "Отвечу позже",
        Availability::DoNotDisturb => "Не беспокоить",
    }
}

fn status_view(state: &StatusState, now_server_ms: i64) -> StatusView<'_> {
    let change = state.shown().map(|s| &effective(s, now_server_ms).change);
    let dot = change.map(|c| c.availability);
    let custom = change.and_then(|c| c.custom.as_ref());
    StatusView {
        dot,
        title: dot.map_or("Статус неизвестен", status_title),
        emoji: custom.map(|c| c.emoji.as_str()).filter(|s| !s.is_empty()),
        text: custom.map(|c| c.text.as_str()).filter(|s| !s.is_empty()),
        notifications_off: dot == Some(Availability::DoNotDisturb)
            || change.is_some_and(|c| c.notifications == Notifications::Disabled),
        pending: matches!(state, StatusState::Sending { .. }),
    }
}

/// Find the first whole second on the next local day, not 24 hours from today's
/// midnight: a clock change may shorten or lengthen the day. Starting at the
/// floored second rounds the duration up even in the last fraction of a second.
pub fn next_local_midnight_secs(now: Clock) -> u32 {
    seconds_to_next_day(now.now_us().div_euclid(1_000_000), |seconds| {
        day_key(seconds * 1_000_000, now)
    })
}

fn seconds_to_next_day(now: i64, day: impl Fn(i64) -> i64) -> u32 {
    let today = day(now);
    let (mut low, mut high) = (1, 2 * 86_400);
    while low < high {
        let mid = (low + high) / 2;
        if day(now + mid) <= today {
            low = mid + 1;
        } else {
            high = mid;
        }
    }
    low as u32
}

#[derive(Default)]
struct MediaCache {
    paths: HashMap<MediaRef, PathBuf>,
    requested: HashSet<MediaRef>,
}

impl MediaCache {
    /// Only avatars and thumbnails are automatic; originals and playback are explicit downloads.
    fn want_media(&mut self, media: &MediaRef, commands: &Sender<Command>) {
        if matches!(media.kind, MediaKind::File | MediaKind::Playback)
            || self.paths.contains_key(media)
            || self.requested.contains(media)
        {
            return;
        }
        self.requested.insert(media.clone());
        let _ = commands.try_send(Command::FetchMedia(media.clone()));
    }
}

pub struct ChatStore {
    commands: Sender<Command>,
    chats: HashMap<ChatId, ChatSummary>,
    chats_loaded: bool,
    selected: Option<ChatId>,
    timelines: HashMap<ChatId, Timeline>,
    media: MediaCache,
    downloads: HashMap<MediaRef, DownloadState>,
    connection: ConnectionState,
    session: SessionState,
    drafts: HashMap<ChatId, Draft>,
    typing: HashMap<ChatId, Vec<Typist>>,
    search: Option<SearchState>,
    in_chat_search: Option<InChatSearchState>,
    media_lists: Option<MediaLists>,
    /// Shared across scopes and never reset, even on an account switch.
    last_search: SearchId,
    /// Member lists by chat, held in memory only.
    members: HashMap<ChatId, MembersState>,
    /// Chats whose `LoadMembers` was sent before the connection last came back and is still out. Its
    /// answer may predate the reconnect, so it is dropped and the list is asked for once more.
    members_stale: HashSet<ChatId>,
    profile: Option<ProfileState>,
    /// The same for the profile read.
    profile_stale: bool,
    status: StatusControl,
    creation: Option<CreationState>,
    /// The person of the creation in flight.
    creating: Option<UserId>,
    /// A created chat to select once the list holds it.
    pending_open: Option<PendingOpen>,
    /// The open reactor list.
    reactors: Option<ReactorsView>,
    /// The open user card.
    user_card: Option<UserCardView>,
    card_activity: Option<CardActivity>,
    /// Shared by reactor, user card and media reads; never reset by close, reopen or sign-out.
    next_request: u64,
    /// When the open list is read again after a change of its message's reactions.
    refresh: RefreshSchedule,
    /// The timer of `refresh`; replacing or dropping it cancels the wait.
    refresh_timer: Option<Task<()>>,
    /// The thread list (design D5). Held apart from `chats`: no thread is a chat row.
    threads: ThreadsState,
    /// Chats whose change waits for its answer.
    changing: HashSet<ChatId>,
    /// The open thread. The core has one open conversation at a time, so opening a thread
    /// replaces the chat in it; `selected` stays the user's chat and is opened again when the
    /// thread closes.
    selected_thread: Option<ThreadId>,
    /// The open thread's parent, once a history answer has dropped it from its chat's timeline: the
    /// thread stays open and goes on showing it as last known. The core's cache dropped it as well,
    /// so until an edit or a history page brings it back no count or reaction change arrives for it.
    evicted_parent: Option<Message>,
    /// The open thread's row, once the list lost it (it was unfollowed): the title of the view.
    dropped_row: Option<ThreadSummary>,
    /// The newest page of the open thread could not be read.
    thread_failed: bool,
}

impl EventEmitter<StoreEvent> for ChatStore {}

impl ChatStore {
    /// Drains `events` on the foreground executor until the channel closes or the store is dropped.
    pub fn new(
        events: Receiver<ClientEvent>,
        commands: Sender<Command>,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.spawn(async move |this, cx| {
            while let Ok(event) = events.recv().await {
                if this.update(cx, |store, cx| store.apply(event, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        Self {
            commands,
            chats: HashMap::new(),
            chats_loaded: false,
            selected: None,
            timelines: HashMap::new(),
            media: MediaCache::default(),
            downloads: HashMap::new(),
            connection: ConnectionState::Connecting,
            session: SessionState::Active,
            drafts: HashMap::new(),
            typing: HashMap::new(),
            search: None,
            in_chat_search: None,
            media_lists: None,
            last_search: SearchId(0),
            members: HashMap::new(),
            members_stale: HashSet::new(),
            profile: None,
            profile_stale: false,
            status: StatusControl::default(),
            creation: None,
            creating: None,
            pending_open: None,
            reactors: None,
            user_card: None,
            card_activity: None,
            next_request: 0,
            refresh: RefreshSchedule::default(),
            refresh_timer: None,
            threads: ThreadsState::default(),
            changing: HashSet::new(),
            selected_thread: None,
            evicted_parent: None,
            dropped_row: None,
            thread_failed: false,
        }
    }

    /// Drops everything held of the account that was shown: the chat list, timelines, files,
    /// transfers and every open read.
    fn deselect(&mut self) {
        self.selected = None;
        self.in_chat_search = None;
        self.media_lists = None;
    }

    fn forget_account(&mut self) {
        self.chats.clear();
        self.chats_loaded = false;
        self.selected = None;
        self.timelines.clear();
        self.media.paths.clear();
        self.media.requested.clear();
        self.downloads.clear();
        self.search = None;
        self.in_chat_search = None;
        self.media_lists = None;
        self.members.clear();
        self.members_stale.clear();
        self.profile = None;
        self.profile_stale = false;
        self.status = StatusControl::default();
        self.reactors = None;
        self.user_card = None;
        self.card_activity = None;
        self.cancel_refresh();
        self.creation = None;
        self.creating = None;
        self.pending_open = None;
        self.drafts.clear();
        self.typing.clear();
        self.threads = ThreadsState::default();
        self.changing.clear();
        self.dropped_row = None;
        self.selected_thread = None;
        self.evicted_parent = None;
    }

    pub fn apply(&mut self, event: ClientEvent, cx: &mut Context<Self>) {
        match event {
            ClientEvent::ChatsReplaced(chats) => {
                for chat in &chats {
                    self.want_media(chat.avatar.as_ref());
                }
                self.chats = chats.into_iter().map(|c| (c.id.clone(), c)).collect();
                self.chats_loaded = true;
                if self
                    .selected
                    .as_ref()
                    .is_some_and(|id| !self.chats.contains_key(id))
                {
                    self.deselect();
                }
                cx.emit(StoreEvent::Chats);
                self.open_pending(cx);
            }
            ClientEvent::ChatUpdated(chat) => {
                self.want_media(chat.avatar.as_ref());
                self.chats.insert(chat.id.clone(), chat);
                cx.emit(StoreEvent::Chats);
                self.open_pending(cx);
            }
            ClientEvent::History(chunk) => self.apply_history(chunk, cx),
            ClientEvent::PinChanged { chat, pinned } => {
                // An equal value, or a chat that is not shown, is no UI update.
                if !self.set_pinned(&chat, pinned) {
                    return;
                }
            }
            ClientEvent::Incoming { chat, preview } => {
                // Only the arrival is announced: no row, counter or timeline changes, so no redraw.
                cx.emit(StoreEvent::Incoming { chat, preview });
                return;
            }
            ClientEvent::MessageUpserted(message) => self.upsert(message, cx),
            ClientEvent::ReactionsChanged {
                chat,
                timestamp,
                reactions,
            } => {
                let version = reactions.version;
                self.set_reactions(&chat, timestamp, reactions, cx);
                self.reactions_changed(&chat, timestamp, version, cx);
            }
            ClientEvent::ThreadBriefChanged {
                chat,
                timestamp,
                thread,
            } => self.set_thread_brief(&chat, timestamp, thread, cx),
            ClientEvent::MessageDeleted { chat, timestamp } => {
                self.delete(&chat, timestamp, cx);
                self.reactors_gone(&chat, timestamp, cx);
            }
            ClientEvent::MediaReady { media, path } => {
                self.media.paths.insert(media.clone(), path);
                cx.emit(StoreEvent::Media(media));
            }
            // Re-requested when the chat or message that shows it is applied again.
            ClientEvent::MediaUnavailable(media) => {
                self.media.requested.remove(&media);
            }
            ClientEvent::Connection(state) => {
                // A read still out when the connection comes back was sent before it: its answer is
                // not current (the HTTP request is not cancelled by the drop).
                let reconnected = state == ConnectionState::Online && self.connection != state;
                if reconnected {
                    self.members_stale.extend(
                        (self.members.iter())
                            .filter(|(_, s)| **s == MembersState::Loading)
                            .map(|(chat, _)| chat.clone()),
                    );
                    self.profile_stale = self.profile == Some(ProfileState::Loading);
                    self.status.state = StatusState::Loading;
                } else if state != ConnectionState::Online {
                    // A dropped write is reported just before the disconnect. Lose the
                    // connection's status, but leave the reason visible to the user.
                    self.status.state = StatusState::Unknown;
                    self.status.server_offset_ms = 0;
                    self.status.saved = None;
                    self.status.expiry = None;
                    self.card_activity = None;
                }
                self.connection = state;
                if reconnected {
                    for tab in [MediaTab::Files, MediaTab::Links, MediaTab::Media] {
                        if self
                            .media_list(tab)
                            .is_some_and(|s| s.status == MediaStatus::Failed(MediaFailure::Offline))
                        {
                            self.request_media(tab);
                        }
                    }
                }
                cx.emit(StoreEvent::Connection);
            }
            ClientEvent::SessionExpired => {
                self.status = StatusControl::default();
                self.card_activity = None;
                self.session = SessionState::Expired;
                self.creation = None;
                self.creating = None;
                self.pending_open = None;
                cx.emit(StoreEvent::Session);
            }
            ClientEvent::SignedOut => {
                self.forget_account();
                self.session = SessionState::SignedOut;
                cx.emit(StoreEvent::Session);
            }
            ClientEvent::AccountSwitched => {
                self.forget_account();
                cx.emit(StoreEvent::Account);
            }
            ClientEvent::Drafts(drafts) => {
                self.drafts = drafts.into_iter().map(|d| (d.chat.clone(), d)).collect();
                cx.emit(StoreEvent::Drafts);
            }
            ClientEvent::PendingSettled { chat, payload } => self.settle(&chat, &payload, cx),
            ClientEvent::SendRefused { draft, reason } => {
                cx.emit(StoreEvent::SendRefused { draft, reason })
            }
            ClientEvent::Typing {
                chat,
                user,
                name,
                until,
            } => self.typing_started(chat, user, name, until, cx),
            ClientEvent::ActionFailed { chat, reason } => {
                cx.emit(StoreEvent::ActionFailed { chat, reason })
            }
            ClientEvent::DownloadProgress {
                media,
                received,
                total,
            } => {
                self.set_download(media, Some(DownloadState::Running { received, total }), cx);
            }
            ClientEvent::Downloaded { media, path } => {
                self.set_download(media, Some(DownloadState::Saved(path)), cx)
            }
            ClientEvent::DownloadFailed { media, reason } => {
                self.set_download(media, Some(DownloadState::Failed(reason)), cx);
            }
            ClientEvent::DownloadCancelled(media) => self.set_download(media, None, cx),
            ClientEvent::SearchResults { id, hits } => {
                self.finish_search(id, Some(hits), SearchStatus::Ready, cx)
            }
            ClientEvent::SearchFailed { id, reason } => {
                self.finish_search(id, None, SearchStatus::Failed(reason), cx);
            }
            ClientEvent::InChatSearchResults {
                id,
                chat,
                hits,
                full,
            } => {
                let Some(state) = self.pending_in_chat_search(id, &chat) else {
                    return;
                };
                state.status = SearchStatus::Ready;
                state.hits = hits;
                state.full = full;
            }
            ClientEvent::InChatSearchFailed { id, chat, reason } => {
                let Some(state) = self.pending_in_chat_search(id, &chat) else {
                    return;
                };
                state.status = SearchStatus::Failed(reason);
            }
            ClientEvent::MediaLoaded {
                chat,
                tab,
                request,
                mut page,
            } => {
                if let Some(lists) = &self.media_lists
                    && !lists.deleted.is_empty()
                {
                    page.items
                        .retain(|item| !lists.deleted.contains(&media_timestamp(item)));
                }
                let Some(state) = Self::pending_media(&mut self.media_lists, &chat, tab, request)
                else {
                    return;
                };
                if tab == MediaTab::Media {
                    for item in &page.items {
                        if let MediaListItem::Picture { pictures, .. } = item
                            && let Some(cover) = pictures.first()
                        {
                            self.media.want_media(&cover.media, &self.commands);
                        }
                    }
                }
                if state.items.is_empty() {
                    state.items = page.items;
                } else {
                    state.items.extend(page.items);
                }
                state.next = page.next;
                state.more = page.more;
                state.status = MediaStatus::Ready;
            }
            ClientEvent::MediaFailed {
                chat,
                tab,
                request,
                reason,
            } => {
                let Some(state) = Self::pending_media(&mut self.media_lists, &chat, tab, request)
                else {
                    return;
                };
                state.status = MediaStatus::Failed(reason);
            }
            ClientEvent::Members(members) => {
                self.finish_members(members.chat.clone(), MembersState::Ready(members), cx)
            }
            ClientEvent::MembersFailed {
                chat,
                reason,
                offline,
            } => {
                self.finish_members(chat, MembersState::Failed { reason, offline }, cx);
            }
            ClientEvent::OwnStatus {
                status,
                server_time_micros,
            } => {
                if self.connection != ConnectionState::Online
                    || self.session != SessionState::Active
                {
                    return;
                }
                if let Some(status) = status {
                    // A push has no clock; it must not erase the last read's correction.
                    if let Some(server) = server_time_micros {
                        self.status.server_offset_ms =
                            server / 1000 - self.status.clock.now_us() / 1000;
                        self.schedule_presence_tick(cx);
                    }
                    self.status.state.receive(status);
                    self.status.schedule_expiry(cx);
                } else if !matches!(self.status.state, StatusState::Sending { .. }) {
                    self.status.state = StatusState::Unknown;
                    self.status.expiry = None;
                }
            }
            ClientEvent::SavedStatuses(saved) => {
                if self.connection == ConnectionState::Online
                    && self.session == SessionState::Active
                {
                    self.status.saved = Some(saved);
                }
            }
            ClientEvent::SavedStatusesEdited(outcome) => {
                self.status.saved_editing = false;
                cx.emit(StoreEvent::SavedStatusesEdited(outcome));
            }
            ClientEvent::StatusSent(sent) => {
                let StatusState::Sending { held, .. } = &mut self.status.state else {
                    return;
                };
                let newer = held.take().filter(|status| status.set_at > sent.set_at);
                self.status.state = StatusState::Known(newer.unwrap_or(sent));
                self.status.schedule_expiry(cx);
            }
            ClientEvent::StatusFailed { reason, .. } => {
                self.status.error = Some(reason);
                if let StatusState::Sending { previous, held } = &mut self.status.state {
                    self.status.state = held
                        .take()
                        .or_else(|| previous.take())
                        .map_or(StatusState::Unknown, StatusState::Known);
                    self.status.schedule_expiry(cx);
                }
            }
            ClientEvent::Profile(profile) => self.finish_profile(ProfileState::Ready(profile), cx),
            ClientEvent::ProfileFailed { reason, offline } => {
                self.finish_profile(ProfileState::Failed { reason, offline }, cx);
            }
            ClientEvent::Reactors(page) => self.finish_reactors(page, cx),
            ClientEvent::ReactorsFailed {
                chat,
                timestamp,
                request,
                reason,
                offline,
            } => self.fail_reactors(&chat, timestamp, request, reason, offline, cx),
            ClientEvent::PersonPresence {
                user,
                request,
                presence,
            } => {
                self.apply_presence(&user, request, presence, cx);
                return;
            }
            ClientEvent::CommonChats {
                user,
                request,
                items,
            } => {
                let (Some(activity), Some(view)) = (&mut self.card_activity, &self.user_card)
                else {
                    return;
                };
                if view.seed.user != user
                    || view.generation != request
                    || activity.common_chats.is_some()
                {
                    return;
                }
                for avatar in items.iter().filter_map(|item| item.avatar.as_ref()) {
                    self.media.want_media(avatar, &self.commands);
                }
                activity.common_chats = Some(items);
            }
            ClientEvent::UserCard { request, card } => {
                self.finish_user_card(&card.user.clone(), request, UserCardState::Ready(card), cx)
            }
            ClientEvent::UserCardMissing { user, request } => {
                self.finish_user_card(&user, request, UserCardState::Missing, cx)
            }
            ClientEvent::UserCardFailed {
                user,
                request,
                reason,
                offline,
            } => self.finish_user_card(
                &user,
                request,
                UserCardState::Failed { reason, offline },
                cx,
            ),
            ClientEvent::ChatCreated { chat, existing } => self.chat_created(chat, existing, cx),
            ClientEvent::CreationFailed { reason, unknown } => {
                self.creation_failed(CreationState::Failed { reason, unknown }, cx);
            }
            ClientEvent::CreationUnverified { reason } => {
                self.creation_failed(CreationState::Unverified { reason }, cx)
            }
            ClientEvent::ChatChanged {
                chat,
                change,
                outcome,
            } => {
                self.changing.remove(&chat);
                if (&change, &outcome) == (&ChatChange::Leave, &ChangeOutcome::Accepted)
                    && self.selected.as_ref() == Some(&chat)
                {
                    // Left: the chat is closed, also while the server still lists it.
                    self.deselect();
                }
                cx.emit(StoreEvent::ChatChanged {
                    chat,
                    change,
                    outcome,
                });
            }
            ClientEvent::ThreadsFollowed(threads) => self.threads.followed = Some(threads),
            ClientEvent::ThreadFollowed {
                thread,
                follow,
                accepted,
            } => {
                self.threads.following.remove(&thread);
                if let Some(followed) = self.threads.followed.as_mut().filter(|_| accepted) {
                    if follow {
                        followed.insert(thread);
                    } else {
                        followed.remove(&thread);
                    }
                }
                cx.emit(StoreEvent::ThreadFollowed { follow, accepted });
            }
            ClientEvent::Threads(rows) => {
                self.keep_row_of_open_thread(&rows);
                self.threads.replace(rows);
                self.want_thread_media();
            }
            ClientEvent::ThreadUpdated(row) => {
                self.threads.update(row);
                self.want_thread_media();
            }
            // The message carries the thread's id as its chat, so the thread's timeline is
            // kept by the code that keeps a chat's.
            // A change of its reactions and its deletion arrive this way too.
            ClientEvent::ThreadMessage { message, .. } => {
                let (chat, ts) = (message.chat.clone(), message.timestamp);
                let version = message.reactions.version;
                let deleted = message.body == MessageBody::Deleted;
                self.upsert(message, cx);
                if deleted {
                    self.reactors_gone(&chat, ts, cx);
                } else {
                    self.reactions_changed(&chat, ts, version, cx);
                }
            }
            ClientEvent::ThreadsFailed => self.threads.error = true,
            ClientEvent::ThreadPage { thread, loaded } => {
                if self.selected_thread.as_ref() == Some(&thread) {
                    self.thread_failed = !loaded;
                }
            }
        }
        cx.notify();
    }

    pub fn status_view(&self) -> StatusView<'_> {
        status_view(&self.status.state, self.status.server_now_ms())
    }

    pub fn saved_statuses(&self) -> &[SavedStatus] {
        self.status.saved.as_deref().unwrap_or_default()
    }

    /// The list is known and no edit of it is running.
    pub fn can_edit_saved(&self) -> bool {
        self.connection == ConnectionState::Online
            && self.session == SessionState::Active
            && self.status.saved.is_some()
            && !self.status.saved_editing
    }

    /// What the menu shows of the list follows the server, never the request.
    pub fn edit_saved_statuses(&mut self, edit: SavedStatusEdit, cx: &mut Context<Self>) -> bool {
        if !self.can_edit_saved()
            || self
                .commands
                .try_send(Command::EditSavedStatuses(edit))
                .is_err()
        {
            return false;
        }
        self.status.saved_editing = true;
        cx.notify();
        true
    }

    pub fn status_error(&self) -> Option<&str> {
        self.status.error.as_deref()
    }

    pub fn set_status(&mut self, change: StatusChange, cx: &mut Context<Self>) -> bool {
        if self.connection != ConnectionState::Online
            || self.session != SessionState::Active
            || matches!(self.status.state, StatusState::Sending { .. })
        {
            return false;
        }
        if self.commands.try_send(Command::SetStatus(change)).is_err() {
            return false;
        }
        let previous = match std::mem::take(&mut self.status.state) {
            StatusState::Known(status) => Some(status),
            _ => None,
        };
        self.status.state = StatusState::Sending {
            previous,
            held: None,
        };
        self.status.error = None;
        cx.notify();
        true
    }

    /// Stores the pin of a listed chat. Returns whether the open chat's bar has to be drawn
    /// again: the value differs and the chat is the open one. Touches nothing but the summary's
    /// `pinned_message`: no timeline, row preview or order, unread counter or typing state.
    fn set_pinned(&mut self, chat: &ChatId, pinned: Option<PinnedMessage>) -> bool {
        let Some(summary) = self.chats.get_mut(chat) else {
            return false;
        };
        if summary.pinned_message == pinned {
            return false;
        }
        summary.pinned_message = pinned;
        self.selected.as_ref() == Some(chat)
    }

    /// Opens a chat: the core answers with its newest chunk. Never marks anything as read.
    pub fn select(&mut self, chat: ChatId, cx: &mut Context<Self>) {
        // Any choice of the user ends the wait for a created chat.
        self.pending_open = None;
        let thread_open = self.selected_thread.take().is_some();
        self.evicted_parent = None;
        if self.selected.as_ref() == Some(&chat) && !thread_open {
            return;
        }
        if let Some(timeline) = self.timelines.get_mut(&chat) {
            timeline.loading_older = false;
        }
        self.in_chat_search = None;
        self.media_lists = None;
        self.selected = Some(chat.clone());
        self.send(Command::OpenChat(chat));
        cx.notify();
    }

    /// Requests the chunk before the oldest loaded message, once, unless the start of history is known.
    pub fn load_older(&mut self, chat: &ChatId, cx: &mut Context<Self>) {
        let Some(timeline) = self.timelines.get_mut(chat) else {
            return;
        };
        if !timeline.loaded || timeline.reached_start || timeline.loading_older {
            return;
        }
        let Some(before) = timeline.messages.first().map(|m| m.timestamp) else {
            return;
        };
        timeline.loading_older = true;
        self.send(Command::LoadOlder {
            chat: chat.clone(),
            before,
        });
        cx.emit(StoreEvent::Timeline {
            chat: chat.clone(),
            change: TimelineChange::Status,
        });
        cx.notify();
    }

    pub fn sign_out(&mut self) {
        self.card_activity = None;
        self.send(Command::SignOut);
    }

    /// Queues a message; the core answers with the pending copy. Sending replaces the chat's draft.
    pub fn send_text(
        &mut self,
        chat: ChatId,
        text: String,
        reply_to: Option<ReplyTarget>,
        cx: &mut Context<Self>,
    ) {
        self.drafts.remove(&chat);
        self.send(Command::Send {
            chat,
            text,
            reply_to,
        });
        cx.notify();
    }

    pub fn retry(&self, payload: PayloadId) {
        self.send(Command::Retry(payload));
    }

    pub fn edit(&self, chat: ChatId, timestamp: MessageTs, text: String) {
        self.send(Command::Edit {
            chat,
            timestamp,
            text,
        });
    }

    pub fn delete_message(&self, chat: ChatId, timestamp: MessageTs) {
        self.send(Command::Delete { chat, timestamp });
    }

    /// The user chose `code` on a message: the core decides between add, replace and remove.
    pub fn toggle_reaction(&self, chat: ChatId, timestamp: MessageTs, code: ReactionCode) {
        self.send(Command::ToggleReaction {
            chat,
            timestamp,
            code,
        });
    }

    pub fn mark_read(&self, chat: ChatId, timestamp: MessageTs, seq: i64) {
        self.send(Command::MarkRead {
            chat,
            timestamp,
            seq,
        });
    }

    /// The user changed the composer text of `chat`.
    pub fn typing(&self, chat: ChatId) {
        self.send(Command::Typing(chat));
    }

    pub fn draft(&self, chat: &ChatId) -> Option<&Draft> {
        self.drafts.get(chat)
    }

    /// Remembers the composer state of a chat and asks the core to persist it; nothing happens when
    /// it equals what is already stored. An empty text with no reply removes the draft.
    pub fn save_draft(&mut self, draft: Draft, cx: &mut Context<Self>) {
        if draft.text.is_empty() && draft.reply_to.is_none() {
            if self.drafts.remove(&draft.chat).is_none() {
                return;
            }
        } else if self.drafts.get(&draft.chat) == Some(&draft) {
            return;
        } else {
            self.drafts.insert(draft.chat.clone(), draft.clone());
        }
        self.send(Command::SaveDraft(draft));
        cx.notify();
    }

    /// Who is typing in `chat`, as shown in the header and the chat row.
    pub fn typing_text(&self, chat: &ChatId) -> Option<String> {
        let typists = self.typing.get(chat).filter(|t| !t.is_empty())?;
        if self
            .chats
            .get(chat)
            .is_some_and(|c| c.kind == ChatKind::Private)
        {
            return Some("печатает…".into());
        }
        let first = typists[0].name.as_deref().unwrap_or("Кто-то");
        Some(match typists.len() {
            1 => format!("{first} печатает…"),
            n => format!("{first} и ещё {} печатают…", n - 1),
        })
    }

    fn typing_started(
        &mut self,
        chat: ChatId,
        user: UserId,
        name: Option<String>,
        until: Instant,
        cx: &mut Context<Self>,
    ) {
        let now = cx.background_executor().now();
        if until <= now {
            return;
        }
        let typists = self.typing.entry(chat).or_default();
        match typists.iter_mut().find(|t| t.user == user) {
            Some(typist) => {
                typist.name = name.or(typist.name.take());
                typist.until = until;
            }
            None => typists.push(Typist { user, name, until }),
        }
        let wait = until - now;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            this.update(cx, |store, cx| store.expire_typing(cx)).ok();
        })
        .detach();
    }

    fn expire_typing(&mut self, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        for typists in self.typing.values_mut() {
            typists.retain(|t| t.until > now);
        }
        self.typing.retain(|_, typists| !typists.is_empty());
        cx.notify();
    }

    /// A message by `user` ends their typing.
    fn typing_stopped(&mut self, chat: &ChatId, user: &UserId) {
        if let Some(typists) = self.typing.get_mut(chat) {
            typists.retain(|t| &t.user != user);
            if typists.is_empty() {
                self.typing.remove(chat);
            }
        }
    }

    /// Drops the local copy of a send the server has confirmed or echoed; its server copy follows.
    fn settle(&mut self, chat: &ChatId, payload: &PayloadId, cx: &mut Context<Self>) {
        let Some(timeline) = self.timelines.get_mut(chat) else {
            return;
        };
        let pending = |m: &Message| matches!(&m.delivery, Delivery::Pending(p) | Delivery::Failed { payload: p, .. } if p == payload);
        let Some(at) = timeline.messages.iter().position(pending) else {
            return;
        };
        timeline.messages.remove(at);
        cx.emit(StoreEvent::Timeline {
            chat: chat.clone(),
            change: TimelineChange::Removed { at },
        });
    }

    pub fn chat(&self, id: &ChatId) -> Option<&ChatSummary> {
        self.chats.get(id)
    }

    pub fn chats_loaded(&self) -> bool {
        self.chats_loaded
    }

    pub fn chat_count(&self) -> usize {
        self.chats.len()
    }

    /// `badge_total` of the chats held now.
    pub fn badge_count(&self) -> u32 {
        badge_total(&self.chats)
    }

    pub fn threads(&self) -> &ThreadsState {
        &self.threads
    }

    /// Asks the core for the thread list: the cached rows first, then the server's. Also the
    /// retry after a failure.
    pub fn load_threads(&mut self, cx: &mut Context<Self>) {
        self.threads.error = false;
        self.send(Command::LoadThreads);
        cx.notify();
    }

    /// The request of the thread list that no screen asks for, made once when the window opens (the
    /// chat list does not matter: with no chat cached it may never come): the cache answers at once,
    /// then the server, so the sidebar badge counts the unread threads before the list is opened. The
    /// core reads the list again on every connection after this.
    pub fn ask_threads(&mut self) {
        self.send(Command::LoadThreads);
    }

    pub fn selected_thread(&self) -> Option<&ThreadId> {
        self.selected_thread.as_ref()
    }

    /// The parent chat and message of the open thread: from the thread's row, or, when the list does not
    /// hold it (a thread opened from its message), from the parent chat's loaded messages, where a deleted
    /// one is kept as its placeholder.
    pub fn thread_parent(&self) -> Option<(ChatId, &Message)> {
        let id = self.selected_thread.as_ref()?;
        let row = self.threads.rows.iter().find(|row| &row.id == id);
        if let Some(row) = row
            && let Some(parent) = &row.parent
        {
            return Some((row.parent_chat.clone(), parent));
        }
        let ThreadRef { parent, parent_ts } = parse_thread_id(&id.0)?;
        let message = self.loaded_message(&parent, parent_ts).or_else(|| {
            self.evicted_parent
                .as_ref()
                .filter(|m| m.chat == parent && m.timestamp == parent_ts)
        })?;
        Some((parent, message))
    }

    /// The open thread is about to lose its row (it was unfollowed): the view keeps what it shows of it.
    fn keep_row_of_open_thread(&mut self, rows: &[ThreadSummary]) {
        let Some(id) = &self.selected_thread else {
            return;
        };
        if rows.iter().any(|row| &row.id == id) {
            return;
        }
        let Some(row) = self.threads.rows.iter().find(|row| &row.id == id) else {
            return;
        };
        self.dropped_row = Some(row.clone());
        if let Some(parent) = &row.parent {
            self.evicted_parent = Some(parent.clone());
        }
    }

    /// Whether the controls that change `chat` work: online, with no change of it on the way.
    pub fn can_change(&self, chat: &ChatId) -> bool {
        self.connection == ConnectionState::Online && !self.changing.contains(chat)
    }

    /// The user changed `chat`. What the app shows of it follows the chat list, never the request.
    pub fn change_chat(&mut self, chat: ChatId, change: ChatChange, cx: &mut Context<Self>) {
        if self.can_change(&chat) {
            self.changing.insert(chat.clone());
            self.send(Command::ChangeChat { chat, change });
            cx.notify();
        }
    }

    /// Whether the account follows the open thread: `None` while that is not known, and for a thread
    /// nobody has answered in, which does not exist yet.
    pub fn thread_followed(&self) -> Option<bool> {
        let id = self.selected_thread.as_ref()?;
        let followed = self.threads.followed.as_ref()?.contains(id);
        (followed || !self.thread_unstarted()).then_some(followed)
    }

    /// Whether a follow change of the open thread waits for its answer.
    pub fn follow_pending(&self) -> bool {
        (self.selected_thread.as_ref()).is_some_and(|id| self.threads.following.contains(id))
    }

    /// The user chose the follow control of the open thread. What it shows changes with the answer.
    pub fn toggle_follow(&mut self, cx: &mut Context<Self>) {
        let (Some(thread), Some(followed)) = (self.selected_thread.clone(), self.thread_followed())
        else {
            return;
        };
        if self.threads.following.insert(thread.clone()) {
            self.send(Command::FollowThread {
                thread,
                follow: !followed,
            });
            cx.notify();
        }
    }

    fn loaded_message(&self, chat: &ChatId, ts: MessageTs) -> Option<&Message> {
        let messages = &self.timelines.get(chat)?.messages;
        let at = messages.binary_search_by_key(&ts, |m| m.timestamp).ok()?;
        Some(&messages[at])
    }

    /// Applies a change of the message `(chat, ts)` to the kept copy of the open thread's parent.
    fn change_evicted_parent(
        &mut self,
        chat: &ChatId,
        ts: MessageTs,
        change: impl FnOnce(&mut Message),
        cx: &mut Context<Self>,
    ) {
        let Some(parent) = self
            .evicted_parent
            .as_mut()
            .filter(|m| m.chat == *chat && m.timestamp == ts)
        else {
            return;
        };
        change(parent);
        cx.emit(StoreEvent::Timeline {
            chat: chat.clone(),
            change: TimelineChange::Delta {
                prepended: 0,
                appended: 0,
                touched: vec![],
            },
        });
    }

    /// The parent chat's name and the reply count of the open thread, from the same places.
    pub fn thread_title(&self) -> Option<(&str, u32)> {
        let id = self.selected_thread.as_ref()?;
        if let Some(row) = self.threads.rows.iter().find(|row| &row.id == id) {
            return Some((&row.parent_chat_title, row.replies));
        }
        let counted = self.thread_parent().and_then(|(chat, message)| {
            Some((self.chat(&chat)?.title.as_str(), message.thread?.replies))
        });
        let dropped = (self.dropped_row.as_ref())
            .filter(|row| &row.id == id)
            .map(|row| (row.parent_chat_title.as_str(), row.replies));
        match (counted, dropped) {
            (Some((title, a)), Some((_, b))) => Some((title, a.max(b))),
            (a, b) => a.or(b),
        }
    }

    /// Whether nobody has answered in the open thread as far as is known here: the list lacks it, and its
    /// parent message counts no reply.
    pub fn thread_unstarted(&self) -> bool {
        let listed = |id| self.threads.rows.iter().any(|row| &row.id == id);
        !self.selected_thread.as_ref().is_some_and(listed)
            && self.dropped_row.as_ref().map(|row| &row.id) != self.selected_thread.as_ref()
            && self
                .thread_parent()
                .is_some_and(|(_, m)| m.thread.is_none_or(|t| t.replies == 0))
    }

    /// Whether the newest page of the open thread could not be read; reading it clears this.
    pub fn thread_failed(&self) -> bool {
        self.thread_failed
    }

    /// The retry of a failed page of the open thread.
    pub fn reload_thread(&mut self, cx: &mut Context<Self>) {
        if let Some(thread) = self.selected_thread.clone() {
            self.thread_failed = false;
            self.send(Command::OpenThread(thread));
            cx.notify();
        }
    }

    /// Opens a thread: the core answers with its newest page, as for a chat. Never marks
    /// anything as read. Older pages are `load_older` of the thread's id as a chat id.
    pub fn select_thread(&mut self, thread: ThreadId, cx: &mut Context<Self>) {
        // Like any choice of the user, this ends the wait for a created chat.
        self.pending_open = None;
        if self.selected_thread.as_ref() == Some(&thread) {
            return;
        }
        self.selected_thread = Some(thread.clone());
        self.thread_failed = false;
        self.evicted_parent = None;
        self.send(Command::OpenThread(thread));
        self.want_thread_media();
        cx.notify();
    }

    /// Closes the open thread. The core's open conversation goes back to the chat the user
    /// had selected; with none, nothing is open in the core.
    pub fn close_thread(&mut self, cx: &mut Context<Self>) {
        if self.selected_thread.take().is_none() {
            return;
        }
        self.evicted_parent = None;
        self.send(match self.selected.clone() {
            Some(chat) => Command::OpenChat(chat),
            None => Command::CloseThread,
        });
        cx.notify();
    }

    pub fn selected(&self) -> Option<&ChatId> {
        self.selected.as_ref()
    }

    pub fn timeline(&self, id: &ChatId) -> Option<&Timeline> {
        self.timelines.get(id)
    }

    pub fn media_path(&self, media: &MediaRef) -> Option<&Path> {
        self.media.paths.get(media).map(PathBuf::as_path)
    }

    /// Starts saving `original` (kind `File`, or `Playback` for the private copy) under `name`. The card shows `Running` at once;
    /// when the connection is not online nothing is sent and the state is `Failed(Offline)`. A download
    /// already running for the same file is not started twice.
    pub fn download(&mut self, original: MediaRef, name: Option<String>, cx: &mut Context<Self>) {
        if matches!(
            self.downloads.get(&original),
            Some(DownloadState::Running { .. })
        ) {
            return;
        }
        if self.connection != ConnectionState::Online {
            self.set_download(
                original,
                Some(DownloadState::Failed(DownloadFailure::Offline)),
                cx,
            );
            cx.notify();
            return;
        }
        self.set_download(
            original.clone(),
            Some(DownloadState::Running {
                received: 0,
                total: None,
            }),
            cx,
        );
        self.send(Command::Download {
            media: original,
            name,
        });
        cx.notify();
    }

    /// Asks the core to stop a running download; the state clears when `DownloadCancelled` arrives.
    pub fn cancel_download(&self, original: &MediaRef) {
        if matches!(
            self.downloads.get(original),
            Some(DownloadState::Running { .. })
        ) {
            self.send(Command::CancelDownload(original.clone()));
        }
    }

    pub fn download_state(&self, original: &MediaRef) -> Option<&DownloadState> {
        self.downloads.get(original)
    }

    /// Asks to show the file saved for `original` in the file manager. Does nothing unless the state is
    /// `Saved(path)`. A file that definitely no longer exists (`Ok(false)`) clears the state, so the card
    /// returns to "download", and emits no `Reveal`; otherwise (`Ok(true)` or a stat error) it emits
    /// `StoreEvent::Reveal(path)` and the file manager decides. No command is sent, nothing is logged,
    /// and the connection is not consulted: the action is local.
    pub fn reveal_download(&mut self, original: &MediaRef, cx: &mut Context<Self>) {
        let Some(DownloadState::Saved(path)) = self.downloads.get(original) else {
            return;
        };
        if matches!(path.try_exists(), Ok(false)) {
            self.set_download(original.clone(), None, cx);
            cx.notify();
            return;
        }
        cx.emit(StoreEvent::Reveal(path.clone()));
    }

    fn next_search_id(&mut self) -> SearchId {
        self.last_search = SearchId(self.last_search.0 + 1);
        self.last_search
    }

    pub fn media_list(&self, tab: MediaTab) -> Option<&MediaTabState> {
        let lists = self.media_lists.as_ref()?;
        match tab {
            MediaTab::Files => lists.files.as_ref(),
            MediaTab::Links => lists.links.as_ref(),
            MediaTab::Media => lists.media.as_ref(),
        }
    }

    pub fn media_pictures(&self, chat: &ChatId, ts: MessageTs) -> Option<&[GalleryItem]> {
        let lists = self
            .media_lists
            .as_ref()
            .filter(|lists| lists.chat == *chat)?;
        lists
            .media
            .as_ref()?
            .items
            .iter()
            .find_map(|item| match item {
                MediaListItem::Picture {
                    timestamp,
                    pictures,
                    ..
                } if *timestamp == ts => Some(pictures.as_slice()),
                _ => None,
            })
    }

    pub fn open_media_tab(&mut self, chat: &ChatId, tab: MediaTab, cx: &mut Context<Self>) {
        if self
            .media_lists
            .as_ref()
            .is_none_or(|lists| lists.chat != *chat)
        {
            self.media_lists = Some(MediaLists {
                chat: chat.clone(),
                files: None,
                links: None,
                media: None,
                deleted: HashSet::new(),
            });
        }
        if self.media_list(tab).is_none() {
            self.request_media(tab);
            cx.notify();
        }
    }

    pub fn close_media(&mut self, cx: &mut Context<Self>) {
        if self.media_lists.take().is_some() {
            cx.notify();
        }
    }

    pub fn load_more_media(&mut self, chat: &ChatId, tab: MediaTab, cx: &mut Context<Self>) {
        if self
            .media_lists
            .as_ref()
            .is_some_and(|lists| lists.chat == *chat)
            && self
                .media_list(tab)
                .is_some_and(|s| s.status == MediaStatus::Ready && s.more && s.next.is_some())
        {
            self.request_media(tab);
            cx.notify();
        }
    }

    pub fn retry_media(&mut self, chat: &ChatId, tab: MediaTab, cx: &mut Context<Self>) {
        if self
            .media_lists
            .as_ref()
            .is_some_and(|lists| lists.chat == *chat)
            && self
                .media_list(tab)
                .is_some_and(|s| matches!(s.status, MediaStatus::Failed(_)))
        {
            self.request_media(tab);
            cx.notify();
        }
    }

    fn request_media(&mut self, tab: MediaTab) {
        let Some(lists) = self.media_lists.as_mut() else {
            return;
        };
        let state = lists.slot(tab).get_or_insert_with(|| MediaTabState {
            request: 0,
            status: MediaStatus::Loading,
            items: Vec::new(),
            more: false,
            next: None,
        });
        if self.connection != ConnectionState::Online {
            state.status = MediaStatus::Failed(MediaFailure::Offline);
            return;
        }
        self.next_request += 1;
        state.request = self.next_request;
        state.status = MediaStatus::Loading;
        let before = state.next;
        let command = Command::LoadMedia {
            chat: lists.chat.clone(),
            tab,
            before,
            request: self.next_request,
        };
        self.send(command);
    }

    fn pending_media<'a>(
        lists: &'a mut Option<MediaLists>,
        chat: &ChatId,
        tab: MediaTab,
        request: u64,
    ) -> Option<&'a mut MediaTabState> {
        lists
            .as_mut()
            .filter(|lists| lists.chat == *chat)?
            .slot(tab)
            .as_mut()
            .filter(|s| s.request == request && s.status == MediaStatus::Loading)
    }

    pub fn in_chat_search_state(&self) -> Option<&InChatSearchState> {
        self.in_chat_search.as_ref()
    }

    pub fn search_in_chat(
        &mut self,
        chat: ChatId,
        query: String,
        important_only: bool,
        cx: &mut Context<Self>,
    ) {
        let (hits, full) = self
            .in_chat_search
            .take()
            .filter(|s| s.chat == chat && s.important == important_only)
            .map(|s| (s.hits, s.full))
            .unwrap_or_default();
        let (id, status) = if self.connection == ConnectionState::Online {
            let id = self.next_search_id();
            self.send(Command::SearchInChat {
                id,
                chat: chat.clone(),
                query: query.clone(),
                important_only,
            });
            (id, SearchStatus::Loading)
        } else {
            (SearchId(0), SearchStatus::Failed(SearchFailure::Offline))
        };
        self.in_chat_search = Some(InChatSearchState {
            chat,
            important: important_only,
            id,
            query,
            status,
            hits,
            full,
        });
        cx.notify();
    }

    /// Invalidate an outstanding answer during the debounce, but keep the displayed page.
    pub fn supersede_in_chat_search(&mut self, next: &str) {
        if let Some(state) = self
            .in_chat_search
            .as_mut()
            .filter(|s| !s.important && s.status == SearchStatus::Loading && s.query != next)
        {
            state.id = SearchId(0);
            state.query.clear();
        }
    }

    pub fn close_in_chat_search(&mut self, cx: &mut Context<Self>) {
        if self.in_chat_search.take().is_some() {
            cx.notify();
        }
    }

    fn pending_in_chat_search(
        &mut self,
        id: SearchId,
        chat: &ChatId,
    ) -> Option<&mut InChatSearchState> {
        self.in_chat_search
            .as_mut()
            .filter(|s| s.id == id && &s.chat == chat && s.status == SearchStatus::Loading)
    }

    /// Asks the server for `query`: the previous hits stay while the state is `Loading`. The UI applies the
    /// debounce, the minimum length and the offline rule before calling this.
    pub fn search(&mut self, query: String, cx: &mut Context<Self>) {
        let id = self.next_search_id();
        let hits = self.search.take().map(|s| s.hits).unwrap_or_default();
        self.search = Some(SearchState {
            id,
            query: query.clone(),
            status: SearchStatus::Loading,
            hits,
        });
        self.send(Command::Search { id, query });
        cx.emit(StoreEvent::Search);
        cx.notify();
    }

    /// Forgets the query and its hits; a reply still on its way is dropped here and in the core.
    /// Nothing is sent when no search is active (the core has nothing to drop either).
    pub fn cancel_search(&mut self, cx: &mut Context<Self>) {
        if self.search.take().is_none() {
            return;
        }
        self.send(Command::CancelSearch);
        cx.emit(StoreEvent::Search);
        cx.notify();
    }

    /// The query text changed to `next` but the request for it is not sent yet. A reply still on its way
    /// belongs to the old text, so it is dropped on arrival instead of being shown (stale replies never
    /// change the view); the hits already shown stay until the new reply. The state gets the id 0, which
    /// is never issued, and no query, so the next `search` is not mistaken for a repeat.
    pub fn supersede_search(&mut self, next: &str) {
        if let Some(state) = self
            .search
            .as_mut()
            .filter(|s| s.status == SearchStatus::Loading && s.query != next)
        {
            state.id = SearchId(0);
            state.query.clear();
        }
    }

    pub fn search_state(&self) -> Option<&SearchState> {
        self.search.as_ref()
    }

    /// Stores the outcome of search `id`; an outcome of any other id (superseded or cancelled) is ignored.
    /// A failure keeps the hits already shown.
    fn finish_search(
        &mut self,
        id: SearchId,
        hits: Option<SearchHits>,
        status: SearchStatus,
        cx: &mut Context<Self>,
    ) {
        let Some(state) = self.search.as_mut().filter(|s| s.id == id) else {
            return;
        };
        state.status = status;
        if let Some(hits) = hits {
            let avatars: Vec<MediaRef> = (hits.chats.iter().filter_map(|h| h.avatar.clone()))
                .chain(hits.people.iter().filter_map(|h| h.avatar.clone()))
                .collect();
            state.hits = hits;
            for avatar in &avatars {
                self.want_media(Some(avatar));
            }
        }
        cx.emit(StoreEvent::Search);
    }

    /// Asks the core for the people of `chat`. The state becomes `Loading` at once, so a list from an
    /// earlier request is never shown as current; while a request is already running nothing is sent
    /// again (its answer is on the way). Also the retry of a `Failed` state.
    pub fn load_members(&mut self, chat: ChatId, cx: &mut Context<Self>) {
        if self.members.get(&chat) == Some(&MembersState::Loading) {
            return;
        }
        self.members_stale.remove(&chat);
        self.members.insert(chat.clone(), MembersState::Loading);
        self.send(Command::LoadMembers(chat.clone()));
        cx.emit(StoreEvent::Members(chat));
        cx.notify();
    }

    pub fn members_state(&self, chat: &ChatId) -> Option<&MembersState> {
        self.members.get(chat)
    }

    /// Stores the outcome of a member load; an outcome for a chat that is not loading is ignored. An
    /// outcome of a load sent before the connection came back is dropped instead, and the list is read
    /// once more, so it stays `Loading` until an answer to a request sent after the reconnect.
    fn finish_members(&mut self, chat: ChatId, outcome: MembersState, cx: &mut Context<Self>) {
        if self.members.get(&chat) != Some(&MembersState::Loading) {
            return;
        }
        if self.members_stale.remove(&chat) {
            self.send(Command::LoadMembers(chat));
            return;
        }
        if let MembersState::Ready(members) = &outcome {
            for avatar in members.users.iter().filter_map(|m| m.avatar.as_ref()) {
                self.want_media(Some(avatar));
            }
        }
        self.members.insert(chat.clone(), outcome);
        cx.emit(StoreEvent::Members(chat));
    }

    /// Asks the core for the account's own profile, with the same rules as `load_members`.
    pub fn load_profile(&mut self, cx: &mut Context<Self>) {
        if self.profile == Some(ProfileState::Loading) {
            return;
        }
        self.profile_stale = false;
        self.profile = Some(ProfileState::Loading);
        self.send(Command::LoadProfile);
        cx.emit(StoreEvent::Profile);
        cx.notify();
    }

    pub fn profile_state(&self) -> Option<&ProfileState> {
        self.profile.as_ref()
    }

    fn finish_profile(&mut self, outcome: ProfileState, cx: &mut Context<Self>) {
        if self.profile != Some(ProfileState::Loading) {
            return;
        }
        if std::mem::take(&mut self.profile_stale) {
            self.send(Command::LoadProfile);
            return;
        }
        if let ProfileState::Ready(profile) = &outcome {
            self.want_media(profile.avatar.as_ref());
        }
        self.profile = Some(outcome);
        cx.emit(StoreEvent::Profile);
        cx.notify();
    }

    /// Opens the card of `seed.user`, replacing any card open: `Loading`, one `LoadUserCard` with a
    /// fresh token (a request still out for an earlier card, or an earlier opening of this person, is
    /// superseded by it) and a request for the seed's avatar.
    pub fn open_user_card(&mut self, seed: UserCardSeed, cx: &mut Context<Self>) {
        self.want_media(seed.avatar.as_ref());
        self.user_card = Some(UserCardView {
            seed,
            state: UserCardState::Loading,
            generation: 0,
        });
        self.request_user_card(cx);
    }

    /// Reads the open card again (the retry, and the read after the connection came back): back to
    /// `Loading` with a fresh token, so nothing of the earlier state stays and a read still out is
    /// superseded. Nothing happens without an open card.
    pub fn reload_user_card(&mut self, cx: &mut Context<Self>) {
        let Some(view) = self.user_card.as_mut() else {
            return;
        };
        view.state = UserCardState::Loading;
        self.request_user_card(cx);
    }

    /// Closes the card and forgets it; answers still on the way are dropped when they arrive.
    pub fn close_user_card(&mut self, cx: &mut Context<Self>) {
        if self.user_card.take().is_some() {
            self.card_activity = None;
            cx.emit(StoreEvent::UserCard);
            cx.notify();
        }
    }

    pub fn user_card_state(&self) -> Option<&UserCardView> {
        self.user_card.as_ref()
    }

    /// Sends a `LoadUserCard` for the open card with a fresh token.
    fn request_user_card(&mut self, cx: &mut Context<Self>) {
        self.card_activity = None;
        let Some(view) = self.user_card.as_mut() else {
            return;
        };
        self.next_request += 1;
        view.generation = self.next_request;
        let command = Command::LoadUserCard {
            user: view.seed.user.clone(),
            request: view.generation,
        };
        self.send(command);
        cx.emit(StoreEvent::UserCard);
        cx.notify();
    }

    /// Applies an outcome when it is the one the open card waits for: the same person, the same
    /// token and a `Loading` card. Anything else is dropped.
    fn finish_user_card(
        &mut self,
        user: &UserId,
        request: u64,
        outcome: UserCardState,
        cx: &mut Context<Self>,
    ) {
        let Some(view) = self.user_card.as_mut().filter(|v| {
            v.seed.user == *user && v.generation == request && v.state == UserCardState::Loading
        }) else {
            return;
        };
        let avatar = match &outcome {
            UserCardState::Ready(card) => card.avatar.clone(),
            _ => None,
        };
        let eligible = matches!(&outcome, UserCardState::Ready(card) if !card.me && !card.deleted)
            && self.connection == ConnectionState::Online
            && self.session == SessionState::Active;
        view.state = outcome;
        self.want_media(avatar.as_ref());
        if eligible {
            let renewal = cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_secs(50))
                        .await;
                    if this.update(cx, |s, _| s.renew_presence()).is_err() {
                        break;
                    }
                }
            });
            self.card_activity = Some(CardActivity {
                common_chats: None,
                request: None,
                sample: Presence::Unknown,
                _renewal: renewal,
                tick: None,
            });
            self.renew_presence();
            self.send(Command::LoadCommonChats {
                user: user.clone(),
                request,
            });
        }
        cx.emit(StoreEvent::UserCard);
    }

    pub(crate) fn common_chats(&self) -> &[CommonChat] {
        self.card_activity
            .as_ref()
            .and_then(|activity| activity.common_chats.as_deref())
            .unwrap_or_default()
    }

    fn renew_presence(&mut self) {
        let (Some(watch), Some(view)) = (&mut self.card_activity, &self.user_card) else {
            return;
        };
        self.next_request += 1;
        watch.request = Some(self.next_request);
        let user = view.seed.user.clone();
        self.send(Command::SubscribePresence {
            user,
            request: self.next_request,
        });
    }

    fn apply_presence(
        &mut self,
        user: &UserId,
        request: Option<u64>,
        sample: Presence,
        cx: &mut Context<Self>,
    ) {
        let (Some(watch), Some(view)) = (&mut self.card_activity, &self.user_card) else {
            return;
        };
        if view.seed.user != *user || (request.is_some() && request != watch.request) {
            return;
        }
        if let (Some(old), Some(new)) = (heartbeat_time(watch.sample), heartbeat_time(sample))
            && new < old
        {
            return;
        }
        // A repeated heartbeat brings nothing newer than the outstanding read may.
        if watch.sample == sample {
            return;
        }
        // A fresh push also supersedes the outstanding read, even an empty reply.
        watch.request = None;
        watch.sample = sample;
        self.schedule_presence_tick(cx);
        cx.notify();
    }

    /// Expire at the heartbeat deadline, then refresh the relative time at minute boundaries.
    fn schedule_presence_tick(&mut self, cx: &mut Context<Self>) {
        let now = self.presence_now();
        let Some(watch) = self.card_activity.as_mut() else {
            return;
        };
        watch.tick = None;
        let delay = match watch.sample {
            Presence::Online { until, .. } if until > now => until - now,
            Presence::Online { last_seen, .. } | Presence::LastSeen(last_seen) => {
                60_000_000 - now.saturating_sub(last_seen).rem_euclid(60_000_000)
            }
            Presence::Unknown => return,
        };
        let timer = cx
            .background_executor()
            .timer(Duration::from_micros(delay as u64));
        watch.tick = Some(cx.spawn(async move |this, cx| {
            timer.await;
            this.update(cx, |s, cx| {
                s.schedule_presence_tick(cx);
                cx.notify();
            })
            .ok();
        }));
    }

    #[cfg(test)]
    pub(crate) fn set_presence_clock(&mut self, clock: Clock) {
        self.status.clock = clock;
    }

    pub(crate) fn presence_now(&self) -> i64 {
        self.status
            .clock
            .now_us()
            .saturating_add(self.status.server_offset_ms.saturating_mul(1000))
    }

    pub(crate) fn card_presence(&self) -> Presence {
        let Some(watch) = &self.card_activity else {
            return Presence::Unknown;
        };
        match watch.sample {
            Presence::Online { last_seen, until } if until <= self.presence_now() => {
                Presence::LastSeen(last_seen)
            }
            sample => sample,
        }
    }

    /// Opens the list of the people who reacted to `(chat, timestamp)` and asks for its first page.
    /// It replaces any list already open; a request still out for that one, or for an earlier opening
    /// of this message, is superseded by the new token.
    pub fn open_reactors(&mut self, chat: ChatId, timestamp: MessageTs, cx: &mut Context<Self>) {
        self.cancel_refresh();
        self.reactors = Some(ReactorsView {
            chat,
            timestamp,
            base_version: None,
            generation: 0,
            kind: RequestKind::First,
            state: ReactorsState::Loading,
        });
        self.request_reactors(RequestKind::First, cx);
    }

    /// Closes the list and forgets it; answers still on the way are dropped when they arrive.
    pub fn close_reactors(&mut self, cx: &mut Context<Self>) {
        self.cancel_refresh();
        if self.reactors.take().is_some() {
            cx.emit(StoreEvent::Reactors);
            cx.notify();
        }
    }

    pub fn reactors(&self) -> Option<&ReactorsView> {
        self.reactors.as_ref()
    }

    /// Tries again after a failure: a failed list goes back to `Loading` and asks for the first page;
    /// a shown list whose next page failed asks for that page while the connection is online; a
    /// shown list otherwise (the offline retry, which the view offers for a list it shows as
    /// «Нет соединения») asks for the first page again, so rows from before the outage are re-read,
    /// and keeps them until the answer. A list that is loading already has a request out and sends
    /// nothing.
    pub fn retry_reactors(&mut self, cx: &mut Context<Self>) {
        let online = self.connection == ConnectionState::Online;
        let Some(view) = self.reactors.as_mut() else {
            return;
        };
        let kind = match &view.state {
            ReactorsState::Loading => return,
            ReactorsState::Failed { .. } => RequestKind::First,
            ReactorsState::Ready {
                more_failed: Some(_),
                ..
            } if online => RequestKind::More,
            ReactorsState::Ready { .. } => RequestKind::First,
        };
        if matches!(view.state, ReactorsState::Failed { .. }) {
            view.state = ReactorsState::Loading;
        }
        self.request_reactors(kind, cx);
    }

    /// Asks for the page after the loaded rows («Показать ещё»): `LoadReactors { before: oldest }`
    /// with a fresh token, and the list shows `loading_more` until the answer. Only a shown list that
    /// is not exhausted and has no page out sends it; for anything else, including a second choice
    /// while the page is out, nothing happens, so one choice is one request.
    pub fn load_more_reactors(&mut self, cx: &mut Context<Self>) {
        self.request_reactors(RequestKind::More, cx);
    }

    /// Sends a `LoadReactors` for the open list with a fresh token, which supersedes any request
    /// still out. `First` records the message's current reaction version as `base_version`, takes
    /// over a refresh still waiting for its delay (this read is that refresh) and leaves the rows as
    /// they are (the caller sets `Loading` when the rows must go); on a shown list it marks
    /// `loading_more`, so that no next page is asked from the old rows while this read is out. `More`
    /// is sent only for a shown list that is not exhausted and has no request out, and marks it
    /// `loading_more`.
    fn request_reactors(&mut self, kind: RequestKind, cx: &mut Context<Self>) {
        let Some(view) = self.reactors.as_mut() else {
            return;
        };
        let before = match kind {
            RequestKind::First => {
                view.base_version = reactions_version(&self.timelines, &view.chat, view.timestamp);
                self.refresh.cancel();
                if let ReactorsState::Ready {
                    loading_more,
                    more_failed,
                    ..
                } = &mut view.state
                {
                    *loading_more = true;
                    *more_failed = None;
                }
                None
            }
            RequestKind::More => match &mut view.state {
                ReactorsState::Ready {
                    oldest: Some(oldest),
                    exhausted: false,
                    loading_more,
                    more_failed,
                    ..
                } if !*loading_more => {
                    *loading_more = true;
                    *more_failed = None;
                    Some(*oldest)
                }
                _ => return,
            },
        };
        self.next_request += 1;
        view.generation = self.next_request;
        view.kind = kind;
        let command = Command::LoadReactors {
            chat: view.chat.clone(),
            timestamp: view.timestamp,
            before,
            request: view.generation,
        };
        self.send(command);
        cx.emit(StoreEvent::Reactors);
        cx.notify();
    }

    /// The open list, if `(chat, timestamp, request)` names the request it is waiting for.
    fn awaited_reactors(
        &mut self,
        chat: &ChatId,
        timestamp: MessageTs,
        request: u64,
    ) -> Option<&mut ReactorsView> {
        self.reactors
            .as_mut()
            .filter(|v| v.chat == *chat && v.timestamp == timestamp && v.generation == request)
    }

    /// Applies a page: `First` replaces the rows, `More` appends them, both in server order and
    /// without a guid twice. An answer to anything but the awaited request is dropped.
    fn finish_reactors(&mut self, page: ReactorsPage, cx: &mut Context<Self>) {
        let Some(view) = self.awaited_reactors(&page.chat, page.timestamp, page.request) else {
            return;
        };
        let avatars: Vec<MediaRef> = page
            .reactors
            .iter()
            .filter_map(|r| r.avatar.clone())
            .collect();
        match (view.kind, &mut view.state) {
            (
                RequestKind::More,
                ReactorsState::Ready {
                    rows,
                    skipped,
                    oldest,
                    exhausted,
                    loading_more,
                    more_failed,
                },
            ) => {
                *exhausted = page_exhausted(*oldest, page.raw, page.oldest, REACTORS_PAGE);
                append_new(rows, page.reactors);
                *skipped = skipped.saturating_add(page.skipped);
                *oldest = match (page.oldest, *oldest) {
                    (Some(a), Some(b)) => Some(a.min(b)),
                    (a, b) => a.or(b),
                };
                *loading_more = false;
                *more_failed = None;
            }
            // A next page can only be asked of a shown list; nothing else awaits one.
            (RequestKind::More, _) => return,
            (RequestKind::First, state) => {
                let mut rows = Vec::with_capacity(page.reactors.len());
                append_new(&mut rows, page.reactors);
                *state = ReactorsState::Ready {
                    rows,
                    skipped: page.skipped,
                    oldest: page.oldest,
                    exhausted: page_exhausted(None, page.raw, page.oldest, REACTORS_PAGE),
                    loading_more: false,
                    more_failed: None,
                };
            }
        }
        for avatar in &avatars {
            self.want_media(Some(avatar));
        }
        cx.emit(StoreEvent::Reactors);
    }

    /// Applies a failure of the awaited request: a failed next page keeps the rows and offers a
    /// retry, anything else leaves a `Failed` list (an earlier list must not look current).
    fn fail_reactors(
        &mut self,
        chat: &ChatId,
        timestamp: MessageTs,
        request: u64,
        reason: String,
        offline: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(view) = self.awaited_reactors(chat, timestamp, request) else {
            return;
        };
        match (view.kind, &mut view.state) {
            (
                RequestKind::More,
                ReactorsState::Ready {
                    loading_more,
                    more_failed,
                    ..
                },
            ) => {
                *loading_more = false;
                *more_failed = Some(reason);
            }
            (_, state) => *state = ReactorsState::Failed { reason, offline },
        }
        cx.emit(StoreEvent::Reactors);
    }

    /// A change of the reactions of `(chat, ts)`, now at `version`, reached the store. When it is the
    /// open list's message, the message is not gone, and the version is not the one the list was
    /// read at, the read from the first page is (re)scheduled after `REACTORS_REFRESH_DELAY`,
    /// whatever the list shows meanwhile (a failure of an older read does not make it current).
    fn reactions_changed(
        &mut self,
        chat: &ChatId,
        ts: MessageTs,
        version: Option<i64>,
        cx: &mut Context<Self>,
    ) {
        let Some(view) = self
            .reactors
            .as_ref()
            .filter(|v| v.chat == *chat && v.timestamp == ts)
        else {
            return;
        };
        if view.base_version == version || is_gone(&view.state) {
            return;
        }
        let ticket = self.refresh.schedule();
        self.refresh_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(REACTORS_REFRESH_DELAY).await;
            this.update(cx, |store, cx| store.refresh_reactors(ticket, cx))
                .ok();
        }));
    }

    /// The delay of a refresh ran out: reads the first page again with a fresh token, which
    /// supersedes any request still out. A failed list goes back to `Loading` first, as for a
    /// retry. A timer that was cancelled or superseded, or a list that closed or whose message is
    /// gone meanwhile, does nothing.
    fn refresh_reactors(&mut self, ticket: u64, cx: &mut Context<Self>) {
        if !self.refresh.fire(ticket) {
            return;
        }
        let Some(view) = self.reactors.as_mut() else {
            return;
        };
        if is_gone(&view.state) {
            return;
        }
        if matches!(view.state, ReactorsState::Failed { .. }) {
            view.state = ReactorsState::Loading;
        }
        self.request_reactors(RequestKind::First, cx);
    }

    /// Turns the open list of `(chat, ts)` into the "message gone" failure, drops the answer it
    /// was waiting for (a fresh token, nothing sent) and cancels its refresh.
    fn reactors_gone(&mut self, chat: &ChatId, ts: MessageTs, cx: &mut Context<Self>) {
        let Some(view) = self
            .reactors
            .as_mut()
            .filter(|v| v.chat == *chat && v.timestamp == ts)
        else {
            return;
        };
        let gone = ReactorsState::Failed {
            reason: MESSAGE_GONE.into(),
            offline: false,
        };
        if view.state == gone {
            return;
        }
        self.next_request += 1;
        view.generation = self.next_request;
        view.state = gone;
        self.cancel_refresh();
        cx.emit(StoreEvent::Reactors);
        cx.notify();
    }

    /// Forgets a scheduled refresh and its timer. Not for use from the timer's own task.
    fn cancel_refresh(&mut self) {
        self.refresh.cancel();
        self.refresh_timer = None;
    }

    /// Asks the core to start a private chat with `user`. The state becomes `InFlight` at once; while
    /// one is running nothing is sent again (the core drops it too). The dialog must have shown the
    /// confirmation first: this, `create_group_chat` and `create_channel` are the only calls that create a chat.
    pub fn create_private_chat(&mut self, user: UserId, cx: &mut Context<Self>) {
        self.start_creation(
            Command::CreatePrivateChat { user: user.clone() },
            Some(user),
            cx,
        );
    }

    /// Asks the core to start a group chat named `title` with `users`, under the same rules as
    /// `create_private_chat`. The caller has checked the title and the participants: the dialog
    /// enables "Создать" only for a non-blank title and at least one other participant. A created
    /// group is selected once the list holds the id the reply named; a reply without an id selects
    /// nothing (there is no person to look for in the list).
    pub fn create_group_chat(&mut self, title: String, users: Vec<UserId>, cx: &mut Context<Self>) {
        self.start_creation(Command::CreateGroupChat { title, users }, None, cx);
    }

    /// Asks the core to start a channel named `title`, under the same rules as `create_group_chat`.
    /// The caller has checked the title: the dialog enables "Создать" only for a usable one. A
    /// created channel is selected once the list holds the id the reply named; a reply without an
    /// id selects nothing (a channel has no person to look for in the list).
    pub fn create_channel(&mut self, title: String, cx: &mut Context<Self>) {
        self.start_creation(Command::CreateChannel { title }, None, cx);
    }

    /// `creating` is the person of a private creation, for a reply that names no chat.
    fn start_creation(
        &mut self,
        command: Command,
        creating: Option<UserId>,
        cx: &mut Context<Self>,
    ) {
        if self.creation == Some(CreationState::InFlight) {
            return;
        }
        self.creation = Some(CreationState::InFlight);
        self.pending_open = None;
        self.creating = creating;
        self.send(command);
        cx.emit(StoreEvent::Creation);
        cx.notify();
    }

    pub fn creation_state(&self) -> Option<&CreationState> {
        self.creation.as_ref()
    }

    /// Forgets a failure (the dialog closed or the user edited the choice). A creation that is in
    /// flight cannot be recalled and stays, so its outcome still reaches the UI.
    pub fn dismiss_creation(&mut self, cx: &mut Context<Self>) {
        if matches!(
            self.creation,
            Some(CreationState::Failed { .. } | CreationState::Unverified { .. })
        ) {
            self.creation = None;
            cx.emit(StoreEvent::Creation);
            cx.notify();
        }
    }

    /// A creation that is not in flight (late, or ended by an expired session) changes nothing.
    fn creation_failed(&mut self, failure: CreationState, cx: &mut Context<Self>) {
        if self.creation != Some(CreationState::InFlight) {
            return;
        }
        self.creating = None;
        self.creation = Some(failure);
        cx.emit(StoreEvent::Creation);
    }

    fn chat_created(&mut self, chat: Option<ChatId>, existing: bool, cx: &mut Context<Self>) {
        if self.creation != Some(CreationState::InFlight) {
            return;
        }
        self.creation = None;
        // A chat the answer does not name is opened once the list shows the private chat with that person.
        let creating = self.creating.take();
        self.pending_open = match (chat.clone(), creating) {
            (Some(chat), _) => Some(PendingOpen::Chat(chat)),
            (None, Some(user)) => Some(PendingOpen::Partner(user)),
            (None, None) => None,
        };
        cx.emit(StoreEvent::Creation);
        self.open_pending(cx);
        cx.emit(StoreEvent::ChatCreated { chat, existing });
    }

    /// Selects the created chat once the list holds it.
    fn open_pending(&mut self, cx: &mut Context<Self>) {
        let found = match self.pending_open.as_ref() {
            Some(PendingOpen::Chat(id)) => self.chats.contains_key(id).then(|| id.clone()),
            Some(PendingOpen::Partner(user)) => self
                .chats
                .values()
                .find(|c| c.kind == ChatKind::Private && c.partner.as_ref() == Some(user))
                .map(|c| c.id.clone()),
            None => None,
        };
        if let Some(chat) = found {
            self.select(chat, cx);
        }
    }

    fn set_download(
        &mut self,
        media: MediaRef,
        state: Option<DownloadState>,
        cx: &mut Context<Self>,
    ) {
        match state {
            Some(state) => self.downloads.insert(media.clone(), state),
            None => self.downloads.remove(&media),
        };
        cx.emit(StoreEvent::Download(media));
    }

    pub fn connection(&self) -> ConnectionState {
        self.connection
    }

    pub fn session(&self) -> SessionState {
        self.session
    }

    /// Chats matching the name query (case-insensitive substring) and filter, in display order:
    /// pinned by rank, then by last activity, newest first.
    pub fn visible_chats(&self, query: &str, filter: ChatFilter) -> Vec<&ChatSummary> {
        let query = query.trim().to_lowercase();
        let mut chats: Vec<&ChatSummary> = self
            .chats
            .values()
            .filter(|c| {
                filter.accepts(c) && (query.is_empty() || c.title.to_lowercase().contains(&query))
            })
            .collect();
        chats.sort_by(|a, b| {
            let activity = |c: &ChatSummary| c.last_message.as_ref().map(|m| m.timestamp);
            (
                a.pinned_rank.is_none(),
                a.pinned_rank,
                Reverse(activity(a)),
                &a.title,
                &a.id,
            )
                .cmp(&(
                    b.pinned_rank.is_none(),
                    b.pinned_rank,
                    Reverse(activity(b)),
                    &b.title,
                    &b.id,
                ))
        });
        chats
    }

    fn send(&self, command: Command) {
        // The channel is unbounded; it only fails once the core is gone, and then there is nobody to tell.
        let _ = self.commands.try_send(command);
    }

    /// Asks the core for avatars and image thumbnails once each. Files and playback copies are never
    /// downloaded here.
    fn want_media(&mut self, media: Option<&MediaRef>) {
        if let Some(media) = media {
            self.media.want_media(media, &self.commands);
        }
    }

    pub fn want_gallery(&mut self, items: &[GalleryItem]) {
        for item in items {
            self.want_media(Some(&item.media));
        }
    }

    /// Thumbnails of every picture of the message; originals are never requested here.
    fn want_message_media(&mut self, message: &Message) {
        self.want_media(message.author_avatar.as_ref());
        match &message.body {
            MessageBody::Image { media, .. } => self.want_media(Some(media)),
            MessageBody::Gallery { items, .. } => self.want_gallery(items),
            _ => {}
        }
    }

    /// Thumbnails of the open thread's parent message, which is held by the thread's row and so is
    /// never part of a history chunk. Each is requested once, like every other.
    fn want_thread_media(&mut self) {
        if let Some(parent) = self.thread_parent().map(|(_, m)| m.clone()) {
            self.want_message_media(&parent);
        }
    }

    fn apply_history(&mut self, chunk: HistoryChunk, cx: &mut Context<Self>) {
        for message in &chunk.messages {
            if message.body == MessageBody::Deleted {
                self.remove_media_message(&chunk.chat, message.timestamp);
            }
            self.want_message_media(message);
        }
        // A send whose confirmation and echo were lost is told apart by its payload: its server copy
        // arrives in this chunk, so the local one goes.
        for payload in &chunk.payloads {
            self.settle(&chunk.chat, payload, cx);
        }
        let parent = self
            .thread_parent()
            .filter(|(chat, _)| *chat == chunk.chat)
            .map(|(_, message)| message.clone());
        let timeline = self.timelines.entry(chunk.chat.clone()).or_default();
        let older_page = std::mem::take(&mut timeline.loading_older);
        // A page without messages cannot make progress; treat it as the start so loading stops.
        let start = chunk.reached_start || (older_page && chunk.messages.is_empty());
        // A replacement open at the bottom redefines where the history starts.
        if chunk.replaces.is_some_and(|(from, _)| from.is_none()) {
            timeline.reached_start = start;
        } else {
            timeline.reached_start |= start;
        }
        let change = if timeline.loaded {
            let lists = self
                .media_lists
                .as_mut()
                .filter(|lists| lists.chat == chunk.chat);
            merge_chunk(
                &mut timeline.messages,
                chunk.messages,
                chunk.replaces,
                lists,
            )
        } else {
            timeline.messages = normalized(chunk.messages);
            TimelineChange::Reset
        };
        timeline.loaded = true;
        if let Some(parent) = parent {
            self.evicted_parent = self
                .loaded_message(&parent.chat, parent.timestamp)
                .is_none()
                .then_some(parent);
        }
        cx.emit(StoreEvent::Timeline {
            chat: chunk.chat,
            change,
        });
    }

    fn upsert(&mut self, mut message: Message, cx: &mut Context<Self>) {
        if message.body == MessageBody::Deleted {
            self.remove_media_message(&message.chat, message.timestamp);
        }
        self.want_message_media(&message);
        if message.delivery == Delivery::Sent {
            self.typing_stopped(&message.chat, &message.author);
        }
        // The core's cache dropped the message too, so the copy may lack what was known of it.
        self.change_evicted_parent(
            &message.chat.clone(),
            message.timestamp,
            |parent| {
                message.inherit_known(parent);
                *parent = message.clone();
            },
            cx,
        );
        let Some(timeline) = self.timelines.get_mut(&message.chat).filter(|t| t.loaded) else {
            return;
        };
        let chat = message.chat.clone();
        let ts = message.timestamp;
        let own_reply = message.outgoing && parse_thread_id(&chat.0).is_some();
        let change = match timeline.messages.binary_search_by_key(&ts, |m| m.timestamp) {
            Ok(i) if timeline.messages[i] == message => return,
            Ok(i) => {
                timeline.messages[i] = message;
                TimelineChange::Delta {
                    prepended: 0,
                    appended: 0,
                    touched: vec![i],
                }
            }
            Err(i) if i == timeline.messages.len() => {
                let was_empty = i == 0;
                timeline.messages.push(message);
                if was_empty {
                    TimelineChange::Reset
                } else {
                    TimelineChange::Delta {
                        prepended: 0,
                        appended: 1,
                        touched: vec![],
                    }
                }
            }
            // A confirmed reply of a thread whose page is not there yet stays before the pending
            // ones. In a chat an old message here would hide the history between them.
            Err(0)
                if timeline.reached_start
                    || own_reply
                        && timeline
                            .messages
                            .iter()
                            .all(|m| m.delivery != Delivery::Sent) =>
            {
                timeline.messages.insert(0, message);
                TimelineChange::Delta {
                    prepended: 1,
                    appended: 0,
                    touched: vec![],
                }
            }
            // Older than the loaded window: it will arrive with its page.
            Err(0) => return,
            Err(i) => {
                timeline.messages.insert(i, message);
                TimelineChange::Reset
            }
        };
        cx.emit(StoreEvent::Timeline { chat, change });
    }

    fn remove_media_message(&mut self, chat: &ChatId, ts: MessageTs) {
        if let Some(lists) = self
            .media_lists
            .as_mut()
            .filter(|lists| lists.chat == *chat)
        {
            lists.remove(ts);
        }
    }

    fn delete(&mut self, chat: &ChatId, ts: MessageTs, cx: &mut Context<Self>) {
        self.remove_media_message(chat, ts);
        self.change_evicted_parent(chat, ts, mark_deleted, cx);
        let Some(timeline) = self.timelines.get_mut(chat) else {
            return;
        };
        let Ok(i) = timeline.messages.binary_search_by_key(&ts, |m| m.timestamp) else {
            return;
        };
        let message = &mut timeline.messages[i];
        if message.body == MessageBody::Deleted {
            return;
        }
        mark_deleted(message);
        cx.emit(StoreEvent::Timeline {
            chat: chat.clone(),
            change: TimelineChange::Delta {
                prepended: 0,
                appended: 0,
                touched: vec![i],
            },
        });
    }

    /// Replaces the reactions of a loaded message in place. Unlike `upsert` this leaves the author's
    /// typing indicator and the media requests alone: a reaction update carries no message body.
    fn set_reactions(
        &mut self,
        chat: &ChatId,
        ts: MessageTs,
        reactions: Reactions,
        cx: &mut Context<Self>,
    ) {
        self.change_evicted_parent(chat, ts, |m| m.reactions = reactions.clone(), cx);
        let Some(timeline) = self.timelines.get_mut(chat).filter(|t| t.loaded) else {
            return;
        };
        let Ok(i) = timeline.messages.binary_search_by_key(&ts, |m| m.timestamp) else {
            return;
        };
        let message = &mut timeline.messages[i];
        if message.reactions == reactions {
            return;
        }
        message.reactions = reactions;
        cx.emit(StoreEvent::Timeline {
            chat: chat.clone(),
            change: TimelineChange::Delta {
                prepended: 0,
                appended: 0,
                touched: vec![i],
            },
        });
    }

    /// Replaces the thread state of a loaded message in place, as `set_reactions` does for reactions.
    fn set_thread_brief(
        &mut self,
        chat: &ChatId,
        ts: MessageTs,
        thread: ThreadBrief,
        cx: &mut Context<Self>,
    ) {
        self.change_evicted_parent(chat, ts, |m| m.thread = Some(thread), cx);
        let Some(timeline) = self.timelines.get_mut(chat).filter(|t| t.loaded) else {
            return;
        };
        let Ok(i) = timeline.messages.binary_search_by_key(&ts, |m| m.timestamp) else {
            return;
        };
        timeline.messages[i].thread = Some(thread);
        cx.emit(StoreEvent::Timeline {
            chat: chat.clone(),
            change: TimelineChange::Delta {
                prepended: 0,
                appended: 0,
                touched: vec![i],
            },
        });
    }
}

/// Turns a message into the placeholder of a deleted one.
fn mark_deleted(message: &mut Message) {
    message.body = MessageBody::Deleted;
    message.reply_to = None;
    message.forwarded_from = None;
}

/// The failure of a list whose message was deleted: the one state a change of reactions cannot mend.
fn is_gone(state: &ReactorsState) -> bool {
    matches!(state, ReactorsState::Failed { reason, .. } if reason == MESSAGE_GONE)
}

/// The reaction version of the loaded message `(chat, ts)`; `None` when it is not loaded or has none.
fn reactions_version(
    timelines: &HashMap<ChatId, Timeline>,
    chat: &ChatId,
    ts: MessageTs,
) -> Option<i64> {
    let messages = &timelines.get(chat)?.messages;
    let i = messages.binary_search_by_key(&ts, |m| m.timestamp).ok()?;
    messages[i].reactions.version
}

/// Whether a page ends the list. Decided from the page alone, with strict cursor progress: no
/// timestamp seen, a page shorter than the `limit` asked, or an `oldest` that did not get below
/// the `before` cursor (a repeat of the boundary; continuing would loop). The message's known
/// counts never decide it.
fn page_exhausted(
    before: Option<MessageTs>,
    raw: usize,
    oldest: Option<MessageTs>,
    limit: usize,
) -> bool {
    match oldest {
        None => true,
        Some(oldest) => raw < limit || before.is_some_and(|b| oldest >= b),
    }
}

/// Appends `incoming` in order, skipping a person already in `rows` (or earlier in `incoming`).
fn append_new(rows: &mut Vec<Reactor>, incoming: Vec<Reactor>) {
    let mut seen: HashSet<UserId> = rows.iter().map(|r| r.user.clone()).collect();
    rows.extend(incoming.into_iter().filter(|r| seen.insert(r.user.clone())));
}

/// Sorted by timestamp, duplicates keep the last occurrence.
fn normalized(mut messages: Vec<Message>) -> Vec<Message> {
    messages.sort_by_key(|m| m.timestamp);
    let mut out: Vec<Message> = Vec::with_capacity(messages.len());
    for message in messages {
        match out.last_mut() {
            Some(last) if last.timestamp == message.timestamp => *last = message,
            _ => out.push(message),
        }
    }
    out
}

/// Replaces the range the core replaced (else the span covered by `incoming`), so server-side
/// removals vanish, and reports the change.
fn merge_chunk(
    old: &mut Vec<Message>,
    incoming: Vec<Message>,
    replaces: Option<(Option<MessageTs>, Option<MessageTs>)>,
    mut lists: Option<&mut MediaLists>,
) -> TimelineChange {
    let incoming = normalized(incoming);
    let span = replaces.or_else(|| {
        incoming
            .first()
            .zip(incoming.last())
            .map(|(a, b)| (Some(a.timestamp), Some(b.timestamp)))
    });
    let Some((from, to)) = span else {
        return TimelineChange::Status;
    };
    let covered = |ts: MessageTs| from.is_none_or(|f| ts >= f) && to.is_none_or(|t| ts <= t);
    let mut merged = Vec::with_capacity(old.len() + incoming.len());
    let mut incoming = incoming.into_iter().peekable();
    for existing in old.iter() {
        while incoming
            .peek()
            .is_some_and(|m| m.timestamp < existing.timestamp)
        {
            merged.extend(incoming.next());
        }
        if incoming
            .peek()
            .is_some_and(|m| m.timestamp == existing.timestamp)
        {
            merged.extend(incoming.next());
        } else if !covered(existing.timestamp) {
            merged.push(existing.clone());
        } else if let Some(lists) = lists.as_deref_mut() {
            lists.remove(existing.timestamp);
        }
    }
    merged.extend(incoming);
    let change = diff(old, &merged);
    *old = merged;
    change
}

fn diff(old: &[Message], new: &[Message]) -> TimelineChange {
    let (Some(first), Some(last)) = (old.first(), old.last()) else {
        return TimelineChange::Reset;
    };
    let prepended = new.partition_point(|m| m.timestamp < first.timestamp);
    let end = new.partition_point(|m| m.timestamp <= last.timestamp);
    let middle = &new[prepended..end];
    if middle.len() != old.len()
        || middle
            .iter()
            .zip(old)
            .any(|(n, o)| n.timestamp != o.timestamp)
    {
        return TimelineChange::Reset;
    }
    let touched = middle
        .iter()
        .zip(old)
        .enumerate()
        .filter(|(_, (n, o))| n != o)
        .map(|(i, _)| prepended + i)
        .collect();
    TimelineChange::Delta {
        prepended,
        appended: new.len() - end,
        touched,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn msg(ts: i64, text: &str) -> Message {
        Message {
            chat: ChatId("c".into()),
            timestamp: ts,
            author: bt_chat_core::model::UserId("u".into()),
            author_name: None,
            author_avatar: None,
            outgoing: false,
            body: MessageBody::Text(text.into()),
            edited: false,
            reply_to: None,
            forwarded_from: None,
            delivery: bt_chat_core::model::Delivery::Sent,
            reactions: Default::default(),
            important: false,
            seq: None,
            thread: None,
        }
    }

    fn texts(ms: &[Message]) -> Vec<i64> {
        ms.iter().map(|m| m.timestamp).collect()
    }

    #[test]
    fn older_page_is_a_prepend() {
        let mut old = vec![msg(3, "c"), msg(4, "d")];
        let change = merge_chunk(&mut old, vec![msg(1, "a"), msg(2, "b")], None, None);
        assert_eq!(
            change,
            TimelineChange::Delta {
                prepended: 2,
                appended: 0,
                touched: vec![]
            }
        );
        assert_eq!(texts(&old), [1, 2, 3, 4]);
    }

    #[test]
    fn catch_up_chunk_appends_and_updates() {
        let mut old = vec![msg(1, "a"), msg(2, "b"), msg(3, "c")];
        let change = merge_chunk(
            &mut old,
            vec![msg(2, "b"), msg(3, "C"), msg(4, "d")],
            None,
            None,
        );
        assert_eq!(
            change,
            TimelineChange::Delta {
                prepended: 0,
                appended: 1,
                touched: vec![2]
            }
        );
        assert_eq!(texts(&old), [1, 2, 3, 4]);
    }

    #[test]
    fn chunk_replaces_its_span() {
        let mut old = vec![msg(1, "a"), msg(2, "b"), msg(3, "c")];
        let change = merge_chunk(&mut old, vec![msg(1, "a"), msg(3, "c")], None, None);
        assert_eq!(change, TimelineChange::Reset);
        assert_eq!(texts(&old), [1, 3]);
    }

    #[test]
    fn empty_chunk_changes_nothing() {
        let mut old = vec![msg(1, "a")];
        assert_eq!(
            merge_chunk(&mut old, vec![], None, None),
            TimelineChange::Status
        );
        assert_eq!(texts(&old), [1]);
    }

    #[test]
    fn normalized_sorts_and_dedups() {
        let out = normalized(vec![msg(2, "x"), msg(1, "a"), msg(2, "b")]);
        assert_eq!(texts(&out), [1, 2]);
        assert_eq!(out[1].body, MessageBody::Text("b".into()));
    }

    mod own_status {
        use super::*;
        use bt_chat_core::model::CustomStatus;
        use gpui::{AppContext, Entity, TestAppContext};
        use std::cell::Cell;
        use std::num::NonZeroU32;
        use std::rc::Rc;

        fn status(availability: Availability, micros: i64) -> OwnStatus {
            OwnStatus {
                change: StatusChange::builtin(availability, None),
                set_at: Some(micros),
            }
        }

        fn feed(status: OwnStatus) -> ClientEvent {
            ClientEvent::OwnStatus {
                status: Some(status),
                server_time_micros: None,
            }
        }

        fn store(cx: &mut TestAppContext) -> (Entity<ChatStore>, Receiver<Command>) {
            let (_, events) = async_channel::unbounded();
            let (tx, commands) = async_channel::unbounded();
            let store = cx.new(|cx| ChatStore::new(events, tx, cx));
            store.update(cx, |s, cx| {
                s.apply(ClientEvent::Connection(ConnectionState::Online), cx);
                s.status.clock = Clock::fixed(0, 0);
            });
            (store, commands)
        }

        #[gpui::test]
        fn saved_statuses_belong_only_to_the_active_connection(cx: &mut TestAppContext) {
            let (store, commands) = store(cx);
            let saved = SavedStatus {
                availability: Availability::Away,
                notifications: Notifications::Disabled,
                custom: CustomStatus {
                    text: "SENTINEL-TEXT".into(),
                    emoji: "SENTINEL-EMOJI".into(),
                },
            };
            store.update(cx, |s, cx| {
                let received = || ClientEvent::SavedStatuses(vec![saved.clone()]);
                for state in [ConnectionState::Connecting, ConnectionState::Offline] {
                    s.apply(received(), cx);
                    assert_eq!(s.saved_statuses(), std::slice::from_ref(&saved));
                    s.apply(ClientEvent::Connection(state), cx);
                    s.apply(received(), cx);
                    assert!(s.saved_statuses().is_empty());
                    s.apply(ClientEvent::Connection(ConnectionState::Online), cx);
                    assert!(s.saved_statuses().is_empty());
                }
                s.apply(received(), cx);
                s.apply(ClientEvent::SessionExpired, cx);
                s.apply(received(), cx);
                assert!(s.saved_statuses().is_empty());
                assert!(commands.is_empty());
            });
        }

        #[test]
        fn custom_status_is_visible_but_not_logged_and_mute_is_independent() {
            let mut away = status(Availability::Away, 0);
            away.change.custom = Some(CustomStatus {
                text: "sentinel-text".into(),
                emoji: "sentinel-icon".into(),
            });
            away.change.notifications = Notifications::Disabled;
            let state = StatusState::Known(away);
            let view = status_view(&state, 0);
            assert_eq!(view.title, "Нет на месте");
            assert_eq!(view.text, Some("sentinel-text"));
            assert_eq!(view.emoji, Some("sentinel-icon"));
            assert!(view.notifications_off);
            assert!(!format!("{state:?}").contains("sentinel"));

            let mut dnd = status(Availability::DoNotDisturb, 0);
            dnd.change.notifications = Notifications::Enabled;
            assert!(status_view(&StatusState::Known(dnd), 0).notifications_off);
        }

        #[test]
        fn expiry_is_inclusive_and_only_with_a_known_end() {
            let mut away = status(Availability::Away, 1_000_000);
            assert_eq!(effective(&away, i64::MAX), &away);
            away.change.duration = NonZeroU32::new(1800);
            assert_eq!(effective(&away, 1_800_999), &away);
            assert_eq!(
                effective(&away, 1_801_000).change,
                StatusChange::builtin(Availability::Default, None)
            );
            away.set_at = None;
            assert_eq!(effective(&away, i64::MAX), &away);
        }

        #[test]
        fn midnight_rounds_up_and_uses_the_day_at_the_end_of_the_interval() {
            for (now, seconds) in [
                (15 * 3_600_000_000, 9 * 3600),
                (86_399_000_000, 1),
                (86_399_500_000, 1),
                (0, 86_400),
            ] {
                assert_eq!(next_local_midnight_secs(Clock::fixed(now, 0)), seconds);
            }
            assert_eq!(next_local_midnight_secs(Clock::fixed(0, 3600)), 23 * 3600);
            for shift in [-3600, 3600] {
                let duration = seconds_to_next_day(0, |sec| {
                    let offset = if sec < 7200 { 0 } else { shift };
                    (sec + offset).div_euclid(86_400)
                });
                assert_eq!(i64::from(duration), 86_400 - shift);
            }
        }

        #[gpui::test]
        fn loading_failure_and_disconnect_never_imply_available(cx: &mut TestAppContext) {
            let (store, commands) = store(cx);
            store.update(cx, |s, cx| {
                assert!(matches!(s.status.state, StatusState::Loading));
                assert_eq!(s.status_view().dot, None);
                assert_ne!(s.status_view().title, "В сети");
                s.apply(
                    ClientEvent::OwnStatus {
                        status: None,
                        server_time_micros: None,
                    },
                    cx,
                );
                assert_eq!(s.status_view().dot, None);
                assert_ne!(s.status_view().title, "В сети");
                let mut away = status(Availability::Away, 0);
                away.change.duration = NonZeroU32::new(1800);
                s.apply(feed(away.clone()), cx);
                s.status.clock = Clock::fixed(1_200_000_000, 0);
                assert_eq!(s.status_view().title, "Нет на месте");
                s.apply(ClientEvent::Connection(ConnectionState::Offline), cx);
                s.apply(feed(away), cx);
                assert_eq!(s.status_view().dot, None);
                assert!(!s.set_status(StatusChange::builtin(Availability::Busy, None), cx));
            });
            assert!(commands.is_empty());
        }

        #[gpui::test]
        fn authoritative_reread_can_reset_or_invalidate_a_known_status(cx: &mut TestAppContext) {
            let (store, _commands) = store(cx);
            store.update(cx, |s, cx| {
                let mut reset = status(Availability::Default, 0);
                reset.set_at = None;
                for answer in [Some(reset), None] {
                    s.apply(feed(status(Availability::Away, 1)), cx);
                    assert!(s.set_status(StatusChange::builtin(Availability::Busy, None), cx));
                    s.apply(
                        ClientEvent::StatusFailed {
                            reason: "unknown".into(),
                            offline: false,
                        },
                        cx,
                    );
                    assert_eq!(s.status_view().dot, Some(Availability::Away));
                    let expected = answer.as_ref().map(|_| Availability::Default);
                    s.apply(
                        ClientEvent::OwnStatus {
                            status: answer,
                            server_time_micros: None,
                        },
                        cx,
                    );
                    assert_eq!(s.status_view().dot, expected);
                    assert_eq!(s.status_error(), Some("unknown"));
                }
            });
        }

        #[gpui::test]
        fn disconnect_keeps_the_write_failure_but_not_the_status(cx: &mut TestAppContext) {
            let (store, _commands) = store(cx);
            store.update(cx, |s, cx| {
                s.apply(feed(status(Availability::Away, 1)), cx);
                assert!(s.set_status(StatusChange::builtin(Availability::Busy, None), cx));
                s.apply(
                    ClientEvent::StatusFailed {
                        reason: "lost connection".into(),
                        offline: false,
                    },
                    cx,
                );
                s.apply(ClientEvent::Connection(ConnectionState::Offline), cx);
                assert_eq!(s.status_view().dot, None);
                assert_eq!(s.status_error(), Some("lost connection"));
                s.apply(ClientEvent::AccountSwitched, cx);
                assert_eq!(s.status_error(), None);
            });
        }

        #[gpui::test]
        fn a_refusal_after_disconnect_shows_the_reason_without_restoring_status(
            cx: &mut TestAppContext,
        ) {
            let (store, _commands) = store(cx);
            store.update(cx, |s, cx| {
                s.apply(feed(status(Availability::Away, 1)), cx);
                assert!(s.set_status(StatusChange::builtin(Availability::Busy, None), cx));
                s.apply(ClientEvent::Connection(ConnectionState::Connecting), cx);
                s.apply(
                    ClientEvent::StatusFailed {
                        reason: "offline".into(),
                        offline: true,
                    },
                    cx,
                );
                assert_eq!(s.status_error(), Some("offline"));
                assert_eq!(s.status_view().dot, None);
            });
        }

        #[gpui::test]
        fn server_clock_advances_expiry_and_wakes_only_the_view(cx: &mut TestAppContext) {
            let (store, commands) = store(cx);
            let mut away = status(Availability::Away, 0);
            away.change.duration = NonZeroU32::new(1800);
            store.update(cx, |s, cx| {
                s.apply(
                    ClientEvent::OwnStatus {
                        status: Some(away.clone()),
                        server_time_micros: Some(600_000_000),
                    },
                    cx,
                );
                s.status.clock = Clock::fixed(1_199_999_000, 0);
                assert_eq!(s.status_view().title, "Нет на месте");
            });
            cx.run_until_parked();
            let wakes = Rc::new(Cell::new(0));
            let count = wakes.clone();
            let _observer =
                cx.update(|cx| cx.observe(&store, move |_, _| count.set(count.get() + 1)));
            cx.executor().advance_clock(Duration::from_secs(1199));
            cx.run_until_parked();
            assert_eq!(wakes.get(), 0);
            store.update(cx, |s, _| s.status.clock = Clock::fixed(1_200_000_000, 0));
            cx.executor().advance_clock(Duration::from_secs(1));
            cx.run_until_parked();
            assert_eq!(wakes.get(), 1);
            store.update(cx, |s, cx| {
                assert_eq!(s.status_view().title, "В сети");
                s.apply(ClientEvent::Connection(ConnectionState::Connecting), cx);
                s.apply(ClientEvent::Connection(ConnectionState::Online), cx);
                s.status.clock = Clock::fixed(1_200_000_000, 0);
                s.apply(feed(away), cx);
                assert_eq!(s.status_view().title, "Нет на месте");
            });
            assert!(commands.is_empty());
        }

        #[gpui::test]
        fn only_a_newer_held_status_beats_the_ack(cx: &mut TestAppContext) {
            for (at, expected) in [(9, "Отвечу позже"), (10, "Отвечу позже"), (11, "В сети")]
            {
                let (store, commands) = store(cx);
                store.update(cx, |s, cx| {
                    s.apply(feed(status(Availability::Away, 1)), cx);
                    let sent = status(Availability::Busy, 10);
                    assert!(s.set_status(sent.change.clone(), cx));
                    assert!(!s.set_status(sent.change.clone(), cx));
                    s.apply(feed(status(Availability::Default, at)), cx);
                    assert!(s.status_view().pending);
                    assert_eq!(s.status_view().title, "Нет на месте");
                    assert_eq!(
                        commands.try_recv(),
                        Ok(Command::SetStatus(sent.change.clone()))
                    );
                    s.apply(ClientEvent::StatusSent(sent), cx);
                    assert!(!s.status_view().pending);
                    assert_eq!(s.status_view().title, expected);
                });
                assert!(commands.is_empty());
            }
        }

        #[gpui::test]
        fn refusal_keeps_previous_or_newest_held_and_reports_reason(cx: &mut TestAppContext) {
            let (store, commands) = store(cx);
            store.update(cx, |s, cx| {
                s.apply(feed(status(Availability::Away, 1)), cx);
                for held in [false, true] {
                    assert!(s.set_status(StatusChange::builtin(Availability::Busy, None), cx));
                    assert_eq!(s.status_error(), None);
                    assert!(matches!(commands.try_recv(), Ok(Command::SetStatus(_))));
                    if held {
                        s.apply(feed(status(Availability::DoNotDisturb, 3)), cx);
                        s.apply(feed(status(Availability::Default, 2)), cx);
                    }
                    s.apply(
                        ClientEvent::StatusFailed {
                            reason: "refused".into(),
                            offline: false,
                        },
                        cx,
                    );
                    let title = if held {
                        "Не беспокоить"
                    } else {
                        "Нет на месте"
                    };
                    assert_eq!(s.status_view().title, title);
                    assert_eq!(s.status_error(), Some("refused"));
                    assert!(!s.status_view().pending);
                }
            });
            assert!(commands.is_empty());
        }
    }
    mod reactions {
        use super::*;
        use bt_chat_core::reactions::ReactionCount;
        use gpui::{AppContext, Entity, Subscription, TestAppContext};
        use std::cell::RefCell;
        use std::rc::Rc;

        struct Rig {
            store: Entity<ChatStore>,
            commands: Receiver<Command>,
            events: Rc<RefCell<Vec<StoreEvent>>>,
            _client: Sender<ClientEvent>,
            _subscription: Subscription,
        }

        impl Rig {
            fn new(cx: &mut TestAppContext) -> Self {
                let (client, event_rx) = async_channel::unbounded();
                let (command_tx, commands) = async_channel::unbounded();
                let store = cx.new(|cx| ChatStore::new(event_rx, command_tx, cx));
                let events = Rc::new(RefCell::new(Vec::new()));
                let log = events.clone();
                let subscription = cx.update(|cx| {
                    cx.subscribe(&store, move |_, event: &StoreEvent, _| {
                        log.borrow_mut().push(event.clone())
                    })
                });
                Self {
                    store,
                    commands,
                    events,
                    _client: client,
                    _subscription: subscription,
                }
            }

            /// A rig whose chat `c` holds the messages 1 and 2, loaded.
            fn loaded(cx: &mut TestAppContext) -> Self {
                let rig = Self::new(cx);
                let chunk = HistoryChunk {
                    chat: chat(),
                    messages: vec![msg(1, "a"), msg(2, "b")],
                    reached_start: true,
                    replaces: None,
                    payloads: vec![],
                };
                rig.apply(cx, ClientEvent::History(chunk));
                rig.take_events();
                rig
            }

            fn apply(&self, cx: &mut TestAppContext, event: ClientEvent) {
                self.store.update(cx, |s, cx| s.apply(event, cx));
            }

            fn messages(&self, cx: &mut TestAppContext) -> Vec<Message> {
                self.store.read_with(cx, |s, _| {
                    s.timeline(&chat())
                        .map(|t| t.messages.clone())
                        .unwrap_or_default()
                })
            }

            fn commands(&self) -> Vec<Command> {
                std::iter::from_fn(|| self.commands.try_recv().ok()).collect()
            }

            fn take_events(&self) -> Vec<StoreEvent> {
                std::mem::take(&mut *self.events.borrow_mut())
            }
        }

        fn chat() -> ChatId {
            ChatId("c".into())
        }

        fn reactions(pairs: &[(i64, u32)], mine: Option<i64>, version: i64) -> Reactions {
            Reactions {
                counts: pairs
                    .iter()
                    .map(|&(c, count)| ReactionCount {
                        code: ReactionCode(c),
                        count,
                    })
                    .collect(),
                mine: mine.map(ReactionCode),
                version: Some(version),
            }
        }

        fn changed(ts: i64, reactions: Reactions) -> ClientEvent {
            ClientEvent::ReactionsChanged {
                chat: chat(),
                timestamp: ts,
                reactions,
            }
        }

        fn delta(touched: Vec<usize>) -> StoreEvent {
            StoreEvent::Timeline {
                chat: chat(),
                change: TimelineChange::Delta {
                    prepended: 0,
                    appended: 0,
                    touched,
                },
            }
        }

        #[gpui::test]
        fn an_update_changes_only_the_reactions_of_that_message(cx: &mut TestAppContext) {
            let rig = Rig::loaded(cx);
            let before = rig.messages(cx);

            rig.apply(cx, changed(2, reactions(&[(7, 2)], Some(7), 3)));
            assert_eq!(rig.take_events(), [delta(vec![1])]);
            let after = rig.messages(cx);
            assert_eq!(after[0], before[0], "the other message is untouched");
            assert_eq!(after[1].reactions, reactions(&[(7, 2)], Some(7), 3));
            let mut rest = after[1].clone();
            rest.reactions = Reactions::default();
            assert_eq!(rest, before[1], "nothing but the reactions changed");
        }

        #[gpui::test]
        fn an_equal_update_emits_nothing(cx: &mut TestAppContext) {
            let rig = Rig::loaded(cx);
            rig.apply(cx, changed(2, reactions(&[(7, 2)], None, 3)));
            rig.take_events();

            rig.apply(cx, changed(2, reactions(&[(7, 2)], None, 3)));
            assert!(rig.take_events().is_empty());
            assert_eq!(rig.messages(cx)[1].reactions, reactions(&[(7, 2)], None, 3));
        }

        #[gpui::test]
        fn an_unloaded_timeline_or_unknown_message_is_a_no_op(cx: &mut TestAppContext) {
            let rig = Rig::new(cx);
            rig.apply(cx, changed(2, reactions(&[(7, 1)], None, 1)));
            assert!(rig.take_events().is_empty());
            assert!(
                rig.store
                    .read_with(cx, |s, _| s.timeline(&chat()).is_none()),
                "no timeline is made up"
            );

            let rig = Rig::loaded(cx);
            rig.apply(cx, changed(99, reactions(&[(7, 1)], None, 1)));
            rig.apply(
                cx,
                ClientEvent::ReactionsChanged {
                    chat: ChatId("other".into()),
                    timestamp: 2,
                    reactions: reactions(&[(7, 1)], None, 1),
                },
            );
            assert!(rig.take_events().is_empty());
            assert!(
                rig.messages(cx)
                    .iter()
                    .all(|m| m.reactions == Reactions::default())
            );
        }

        #[gpui::test]
        fn the_authors_typing_indicator_survives_an_update(cx: &mut TestAppContext) {
            let rig = Rig::loaded(cx);
            let until = cx.executor().now() + Duration::from_secs(60);
            rig.apply(
                cx,
                ClientEvent::Typing {
                    chat: chat(),
                    user: UserId("u".into()),
                    name: None,
                    until,
                },
            );
            let typing =
                |cx: &mut TestAppContext| rig.store.read_with(cx, |s, _| s.typing_text(&chat()));
            assert!(typing(cx).is_some());

            rig.apply(cx, changed(1, reactions(&[(7, 1)], None, 1)));
            assert!(
                typing(cx).is_some(),
                "an upsert of the author's message would have cleared it"
            );
        }

        #[gpui::test]
        fn toggling_sends_the_command_without_touching_the_timeline(cx: &mut TestAppContext) {
            let rig = Rig::loaded(cx);
            rig.store
                .update(cx, |s, _| s.toggle_reaction(chat(), 2, ReactionCode(7)));
            assert_eq!(
                rig.commands(),
                [Command::ToggleReaction {
                    chat: chat(),
                    timestamp: 2,
                    code: ReactionCode(7)
                }]
            );
            assert!(
                rig.take_events().is_empty(),
                "the overlay arrives from the core as an event"
            );
        }

        // A flag flip arrives as an upsert of the whole message (PIN 2.4).
        #[gpui::test]
        fn a_flag_flip_changes_a_loaded_message_in_place_with_one_touched_row(
            cx: &mut TestAppContext,
        ) {
            let rig = Rig::loaded(cx);
            let mut flipped = msg(2, "b");
            flipped.important = true;
            rig.apply(cx, ClientEvent::MessageUpserted(flipped));
            assert_eq!(rig.take_events(), [delta(vec![1])]);
            let messages = rig.messages(cx);
            assert_eq!(messages.len(), 2);
            assert!(messages[1].important && !messages[1].edited);
        }

        #[gpui::test]
        fn a_flag_flip_for_an_unloaded_message_is_ignored_without_events(cx: &mut TestAppContext) {
            // No timeline at all.
            let rig = Rig::new(cx);
            let mut flipped = msg(2, "b");
            flipped.important = true;
            rig.apply(cx, ClientEvent::MessageUpserted(flipped.clone()));
            assert!(rig.take_events().is_empty());
            assert!(
                rig.store
                    .read_with(cx, |s, _| s.timeline(&chat()).is_none()),
                "no timeline is made up"
            );

            // A loaded window that starts after the message: it arrives with its page.
            let rig = Rig::new(cx);
            rig.apply(
                cx,
                ClientEvent::History(HistoryChunk {
                    chat: chat(),
                    messages: vec![msg(5, "e"), msg(6, "f")],
                    reached_start: false,
                    replaces: None,
                    payloads: vec![],
                }),
            );
            rig.take_events();
            rig.apply(cx, ClientEvent::MessageUpserted(flipped));
            assert!(rig.take_events().is_empty());
            assert_eq!(rig.messages(cx).len(), 2);
        }
    }

    mod search {
        use super::*;
        use bt_chat_core::model::{ChatHit, MessageHit, PersonHit};
        use gpui::{AppContext, Entity, Subscription, TestAppContext};
        use std::cell::RefCell;
        use std::rc::Rc;

        struct Rig {
            store: Entity<ChatStore>,
            commands: Receiver<Command>,
            events: Rc<RefCell<Vec<StoreEvent>>>,
            // Keep the channel and the subscription alive for the whole test.
            _client: Sender<ClientEvent>,
            _subscription: Subscription,
        }

        impl Rig {
            fn new(cx: &mut TestAppContext) -> Self {
                let (client, event_rx) = async_channel::unbounded();
                let (command_tx, commands) = async_channel::unbounded();
                let store = cx.new(|cx| ChatStore::new(event_rx, command_tx, cx));
                let events = Rc::new(RefCell::new(Vec::new()));
                let log = events.clone();
                let subscription = cx.update(|cx| {
                    cx.subscribe(&store, move |_, event: &StoreEvent, _| {
                        log.borrow_mut().push(event.clone())
                    })
                });
                Self {
                    store,
                    commands,
                    events,
                    _client: client,
                    _subscription: subscription,
                }
            }

            fn search(&self, cx: &mut TestAppContext, query: &str) {
                self.store.update(cx, |s, cx| s.search(query.into(), cx));
            }

            fn cancel(&self, cx: &mut TestAppContext) {
                self.store.update(cx, |s, cx| s.cancel_search(cx));
            }

            fn apply(&self, cx: &mut TestAppContext, event: ClientEvent) {
                self.store.update(cx, |s, cx| s.apply(event, cx));
            }

            fn state(&self, cx: &mut TestAppContext) -> Option<SearchState> {
                self.store.read_with(cx, |s, _| s.search_state().cloned())
            }

            fn commands(&self) -> Vec<Command> {
                std::iter::from_fn(|| self.commands.try_recv().ok()).collect()
            }

            fn take_events(&self) -> Vec<StoreEvent> {
                std::mem::take(&mut *self.events.borrow_mut())
            }
        }

        fn hits(tag: &str) -> SearchHits {
            SearchHits {
                chats: vec![ChatHit {
                    id: ChatId(format!("c-{tag}")),
                    kind: ChatKind::Group,
                    title: tag.into(),
                    avatar: None,
                }],
                people: vec![PersonHit {
                    user: UserId(format!("u-{tag}")),
                    name: tag.into(),
                    avatar: None,
                    chat: None,
                }],
                messages: vec![MessageHit {
                    chat: ChatId(format!("c-{tag}")),
                    chat_title: tag.into(),
                    timestamp: 7,
                    author_name: Some("A".into()),
                    text: tag.into(),
                }],
            }
        }

        fn results(id: u64, tag: &str) -> ClientEvent {
            ClientEvent::SearchResults {
                id: SearchId(id),
                hits: hits(tag),
            }
        }

        #[gpui::test]
        fn a_result_with_the_current_id_is_stored_and_announced(cx: &mut TestAppContext) {
            let rig = Rig::new(cx);
            assert_eq!(rig.state(cx), None);
            rig.search(cx, "ab");
            assert_eq!(
                rig.commands(),
                [Command::Search {
                    id: SearchId(1),
                    query: "ab".into()
                }]
            );
            assert_eq!(rig.take_events(), [StoreEvent::Search]);
            assert_eq!(
                rig.state(cx),
                Some(SearchState {
                    id: SearchId(1),
                    query: "ab".into(),
                    status: SearchStatus::Loading,
                    hits: SearchHits::default()
                })
            );

            rig.apply(cx, results(1, "ab"));
            assert_eq!(rig.take_events(), [StoreEvent::Search]);
            let state = rig.state(cx).unwrap();
            assert_eq!(state.status, SearchStatus::Ready);
            assert_eq!(state.hits, hits("ab"));
            assert!(rig.commands().is_empty(), "no hit has an avatar to fetch");
        }

        #[gpui::test]
        fn a_stale_id_is_ignored(cx: &mut TestAppContext) {
            let rig = Rig::new(cx);
            rig.search(cx, "ab");
            rig.search(cx, "abc");
            rig.take_events();
            rig.commands();

            rig.apply(cx, results(1, "ab"));
            rig.apply(
                cx,
                ClientEvent::SearchFailed {
                    id: SearchId(1),
                    reason: SearchFailure::Failed,
                },
            );
            assert!(
                rig.take_events().is_empty(),
                "a superseded reply announces nothing"
            );
            let state = rig.state(cx).unwrap();
            assert_eq!(
                (state.id, state.query.as_str(), state.status),
                (SearchId(2), "abc", SearchStatus::Loading)
            );
            assert_eq!(state.hits, SearchHits::default());

            rig.apply(cx, results(2, "abc"));
            let state = rig.state(cx).unwrap();
            assert_eq!(
                (state.status, state.hits),
                (SearchStatus::Ready, hits("abc"))
            );
        }

        #[gpui::test]
        fn a_new_query_keeps_the_old_hits_while_loading(cx: &mut TestAppContext) {
            let rig = Rig::new(cx);
            rig.search(cx, "ab");
            rig.apply(cx, results(1, "ab"));
            rig.search(cx, "abc");
            let state = rig.state(cx).unwrap();
            assert_eq!(
                (state.id, state.status),
                (SearchId(2), SearchStatus::Loading)
            );
            assert_eq!(state.hits, hits("ab"));
            assert_eq!(
                rig.commands(),
                [
                    Command::Search {
                        id: SearchId(1),
                        query: "ab".into()
                    },
                    Command::Search {
                        id: SearchId(2),
                        query: "abc".into()
                    }
                ]
            );

            rig.apply(cx, results(2, "abc"));
            assert_eq!(rig.state(cx).unwrap().hits, hits("abc"));
        }

        #[gpui::test]
        fn a_failure_for_the_current_id_is_shown_and_keeps_the_hits(cx: &mut TestAppContext) {
            let rig = Rig::new(cx);
            rig.search(cx, "ab");
            rig.apply(cx, results(1, "ab"));
            rig.search(cx, "abc");
            rig.take_events();

            rig.apply(
                cx,
                ClientEvent::SearchFailed {
                    id: SearchId(2),
                    reason: SearchFailure::Offline,
                },
            );
            assert_eq!(rig.take_events(), [StoreEvent::Search]);
            let state = rig.state(cx).unwrap();
            assert_eq!(state.status, SearchStatus::Failed(SearchFailure::Offline));
            assert_eq!(state.hits, hits("ab"));
        }

        #[gpui::test]
        fn cancelling_clears_the_state_sends_the_command_and_drops_late_replies(
            cx: &mut TestAppContext,
        ) {
            let rig = Rig::new(cx);
            rig.search(cx, "ab");
            rig.apply(cx, results(1, "ab"));
            rig.search(cx, "abc");
            rig.commands();
            rig.take_events();

            rig.cancel(cx);
            assert_eq!(rig.state(cx), None);
            assert_eq!(rig.commands(), [Command::CancelSearch]);
            assert_eq!(rig.take_events(), [StoreEvent::Search]);

            rig.apply(cx, results(2, "abc"));
            assert_eq!(rig.state(cx), None, "a reply after the cancel is dropped");
            assert!(rig.take_events().is_empty());

            rig.cancel(cx);
            assert!(rig.commands().is_empty(), "nothing to cancel, nothing sent");
            assert!(rig.take_events().is_empty());

            rig.search(cx, "xy");
            assert_eq!(
                rig.commands(),
                [Command::Search {
                    id: SearchId(3),
                    query: "xy".into()
                }],
                "ids never repeat"
            );
            rig.apply(cx, results(2, "abc"));
            assert_eq!(rig.state(cx).unwrap().status, SearchStatus::Loading);
        }

        #[gpui::test]
        fn avatars_of_chat_and_person_hits_are_requested_once(cx: &mut TestAppContext) {
            let rig = Rig::new(cx);
            let avatar = |id: &str| {
                Some(MediaRef {
                    id: id.into(),
                    kind: MediaKind::Avatar,
                })
            };
            let mut found = hits("ab");
            found.chats[0].avatar = avatar("chat-av");
            found.people[0].avatar = avatar("person-av");
            rig.search(cx, "ab");
            rig.commands();

            rig.apply(
                cx,
                ClientEvent::SearchResults {
                    id: SearchId(1),
                    hits: found.clone(),
                },
            );
            rig.search(cx, "abc");
            rig.apply(
                cx,
                ClientEvent::SearchResults {
                    id: SearchId(2),
                    hits: found,
                },
            );
            let fetched: Vec<Command> = rig
                .commands()
                .into_iter()
                .filter(|c| matches!(c, Command::FetchMedia(_)))
                .collect();
            assert_eq!(
                fetched,
                [
                    Command::FetchMedia(avatar("chat-av").unwrap()),
                    Command::FetchMedia(avatar("person-av").unwrap())
                ]
            );
        }

        #[gpui::test]
        fn signing_out_forgets_the_search(cx: &mut TestAppContext) {
            let rig = Rig::new(cx);
            rig.search(cx, "ab");
            rig.apply(cx, results(1, "ab"));
            rig.apply(cx, ClientEvent::SignedOut);
            assert_eq!(rig.state(cx), None);
        }

        impl Rig {
            fn in_chat(&self, cx: &mut TestAppContext, query: &str, important: bool) {
                self.store.update(cx, |s, cx| {
                    s.search_in_chat(ChatId("room".into()), query.into(), important, cx)
                });
            }

            fn scoped(&self, cx: &mut TestAppContext) -> Option<InChatSearchState> {
                self.store
                    .read_with(cx, |s, _| s.in_chat_search_state().cloned())
            }
        }

        fn scoped_results(id: u64, chat: &str, text: &str, full: bool) -> ClientEvent {
            ClientEvent::InChatSearchResults {
                id: SearchId(id),
                chat: ChatId(chat.into()),
                hits: vec![MessageHit {
                    chat: ChatId(chat.into()),
                    chat_title: "Room".into(),
                    timestamp: 7,
                    author_name: None,
                    text: text.into(),
                }],
                full,
            }
        }

        #[gpui::test]
        fn in_chat_edits_discard_stale_answers_before_and_after_dispatch(cx: &mut TestAppContext) {
            let rig = Rig::new(cx);
            rig.apply(cx, ClientEvent::Connection(ConnectionState::Online));
            rig.in_chat(cx, "old", false);
            rig.apply(cx, scoped_results(1, "room", "old", true));
            rig.in_chat(cx, "aa", false);
            let edit = |cx: &mut TestAppContext, text| {
                rig.store
                    .update(cx, |s, _| s.supersede_in_chat_search(text))
            };
            edit(cx, "aa");
            let state = rig.scoped(cx).unwrap();
            assert_eq!(state.id, SearchId(2));
            assert_eq!(state.status, SearchStatus::Loading);
            assert_eq!(state.hits[0].text, "old");
            assert!(state.full);

            edit(cx, "bb");
            rig.apply(cx, scoped_results(2, "room", "aa", false));
            let pending = rig.scoped(cx).unwrap();
            assert_eq!(pending.id, SearchId(0));
            assert!(pending.query.is_empty());
            assert_eq!(pending.hits, state.hits);

            rig.in_chat(cx, "bb", false);
            rig.apply(cx, scoped_results(2, "room", "aa", false));
            rig.apply(cx, scoped_results(3, "other", "wrong", false));
            for (id, chat) in [(2, "room"), (3, "other")] {
                rig.apply(
                    cx,
                    ClientEvent::InChatSearchFailed {
                        id: SearchId(id),
                        chat: ChatId(chat.into()),
                        reason: SearchFailure::Failed,
                    },
                );
            }
            let loading = rig.scoped(cx).unwrap();
            assert_eq!(loading.status, SearchStatus::Loading);
            assert_eq!(loading.hits, state.hits);
            rig.apply(cx, scoped_results(3, "room", "bb", false));
            let ready = rig.scoped(cx).unwrap();
            assert_eq!(ready.status, SearchStatus::Ready);
            assert_eq!(ready.hits[0].text, "bb");
            assert!(!ready.full);
        }

        #[gpui::test]
        fn in_chat_search_is_independent_and_important_replaces_plain(cx: &mut TestAppContext) {
            let rig = Rig::new(cx);
            rig.apply(cx, ClientEvent::Connection(ConnectionState::Online));
            rig.search(cx, "all");
            rig.in_chat(cx, "plain", false);
            rig.apply(cx, results(1, "all"));
            rig.apply(cx, scoped_results(2, "room", "plain", false));
            assert!(matches!(
                rig.commands().as_slice(),
                [Command::Search { .. }, Command::SearchInChat { .. }]
            ));
            rig.in_chat(cx, "", true);
            assert_eq!(
                rig.commands(),
                [Command::SearchInChat {
                    chat: ChatId("room".into()),
                    id: SearchId(3),
                    query: String::new(),
                    important_only: true,
                }]
            );
            let state = rig.scoped(cx).unwrap();
            assert!(state.important && state.hits.is_empty());
            rig.apply(cx, scoped_results(3, "room", "star", true));
            assert_eq!(rig.scoped(cx).unwrap().hits[0].text, "star");
            rig.in_chat(cx, "plain", false);
            assert!(rig.scoped(cx).unwrap().hits.is_empty());
            rig.store.update(cx, |s, cx| s.close_in_chat_search(cx));
            rig.apply(cx, scoped_results(4, "room", "late", false));
            assert_eq!(rig.scoped(cx), None);
            assert_eq!(rig.state(cx).unwrap().hits, hits("all"));
            assert!(matches!(
                rig.commands().as_slice(),
                [Command::SearchInChat { .. }]
            ));
        }

        #[gpui::test]
        fn offline_in_chat_search_and_failures_keep_only_the_same_rooms_hits(
            cx: &mut TestAppContext,
        ) {
            let rig = Rig::new(cx);
            rig.in_chat(cx, "ab", false);
            assert!(rig.commands().is_empty());
            assert_eq!(
                rig.scoped(cx).unwrap().status,
                SearchStatus::Failed(SearchFailure::Offline)
            );
            rig.apply(cx, ClientEvent::Connection(ConnectionState::Online));
            rig.in_chat(cx, "ab", false);
            let id = rig.scoped(cx).unwrap().id;
            rig.apply(cx, scoped_results(id.0, "room", "ab", true));
            rig.in_chat(cx, "cd", false);
            let id = rig.scoped(cx).unwrap().id;
            rig.apply(
                cx,
                ClientEvent::InChatSearchFailed {
                    id,
                    chat: ChatId("room".into()),
                    reason: SearchFailure::Failed,
                },
            );
            let failed = rig.scoped(cx).unwrap();
            assert_eq!(failed.status, SearchStatus::Failed(SearchFailure::Failed));
            assert_eq!(failed.hits[0].text, "ab");
            rig.store.update(cx, |s, cx| {
                s.search_in_chat(ChatId("other".into()), "cd".into(), false, cx)
            });
            let state = rig.scoped(cx).unwrap();
            assert!(state.hits.is_empty() && !state.full);
        }

        mod media_lists {
            use super::*;
            use MediaTab::{Files, Links};
            use bt_chat_core::model::MediaChunk;

            fn room() -> ChatId {
                ChatId("room".into())
            }

            fn link(timestamp: MessageTs) -> MediaListItem {
                MediaListItem::Link {
                    timestamp,
                    author: None,
                    address: format!("https://example.org/{timestamp}"),
                    title: None,
                }
            }

            fn loaded(request: u64, timestamp: MessageTs, more: bool) -> ClientEvent {
                ClientEvent::MediaLoaded {
                    chat: room(),
                    tab: Links,
                    request,
                    page: MediaChunk {
                        items: vec![link(timestamp)],
                        more,
                        next: Some(timestamp - 1),
                    },
                }
            }

            fn failed(request: u64, reason: MediaFailure) -> ClientEvent {
                ClientEvent::MediaFailed {
                    chat: room(),
                    tab: Links,
                    request,
                    reason,
                }
            }

            impl Rig {
                fn open(&self, cx: &mut TestAppContext, tab: MediaTab) {
                    self.store
                        .update(cx, |s, cx| s.open_media_tab(&room(), tab, cx));
                }

                fn request(&self, tab: MediaTab, before: Option<MessageTs>) -> u64 {
                    let commands = self.commands();
                    let [
                        Command::LoadMedia {
                            chat,
                            tab: actual,
                            before: cursor,
                            request,
                        },
                    ] = commands.as_slice()
                    else {
                        panic!("expected one media request, got {commands:?}");
                    };
                    assert_eq!((chat, *actual, *cursor), (&room(), tab, before));
                    *request
                }

                fn links(
                    &self,
                    cx: &mut TestAppContext,
                    status: MediaStatus,
                    items: &[MediaListItem],
                ) {
                    self.store.read_with(cx, |s, _| {
                        let state = s.media_list(Links).unwrap();
                        assert_eq!(state.status, status);
                        assert_eq!(state.items, items);
                    });
                }
            }

            #[gpui::test]
            fn only_current_grid_pages_fetch_covers_and_viewer_fetches_the_rest_once(
                cx: &mut TestAppContext,
            ) {
                let rig = Rig::new(cx);
                rig.apply(cx, ClientEvent::Connection(ConnectionState::Online));
                rig.open(cx, MediaTab::Media);
                let stale = rig.request(MediaTab::Media, None);
                rig.store.update(cx, |s, cx| s.close_media(cx));
                rig.open(cx, MediaTab::Media);
                let current = rig.request(MediaTab::Media, None);
                let picture = |id: &str| GalleryItem {
                    media: MediaRef {
                        id: id.into(),
                        kind: MediaKind::Thumbnail,
                    },
                    width: 800,
                    height: 600,
                    name: None,
                };
                let gallery = [picture("a"), picture("b"), picture("c")];
                let other = picture("d");
                let page = |request| ClientEvent::MediaLoaded {
                    chat: room(),
                    tab: MediaTab::Media,
                    request,
                    page: MediaChunk {
                        items: vec![
                            MediaListItem::Picture {
                                timestamp: 90,
                                author: None,
                                pictures: gallery.to_vec(),
                            },
                            MediaListItem::Picture {
                                timestamp: 70,
                                author: None,
                                pictures: vec![other.clone()],
                            },
                        ],
                        more: false,
                        next: Some(69),
                    },
                };
                rig.apply(cx, page(stale));
                assert!(rig.commands().is_empty());
                rig.apply(cx, page(current));
                assert!(matches!(
                    rig.commands().as_slice(),
                    [Command::FetchMedia(a), Command::FetchMedia(d)]
                        if a == &gallery[0].media && d == &other.media
                ));
                rig.store.read_with(cx, |s, _| {
                    assert_eq!(s.media_pictures(&room(), 90), Some(gallery.as_slice()));
                    assert_eq!(
                        s.media_pictures(&room(), 70),
                        Some(std::slice::from_ref(&other))
                    );
                    assert!(s.media_pictures(&ChatId("other".into()), 90).is_none());
                    assert!(s.media_pictures(&room(), 80).is_none());
                });
                rig.store.update(cx, |s, _| {
                    s.want_gallery(&gallery);
                    s.want_gallery(&gallery);
                });
                assert!(matches!(
                    rig.commands().as_slice(),
                    [Command::FetchMedia(b), Command::FetchMedia(c)]
                        if b == &gallery[1].media && c == &gallery[2].media
                ));
                rig.store.update(cx, |s, cx| s.close_media(cx));
                rig.store.read_with(cx, |s, _| {
                    assert!(s.media_pictures(&room(), 90).is_none());
                });
            }

            #[gpui::test]
            fn grid_opened_offline_loads_once_on_reconnect(cx: &mut TestAppContext) {
                let rig = Rig::new(cx);
                rig.apply(cx, ClientEvent::Connection(ConnectionState::Offline));
                rig.open(cx, MediaTab::Media);
                rig.store.read_with(cx, |s, _| {
                    assert_eq!(
                        s.media_list(MediaTab::Media).unwrap().status,
                        MediaStatus::Failed(MediaFailure::Offline)
                    );
                });
                assert!(rig.commands().is_empty());
                rig.apply(cx, ClientEvent::Connection(ConnectionState::Online));
                rig.apply(cx, ClientEvent::Connection(ConnectionState::Online));
                rig.request(MediaTab::Media, None);
            }

            #[gpui::test]
            fn tabs_load_once_and_only_accept_their_own_opening(cx: &mut TestAppContext) {
                let rig = Rig::new(cx);
                rig.apply(cx, ClientEvent::Connection(ConnectionState::Online));
                rig.open(cx, Links);
                rig.open(cx, Links);
                let old = rig.request(Links, None);
                rig.links(cx, MediaStatus::Loading, &[]);
                rig.open(cx, Files);
                rig.open(cx, Links);
                let files = rig.request(Files, None);
                rig.apply(cx, loaded(files, 55, false));
                rig.links(cx, MediaStatus::Loading, &[]);
                rig.store.update(cx, |s, cx| s.close_media(cx));
                rig.apply(cx, loaded(old, 50, false));
                rig.store.read_with(cx, |s, _| {
                    assert!(s.media_list(Files).is_none());
                    assert!(s.media_list(Links).is_none());
                });

                rig.open(cx, Links);
                let new = rig.request(Links, None);
                rig.apply(cx, loaded(old, 50, false));
                rig.apply(
                    cx,
                    ClientEvent::MediaFailed {
                        chat: ChatId("other".into()),
                        tab: Links,
                        request: new,
                        reason: MediaFailure::Failed,
                    },
                );
                rig.links(cx, MediaStatus::Loading, &[]);
                rig.apply(cx, loaded(new, 60, false));
                rig.links(cx, MediaStatus::Ready, &[link(60)]);
                rig.store
                    .update(cx, |s, cx| s.select(ChatId("other".into()), cx));
                rig.store
                    .read_with(cx, |s, _| assert!(s.media_list(Links).is_none()));
            }

            #[gpui::test]
            fn paging_keeps_rows_and_retries_the_same_cursor_once(cx: &mut TestAppContext) {
                let rig = Rig::new(cx);
                rig.apply(cx, ClientEvent::Connection(ConnectionState::Online));
                let more = |cx: &mut TestAppContext| {
                    rig.store
                        .update(cx, |s, cx| s.load_more_media(&room(), Links, cx));
                };
                more(cx);
                assert!(rig.commands().is_empty());
                rig.open(cx, Links);
                more(cx);
                rig.apply(cx, loaded(rig.request(Links, None), 90, true));
                more(cx);
                more(cx);
                let page = rig.request(Links, Some(89));
                rig.links(cx, MediaStatus::Loading, &[link(90)]);
                rig.apply(cx, failed(page, MediaFailure::Failed));
                more(cx);
                rig.links(cx, MediaStatus::Failed(MediaFailure::Failed), &[link(90)]);
                assert!(rig.commands().is_empty());
                for _ in 0..2 {
                    rig.store
                        .update(cx, |s, cx| s.retry_media(&room(), Links, cx));
                }
                let retry = rig.request(Links, Some(89));
                rig.apply(cx, failed(page, MediaFailure::Failed));
                rig.links(cx, MediaStatus::Loading, &[link(90)]);
                rig.apply(cx, loaded(retry, 70, false));
                more(cx);
                rig.links(cx, MediaStatus::Ready, &[link(90), link(70)]);
                assert!(rig.commands().is_empty());
            }

            #[gpui::test]
            fn links_first_page_failure_needs_a_manual_retry(cx: &mut TestAppContext) {
                let rig = Rig::new(cx);
                rig.apply(cx, ClientEvent::Connection(ConnectionState::Online));
                rig.open(cx, Links);
                rig.apply(cx, failed(rig.request(Links, None), MediaFailure::Failed));
                for _ in 0..3 {
                    rig.open(cx, Links);
                    rig.store
                        .update(cx, |s, cx| s.load_more_media(&room(), Links, cx));
                    rig.apply(cx, ClientEvent::Connection(ConnectionState::Offline));
                    rig.apply(cx, ClientEvent::Connection(ConnectionState::Online));
                    rig.links(cx, MediaStatus::Failed(MediaFailure::Failed), &[]);
                }
                assert!(rig.commands().is_empty());
                for _ in 0..2 {
                    rig.store
                        .update(cx, |s, cx| s.retry_media(&room(), Links, cx));
                }
                rig.apply(cx, loaded(rig.request(Links, None), 80, false));
                rig.links(cx, MediaStatus::Ready, &[link(80)]);
            }

            #[gpui::test]
            fn reconnect_resumes_only_offline_pages_once(cx: &mut TestAppContext) {
                let rig = Rig::new(cx);
                rig.apply(cx, ClientEvent::Connection(ConnectionState::Online));
                rig.open(cx, Links);
                rig.apply(cx, loaded(rig.request(Links, None), 40, true));
                rig.apply(cx, ClientEvent::Connection(ConnectionState::Offline));
                rig.open(cx, Files);
                rig.store.read_with(cx, |s, _| {
                    assert_eq!(
                        s.media_list(Files).unwrap().status,
                        MediaStatus::Failed(MediaFailure::Offline)
                    );
                });
                assert!(rig.commands().is_empty());
                rig.apply(cx, ClientEvent::Connection(ConnectionState::Online));
                rig.apply(cx, ClientEvent::Connection(ConnectionState::Online));
                rig.request(Files, None);
                rig.links(cx, MediaStatus::Ready, &[link(40)]);
                rig.store
                    .update(cx, |s, cx| s.load_more_media(&room(), Links, cx));
                let page = rig.request(Links, Some(39));
                rig.apply(cx, ClientEvent::Connection(ConnectionState::Offline));
                rig.apply(cx, failed(page, MediaFailure::Offline));
                rig.links(cx, MediaStatus::Failed(MediaFailure::Offline), &[link(40)]);
                assert!(rig.commands().is_empty());
                rig.apply(cx, ClientEvent::Connection(ConnectionState::Online));
                rig.request(Links, Some(39));
                rig.links(cx, MediaStatus::Loading, &[link(40)]);
            }
        }

        #[gpui::test]
        fn in_chat_search_drops_on_chat_and_account_changes(cx: &mut TestAppContext) {
            let rig = Rig::new(cx);
            rig.apply(cx, ClientEvent::Connection(ConnectionState::Online));
            rig.in_chat(cx, "ab", false);
            rig.store
                .update(cx, |s, cx| s.select(ChatId("other".into()), cx));
            assert_eq!(rig.scoped(cx), None);
            for event in [ClientEvent::AccountSwitched, ClientEvent::SignedOut] {
                rig.in_chat(cx, "ab", false);
                let id = rig.scoped(cx).unwrap().id;
                rig.apply(cx, event);
                assert_eq!(rig.scoped(cx), None);
                rig.in_chat(cx, "ab", false);
                rig.apply(cx, scoped_results(id.0, "room", "late", false));
                assert!(rig.scoped(cx).unwrap().hits.is_empty());
            }
        }
    }

    mod members {
        use super::*;
        use bt_chat_core::model::{Member, MemberRole};
        use gpui::{AppContext, Entity, Subscription, TestAppContext};
        use std::cell::RefCell;
        use std::rc::Rc;

        struct Rig {
            store: Entity<ChatStore>,
            commands: Receiver<Command>,
            events: Rc<RefCell<Vec<StoreEvent>>>,
            _client: Sender<ClientEvent>,
            _subscription: Subscription,
        }

        impl Rig {
            fn new(cx: &mut TestAppContext) -> Self {
                let (client, event_rx) = async_channel::unbounded();
                let (command_tx, commands) = async_channel::unbounded();
                let store = cx.new(|cx| ChatStore::new(event_rx, command_tx, cx));
                let events = Rc::new(RefCell::new(Vec::new()));
                let log = events.clone();
                let subscription = cx.update(|cx| {
                    cx.subscribe(&store, move |_, event: &StoreEvent, _| {
                        log.borrow_mut().push(event.clone())
                    })
                });
                Self {
                    store,
                    commands,
                    events,
                    _client: client,
                    _subscription: subscription,
                }
            }

            fn load(&self, cx: &mut TestAppContext, chat: &ChatId) {
                self.store
                    .update(cx, |s, cx| s.load_members(chat.clone(), cx));
            }

            fn load_profile(&self, cx: &mut TestAppContext) {
                self.store.update(cx, |s, cx| s.load_profile(cx));
            }

            fn apply(&self, cx: &mut TestAppContext, event: ClientEvent) {
                self.store.update(cx, |s, cx| s.apply(event, cx));
            }

            fn state(&self, cx: &mut TestAppContext, chat: &ChatId) -> Option<MembersState> {
                self.store
                    .read_with(cx, |s, _| s.members_state(chat).cloned())
            }

            fn profile(&self, cx: &mut TestAppContext) -> Option<ProfileState> {
                self.store.read_with(cx, |s, _| s.profile_state().cloned())
            }

            fn commands(&self) -> Vec<Command> {
                std::iter::from_fn(|| self.commands.try_recv().ok()).collect()
            }

            fn take_events(&self) -> Vec<StoreEvent> {
                std::mem::take(&mut *self.events.borrow_mut())
            }
        }

        fn chat(tag: &str) -> ChatId {
            ChatId(tag.into())
        }

        fn avatar(id: &str) -> Option<MediaRef> {
            Some(MediaRef {
                id: id.into(),
                kind: MediaKind::Avatar,
            })
        }

        fn listed(tag: &str) -> ChatMembers {
            ChatMembers {
                chat: chat(tag),
                users: vec![
                    Member {
                        user: UserId("u1".into()),
                        name: Some("Анна".into()),
                        avatar: avatar("av1"),
                        role: MemberRole::Admin,
                        me: false,
                    },
                    Member {
                        user: UserId("u2".into()),
                        name: Some("Борис".into()),
                        avatar: None,
                        role: MemberRole::Member,
                        me: true,
                    },
                ],
                partial: false,
            }
        }

        fn failed(chat_tag: &str, reason: &str, offline: bool) -> ClientEvent {
            ClientEvent::MembersFailed {
                chat: chat(chat_tag),
                reason: reason.into(),
                offline,
            }
        }

        #[gpui::test]
        fn loading_becomes_ready_and_asks_for_the_avatars_once(cx: &mut TestAppContext) {
            let rig = Rig::new(cx);
            assert_eq!(rig.state(cx, &chat("a")), None);

            rig.load(cx, &chat("a"));
            assert_eq!(rig.state(cx, &chat("a")), Some(MembersState::Loading));
            assert_eq!(rig.commands(), [Command::LoadMembers(chat("a"))]);
            assert_eq!(rig.take_events(), [StoreEvent::Members(chat("a"))]);

            rig.apply(cx, ClientEvent::Members(listed("a")));
            assert_eq!(
                rig.state(cx, &chat("a")),
                Some(MembersState::Ready(listed("a")))
            );
            assert_eq!(rig.take_events(), [StoreEvent::Members(chat("a"))]);
            assert_eq!(
                rig.commands(),
                [Command::FetchMedia(avatar("av1").unwrap())]
            );
        }

        #[gpui::test]
        fn loading_becomes_failed_with_the_reason_and_the_offline_flag(cx: &mut TestAppContext) {
            let rig = Rig::new(cx);
            rig.load(cx, &chat("a"));
            rig.take_events();

            rig.apply(cx, failed("a", "нет прав", false));
            assert_eq!(
                rig.state(cx, &chat("a")),
                Some(MembersState::Failed {
                    reason: "нет прав".into(),
                    offline: false
                })
            );
            assert_eq!(rig.take_events(), [StoreEvent::Members(chat("a"))]);

            rig.load(cx, &chat("a"));
            rig.apply(cx, failed("a", "Нет соединения", true));
            assert_eq!(
                rig.state(cx, &chat("a")),
                Some(MembersState::Failed {
                    reason: "Нет соединения".into(),
                    offline: true
                })
            );
        }

        #[gpui::test]
        fn a_retry_after_a_failure_or_a_list_goes_back_to_loading_and_asks_again(
            cx: &mut TestAppContext,
        ) {
            let rig = Rig::new(cx);
            rig.load(cx, &chat("a"));
            rig.apply(cx, failed("a", "x", false));
            rig.commands();
            rig.take_events();

            rig.load(cx, &chat("a"));
            assert_eq!(rig.state(cx, &chat("a")), Some(MembersState::Loading));
            assert_eq!(rig.commands(), [Command::LoadMembers(chat("a"))]);
            assert_eq!(rig.take_events(), [StoreEvent::Members(chat("a"))]);

            rig.apply(cx, ClientEvent::Members(listed("a")));
            rig.load(cx, &chat("a"));
            assert_eq!(
                rig.state(cx, &chat("a")),
                Some(MembersState::Loading),
                "a list is never shown as current again"
            );
            assert_eq!(
                rig.commands()
                    .iter()
                    .filter(|c| **c == Command::LoadMembers(chat("a")))
                    .count(),
                1
            );
        }

        #[gpui::test]
        fn a_load_that_is_running_is_not_sent_twice(cx: &mut TestAppContext) {
            let rig = Rig::new(cx);
            rig.load(cx, &chat("a"));
            rig.take_events();
            rig.commands();

            rig.load(cx, &chat("a"));
            assert!(rig.commands().is_empty());
            assert!(rig.take_events().is_empty());
        }

        #[gpui::test]
        fn an_answer_for_a_chat_that_is_not_loading_is_ignored(cx: &mut TestAppContext) {
            let rig = Rig::new(cx);
            rig.apply(cx, ClientEvent::Members(listed("a")));
            rig.apply(cx, failed("a", "x", false));
            assert_eq!(rig.state(cx, &chat("a")), None);
            assert!(rig.take_events().is_empty());

            rig.load(cx, &chat("b"));
            rig.apply(cx, ClientEvent::Members(listed("a")));
            assert_eq!(
                rig.state(cx, &chat("a")),
                None,
                "the answer for another chat changes nothing"
            );
            assert_eq!(rig.state(cx, &chat("b")), Some(MembersState::Loading));

            rig.apply(cx, ClientEvent::Members(listed("b")));
            rig.apply(cx, failed("b", "late", false));
            assert_eq!(
                rig.state(cx, &chat("b")),
                Some(MembersState::Ready(listed("b"))),
                "a late duplicate does not overwrite"
            );
        }

        #[gpui::test]
        fn the_profile_goes_loading_to_ready_and_asks_for_its_avatar(cx: &mut TestAppContext) {
            let rig = Rig::new(cx);
            assert_eq!(rig.profile(cx), None);
            rig.load_profile(cx);
            assert_eq!(rig.profile(cx), Some(ProfileState::Loading));
            assert_eq!(rig.commands(), [Command::LoadProfile]);
            assert_eq!(rig.take_events(), [StoreEvent::Profile]);

            let own = Profile {
                user: UserId("me".into()),
                name: Some("Ян".into()),
                avatar: avatar("me-av"),
                status_text: None,
            };
            rig.apply(cx, ClientEvent::Profile(own.clone()));
            assert_eq!(rig.profile(cx), Some(ProfileState::Ready(own)));
            assert_eq!(rig.take_events(), [StoreEvent::Profile]);
            assert_eq!(
                rig.commands(),
                [Command::FetchMedia(avatar("me-av").unwrap())]
            );
        }

        #[gpui::test]
        fn the_profile_goes_loading_to_failed_and_a_retry_asks_again(cx: &mut TestAppContext) {
            let rig = Rig::new(cx);
            rig.load_profile(cx);
            rig.apply(
                cx,
                ClientEvent::ProfileFailed {
                    reason: "Нет соединения".into(),
                    offline: true,
                },
            );
            assert_eq!(
                rig.profile(cx),
                Some(ProfileState::Failed {
                    reason: "Нет соединения".into(),
                    offline: true
                })
            );
            rig.commands();

            rig.load_profile(cx);
            assert_eq!(
                rig.profile(cx),
                Some(ProfileState::Loading),
                "no data of the failed request stays"
            );
            assert_eq!(rig.commands(), [Command::LoadProfile]);
            rig.load_profile(cx);
            assert!(
                rig.commands().is_empty(),
                "a running load is not sent twice"
            );

            rig.apply(
                cx,
                ClientEvent::ProfileFailed {
                    reason: "x".into(),
                    offline: false,
                },
            );
            rig.apply(
                cx,
                ClientEvent::ProfileFailed {
                    reason: "y".into(),
                    offline: false,
                },
            );
            assert_eq!(
                rig.profile(cx),
                Some(ProfileState::Failed {
                    reason: "x".into(),
                    offline: false
                })
            );
        }

        #[gpui::test]
        fn signing_out_forgets_members_and_profile(cx: &mut TestAppContext) {
            let rig = Rig::new(cx);
            rig.load(cx, &chat("a"));
            rig.apply(cx, ClientEvent::Members(listed("a")));
            rig.load_profile(cx);
            rig.apply(cx, ClientEvent::SignedOut);
            assert_eq!(rig.state(cx, &chat("a")), None);
            assert_eq!(rig.profile(cx), None);
        }
    }

    mod reactors {
        use super::*;
        use bt_chat_core::reactions::ReactionCount;
        use gpui::{AppContext, Entity, Subscription, TestAppContext};
        use std::cell::RefCell;
        use std::rc::Rc;

        const TS: MessageTs = 500;

        struct Rig {
            store: Entity<ChatStore>,
            commands: Receiver<Command>,
            events: Rc<RefCell<Vec<StoreEvent>>>,
            _client: Sender<ClientEvent>,
            _subscription: Subscription,
        }

        impl Rig {
            fn new(cx: &mut TestAppContext) -> Self {
                let (client, event_rx) = async_channel::unbounded();
                let (command_tx, commands) = async_channel::unbounded();
                let store = cx.new(|cx| ChatStore::new(event_rx, command_tx, cx));
                let events = Rc::new(RefCell::new(Vec::new()));
                let log = events.clone();
                let subscription = cx.update(|cx| {
                    cx.subscribe(&store, move |_, event: &StoreEvent, _| {
                        log.borrow_mut().push(event.clone())
                    })
                });
                Self {
                    store,
                    commands,
                    events,
                    _client: client,
                    _subscription: subscription,
                }
            }

            /// A rig that has opened the list of message `TS` of chat `c`, with the open's
            /// command and event already taken.
            fn opened(cx: &mut TestAppContext) -> Self {
                let rig = Self::new(cx);
                rig.open(cx);
                rig.commands();
                rig.take_events();
                rig
            }

            fn apply(&self, cx: &mut TestAppContext, event: ClientEvent) {
                self.store.update(cx, |s, cx| s.apply(event, cx));
            }

            fn open(&self, cx: &mut TestAppContext) {
                self.store
                    .update(cx, |s, cx| s.open_reactors(chat(), TS, cx));
            }

            fn close(&self, cx: &mut TestAppContext) {
                self.store.update(cx, |s, cx| s.close_reactors(cx));
            }

            fn retry(&self, cx: &mut TestAppContext) {
                self.store.update(cx, |s, cx| s.retry_reactors(cx));
            }

            fn more(&self, cx: &mut TestAppContext) {
                self.store.update(cx, |s, cx| s.load_more_reactors(cx));
            }

            fn request(&self, cx: &mut TestAppContext, kind: RequestKind) {
                self.store.update(cx, |s, cx| s.request_reactors(kind, cx));
            }

            fn view(&self, cx: &mut TestAppContext) -> Option<ReactorsView> {
                self.store.read_with(cx, |s, _| s.reactors().cloned())
            }

            fn commands(&self) -> Vec<Command> {
                std::iter::from_fn(|| self.commands.try_recv().ok()).collect()
            }

            fn take_events(&self) -> Vec<StoreEvent> {
                std::mem::take(&mut *self.events.borrow_mut())
            }
        }

        fn chat() -> ChatId {
            ChatId("c".into())
        }

        fn reactor(guid: &str) -> Reactor {
            Reactor {
                user: UserId(guid.into()),
                name: Some(format!("name {guid}")),
                avatar: None,
                code: ReactionCode(1),
                at: Some(1),
                me: false,
            }
        }

        /// `n` guids `{prefix}0 ..`.
        fn guids(prefix: &str, n: usize) -> Vec<String> {
            (0..n).map(|i| format!("{prefix}{i}")).collect()
        }

        fn page_for(
            chat: ChatId,
            request: u64,
            who: &[String],
            raw: usize,
            oldest: Option<i64>,
        ) -> ReactorsPage {
            ReactorsPage {
                chat,
                timestamp: TS,
                request,
                reactors: who.iter().map(|g| reactor(g)).collect(),
                skipped: 0,
                raw,
                oldest,
            }
        }

        fn page(request: u64, who: &[String], raw: usize, oldest: Option<i64>) -> ClientEvent {
            ClientEvent::Reactors(page_for(chat(), request, who, raw, oldest))
        }

        /// A full first page (`REACTORS_PAGE` entries `a0 ..`) whose oldest entry is at 200.
        fn full(request: u64) -> ClientEvent {
            page(
                request,
                &guids("a", REACTORS_PAGE),
                REACTORS_PAGE,
                Some(200),
            )
        }

        fn failure(request: u64, reason: &str, offline: bool) -> ClientEvent {
            ClientEvent::ReactorsFailed {
                chat: chat(),
                timestamp: TS,
                request,
                reason: reason.into(),
                offline,
            }
        }

        fn load(before: Option<i64>, request: u64) -> Command {
            Command::LoadReactors {
                chat: chat(),
                timestamp: TS,
                before,
                request,
            }
        }

        fn rows(view: &ReactorsView) -> Vec<String> {
            match &view.state {
                ReactorsState::Ready { rows, .. } => {
                    rows.iter().map(|r| r.user.0.clone()).collect()
                }
                other => panic!("not ready: {other:?}"),
            }
        }

        /// `(exhausted, loading_more, more_failed)` of a ready list.
        fn flags(view: &ReactorsView) -> (bool, bool, Option<String>) {
            match &view.state {
                ReactorsState::Ready {
                    exhausted,
                    loading_more,
                    more_failed,
                    ..
                } => (*exhausted, *loading_more, more_failed.clone()),
                other => panic!("not ready: {other:?}"),
            }
        }

        fn with_reactions(cx: &mut TestAppContext, rig: &Rig, count: u32, version: i64) {
            let mut message = msg(TS, "a");
            message.reactions = Reactions {
                counts: vec![ReactionCount {
                    code: ReactionCode(1),
                    count,
                }],
                mine: None,
                version: Some(version),
            };
            rig.apply(
                cx,
                ClientEvent::History(HistoryChunk {
                    chat: chat(),
                    messages: vec![message],
                    reached_start: true,
                    replaces: None,
                    payloads: vec![],
                }),
            );
            rig.take_events();
        }

        #[gpui::test]
        fn opening_sends_the_first_command_with_a_fresh_token_and_is_loading(
            cx: &mut TestAppContext,
        ) {
            let rig = Rig::new(cx);
            assert_eq!(rig.view(cx), None);

            rig.open(cx);
            let view = rig.view(cx).unwrap();
            assert_eq!(
                (view.chat, view.timestamp, view.generation, view.kind),
                (chat(), TS, 1, RequestKind::First)
            );
            assert_eq!(view.state, ReactorsState::Loading);
            assert_eq!(view.base_version, None, "no timeline, no version");
            assert_eq!(rig.commands(), [load(None, 1)]);
            assert_eq!(rig.take_events(), [StoreEvent::Reactors]);
        }

        #[gpui::test]
        fn the_base_version_is_the_messages_current_one(cx: &mut TestAppContext) {
            let rig = Rig::new(cx);
            with_reactions(cx, &rig, 2, 4);
            rig.open(cx);
            assert_eq!(rig.view(cx).unwrap().base_version, Some(4));
        }

        #[gpui::test]
        fn a_page_becomes_ready_and_asks_for_the_avatars(cx: &mut TestAppContext) {
            let rig = Rig::opened(cx);
            let mut with_avatar = page_for(chat(), 1, &guids("a", 2), 2, Some(100));
            with_avatar.reactors[0].avatar = Some(MediaRef {
                id: "av".into(),
                kind: MediaKind::Avatar,
            });
            with_avatar.skipped = 1;
            rig.apply(cx, ClientEvent::Reactors(with_avatar));

            let view = rig.view(cx).unwrap();
            assert_eq!(rows(&view), ["a0", "a1"]);
            assert!(matches!(
                view.state,
                ReactorsState::Ready {
                    skipped: 1,
                    oldest: Some(100),
                    ..
                }
            ));
            assert_eq!(flags(&view), (true, false, None));
            assert_eq!(rig.take_events(), [StoreEvent::Reactors]);
            assert_eq!(
                rig.commands(),
                [Command::FetchMedia(MediaRef {
                    id: "av".into(),
                    kind: MediaKind::Avatar
                })]
            );
        }

        #[gpui::test]
        fn a_second_page_appends_in_server_order_and_drops_a_repeated_guid(
            cx: &mut TestAppContext,
        ) {
            let rig = Rig::opened(cx);
            rig.apply(cx, full(1));
            assert_eq!(flags(&rig.view(cx).unwrap()), (false, false, None));
            rig.take_events();

            rig.more(cx);
            let view = rig.view(cx).unwrap();
            assert_eq!((view.generation, view.kind), (2, RequestKind::More));
            assert_eq!(flags(&view), (false, true, None));
            assert_eq!(rig.commands(), [load(Some(200), 2)]);
            assert_eq!(rig.take_events(), [StoreEvent::Reactors]);

            let last = format!("a{}", REACTORS_PAGE - 1);
            rig.apply(cx, page(2, &[last, "x".into(), "y".into()], 3, Some(150)));
            let view = rig.view(cx).unwrap();
            let mut expected = guids("a", REACTORS_PAGE);
            expected.extend(["x".to_string(), "y".to_string()]);
            assert_eq!(
                rows(&view),
                expected,
                "the repeated boundary entry is dropped"
            );
            assert_eq!(flags(&view), (true, false, None), "a short page is the end");
            assert!(matches!(
                view.state,
                ReactorsState::Ready {
                    oldest: Some(150),
                    ..
                }
            ));
            assert_eq!(rig.take_events(), [StoreEvent::Reactors]);
        }

        #[gpui::test]
        fn a_failure_is_failed_with_its_offline_flag(cx: &mut TestAppContext) {
            let rig = Rig::opened(cx);
            rig.apply(cx, failure(1, "нет прав", false));
            assert_eq!(
                rig.view(cx).unwrap().state,
                ReactorsState::Failed {
                    reason: "нет прав".into(),
                    offline: false
                }
            );
            assert_eq!(rig.take_events(), [StoreEvent::Reactors]);

            rig.retry(cx);
            rig.apply(cx, failure(2, "Нет соединения", true));
            assert_eq!(
                rig.view(cx).unwrap().state,
                ReactorsState::Failed {
                    reason: "Нет соединения".into(),
                    offline: true
                }
            );
        }

        #[gpui::test]
        fn an_answer_for_a_closed_or_different_list_is_ignored(cx: &mut TestAppContext) {
            let rig = Rig::new(cx);
            rig.apply(cx, page(1, &guids("a", 1), 1, Some(1)));
            rig.apply(cx, failure(1, "x", false));
            assert_eq!(rig.view(cx), None);
            assert!(rig.take_events().is_empty());

            rig.open(cx);
            rig.take_events();
            let other_chat = page_for(ChatId("d".into()), 1, &guids("a", 1), 1, Some(1));
            let mut other_message = page_for(chat(), 1, &guids("a", 1), 1, Some(1));
            other_message.timestamp = TS + 1;
            rig.apply(cx, ClientEvent::Reactors(other_chat));
            rig.apply(cx, ClientEvent::Reactors(other_message));
            rig.apply(
                cx,
                ClientEvent::ReactorsFailed {
                    chat: chat(),
                    timestamp: TS + 1,
                    request: 1,
                    reason: "x".into(),
                    offline: false,
                },
            );
            rig.apply(cx, page(9, &guids("a", 1), 1, Some(1)));
            assert_eq!(rig.view(cx).unwrap().state, ReactorsState::Loading);
            assert!(rig.take_events().is_empty());
        }

        #[gpui::test]
        fn closing_drops_the_state_and_a_late_answer(cx: &mut TestAppContext) {
            let rig = Rig::opened(cx);
            rig.close(cx);
            assert_eq!(rig.view(cx), None);
            assert_eq!(rig.take_events(), [StoreEvent::Reactors]);

            rig.apply(cx, page(1, &guids("a", 1), 1, Some(1)));
            assert_eq!(rig.view(cx), None);
            assert!(rig.take_events().is_empty());

            rig.close(cx);
            assert!(
                rig.take_events().is_empty(),
                "nothing open, nothing announced"
            );
            assert!(rig.commands().is_empty(), "closing sends nothing");
        }

        #[gpui::test]
        fn reopening_the_same_message_drops_the_first_openings_answers(cx: &mut TestAppContext) {
            for failing in [false, true] {
                let rig = Rig::opened(cx);
                rig.close(cx);
                rig.open(cx);
                assert_eq!(rig.commands(), [load(None, 2)]);
                rig.take_events();

                if failing {
                    rig.apply(cx, failure(1, "старый", false));
                } else {
                    rig.apply(cx, page(1, &guids("old", 3), 3, Some(1)));
                }
                assert_eq!(rig.view(cx).unwrap().state, ReactorsState::Loading);
                assert!(rig.take_events().is_empty());

                rig.apply(cx, page(2, &guids("new", 2), 2, Some(2)));
                assert_eq!(rows(&rig.view(cx).unwrap()), ["new0", "new1"]);
            }
        }

        #[gpui::test]
        fn a_refresh_supersedes_a_page_in_flight_and_the_late_page_changes_nothing(
            cx: &mut TestAppContext,
        ) {
            let rig = Rig::opened(cx);
            rig.apply(cx, full(1));
            rig.more(cx);
            rig.commands();
            rig.take_events();

            rig.request(cx, RequestKind::First);
            assert_eq!(rig.commands(), [load(None, 3)]);
            let view = rig.view(cx).unwrap();
            assert_eq!((view.generation, view.kind), (3, RequestKind::First));
            assert_eq!(
                rows(&view),
                guids("a", REACTORS_PAGE),
                "rows stay until the answer"
            );
            rig.take_events();

            let late_page = page(2, &guids("late", 3), 3, Some(100));
            rig.apply(cx, late_page.clone());
            rig.apply(cx, failure(2, "x", false));
            assert_eq!(rows(&rig.view(cx).unwrap()), guids("a", REACTORS_PAGE));
            assert!(rig.take_events().is_empty());

            rig.apply(cx, page(3, &guids("n", 2), 2, Some(900)));
            let view = rig.view(cx).unwrap();
            assert_eq!(rows(&view), ["n0", "n1"], "the answer replaces the rows");
            assert_eq!(flags(&view), (true, false, None), "exhausted is recomputed");

            rig.apply(cx, late_page);
            rig.apply(cx, failure(2, "x", false));
            assert_eq!(
                rows(&rig.view(cx).unwrap()),
                ["n0", "n1"],
                "also after the refresh's answer"
            );
        }

        #[gpui::test]
        fn a_failed_refresh_is_failed_and_not_the_old_list(cx: &mut TestAppContext) {
            let rig = Rig::opened(cx);
            rig.apply(cx, full(1));
            rig.request(cx, RequestKind::First);
            rig.apply(cx, failure(2, "x", true));
            assert_eq!(
                rig.view(cx).unwrap().state,
                ReactorsState::Failed {
                    reason: "x".into(),
                    offline: true
                }
            );
        }

        #[gpui::test]
        fn a_retry_takes_a_fresh_token_and_the_failed_requests_answer_is_dropped(
            cx: &mut TestAppContext,
        ) {
            let rig = Rig::opened(cx);
            rig.apply(cx, failure(1, "x", false));
            rig.take_events();

            rig.retry(cx);
            assert_eq!(rig.view(cx).unwrap().state, ReactorsState::Loading);
            assert_eq!(rig.commands(), [load(None, 2)]);
            assert_eq!(rig.take_events(), [StoreEvent::Reactors]);

            rig.apply(cx, page(1, &guids("old", 1), 1, Some(1)));
            rig.apply(cx, failure(1, "again", false));
            assert_eq!(rig.view(cx).unwrap().state, ReactorsState::Loading);
            assert!(rig.take_events().is_empty());

            rig.retry(cx);
            assert!(
                rig.commands().is_empty(),
                "a loading list has its request out"
            );
        }

        #[gpui::test]
        fn a_retry_of_a_shown_list_asks_for_the_first_page_and_keeps_the_rows(
            cx: &mut TestAppContext,
        ) {
            let rig = Rig::opened(cx);
            rig.apply(cx, full(1));
            rig.retry(cx);
            assert_eq!(rig.commands(), [load(None, 2)]);
            assert_eq!(rows(&rig.view(cx).unwrap()), guids("a", REACTORS_PAGE));
        }

        #[gpui::test]
        fn the_token_counter_does_not_restart_on_close(cx: &mut TestAppContext) {
            let rig = Rig::new(cx);
            rig.open(cx);
            rig.close(cx);
            rig.open(cx);
            rig.apply(cx, ClientEvent::SignedOut);
            rig.open(cx);
            assert_eq!(
                rig.commands(),
                [load(None, 1), load(None, 2), load(None, 3)]
            );
        }

        #[test]
        fn the_end_of_the_list_follows_the_page_and_the_cursor() {
            let l = REACTORS_PAGE;
            assert!(page_exhausted(None, l - 1, Some(10), l), "a short page");
            assert!(page_exhausted(None, 0, None, l), "an empty page");
            assert!(
                page_exhausted(None, l, None, l),
                "no timestamp to continue from"
            );
            assert!(
                !page_exhausted(None, l, Some(10), l),
                "a full page that progresses"
            );
            assert!(
                !page_exhausted(Some(100), l, Some(99), l),
                "the cursor moved"
            );
            assert!(
                page_exhausted(Some(100), l, Some(100), l),
                "a repeated boundary"
            );
            assert!(
                page_exhausted(Some(100), l, Some(120), l),
                "a page newer than the cursor"
            );
        }

        #[gpui::test]
        fn a_page_that_does_not_pass_the_cursor_ends_the_list(cx: &mut TestAppContext) {
            let rig = Rig::opened(cx);
            rig.apply(cx, full(1));
            rig.more(cx);
            rig.apply(
                cx,
                page(2, &guids("a", REACTORS_PAGE), REACTORS_PAGE, Some(200)),
            );
            let view = rig.view(cx).unwrap();
            assert_eq!(flags(&view), (true, false, None));
            assert_eq!(
                rows(&view).len(),
                REACTORS_PAGE,
                "all repeated, nothing appended"
            );

            rig.commands();
            rig.more(cx);
            assert!(rig.commands().is_empty(), "no further page is asked");
        }

        #[gpui::test]
        fn known_counts_neither_stop_nor_extend_paging(cx: &mut TestAppContext) {
            // A count below the loaded rows does not stop paging.
            let rig = Rig::new(cx);
            with_reactions(cx, &rig, 1, 1);
            rig.open(cx);
            rig.apply(cx, full(1));
            assert_eq!(flags(&rig.view(cx).unwrap()), (false, false, None));
            rig.commands();
            rig.more(cx);
            assert_eq!(rig.commands(), [load(Some(200), 2)]);

            // A count above all the rows does not keep it going after the end.
            let rig = Rig::new(cx);
            with_reactions(cx, &rig, 100, 1);
            rig.open(cx);
            rig.apply(cx, page(1, &guids("a", 3), 3, Some(10)));
            assert_eq!(flags(&rig.view(cx).unwrap()), (true, false, None));
            rig.commands();
            rig.more(cx);
            assert!(rig.commands().is_empty());
        }

        #[gpui::test]
        fn a_failed_next_page_keeps_the_rows_and_a_retry_asks_for_it_again(
            cx: &mut TestAppContext,
        ) {
            let rig = Rig::opened(cx);
            rig.apply(cx, ClientEvent::Connection(ConnectionState::Online));
            rig.apply(cx, full(1));
            rig.more(cx);
            rig.commands();
            rig.take_events();

            rig.apply(cx, failure(2, "сбой", false));
            let view = rig.view(cx).unwrap();
            assert_eq!(rows(&view), guids("a", REACTORS_PAGE));
            assert_eq!(flags(&view), (false, false, Some("сбой".into())));
            assert_eq!(rig.take_events(), [StoreEvent::Reactors]);

            rig.retry(cx);
            let view = rig.view(cx).unwrap();
            assert_eq!((view.generation, view.kind), (3, RequestKind::More));
            assert_eq!(flags(&view), (false, true, None));
            assert_eq!(rig.commands(), [load(Some(200), 3)]);

            rig.apply(cx, failure(2, "старый", false));
            assert_eq!(flags(&rig.view(cx).unwrap()), (false, true, None));

            rig.apply(cx, page(3, &guids("b", 2), 2, Some(100)));
            assert_eq!(rows(&rig.view(cx).unwrap()).len(), REACTORS_PAGE + 2);
        }

        #[gpui::test]
        fn an_offline_retry_of_a_list_with_a_failed_page_asks_for_the_first_page(
            cx: &mut TestAppContext,
        ) {
            for state in [ConnectionState::Offline, ConnectionState::Connecting] {
                let rig = Rig::opened(cx);
                rig.apply(cx, full(1));
                rig.more(cx);
                rig.apply(cx, failure(2, "сбой", false));
                rig.apply(cx, ClientEvent::Connection(state));
                rig.commands();
                rig.take_events();

                rig.retry(cx);
                let view = rig.view(cx).unwrap();
                assert_eq!((view.generation, view.kind), (3, RequestKind::First));
                assert_eq!(rig.commands(), [load(None, 3)]);
                assert_eq!(
                    rows(&view),
                    guids("a", REACTORS_PAGE),
                    "rows stay until the answer"
                );

                rig.apply(cx, page(3, &guids("n", 2), 2, Some(900)));
                let view = rig.view(cx).unwrap();
                assert_eq!(rows(&view), ["n0", "n1"]);
                assert_eq!(flags(&view), (true, false, None));
            }
        }

        #[gpui::test]
        fn only_one_next_page_is_out_at_a_time(cx: &mut TestAppContext) {
            let rig = Rig::opened(cx);
            rig.apply(cx, full(1));
            rig.more(cx);
            rig.commands();
            rig.more(cx);
            assert!(rig.commands().is_empty());
            assert_eq!(rig.view(cx).unwrap().generation, 2);
        }

        #[gpui::test]
        fn choosing_more_asks_for_the_page_after_the_oldest_and_appends_it(
            cx: &mut TestAppContext,
        ) {
            let rig = Rig::opened(cx);
            rig.apply(cx, full(1));
            rig.take_events();

            rig.more(cx);
            assert_eq!(rig.commands(), [load(Some(200), 2)]);
            let view = rig.view(cx).unwrap();
            assert_eq!((view.generation, view.kind), (2, RequestKind::More));
            assert_eq!(flags(&view), (false, true, None), "loading the next page");
            assert_eq!(rig.take_events(), [StoreEvent::Reactors]);

            rig.apply(cx, page(2, &guids("b", 2), 2, Some(100)));
            let view = rig.view(cx).unwrap();
            let mut expected = guids("a", REACTORS_PAGE);
            expected.extend(guids("b", 2));
            assert_eq!(rows(&view), expected);
            assert_eq!(flags(&view), (true, false, None));

            // A full second page that progresses keeps the row, and the next choice asks again
            // from the new oldest entry with a fresh token.
            let rig = Rig::opened(cx);
            rig.apply(cx, full(1));
            rig.more(cx);
            rig.apply(
                cx,
                page(2, &guids("b", REACTORS_PAGE), REACTORS_PAGE, Some(100)),
            );
            assert_eq!(flags(&rig.view(cx).unwrap()), (false, false, None));
            rig.commands();
            rig.more(cx);
            assert_eq!(rig.commands(), [load(Some(100), 3)]);
        }

        #[gpui::test]
        fn choosing_more_sends_nothing_unless_a_next_page_can_be_asked(cx: &mut TestAppContext) {
            // No list open.
            let rig = Rig::new(cx);
            rig.more(cx);
            assert!(rig.commands().is_empty());
            assert!(rig.take_events().is_empty());

            // Loading, and failed.
            let rig = Rig::opened(cx);
            rig.more(cx);
            assert!(rig.commands().is_empty(), "the first page is still out");
            rig.apply(cx, failure(1, "x", false));
            rig.take_events();
            rig.more(cx);
            assert!(rig.commands().is_empty());
            assert!(rig.take_events().is_empty());
            assert_eq!(rig.view(cx).unwrap().generation, 1);

            // A short page is the end.
            let rig = Rig::opened(cx);
            rig.apply(cx, page(1, &guids("a", 3), 3, Some(10)));
            rig.take_events();
            rig.more(cx);
            assert!(rig.commands().is_empty());
            assert!(rig.take_events().is_empty());
        }

        #[gpui::test]
        fn a_failed_next_page_does_not_change_the_loaded_rows_or_the_end_of_the_list(
            cx: &mut TestAppContext,
        ) {
            let rig = Rig::opened(cx);
            rig.apply(cx, full(1));
            rig.more(cx);
            rig.apply(cx, failure(2, "сбой", true));
            let view = rig.view(cx).unwrap();
            assert_eq!(rows(&view), guids("a", REACTORS_PAGE));
            assert!(matches!(
                view.state,
                ReactorsState::Ready {
                    oldest: Some(200),
                    exhausted: false,
                    ..
                }
            ));
            assert_eq!(flags(&view), (false, false, Some("сбой".into())));
        }

        #[gpui::test]
        fn signing_out_closes_the_list(cx: &mut TestAppContext) {
            let rig = Rig::opened(cx);
            rig.apply(cx, full(1));
            rig.apply(cx, ClientEvent::SignedOut);
            assert_eq!(rig.view(cx), None);
        }

        /// A live change of the open message's reactions to `version`.
        fn changed_at(ts: MessageTs, version: i64) -> ClientEvent {
            ClientEvent::ReactionsChanged {
                chat: chat(),
                timestamp: ts,
                reactions: Reactions {
                    counts: vec![ReactionCount {
                        code: ReactionCode(1),
                        count: version as u32,
                    }],
                    mine: None,
                    version: Some(version),
                },
            }
        }

        fn changed(version: i64) -> ClientEvent {
            changed_at(TS, version)
        }

        fn deleted(ts: MessageTs) -> ClientEvent {
            ClientEvent::MessageDeleted {
                chat: chat(),
                timestamp: ts,
            }
        }

        /// Lets `millis` of the test clock pass and runs what became due.
        fn wait(cx: &mut TestAppContext, millis: u64) {
            cx.executor()
                .advance_clock(std::time::Duration::from_millis(millis));
            cx.run_until_parked();
        }

        /// A rig whose message `TS` is loaded at reaction version 1 and whose list is open
        /// (token 1); the open's command and events are taken.
        fn live(cx: &mut TestAppContext) -> Rig {
            let rig = Rig::new(cx);
            with_reactions(cx, &rig, 1, 1);
            rig.open(cx);
            rig.commands();
            rig.take_events();
            rig
        }

        #[test]
        fn only_the_latest_ticket_fires_and_only_once() {
            let mut schedule = RefreshSchedule::default();
            let first = schedule.schedule();
            let second = schedule.schedule();
            assert!(second > first);
            assert!(!schedule.fire(first), "superseded by the second");
            assert!(schedule.fire(second));
            assert!(!schedule.fire(second), "fired already");

            let third = schedule.schedule();
            schedule.cancel();
            assert!(!schedule.fire(third), "cancelled");
            assert!(!schedule.fire(0), "nothing was scheduled with this ticket");
        }

        #[gpui::test]
        fn a_burst_of_changes_gives_one_read_after_the_delay(cx: &mut TestAppContext) {
            let rig = live(cx);
            rig.apply(cx, full(1));
            rig.apply(cx, changed(2));
            wait(cx, 600);
            rig.apply(cx, changed(3));
            wait(cx, 600);
            assert!(
                rig.commands().is_empty(),
                "the delay restarted with the second change"
            );

            wait(cx, 400);
            assert_eq!(rig.commands(), [load(None, 2)]);
            let view = rig.view(cx).unwrap();
            assert_eq!(
                (view.generation, view.kind, view.base_version),
                (2, RequestKind::First, Some(3))
            );
            assert_eq!(
                rows(&view),
                guids("a", REACTORS_PAGE),
                "the rows stay until the answer"
            );

            wait(cx, 5000);
            assert!(rig.commands().is_empty(), "one read for the whole burst");
        }

        #[gpui::test]
        fn no_refresh_for_an_unchanged_version_another_message_or_a_gone_message(
            cx: &mut TestAppContext,
        ) {
            let rig = live(cx);
            rig.apply(cx, full(1));
            rig.apply(cx, changed(1));
            rig.apply(cx, changed_at(TS + 1, 2));
            wait(cx, 5000);
            assert!(rig.commands().is_empty());

            let rig = live(cx);
            rig.apply(cx, deleted(TS));
            rig.apply(cx, changed(2));
            wait(cx, 5000);
            assert!(rig.commands().is_empty(), "a gone message is terminal");
        }

        #[gpui::test]
        fn a_change_before_the_first_answer_is_refreshed(cx: &mut TestAppContext) {
            // That answer may predate the change.
            let rig = live(cx);
            rig.apply(cx, changed(2));
            wait(cx, 1000);
            assert_eq!(rig.commands(), [load(None, 2)]);
        }

        #[gpui::test]
        fn a_failure_during_the_delay_does_not_lose_the_refresh(cx: &mut TestAppContext) {
            for offline in [false, true] {
                let rig = live(cx);
                rig.apply(cx, changed(2));
                rig.apply(cx, failure(1, "x", offline));
                assert!(matches!(
                    rig.view(cx).unwrap().state,
                    ReactorsState::Failed { .. }
                ));
                assert!(rig.commands().is_empty());

                wait(cx, 1000);
                assert_eq!(rig.commands(), [load(None, 2)]);
                let view = rig.view(cx).unwrap();
                assert_eq!(view.state, ReactorsState::Loading);
                assert_eq!(view.base_version, Some(2));

                rig.apply(cx, page(2, &guids("n", 2), 2, Some(900)));
                assert_eq!(rows(&rig.view(cx).unwrap()), ["n0", "n1"]);
            }
        }

        #[gpui::test]
        fn a_change_while_the_list_is_failed_refreshes_it(cx: &mut TestAppContext) {
            let rig = live(cx);
            rig.apply(cx, failure(1, "x", false));
            rig.apply(cx, changed(2));
            wait(cx, 1000);
            assert_eq!(rig.commands(), [load(None, 2)]);
            assert_eq!(rig.view(cx).unwrap().state, ReactorsState::Loading);
        }

        #[gpui::test]
        fn a_failed_refresh_is_refreshed_again_by_a_later_change(cx: &mut TestAppContext) {
            let rig = live(cx);
            rig.apply(cx, full(1));
            rig.apply(cx, changed(2));
            wait(cx, 1000);
            rig.commands();
            rig.apply(cx, failure(2, "x", false));
            rig.apply(cx, changed(3));
            wait(cx, 1000);
            assert_eq!(rig.commands(), [load(None, 3)]);
        }

        #[gpui::test]
        fn signing_out_with_a_refresh_waiting_sends_nothing(cx: &mut TestAppContext) {
            let rig = live(cx);
            rig.apply(cx, full(1));
            rig.apply(cx, changed(2));
            rig.apply(cx, ClientEvent::SignedOut);
            assert_eq!(rig.view(cx), None);
            wait(cx, 5000);
            assert!(rig.commands().is_empty(), "the timer was cancelled");
        }

        #[gpui::test]
        fn closing_or_reopening_cancels_the_refresh(cx: &mut TestAppContext) {
            let rig = live(cx);
            rig.apply(cx, full(1));
            rig.apply(cx, changed(2));
            rig.close(cx);
            wait(cx, 5000);
            assert!(rig.commands().is_empty(), "closed before the delay ran out");

            rig.open(cx);
            assert_eq!(rig.commands(), [load(None, 2)]);
            rig.apply(cx, changed(3));
            rig.close(cx);
            rig.open(cx);
            assert_eq!(rig.commands(), [load(None, 3)]);
            wait(cx, 5000);
            assert!(
                rig.commands().is_empty(),
                "the timer of the closed list does nothing"
            );
        }

        #[gpui::test]
        fn a_refresh_records_the_version_it_read(cx: &mut TestAppContext) {
            let rig = live(cx);
            rig.apply(cx, full(1));
            rig.apply(cx, changed(2));
            wait(cx, 1000);
            assert_eq!(rig.commands(), [load(None, 2)]);
            assert_eq!(rig.view(cx).unwrap().base_version, Some(2));

            rig.apply(cx, changed(2));
            wait(cx, 5000);
            assert!(
                rig.commands().is_empty(),
                "the list was read at this version"
            );

            rig.apply(cx, changed(3));
            wait(cx, 1000);
            assert_eq!(rig.commands(), [load(None, 3)]);
        }

        #[gpui::test]
        fn a_refresh_supersedes_a_next_page_and_the_late_page_is_dropped(cx: &mut TestAppContext) {
            let rig = live(cx);
            rig.apply(cx, full(1));
            rig.more(cx);
            assert_eq!(rig.commands(), [load(Some(200), 2)]);
            rig.apply(cx, changed(2));
            wait(cx, 1000);
            assert_eq!(rig.commands(), [load(None, 3)]);
            let view = rig.view(cx).unwrap();
            assert_eq!((view.generation, view.kind), (3, RequestKind::First));
            assert_eq!(rows(&view), guids("a", REACTORS_PAGE));

            rig.take_events();
            let late = page(2, &guids("late", 3), 3, Some(100));
            rig.apply(cx, late.clone());
            rig.apply(cx, failure(2, "x", false));
            assert_eq!(rows(&rig.view(cx).unwrap()), guids("a", REACTORS_PAGE));
            assert!(rig.take_events().is_empty());

            rig.more(cx);
            assert!(
                rig.commands().is_empty(),
                "no next page is asked from the old rows while the refresh is out"
            );

            rig.apply(cx, page(3, &guids("n", 2), 2, Some(900)));
            let view = rig.view(cx).unwrap();
            assert_eq!(rows(&view), ["n0", "n1"]);
            assert_eq!(flags(&view), (true, false, None));

            rig.apply(cx, late);
            rig.apply(cx, failure(2, "x", false));
            assert_eq!(rows(&rig.view(cx).unwrap()), ["n0", "n1"]);
        }

        #[gpui::test]
        fn a_refresh_of_a_deep_list_shows_the_first_page_and_paging_continues_from_it(
            cx: &mut TestAppContext,
        ) {
            let rig = live(cx);
            rig.apply(cx, full(1));
            rig.more(cx);
            rig.apply(
                cx,
                page(2, &guids("b", REACTORS_PAGE), REACTORS_PAGE, Some(100)),
            );
            assert_eq!(rows(&rig.view(cx).unwrap()).len(), 2 * REACTORS_PAGE);
            rig.commands();

            rig.apply(cx, changed(2));
            wait(cx, 1000);
            assert_eq!(rig.commands(), [load(None, 3)]);
            assert_eq!(
                rows(&rig.view(cx).unwrap()).len(),
                2 * REACTORS_PAGE,
                "the deep list stays until the answer"
            );

            rig.apply(cx, full(3));
            let view = rig.view(cx).unwrap();
            assert_eq!(rows(&view), guids("a", REACTORS_PAGE));
            assert_eq!(flags(&view), (false, false, None));
            assert!(matches!(
                view.state,
                ReactorsState::Ready {
                    oldest: Some(200),
                    ..
                }
            ));
            rig.more(cx);
            assert_eq!(rig.commands(), [load(Some(200), 4)]);
        }

        #[gpui::test]
        fn a_failed_refresh_is_failed_and_not_the_old_list_with_a_retry(cx: &mut TestAppContext) {
            let rig = live(cx);
            rig.apply(cx, full(1));
            rig.apply(cx, changed(2));
            wait(cx, 1000);
            rig.commands();
            rig.apply(cx, failure(2, "сбой", false));
            assert_eq!(
                rig.view(cx).unwrap().state,
                ReactorsState::Failed {
                    reason: "сбой".into(),
                    offline: false
                }
            );

            rig.retry(cx);
            assert_eq!(rig.commands(), [load(None, 3)]);
            assert_eq!(rig.view(cx).unwrap().state, ReactorsState::Loading);
        }

        #[gpui::test]
        fn a_retry_takes_over_the_refresh_that_is_waiting(cx: &mut TestAppContext) {
            let rig = live(cx);
            rig.apply(cx, full(1));
            rig.apply(cx, changed(2));
            rig.retry(cx);
            assert_eq!(rig.commands(), [load(None, 2)]);
            assert_eq!(rig.view(cx).unwrap().base_version, Some(2));
            wait(cx, 5000);
            assert!(rig.commands().is_empty(), "one read, not two");
        }

        #[gpui::test]
        fn a_deletion_says_the_message_is_gone_and_cancels_the_refresh(cx: &mut TestAppContext) {
            for ready in [false, true] {
                let rig = live(cx);
                if ready {
                    rig.apply(cx, full(1));
                }
                rig.apply(cx, changed(2));
                rig.apply(cx, deleted(TS + 1));
                assert_ne!(
                    rig.view(cx).unwrap().state,
                    ReactorsState::Failed {
                        reason: MESSAGE_GONE.into(),
                        offline: false
                    },
                    "another message was deleted"
                );
                rig.take_events();

                rig.apply(cx, deleted(TS));
                let gone = ReactorsState::Failed {
                    reason: MESSAGE_GONE.into(),
                    offline: false,
                };
                assert_eq!(rig.view(cx).unwrap().state, gone);
                assert!(rig.take_events().contains(&StoreEvent::Reactors));

                wait(cx, 5000);
                assert!(rig.commands().is_empty(), "the timer was cancelled");

                rig.apply(cx, page(1, &guids("late", 2), 2, Some(1)));
                rig.apply(cx, failure(1, "x", false));
                assert_eq!(
                    rig.view(cx).unwrap().state,
                    gone,
                    "the answer the list was waiting for is dropped"
                );
            }
        }
    }

    mod creation {
        use super::*;
        use gpui::{AppContext, Entity, Subscription, TestAppContext};
        use std::cell::RefCell;
        use std::rc::Rc;

        struct Rig {
            store: Entity<ChatStore>,
            commands: Receiver<Command>,
            events: Rc<RefCell<Vec<StoreEvent>>>,
            _client: Sender<ClientEvent>,
            _subscription: Subscription,
        }

        impl Rig {
            fn new(cx: &mut TestAppContext) -> Self {
                let (client, event_rx) = async_channel::unbounded();
                let (command_tx, commands) = async_channel::unbounded();
                let store = cx.new(|cx| ChatStore::new(event_rx, command_tx, cx));
                let events = Rc::new(RefCell::new(Vec::new()));
                let log = events.clone();
                let subscription = cx.update(|cx| {
                    cx.subscribe(&store, move |_, event: &StoreEvent, _| {
                        log.borrow_mut().push(event.clone())
                    })
                });
                Self {
                    store,
                    commands,
                    events,
                    _client: client,
                    _subscription: subscription,
                }
            }

            fn create(&self, cx: &mut TestAppContext, user: &str) {
                self.store
                    .update(cx, |s, cx| s.create_private_chat(UserId(user.into()), cx));
            }

            fn dismiss(&self, cx: &mut TestAppContext) {
                self.store.update(cx, |s, cx| s.dismiss_creation(cx));
            }

            fn select(&self, cx: &mut TestAppContext, tag: &str) {
                self.store.update(cx, |s, cx| s.select(chat(tag), cx));
            }

            fn apply(&self, cx: &mut TestAppContext, event: ClientEvent) {
                self.store.update(cx, |s, cx| s.apply(event, cx));
            }

            fn list(&self, cx: &mut TestAppContext, tags: &[&str]) {
                self.apply(
                    cx,
                    ClientEvent::ChatsReplaced(tags.iter().map(|t| row(t)).collect()),
                );
            }

            fn state(&self, cx: &mut TestAppContext) -> Option<CreationState> {
                self.store.read_with(cx, |s, _| s.creation_state().cloned())
            }

            fn selected(&self, cx: &mut TestAppContext) -> Option<ChatId> {
                self.store.read_with(cx, |s, _| s.selected().cloned())
            }

            fn commands(&self) -> Vec<Command> {
                std::iter::from_fn(|| self.commands.try_recv().ok()).collect()
            }

            fn take_events(&self) -> Vec<StoreEvent> {
                std::mem::take(&mut *self.events.borrow_mut())
            }
        }

        fn chat(tag: &str) -> ChatId {
            ChatId(tag.into())
        }

        fn row(tag: &str) -> ChatSummary {
            ChatSummary {
                id: chat(tag),
                kind: ChatKind::Private,
                title: format!("chat {tag}"),
                avatar: None,
                last_message: None,
                unread: 0,
                muted: false,
                pinned_rank: None,
                partner: Some(UserId(format!("u-{tag}"))),
                pinned_message: None,
                pin_action_ts: None,
                description: None,
                rights: Default::default(),
                meeting: None,
            }
        }

        fn created(tag: &str, existing: bool) -> ClientEvent {
            ClientEvent::ChatCreated {
                chat: Some(chat(tag)),
                existing,
            }
        }

        fn user(tag: &str) -> UserId {
            UserId(tag.into())
        }

        #[gpui::test]
        fn starting_goes_in_flight_sends_one_command_and_ignores_a_second_press(
            cx: &mut TestAppContext,
        ) {
            let rig = Rig::new(cx);
            assert_eq!(rig.state(cx), None);
            rig.create(cx, "u9");
            assert_eq!(rig.state(cx), Some(CreationState::InFlight));
            assert_eq!(
                rig.commands(),
                [Command::CreatePrivateChat { user: user("u9") }]
            );
            assert_eq!(rig.take_events(), [StoreEvent::Creation]);

            rig.create(cx, "u9");
            rig.create(cx, "u8");
            assert!(rig.commands().is_empty(), "nothing is sent while one runs");
            assert!(rig.take_events().is_empty());
        }

        #[gpui::test]
        fn a_created_chat_that_is_in_the_list_is_selected_at_once(cx: &mut TestAppContext) {
            let rig = Rig::new(cx);
            rig.list(cx, &["a", "p"]);
            rig.create(cx, "u9");
            rig.commands();
            rig.take_events();

            rig.apply(cx, created("p", false));
            assert_eq!(rig.state(cx), None);
            assert_eq!(rig.selected(cx), Some(chat("p")));
            assert_eq!(rig.commands(), [Command::OpenChat(chat("p"))]);
            assert_eq!(
                rig.take_events(),
                [
                    StoreEvent::Creation,
                    StoreEvent::ChatCreated {
                        chat: Some(chat("p")),
                        existing: false
                    }
                ]
            );
        }

        #[gpui::test]
        fn a_created_chat_is_selected_once_it_appears_in_the_list(cx: &mut TestAppContext) {
            let rig = Rig::new(cx);
            rig.list(cx, &["a"]);
            rig.create(cx, "u9");
            rig.commands();

            rig.apply(cx, created("p", false));
            assert_eq!(rig.selected(cx), None, "not in the list yet");
            assert!(rig.commands().is_empty());

            rig.list(cx, &["a"]);
            assert_eq!(rig.selected(cx), None);

            rig.apply(cx, ClientEvent::ChatUpdated(row("p")));
            assert_eq!(rig.selected(cx), Some(chat("p")));
            assert_eq!(rig.commands(), [Command::OpenChat(chat("p"))]);

            rig.list(cx, &["a", "p"]);
            assert!(rig.commands().is_empty(), "it is opened once");
        }

        #[gpui::test]
        fn an_existing_chat_is_opened_the_same_way(cx: &mut TestAppContext) {
            let rig = Rig::new(cx);
            rig.list(cx, &["p"]);
            rig.create(cx, "u-p");
            rig.commands();
            rig.take_events();
            rig.apply(cx, created("p", true));
            assert_eq!(rig.selected(cx), Some(chat("p")));
            assert_eq!(
                rig.take_events(),
                [
                    StoreEvent::Creation,
                    StoreEvent::ChatCreated {
                        chat: Some(chat("p")),
                        existing: true
                    }
                ]
            );
        }

        fn group(rig: &Rig, cx: &mut TestAppContext, title: &str, users: &[&str]) {
            rig.store.update(cx, |s, cx| {
                s.create_group_chat(title.into(), users.iter().map(|u| user(u)).collect(), cx)
            });
        }

        #[gpui::test]
        fn a_group_goes_in_flight_sends_one_command_and_ignores_a_second_press_of_either_kind(
            cx: &mut TestAppContext,
        ) {
            let rig = Rig::new(cx);
            group(&rig, cx, "Team", &["u1", "u2"]);
            assert_eq!(rig.state(cx), Some(CreationState::InFlight));
            assert_eq!(
                rig.commands(),
                [Command::CreateGroupChat {
                    title: "Team".into(),
                    users: vec![user("u1"), user("u2")]
                }]
            );
            assert_eq!(rig.take_events(), [StoreEvent::Creation]);

            group(&rig, cx, "Team", &["u1", "u2"]);
            rig.create(cx, "u9");
            assert!(rig.commands().is_empty(), "nothing is sent while one runs");
            assert!(rig.take_events().is_empty());
        }

        #[gpui::test]
        fn a_created_group_is_selected_once_the_list_holds_it(cx: &mut TestAppContext) {
            let rig = Rig::new(cx);
            rig.list(cx, &["a"]);
            group(&rig, cx, "Team", &["u1"]);
            rig.commands();
            rig.take_events();

            rig.apply(cx, created("g", false));
            assert_eq!(rig.state(cx), None);
            assert_eq!(rig.selected(cx), None, "not in the list yet");

            rig.apply(cx, ClientEvent::ChatUpdated(row("g")));
            assert_eq!(rig.selected(cx), Some(chat("g")));
            assert_eq!(rig.commands(), [Command::OpenChat(chat("g"))]);
        }

        #[gpui::test]
        fn a_created_group_without_an_id_selects_nothing_not_even_a_private_chat(
            cx: &mut TestAppContext,
        ) {
            let rig = Rig::new(cx);
            rig.list(cx, &["a"]);
            // `row("p")` is a private chat with `u-p`, a person of the group.
            group(&rig, cx, "Team", &["u-p", "u2"]);
            rig.commands();
            rig.take_events();
            rig.apply(
                cx,
                ClientEvent::ChatCreated {
                    chat: None,
                    existing: false,
                },
            );
            assert_eq!(rig.state(cx), None);
            assert_eq!(
                rig.take_events(),
                [
                    StoreEvent::Creation,
                    StoreEvent::ChatCreated {
                        chat: None,
                        existing: false
                    }
                ]
            );
            rig.list(cx, &["a", "p"]);
            assert_eq!(rig.selected(cx), None);
            assert!(rig.commands().is_empty());
        }

        #[gpui::test]
        fn a_group_failure_is_kept_until_dismissed_and_another_attempt_is_allowed(
            cx: &mut TestAppContext,
        ) {
            let rig = Rig::new(cx);
            group(&rig, cx, "Team", &["u1"]);
            rig.commands();
            rig.take_events();
            rig.apply(
                cx,
                ClientEvent::CreationFailed {
                    reason: "нет прав".into(),
                    unknown: false,
                },
            );
            assert_eq!(
                rig.state(cx),
                Some(CreationState::Failed {
                    reason: "нет прав".into(),
                    unknown: false
                })
            );
            assert_eq!(rig.take_events(), [StoreEvent::Creation]);
            rig.dismiss(cx);
            assert_eq!(rig.state(cx), None);

            group(&rig, cx, "Team", &["u1"]);
            assert_eq!(rig.state(cx), Some(CreationState::InFlight));
            assert_eq!(rig.commands().len(), 1);
        }

        fn channel(rig: &Rig, cx: &mut TestAppContext, title: &str) {
            rig.store
                .update(cx, |s, cx| s.create_channel(title.into(), cx));
        }

        #[gpui::test]
        fn a_channel_goes_in_flight_sends_one_command_and_ignores_a_second_press_of_any_kind(
            cx: &mut TestAppContext,
        ) {
            let rig = Rig::new(cx);
            channel(&rig, cx, "News");
            assert_eq!(rig.state(cx), Some(CreationState::InFlight));
            assert_eq!(
                rig.commands(),
                [Command::CreateChannel {
                    title: "News".into()
                }]
            );
            assert_eq!(rig.take_events(), [StoreEvent::Creation]);

            channel(&rig, cx, "News");
            group(&rig, cx, "Team", &["u1"]);
            rig.create(cx, "u9");
            assert!(rig.commands().is_empty(), "nothing is sent while one runs");
            assert!(rig.take_events().is_empty());
        }

        #[gpui::test]
        fn a_created_channel_is_selected_once_the_list_holds_it(cx: &mut TestAppContext) {
            let rig = Rig::new(cx);
            rig.list(cx, &["a"]);
            channel(&rig, cx, "News");
            rig.commands();
            rig.take_events();

            rig.apply(cx, created("c", false));
            assert_eq!(rig.state(cx), None);
            assert_eq!(rig.selected(cx), None, "not in the list yet");

            rig.apply(cx, ClientEvent::ChatUpdated(row("c")));
            assert_eq!(rig.selected(cx), Some(chat("c")));
            assert_eq!(rig.commands(), [Command::OpenChat(chat("c"))]);
        }

        #[gpui::test]
        fn a_created_channel_without_an_id_selects_nothing_not_even_a_private_chat(
            cx: &mut TestAppContext,
        ) {
            let rig = Rig::new(cx);
            rig.list(cx, &["a"]);
            channel(&rig, cx, "News");
            rig.commands();
            rig.take_events();
            rig.apply(
                cx,
                ClientEvent::ChatCreated {
                    chat: None,
                    existing: false,
                },
            );
            assert_eq!(rig.state(cx), None);
            assert_eq!(
                rig.take_events(),
                [
                    StoreEvent::Creation,
                    StoreEvent::ChatCreated {
                        chat: None,
                        existing: false
                    }
                ]
            );
            // `row("p")` is a private chat; nothing is waiting for it.
            rig.list(cx, &["a", "p"]);
            assert_eq!(rig.selected(cx), None);
            assert!(rig.commands().is_empty());
        }

        #[gpui::test]
        fn a_channel_failure_is_kept_until_dismissed_and_another_attempt_is_allowed(
            cx: &mut TestAppContext,
        ) {
            let rig = Rig::new(cx);
            channel(&rig, cx, "News");
            rig.commands();
            rig.take_events();
            rig.apply(
                cx,
                ClientEvent::CreationFailed {
                    reason: "нет прав".into(),
                    unknown: false,
                },
            );
            assert_eq!(
                rig.state(cx),
                Some(CreationState::Failed {
                    reason: "нет прав".into(),
                    unknown: false
                })
            );
            assert_eq!(rig.take_events(), [StoreEvent::Creation]);
            rig.dismiss(cx);
            assert_eq!(rig.state(cx), None);

            channel(&rig, cx, "News");
            assert_eq!(rig.state(cx), Some(CreationState::InFlight));
            assert_eq!(rig.commands().len(), 1);
        }

        #[gpui::test]
        fn a_created_chat_without_an_id_is_selected_once_the_list_shows_the_person(
            cx: &mut TestAppContext,
        ) {
            let rig = Rig::new(cx);
            rig.list(cx, &["a"]);
            rig.create(cx, "u-p");
            rig.commands();
            rig.take_events();
            rig.apply(
                cx,
                ClientEvent::ChatCreated {
                    chat: None,
                    existing: false,
                },
            );
            assert_eq!(rig.state(cx), None);
            assert_eq!(
                rig.selected(cx),
                None,
                "the list does not show the person yet"
            );
            assert!(rig.commands().is_empty());
            assert_eq!(
                rig.take_events(),
                [
                    StoreEvent::Creation,
                    StoreEvent::ChatCreated {
                        chat: None,
                        existing: false
                    }
                ]
            );

            rig.list(cx, &["a", "b"]);
            assert_eq!(
                rig.selected(cx),
                None,
                "other chats are not the created one"
            );

            rig.list(cx, &["a", "b", "p"]);
            assert_eq!(rig.selected(cx), Some(chat("p")));
            assert_eq!(rig.commands(), [Command::OpenChat(chat("p"))]);

            rig.list(cx, &["a", "b", "p", "q"]);
            assert!(rig.commands().is_empty(), "it is opened once");
        }

        #[gpui::test]
        fn the_wait_for_an_unnamed_created_chat_ends_with_any_choice_of_the_user(
            cx: &mut TestAppContext,
        ) {
            let rig = Rig::new(cx);
            rig.list(cx, &["a"]);
            rig.create(cx, "u-p");
            rig.apply(
                cx,
                ClientEvent::ChatCreated {
                    chat: None,
                    existing: false,
                },
            );
            rig.select(cx, "a");
            rig.commands();

            rig.list(cx, &["a", "p"]);
            assert_eq!(rig.selected(cx), Some(chat("a")), "the user's choice wins");
            assert!(rig.commands().is_empty());
        }

        #[gpui::test]
        fn an_unverified_creation_is_kept_until_dismissed_and_allows_another_attempt(
            cx: &mut TestAppContext,
        ) {
            let rig = Rig::new(cx);
            rig.create(cx, "u9");
            rig.commands();
            rig.take_events();

            rig.apply(
                cx,
                ClientEvent::CreationUnverified {
                    reason: "список не прочитан".into(),
                },
            );
            assert_eq!(
                rig.state(cx),
                Some(CreationState::Unverified {
                    reason: "список не прочитан".into()
                })
            );
            assert_eq!(rig.take_events(), [StoreEvent::Creation]);
            assert_eq!(rig.selected(cx), None);

            rig.create(cx, "u9");
            assert_eq!(
                rig.state(cx),
                Some(CreationState::InFlight),
                "the next attempt is the user's"
            );
            assert_eq!(
                rig.commands(),
                [Command::CreatePrivateChat { user: user("u9") }]
            );
            rig.apply(
                cx,
                ClientEvent::CreationUnverified {
                    reason: "список не прочитан".into(),
                },
            );
            rig.dismiss(cx);
            assert_eq!(rig.state(cx), None);
        }

        #[gpui::test]
        fn a_failure_is_kept_until_dismissed_and_another_attempt_is_allowed(
            cx: &mut TestAppContext,
        ) {
            let rig = Rig::new(cx);
            rig.create(cx, "u9");
            rig.commands();
            rig.take_events();

            rig.apply(
                cx,
                ClientEvent::CreationFailed {
                    reason: "нет прав".into(),
                    unknown: false,
                },
            );
            assert_eq!(
                rig.state(cx),
                Some(CreationState::Failed {
                    reason: "нет прав".into(),
                    unknown: false
                })
            );
            assert_eq!(rig.take_events(), [StoreEvent::Creation]);

            rig.dismiss(cx);
            assert_eq!(rig.state(cx), None);
            assert_eq!(rig.take_events(), [StoreEvent::Creation]);
            rig.dismiss(cx);
            assert!(rig.take_events().is_empty(), "nothing to dismiss");

            rig.create(cx, "u9");
            rig.apply(
                cx,
                ClientEvent::CreationFailed {
                    reason: "результат неизвестен".into(),
                    unknown: true,
                },
            );
            assert_eq!(
                rig.state(cx),
                Some(CreationState::Failed {
                    reason: "результат неизвестен".into(),
                    unknown: true
                })
            );
            rig.commands();
            rig.create(cx, "u9");
            assert_eq!(
                rig.state(cx),
                Some(CreationState::InFlight),
                "the next attempt is the user's"
            );
            assert_eq!(
                rig.commands(),
                [Command::CreatePrivateChat { user: user("u9") }]
            );
        }

        #[gpui::test]
        fn dismissing_never_recalls_a_creation_in_flight(cx: &mut TestAppContext) {
            let rig = Rig::new(cx);
            rig.create(cx, "u9");
            rig.take_events();
            rig.dismiss(cx);
            assert_eq!(rig.state(cx), Some(CreationState::InFlight));
            assert!(rig.take_events().is_empty());
        }

        #[gpui::test]
        fn an_outcome_without_a_creation_in_flight_changes_nothing(cx: &mut TestAppContext) {
            let rig = Rig::new(cx);
            rig.list(cx, &["p"]);
            rig.take_events();
            rig.apply(cx, created("p", false));
            rig.apply(
                cx,
                ClientEvent::CreationFailed {
                    reason: "x".into(),
                    unknown: false,
                },
            );
            assert_eq!(rig.state(cx), None);
            assert_eq!(rig.selected(cx), None);
            assert!(rig.take_events().is_empty());
        }

        #[gpui::test]
        fn choosing_another_chat_cancels_the_wait_for_the_created_one(cx: &mut TestAppContext) {
            let rig = Rig::new(cx);
            rig.list(cx, &["a"]);
            rig.create(cx, "u9");
            rig.apply(cx, created("p", false));
            rig.select(cx, "a");
            rig.commands();

            rig.apply(cx, ClientEvent::ChatUpdated(row("p")));
            assert_eq!(rig.selected(cx), Some(chat("a")), "the user's choice wins");
            assert!(rig.commands().is_empty());
        }

        #[gpui::test]
        fn opening_a_thread_cancels_the_wait_for_the_created_chat(cx: &mut TestAppContext) {
            let rig = Rig::new(cx);
            rig.list(cx, &["a"]);
            rig.select(cx, "a");
            rig.create(cx, "u9");
            rig.apply(cx, created("p", false));
            let thread = ThreadId("100/0/p_1700000000000001".into());
            rig.store
                .update(cx, |s, cx| s.select_thread(thread.clone(), cx));
            rig.commands();

            rig.apply(cx, ClientEvent::ChatUpdated(row("p")));
            rig.list(cx, &["a", "p"]);
            let (open, selected) = rig.store.read_with(cx, |s, _| {
                (s.selected_thread().cloned(), s.selected().cloned())
            });
            assert_eq!(open, Some(thread), "the thread stays open");
            assert_eq!(
                selected,
                Some(chat("a")),
                "the created chat is not selected"
            );
            assert!(rig.commands().is_empty());
        }

        #[gpui::test]
        fn signing_out_or_an_expired_session_forgets_the_creation(cx: &mut TestAppContext) {
            let rig = Rig::new(cx);
            rig.create(cx, "u9");
            rig.apply(cx, ClientEvent::SessionExpired);
            assert_eq!(rig.state(cx), None);

            rig.list(cx, &["a"]);
            rig.create(cx, "u9");
            rig.apply(cx, created("p", false));
            rig.apply(cx, ClientEvent::SignedOut);
            assert_eq!(rig.state(cx), None);
            rig.apply(cx, ClientEvent::ChatUpdated(row("p")));
            assert_eq!(
                rig.selected(cx),
                None,
                "a chat awaited before the sign out is not opened"
            );
        }
    }

    mod pins {
        use super::*;
        use bt_chat_core::model::{ChatKind, MessagePreview};
        use gpui::{AppContext, Entity, Subscription, TestAppContext};
        use std::cell::{Cell, RefCell};
        use std::rc::Rc;

        struct Rig {
            store: Entity<ChatStore>,
            events: Rc<RefCell<Vec<StoreEvent>>>,
            redraws: Rc<Cell<usize>>,
            _client: Sender<ClientEvent>,
            _commands: Receiver<Command>,
            _subscriptions: [Subscription; 2],
        }

        impl Rig {
            /// Chats `c` (open, history loaded) and `d` (listed only).
            fn new(cx: &mut TestAppContext) -> Self {
                let (client, event_rx) = async_channel::unbounded();
                let (command_tx, commands) = async_channel::unbounded();
                let store = cx.new(|cx| ChatStore::new(event_rx, command_tx, cx));
                let events = Rc::new(RefCell::new(Vec::new()));
                let redraws = Rc::new(Cell::new(0));
                let log = events.clone();
                let count = redraws.clone();
                let subscriptions = cx.update(|cx| {
                    [
                        cx.subscribe(&store, move |_, event: &StoreEvent, _| {
                            log.borrow_mut().push(event.clone())
                        }),
                        cx.observe(&store, move |_, _| count.set(count.get() + 1)),
                    ]
                });
                let rig = Self {
                    store,
                    events,
                    redraws,
                    _client: client,
                    _commands: commands,
                    _subscriptions: subscriptions,
                };
                rig.apply(
                    cx,
                    ClientEvent::ChatsReplaced(vec![summary("c", None), summary("d", None)]),
                );
                rig.store.update(cx, |s, cx| s.select(chat("c"), cx));
                rig.apply(
                    cx,
                    ClientEvent::History(HistoryChunk {
                        chat: chat("c"),
                        messages: vec![msg(1, "a"), msg(2, "b")],
                        reached_start: true,
                        replaces: None,
                        payloads: vec![],
                    }),
                );
                rig.settle();
                rig
            }

            fn settle(&self) {
                self.events.borrow_mut().clear();
                self.redraws.set(0);
            }

            fn apply(&self, cx: &mut TestAppContext, event: ClientEvent) {
                self.store.update(cx, |s, cx| s.apply(event, cx));
            }

            fn pin(&self, cx: &mut TestAppContext, tag: &str, pinned: Option<PinnedMessage>) {
                self.apply(
                    cx,
                    ClientEvent::PinChanged {
                        chat: chat(tag),
                        pinned,
                    },
                );
            }

            fn pinned(&self, cx: &mut TestAppContext, tag: &str) -> Option<PinnedMessage> {
                self.store.read_with(cx, |s, _| {
                    s.chat(&chat(tag)).and_then(|c| c.pinned_message.clone())
                })
            }

            fn row(&self, cx: &mut TestAppContext, tag: &str) -> ChatSummary {
                self.store
                    .read_with(cx, |s, _| s.chat(&chat(tag)).cloned().unwrap())
            }

            fn messages(&self, cx: &mut TestAppContext) -> Vec<Message> {
                self.store
                    .read_with(cx, |s, _| s.timeline(&chat("c")).unwrap().messages.clone())
            }

            fn events(&self) -> Vec<StoreEvent> {
                std::mem::take(&mut *self.events.borrow_mut())
            }
        }

        fn chat(tag: &str) -> ChatId {
            ChatId(tag.into())
        }

        fn msg(ts: i64, text: &str) -> Message {
            Message {
                chat: chat("c"),
                timestamp: ts,
                author: UserId("u".into()),
                author_name: None,
                author_avatar: None,
                outgoing: false,
                body: MessageBody::Text(text.into()),
                edited: false,
                reply_to: None,
                forwarded_from: None,
                delivery: Delivery::Sent,
                reactions: Default::default(),
                important: false,
                seq: None,
                thread: None,
            }
        }

        fn summary(tag: &str, pinned: Option<PinnedMessage>) -> ChatSummary {
            ChatSummary {
                id: chat(tag),
                kind: ChatKind::Group,
                title: format!("chat {tag}"),
                avatar: None,
                last_message: Some(MessagePreview {
                    author: Some("u".into()),
                    text: "b".into(),
                    timestamp: 2,
                }),
                unread: 3,
                muted: false,
                pinned_rank: Some(1),
                partner: None,
                pinned_message: pinned,
                pin_action_ts: Some(7),
                description: None,
                rights: Default::default(),
                meeting: None,
            }
        }

        fn pin(ts: i64, text: Option<&str>) -> PinnedMessage {
            PinnedMessage {
                timestamp: ts,
                preview: text.map(|t| MessagePreview {
                    author: Some("u".into()),
                    text: t.into(),
                    timestamp: ts,
                }),
            }
        }

        #[gpui::test]
        fn a_pin_change_of_the_open_chat_redraws_once_and_touches_only_the_pin(
            cx: &mut TestAppContext,
        ) {
            let rig = Rig::new(cx);
            let before = rig.row(cx, "c");
            let messages = rig.messages(cx);

            rig.pin(cx, "c", Some(pin(1, None)));
            assert_eq!(rig.pinned(cx, "c"), Some(pin(1, None)));
            assert_eq!(rig.redraws.get(), 1);
            assert!(rig.events().is_empty(), "no timeline, row or typing event");

            let after = rig.row(cx, "c");
            assert_eq!(after.pinned_message, Some(pin(1, None)));
            assert_eq!(
                ChatSummary {
                    pinned_message: None,
                    ..after
                },
                before,
                "title, preview, unread, rank and clock are untouched"
            );
            assert_eq!(rig.messages(cx), messages);
        }

        #[gpui::test]
        fn a_resolved_preview_replacement_and_removal_each_redraw_once(cx: &mut TestAppContext) {
            let rig = Rig::new(cx);
            rig.pin(cx, "c", Some(pin(1, None)));
            rig.settle();

            rig.pin(cx, "c", Some(pin(1, Some("a"))));
            assert_eq!(rig.pinned(cx, "c"), Some(pin(1, Some("a"))));
            assert_eq!(rig.redraws.get(), 1);

            rig.pin(cx, "c", Some(pin(2, None)));
            assert_eq!(rig.pinned(cx, "c"), Some(pin(2, None)));
            assert_eq!(rig.redraws.get(), 2);

            rig.pin(cx, "c", None);
            assert_eq!(rig.pinned(cx, "c"), None);
            assert_eq!(rig.redraws.get(), 3);
            assert!(rig.events().is_empty());
        }

        #[gpui::test]
        fn an_equal_value_emits_nothing(cx: &mut TestAppContext) {
            let rig = Rig::new(cx);
            rig.pin(cx, "c", None);
            assert_eq!(rig.redraws.get(), 0, "no pin and still no pin");

            rig.pin(cx, "c", Some(pin(1, Some("a"))));
            rig.settle();
            rig.pin(cx, "c", Some(pin(1, Some("a"))));
            assert_eq!(rig.redraws.get(), 0);
            assert!(rig.events().is_empty());
        }

        #[gpui::test]
        fn a_pin_of_a_chat_that_is_not_open_is_kept_without_a_redraw(cx: &mut TestAppContext) {
            let rig = Rig::new(cx);
            rig.pin(cx, "d", Some(pin(1, None)));
            assert_eq!(rig.pinned(cx, "d"), Some(pin(1, None)));
            assert_eq!(rig.redraws.get(), 0);
            assert!(rig.events().is_empty());

            // Opening it later shows what was kept.
            rig.store.update(cx, |s, cx| s.select(chat("d"), cx));
            assert_eq!(rig.pinned(cx, "d"), Some(pin(1, None)));
        }

        #[gpui::test]
        fn a_pin_of_an_unknown_chat_is_ignored(cx: &mut TestAppContext) {
            let rig = Rig::new(cx);
            rig.pin(cx, "zzz", Some(pin(1, None)));
            assert!(
                rig.store
                    .read_with(cx, |s, _| s.chat(&chat("zzz")).is_none())
            );
            assert_eq!(rig.store.read_with(cx, |s, _| s.chat_count()), 2);
            assert_eq!(rig.redraws.get(), 0);
            assert!(rig.events().is_empty());
        }

        #[gpui::test]
        fn the_pin_of_a_summary_is_the_open_chats_pin(cx: &mut TestAppContext) {
            let rig = Rig::new(cx);
            rig.apply(
                cx,
                ClientEvent::ChatUpdated(summary("c", Some(pin(2, Some("b"))))),
            );
            assert_eq!(rig.pinned(cx, "c"), Some(pin(2, Some("b"))));

            rig.apply(
                cx,
                ClientEvent::ChatsReplaced(vec![summary("c", None), summary("d", None)]),
            );
            assert_eq!(
                rig.pinned(cx, "c"),
                None,
                "a list without the pin removes it"
            );
        }
    }

    mod media {
        use super::*;
        use gpui::{AppContext, Entity, TestAppContext};

        struct Rig {
            store: Entity<ChatStore>,
            _client: Sender<ClientEvent>,
            commands: Receiver<Command>,
        }

        impl Rig {
            /// Chat `c` is open and its history empty; the commands of the setup are drained.
            fn new(cx: &mut TestAppContext) -> Self {
                let (client, event_rx) = async_channel::unbounded();
                let (command_tx, commands) = async_channel::unbounded();
                let store = cx.new(|cx| ChatStore::new(event_rx, command_tx, cx));
                let rig = Self {
                    store,
                    _client: client,
                    commands,
                };
                rig.apply(cx, ClientEvent::Connection(ConnectionState::Online));
                rig.store.update(cx, |s, cx| s.select(chat(), cx));
                rig.commands();
                rig
            }

            fn apply(&self, cx: &mut TestAppContext, event: ClientEvent) {
                self.store.update(cx, |s, cx| s.apply(event, cx));
            }

            fn history(&self, cx: &mut TestAppContext, messages: Vec<Message>) {
                self.apply(
                    cx,
                    ClientEvent::History(HistoryChunk {
                        chat: chat(),
                        messages,
                        reached_start: true,
                        replaces: None,
                        payloads: vec![],
                    }),
                );
            }

            fn commands(&self) -> Vec<Command> {
                std::iter::from_fn(|| self.commands.try_recv().ok()).collect()
            }
        }

        fn chat() -> ChatId {
            ChatId("c".into())
        }

        fn media(id: &str, kind: MediaKind) -> MediaRef {
            MediaRef {
                id: id.into(),
                kind,
            }
        }

        fn message(ts: i64, body: MessageBody) -> Message {
            Message {
                chat: chat(),
                timestamp: ts,
                author: UserId("u".into()),
                author_name: None,
                author_avatar: None,
                outgoing: false,
                body,
                edited: false,
                reply_to: None,
                forwarded_from: None,
                delivery: Delivery::Sent,
                reactions: Default::default(),
                important: false,
                seq: None,
                thread: None,
            }
        }

        fn voice(ts: i64, id: &str) -> Message {
            message(
                ts,
                MessageBody::Voice {
                    media: media(id, MediaKind::File),
                    duration_ms: Some(5_000),
                    size: 9,
                    name: None,
                    waveform: Some(vec![1, 2, 3]),
                },
            )
        }

        #[gpui::test]
        fn a_voice_message_requests_nothing_however_often_its_history_arrives(
            cx: &mut TestAppContext,
        ) {
            let rig = Rig::new(cx);
            rig.history(cx, vec![voice(1, "v1"), voice(2, "v2")]);
            rig.history(cx, vec![voice(1, "v1"), voice(2, "v2")]);
            assert_eq!(
                rig.commands(),
                [],
                "no preview, no original, no playback copy"
            );
        }

        #[gpui::test]
        fn a_video_message_requests_nothing_however_often_its_history_arrives(
            cx: &mut TestAppContext,
        ) {
            let video = |ts: i64, id: &str| {
                message(
                    ts,
                    MessageBody::Video {
                        media: media(id, MediaKind::File),
                        name: "clip.mp4".into(),
                        size: 9,
                        width: 4,
                        height: 3,
                        duration_ms: Some(42_000),
                    },
                )
            };
            let rig = Rig::new(cx);
            rig.history(cx, vec![video(1, "m1"), video(2, "m2")]);
            rig.history(cx, vec![video(1, "m1"), video(2, "m2")]);
            assert_eq!(
                rig.commands(),
                [],
                "no preview, no original, no playback copy"
            );
        }

        #[gpui::test]
        fn a_playback_ref_is_never_fetched_but_a_thumbnail_still_is(cx: &mut TestAppContext) {
            let rig = Rig::new(cx);
            let playback = media("v1", MediaKind::File).playback();
            let thumbnail = media("i1", MediaKind::Thumbnail);

            rig.store.update(cx, |s, _| {
                s.want_media(Some(&playback));
                s.want_media(Some(&media("v1", MediaKind::File)));
                s.want_media(Some(&thumbnail));
                s.want_media(Some(&thumbnail));
            });
            assert_eq!(rig.commands(), [Command::FetchMedia(thumbnail)]);
            assert!(
                rig.store
                    .read_with(cx, |s, _| !s.media.requested.contains(&playback))
            );
        }

        #[gpui::test]
        fn a_playback_download_is_its_own_entry_and_signing_out_clears_it(cx: &mut TestAppContext) {
            let rig = Rig::new(cx);
            let original = media("v1", MediaKind::File);
            let playback = original.playback();

            rig.store.update(cx, |s, cx| {
                s.download(playback.clone(), Some("a.ogg".into()), cx)
            });
            assert_eq!(
                rig.commands(),
                [Command::Download {
                    media: playback.clone(),
                    name: Some("a.ogg".into())
                }]
            );
            rig.store.read_with(cx, |s, _| {
                assert!(matches!(
                    s.download_state(&playback),
                    Some(DownloadState::Running { .. })
                ));
                assert_eq!(s.download_state(&original), None);
            });

            rig.apply(cx, ClientEvent::SignedOut);
            rig.store
                .read_with(cx, |s, _| assert_eq!(s.download_state(&playback), None));
        }

        #[gpui::test]
        fn another_account_voids_the_old_ones_state_and_keeps_the_session(cx: &mut TestAppContext) {
            let rig = Rig::new(cx);
            let playback = media("v1", MediaKind::File).playback();
            rig.history(cx, vec![message(1, MessageBody::Text("a".into()))]);
            rig.store
                .update(cx, |s, cx| s.download(playback.clone(), None, cx));
            rig.store.read_with(cx, |s, _| {
                assert_eq!(s.selected(), Some(&chat()));
                assert!(s.timeline(&chat()).is_some());
            });

            rig.apply(cx, ClientEvent::AccountSwitched);
            rig.store.read_with(cx, |s, _| {
                assert_eq!(
                    s.selected(),
                    None,
                    "a same-id chat of the new account is a new open"
                );
                assert!(s.timeline(&chat()).is_none());
                assert_eq!(s.download_state(&playback), None);
                assert_eq!(s.session(), SessionState::Active);
                assert_eq!(s.connection(), ConnectionState::Online);
            });
        }
    }

    mod badge {
        use super::*;
        use gpui::{AppContext, Entity, TestAppContext};

        fn row(tag: &str, unread: u32, muted: bool) -> ChatSummary {
            ChatSummary {
                id: ChatId(tag.into()),
                kind: ChatKind::Private,
                title: format!("chat {tag}"),
                avatar: None,
                last_message: None,
                unread,
                muted,
                pinned_rank: None,
                partner: None,
                pinned_message: None,
                pin_action_ts: None,
                description: None,
                rights: Default::default(),
                meeting: None,
            }
        }

        fn map(rows: Vec<ChatSummary>) -> HashMap<ChatId, ChatSummary> {
            rows.into_iter().map(|c| (c.id.clone(), c)).collect()
        }

        #[test]
        fn no_chats_total_zero() {
            assert_eq!(badge_total(&HashMap::new()), 0);
        }

        #[test]
        fn one_unmuted_chat() {
            assert_eq!(badge_total(&map(vec![row("a", 3, false)])), 3);
        }

        #[test]
        fn muted_chats_are_left_out() {
            let chats = map(vec![row("a", 120, true), row("b", 2, false)]);
            assert_eq!(badge_total(&chats), 2);
            assert_eq!(badge_total(&map(vec![row("a", 9, true)])), 0);
        }

        #[test]
        fn two_chats_add_up() {
            assert_eq!(
                badge_total(&map(vec![row("a", 3, false), row("b", 4, false)])),
                7
            );
        }

        #[test]
        fn a_sum_above_the_range_saturates() {
            let chats = map(vec![row("a", u32::MAX, false), row("b", 5, false)]);
            assert_eq!(badge_total(&chats), u32::MAX);
        }

        fn store(cx: &mut TestAppContext) -> (Entity<ChatStore>, Sender<ClientEvent>) {
            let (client, event_rx) = async_channel::unbounded();
            let (command_tx, _commands) = async_channel::unbounded();
            (
                cx.new(|cx| ChatStore::new(event_rx, command_tx, cx)),
                client,
            )
        }

        fn count(store: &Entity<ChatStore>, cx: &mut TestAppContext) -> u32 {
            store.read_with(cx, |s, _| s.badge_count())
        }

        fn apply(store: &Entity<ChatStore>, cx: &mut TestAppContext, event: ClientEvent) {
            store.update(cx, |s, cx| s.apply(event, cx));
        }

        #[gpui::test]
        fn the_count_follows_the_list_and_its_updates(cx: &mut TestAppContext) {
            let (store, _client) = store(cx);
            assert_eq!(count(&store, cx), 0);

            let list = vec![row("a", 3, false), row("b", 4, false), row("m", 50, true)];
            apply(&store, cx, ClientEvent::ChatsReplaced(list));
            assert_eq!(count(&store, cx), 7);

            // A counter that rises.
            apply(&store, cx, ClientEvent::ChatUpdated(row("a", 4, false)));
            assert_eq!(count(&store, cx), 8);

            // The chat is muted: its counter leaves the total.
            apply(&store, cx, ClientEvent::ChatUpdated(row("b", 4, true)));
            assert_eq!(count(&store, cx), 4);

            // Unmuted again: it counts again.
            apply(&store, cx, ClientEvent::ChatUpdated(row("b", 4, false)));
            assert_eq!(count(&store, cx), 8);

            // A read.
            apply(&store, cx, ClientEvent::ChatUpdated(row("a", 0, false)));
            assert_eq!(count(&store, cx), 4);

            // A reload replaces the list.
            apply(
                &store,
                cx,
                ClientEvent::ChatsReplaced(vec![row("c", 1, false)]),
            );
            assert_eq!(count(&store, cx), 1);
        }

        #[gpui::test]
        fn sign_out_and_account_switch_empty_the_count(cx: &mut TestAppContext) {
            let (store, _client) = store(cx);
            apply(
                &store,
                cx,
                ClientEvent::ChatsReplaced(vec![row("a", 7, false)]),
            );
            assert_eq!(count(&store, cx), 7);
            apply(&store, cx, ClientEvent::SignedOut);
            assert_eq!(count(&store, cx), 0);

            apply(
                &store,
                cx,
                ClientEvent::ChatsReplaced(vec![row("a", 7, false)]),
            );
            apply(&store, cx, ClientEvent::AccountSwitched);
            assert_eq!(count(&store, cx), 0);
        }
    }

    mod incoming {
        use super::*;
        use gpui::{AppContext, Entity, Subscription, TestAppContext};
        use std::cell::{Cell, RefCell};
        use std::rc::Rc;

        fn row(tag: &str, unread: u32) -> ChatSummary {
            ChatSummary {
                id: ChatId(tag.into()),
                kind: ChatKind::Private,
                title: format!("chat {tag}"),
                avatar: None,
                last_message: None,
                unread,
                muted: false,
                pinned_rank: None,
                partner: None,
                pinned_message: None,
                pin_action_ts: None,
                description: None,
                rights: Default::default(),
                meeting: None,
            }
        }

        fn preview(text: &str, timestamp: i64) -> MessagePreview {
            MessagePreview {
                author: Some("Анна".into()),
                text: text.into(),
                timestamp,
            }
        }

        struct Rig {
            store: Entity<ChatStore>,
            events: Rc<RefCell<Vec<StoreEvent>>>,
            redraws: Rc<Cell<usize>>,
            _client: Sender<ClientEvent>,
            _subscriptions: [Subscription; 2],
        }

        impl Rig {
            fn new(cx: &mut TestAppContext) -> Self {
                let (client, event_rx) = async_channel::unbounded();
                let (command_tx, _commands) = async_channel::unbounded();
                let store = cx.new(|cx| ChatStore::new(event_rx, command_tx, cx));
                let events = Rc::new(RefCell::new(Vec::new()));
                let redraws = Rc::new(Cell::new(0));
                let (log, count) = (events.clone(), redraws.clone());
                let subscriptions = cx.update(|cx| {
                    [
                        cx.subscribe(&store, move |_, event: &StoreEvent, _| {
                            log.borrow_mut().push(event.clone())
                        }),
                        cx.observe(&store, move |_, _| count.set(count.get() + 1)),
                    ]
                });
                Self {
                    store,
                    events,
                    redraws,
                    _client: client,
                    _subscriptions: subscriptions,
                }
            }

            fn apply(&self, cx: &mut TestAppContext, event: ClientEvent) {
                self.store.update(cx, |s, cx| s.apply(event, cx));
            }

            fn events(&self) -> Vec<StoreEvent> {
                std::mem::take(&mut *self.events.borrow_mut())
            }
        }

        #[gpui::test]
        fn an_arrival_becomes_one_store_event_and_changes_nothing_else(cx: &mut TestAppContext) {
            let rig = Rig::new(cx);
            rig.apply(cx, ClientEvent::ChatsReplaced(vec![row("a", 2)]));
            rig.events();
            rig.redraws.set(0);
            let before = rig.store.read_with(cx, |s, _| {
                (s.chat(&ChatId("a".into())).cloned(), s.badge_count())
            });

            rig.apply(
                cx,
                ClientEvent::Incoming {
                    chat: ChatId("a".into()),
                    preview: preview("привет", 5),
                },
            );
            assert_eq!(
                rig.events(),
                [StoreEvent::Incoming {
                    chat: ChatId("a".into()),
                    preview: preview("привет", 5),
                }]
            );
            assert_eq!(rig.redraws.get(), 0, "no redraw");
            let after = rig.store.read_with(cx, |s, _| {
                (s.chat(&ChatId("a".into())).cloned(), s.badge_count())
            });
            assert_eq!(after, before, "no row, no unread counter");
        }

        #[gpui::test]
        fn an_arrival_for_a_chat_the_list_lacks_is_forwarded_and_adds_no_row(
            cx: &mut TestAppContext,
        ) {
            let rig = Rig::new(cx);
            rig.apply(
                cx,
                ClientEvent::Incoming {
                    chat: ChatId("new".into()),
                    preview: preview("hi", 1),
                },
            );
            assert_eq!(rig.events().len(), 1);
            rig.store
                .read_with(cx, |s, _| assert!(s.chat(&ChatId("new".into())).is_none()));
        }

        #[gpui::test]
        fn the_list_and_its_updates_never_emit_it(cx: &mut TestAppContext) {
            let rig = Rig::new(cx);
            rig.apply(cx, ClientEvent::ChatsReplaced(vec![row("a", 1)]));
            rig.apply(cx, ClientEvent::ChatUpdated(row("a", 2)));
            rig.apply(cx, ClientEvent::SignedOut);
            let events = rig.events();
            assert!(!events.is_empty());
            assert!(
                events
                    .iter()
                    .all(|e| !matches!(e, StoreEvent::Incoming { .. }))
            );
        }
    }

    mod user_card {
        use super::*;
        use gpui::{AppContext, Entity, Subscription, TestAppContext};
        use std::cell::RefCell;
        use std::rc::Rc;

        struct Rig {
            store: Entity<ChatStore>,
            commands: Receiver<Command>,
            events: Rc<RefCell<Vec<StoreEvent>>>,
            _client: Sender<ClientEvent>,
            _subscription: Subscription,
        }

        impl Rig {
            fn new(cx: &mut TestAppContext) -> Self {
                let (client, event_rx) = async_channel::unbounded();
                let (command_tx, commands) = async_channel::unbounded();
                let store = cx.new(|cx| ChatStore::new(event_rx, command_tx, cx));
                let events = Rc::new(RefCell::new(Vec::new()));
                let log = events.clone();
                let subscription = cx.update(|cx| {
                    cx.subscribe(&store, move |_, event: &StoreEvent, _| {
                        log.borrow_mut().push(event.clone())
                    })
                });
                Self {
                    store,
                    commands,
                    events,
                    _client: client,
                    _subscription: subscription,
                }
            }

            fn open(&self, cx: &mut TestAppContext, guid: &str) {
                let seed = seed(guid);
                self.store.update(cx, |s, cx| s.open_user_card(seed, cx));
            }

            fn reload(&self, cx: &mut TestAppContext) {
                self.store.update(cx, |s, cx| s.reload_user_card(cx));
            }

            fn close(&self, cx: &mut TestAppContext) {
                self.store.update(cx, |s, cx| s.close_user_card(cx));
            }

            fn apply(&self, cx: &mut TestAppContext, event: ClientEvent) {
                self.store.update(cx, |s, cx| s.apply(event, cx));
            }

            fn view(&self, cx: &mut TestAppContext) -> Option<UserCardView> {
                self.store
                    .read_with(cx, |s, _| s.user_card_state().cloned())
            }

            fn state(&self, cx: &mut TestAppContext) -> Option<UserCardState> {
                self.view(cx).map(|v| v.state)
            }

            /// The `LoadUserCard` commands sent since the last call, as `(guid, token)`.
            fn loads(&self) -> Vec<(String, u64)> {
                std::iter::from_fn(|| self.commands.try_recv().ok())
                    .filter_map(|c| match c {
                        Command::LoadUserCard { user, request } => Some((user.0, request)),
                        _ => None,
                    })
                    .collect()
            }

            fn commands(&self) -> Vec<Command> {
                std::iter::from_fn(|| self.commands.try_recv().ok()).collect()
            }

            fn take_events(&self) -> Vec<StoreEvent> {
                std::mem::take(&mut *self.events.borrow_mut())
            }
        }

        fn avatar(id: &str) -> Option<MediaRef> {
            Some(MediaRef {
                id: id.into(),
                kind: MediaKind::Avatar,
            })
        }

        fn seed(guid: &str) -> UserCardSeed {
            UserCardSeed {
                user: UserId(guid.into()),
                name: Some(format!("<name {guid}>")),
                avatar: avatar(&format!("seed-{guid}")),
            }
        }

        fn card(guid: &str) -> UserCard {
            UserCard {
                user: UserId(guid.into()),
                name: Some(format!("<server name {guid}>")),
                avatar: avatar(&format!("server-{guid}")),
                position: Some("<position>".into()),
                department: None,
                email: Some("<email>".into()),
                nickname: None,
                deleted: false,
                me: false,
            }
        }

        fn answer(guid: &str, request: u64) -> ClientEvent {
            ClientEvent::UserCard {
                request,
                card: card(guid),
            }
        }

        fn missing(guid: &str, request: u64) -> ClientEvent {
            ClientEvent::UserCardMissing {
                user: UserId(guid.into()),
                request,
            }
        }

        fn failed(guid: &str, request: u64, offline: bool) -> ClientEvent {
            ClientEvent::UserCardFailed {
                user: UserId(guid.into()),
                request,
                reason: "<reason>".into(),
                offline,
            }
        }

        #[gpui::test]
        fn opening_sends_one_command_with_a_new_token_and_loads(cx: &mut TestAppContext) {
            let rig = Rig::new(cx);
            assert_eq!(rig.view(cx), None);
            rig.open(cx, "a");
            assert_eq!(
                rig.view(cx),
                Some(UserCardView {
                    seed: seed("a"),
                    state: UserCardState::Loading,
                    generation: 1
                })
            );
            assert_eq!(rig.loads(), [("a".to_owned(), 1)]);
            assert_eq!(rig.take_events(), [StoreEvent::UserCard]);
        }

        #[gpui::test]
        fn the_awaited_answer_makes_the_card_ready_and_asks_for_the_servers_avatar(
            cx: &mut TestAppContext,
        ) {
            let rig = Rig::new(cx);
            rig.open(cx, "a");
            rig.commands();
            rig.take_events();
            rig.apply(cx, answer("a", 1));
            assert_eq!(rig.state(cx), Some(UserCardState::Ready(card("a"))));
            assert_eq!(rig.take_events(), [StoreEvent::UserCard]);
            assert_eq!(
                rig.commands(),
                [Command::FetchMedia(avatar("server-a").unwrap())]
            );
        }

        #[gpui::test]
        fn the_seeds_avatar_is_asked_for_once(cx: &mut TestAppContext) {
            let rig = Rig::new(cx);
            rig.open(cx, "a");
            rig.open(cx, "a");
            rig.reload(cx);
            let fetched = rig
                .commands()
                .into_iter()
                .filter(|c| matches!(c, Command::FetchMedia(_)))
                .collect::<Vec<_>>();
            assert_eq!(fetched, [Command::FetchMedia(avatar("seed-a").unwrap())]);
        }

        #[gpui::test]
        fn an_answer_for_another_person_another_token_or_a_settled_card_is_ignored(
            cx: &mut TestAppContext,
        ) {
            let rig = Rig::new(cx);
            rig.apply(cx, answer("a", 1));
            assert_eq!(rig.view(cx), None, "nothing is open");

            rig.open(cx, "a");
            rig.take_events();
            rig.apply(cx, answer("b", 1));
            rig.apply(cx, answer("a", 2));
            rig.apply(cx, missing("b", 1));
            rig.apply(cx, failed("a", 9, false));
            assert_eq!(rig.state(cx), Some(UserCardState::Loading));
            assert!(rig.take_events().is_empty());

            rig.apply(cx, answer("a", 1));
            rig.apply(cx, missing("a", 1));
            rig.apply(cx, failed("a", 1, true));
            assert_eq!(
                rig.state(cx),
                Some(UserCardState::Ready(card("a"))),
                "a second answer does not overwrite"
            );
        }

        #[gpui::test]
        fn open_close_reopen_sends_a_second_command_and_only_the_second_answer_counts(
            cx: &mut TestAppContext,
        ) {
            for first_arrives_last in [false, true] {
                let rig = Rig::new(cx);
                rig.open(cx, "a");
                rig.close(cx);
                rig.open(cx, "a");
                assert_eq!(rig.loads(), [("a".to_owned(), 1), ("a".to_owned(), 2)]);

                let (first, second) = (answer("a", 1), answer("a", 2));
                if first_arrives_last {
                    rig.apply(cx, second);
                    rig.apply(cx, first);
                } else {
                    rig.apply(cx, first);
                    assert_eq!(rig.state(cx), Some(UserCardState::Loading));
                    rig.apply(cx, second);
                }
                let view = rig.view(cx).unwrap();
                assert_eq!(view.state, UserCardState::Ready(card("a")));
                assert_eq!(view.generation, 2);
            }
        }

        #[gpui::test]
        fn missing_and_failed_are_states_and_a_retry_asks_again_with_a_new_token(
            cx: &mut TestAppContext,
        ) {
            let rig = Rig::new(cx);
            rig.open(cx, "a");
            rig.apply(cx, missing("a", 1));
            assert_eq!(rig.state(cx), Some(UserCardState::Missing));

            rig.reload(cx);
            assert_eq!(rig.state(cx), Some(UserCardState::Loading));
            rig.apply(cx, failed("a", 2, true));
            assert_eq!(
                rig.state(cx),
                Some(UserCardState::Failed {
                    reason: "<reason>".into(),
                    offline: true
                })
            );

            rig.loads();
            rig.reload(cx);
            assert_eq!(rig.loads(), [("a".to_owned(), 3)]);
            assert_eq!(
                rig.state(cx),
                Some(UserCardState::Loading),
                "nothing of the failure stays"
            );
            rig.apply(cx, failed("a", 2, true));
            assert_eq!(
                rig.state(cx),
                Some(UserCardState::Loading),
                "the answer to the earlier read is dropped"
            );
            rig.apply(cx, answer("a", 3));
            assert_eq!(rig.state(cx), Some(UserCardState::Ready(card("a"))));
        }

        #[gpui::test]
        fn a_reload_while_loading_supersedes_the_first_read(cx: &mut TestAppContext) {
            let rig = Rig::new(cx);
            rig.open(cx, "a");
            rig.reload(cx);
            assert_eq!(rig.loads(), [("a".to_owned(), 1), ("a".to_owned(), 2)]);
            rig.apply(cx, answer("a", 1));
            assert_eq!(rig.state(cx), Some(UserCardState::Loading));
            rig.apply(cx, answer("a", 2));
            assert_eq!(rig.state(cx), Some(UserCardState::Ready(card("a"))));
        }

        #[gpui::test]
        fn a_reload_without_a_card_sends_nothing(cx: &mut TestAppContext) {
            let rig = Rig::new(cx);
            rig.reload(cx);
            assert!(rig.commands().is_empty());
            assert!(rig.take_events().is_empty());
        }

        #[gpui::test]
        fn closing_drops_the_view_and_a_late_outcome_is_ignored(cx: &mut TestAppContext) {
            let rig = Rig::new(cx);
            rig.open(cx, "a");
            rig.take_events();
            rig.close(cx);
            assert_eq!(rig.view(cx), None);
            assert_eq!(rig.take_events(), [StoreEvent::UserCard]);
            rig.apply(cx, answer("a", 1));
            assert_eq!(rig.view(cx), None);
            rig.close(cx);
            assert!(rig.take_events().is_empty(), "closing nothing is no change");
        }

        #[gpui::test]
        fn reopening_the_same_person_goes_loading_and_keeps_nothing_of_the_earlier_card(
            cx: &mut TestAppContext,
        ) {
            let rig = Rig::new(cx);
            rig.open(cx, "a");
            rig.apply(cx, answer("a", 1));
            rig.open(cx, "a");
            let view = rig.view(cx).unwrap();
            assert_eq!(view.state, UserCardState::Loading);
            assert_eq!(view.generation, 2);
        }

        #[gpui::test]
        fn another_card_replaces_the_one_loading_and_the_old_answer_is_dropped(
            cx: &mut TestAppContext,
        ) {
            let rig = Rig::new(cx);
            rig.open(cx, "a");
            rig.open(cx, "b");
            rig.apply(cx, answer("a", 1));
            assert_eq!(rig.state(cx), Some(UserCardState::Loading));
            rig.apply(cx, answer("b", 2));
            assert_eq!(rig.state(cx), Some(UserCardState::Ready(card("b"))));
        }

        #[gpui::test]
        fn signing_out_and_switching_accounts_clear_the_card_and_tokens_keep_growing(
            cx: &mut TestAppContext,
        ) {
            let rig = Rig::new(cx);
            for event in [ClientEvent::SignedOut, ClientEvent::AccountSwitched] {
                rig.open(cx, "a");
                let token = rig.view(cx).unwrap().generation;
                rig.apply(cx, answer("a", token));
                rig.apply(cx, event);
                assert_eq!(rig.view(cx), None);
            }
            rig.open(cx, "a");
            assert_eq!(rig.view(cx).unwrap().generation, 3);
        }
    }

    // ---- the thread list (THREADS 3.3) ----

    mod threads {
        use super::*;
        use gpui::{AppContext, Entity, Subscription, TestAppContext};
        use std::cell::RefCell;
        use std::rc::Rc;

        fn tid(n: i64) -> ThreadId {
            ThreadId(format!("100/0/p_{}", 1_700_000_000_000_000 + n))
        }

        /// The `n` a thread id was made from.
        fn number(id: &ThreadId) -> i64 {
            id.0.rsplit('_').next().unwrap().parse::<i64>().unwrap() - 1_700_000_000_000_000
        }

        fn row(n: i64, last_ts: i64, unread: u32, muted: bool) -> ThreadSummary {
            ThreadSummary {
                id: tid(n),
                parent_chat: ChatId("0/0/p".into()),
                parent_chat_title: format!("Chat {n}"),
                parent: None,
                replies: unread + 1,
                unread,
                last_ts,
                last_seen_seq: 1,
                muted,
            }
        }

        fn titled(mut row: ThreadSummary, title: &str) -> ThreadSummary {
            row.parent_chat_title = title.into();
            row
        }

        fn parented(mut row: ThreadSummary, author: &str, text: &str) -> ThreadSummary {
            let mut parent = msg(row.last_ts, text);
            parent.chat = row.parent_chat.clone();
            parent.author_name = Some(author.into());
            row.parent = Some(parent);
            row
        }

        fn state(rows: Vec<ThreadSummary>) -> ThreadsState {
            ThreadsState {
                rows,
                ..Default::default()
            }
        }

        fn numbers(rows: &[&ThreadSummary]) -> Vec<i64> {
            rows.iter().map(|r| number(&r.id)).collect()
        }

        #[test]
        fn the_unread_total_sums_the_unread_replies_of_unmuted_threads() {
            let rows = vec![
                row(1, 10, 2, false),
                row(2, 20, 0, false),
                row(3, 30, 5, true),
                row(4, 40, 1, false),
            ];
            assert_eq!(state(rows).unread_total(), 3);
            assert_eq!(state(vec![]).unread_total(), 0);
            assert_eq!(state(vec![row(1, 1, 9, true)]).unread_total(), 0);
            assert_eq!(state(vec![row(1, 1, 0, false)]).unread_total(), 0);
        }

        #[test]
        fn the_unread_filter_keeps_unread_rows_muted_ones_included() {
            let list = state(vec![
                row(1, 40, 2, false),
                row(2, 30, 0, false),
                row(3, 20, 5, true),
                row(4, 10, 0, true),
            ]);
            assert_eq!(numbers(&list.visible("", ThreadFilter::All)), [1, 2, 3, 4]);
            assert_eq!(numbers(&list.visible("", ThreadFilter::Unread)), [1, 3]);
            assert_eq!(numbers(&list.visible("  ", ThreadFilter::Unread)), [1, 3]);
        }

        #[test]
        fn the_search_matches_the_parent_chat_author_and_text_ignoring_case() {
            let list = state(vec![
                parented(
                    titled(row(1, 50, 1, false), "Alpha"),
                    "Ann Lee",
                    "Deploy plan",
                ),
                parented(titled(row(2, 40, 0, false), "Beta"), "Bob", "lunch at noon"),
                titled(row(3, 30, 3, false), "Design review"),
                titled(row(4, 20, 0, false), "Релиз"),
            ]);
            let found = |query: &str| numbers(&list.visible(query, ThreadFilter::All));
            assert_eq!(found("ALPHA"), [1], "the parent chat's name");
            assert_eq!(found("ann lee"), [1], "the parent's author");
            assert_eq!(found("DEPLOY"), [1], "the parent's text");
            assert_eq!(found("  bob "), [2], "the query is trimmed");
            assert_eq!(found("NOON"), [2]);
            assert_eq!(
                found("design"),
                [3],
                "a row with no parent matches by its chat"
            );
            assert_eq!(found("РЕЛИЗ"), [4], "case folding is not ASCII only");
            assert_eq!(found("nothing like it"), Vec::<i64>::new());
            // The filter and the query both apply.
            assert_eq!(numbers(&list.visible("e", ThreadFilter::Unread)), [1, 3]);
        }

        struct Rig {
            store: Entity<ChatStore>,
            commands: Receiver<Command>,
            events: Rc<RefCell<Vec<StoreEvent>>>,
            _client: Sender<ClientEvent>,
            _subscription: Subscription,
        }

        impl Rig {
            fn new(cx: &mut TestAppContext) -> Self {
                let (client, event_rx) = async_channel::unbounded();
                let (command_tx, commands) = async_channel::unbounded();
                let store = cx.new(|cx| ChatStore::new(event_rx, command_tx, cx));
                let events = Rc::new(RefCell::new(Vec::new()));
                let log = events.clone();
                let subscription = cx.update(|cx| {
                    cx.subscribe(&store, move |_, event: &StoreEvent, _| {
                        log.borrow_mut().push(event.clone())
                    })
                });
                Self {
                    store,
                    commands,
                    events,
                    _client: client,
                    _subscription: subscription,
                }
            }

            fn apply(&self, cx: &mut TestAppContext, event: ClientEvent) {
                self.store.update(cx, |s, cx| s.apply(event, cx));
            }

            fn commands(&self) -> Vec<Command> {
                std::iter::from_fn(|| self.commands.try_recv().ok()).collect()
            }

            fn take_events(&self) -> Vec<StoreEvent> {
                std::mem::take(&mut *self.events.borrow_mut())
            }

            fn order(&self, cx: &mut TestAppContext) -> Vec<i64> {
                self.store.read_with(cx, |s, _| {
                    s.threads().rows.iter().map(|r| number(&r.id)).collect()
                })
            }

            fn rows(&self, cx: &mut TestAppContext) -> Vec<ThreadSummary> {
                self.store.read_with(cx, |s, _| s.threads().rows.clone())
            }

            /// The thread `n` with the messages 1 and 2 loaded.
            fn open_thread_page(&self, cx: &mut TestAppContext, n: i64) {
                let chunk = HistoryChunk {
                    chat: thread_chat(n),
                    messages: vec![reply(n, 1, "a"), reply(n, 2, "b")],
                    reached_start: true,
                    replaces: None,
                    payloads: vec![],
                };
                self.apply(cx, ClientEvent::History(chunk));
            }

            fn messages(&self, cx: &mut TestAppContext, chat: &ChatId) -> Vec<Message> {
                self.store.read_with(cx, |s, _| {
                    s.timeline(chat)
                        .map(|t| t.messages.clone())
                        .unwrap_or_default()
                })
            }
        }

        /// A thread's id as the chat id its messages and pages go under.
        fn thread_chat(n: i64) -> ChatId {
            ChatId(tid(n).0)
        }

        fn reply(n: i64, ts: i64, text: &str) -> Message {
            let mut message = msg(ts, text);
            message.chat = thread_chat(n);
            message
        }

        fn thread_message(n: i64, message: Message) -> ClientEvent {
            ClientEvent::ThreadMessage {
                thread: tid(n),
                message,
            }
        }

        #[gpui::test]
        fn the_list_holds_the_rows_newest_reply_first_and_an_update_replaces_in_place(
            cx: &mut TestAppContext,
        ) {
            let rig = Rig::new(cx);
            assert!(rig.store.read_with(cx, |s, _| !s.threads().loaded));
            let list = vec![
                row(1, 10, 0, false),
                row(2, 30, 0, false),
                row(3, 20, 0, false),
            ];
            rig.apply(cx, ClientEvent::Threads(list));
            assert_eq!(rig.order(cx), [2, 3, 1]);
            assert!(rig.store.read_with(cx, |s, _| s.threads().loaded));

            // A reply makes the thread the newest: it moves to the front, none is added.
            rig.apply(cx, ClientEvent::ThreadUpdated(row(1, 40, 3, false)));
            assert_eq!(rig.order(cx), [1, 2, 3]);
            assert_eq!(rig.rows(cx)[0], row(1, 40, 3, false));

            // A change that keeps the time keeps the place.
            rig.apply(cx, ClientEvent::ThreadUpdated(row(2, 30, 7, true)));
            assert_eq!(rig.order(cx), [1, 2, 3]);
            assert_eq!(rig.rows(cx)[1], row(2, 30, 7, true));
        }

        #[gpui::test]
        fn equal_times_keep_a_stable_order(cx: &mut TestAppContext) {
            let rig = Rig::new(cx);
            rig.apply(
                cx,
                ClientEvent::Threads(vec![row(3, 10, 0, false), row(1, 10, 0, false)]),
            );
            assert_eq!(rig.order(cx), [1, 3]);
            rig.apply(cx, ClientEvent::ThreadUpdated(row(3, 10, 1, false)));
            assert_eq!(rig.order(cx), [1, 3]);
        }

        #[gpui::test]
        fn an_update_of_a_row_the_list_does_not_hold_joins_it_and_a_new_list_replaces_all(
            cx: &mut TestAppContext,
        ) {
            let rig = Rig::new(cx);
            rig.apply(cx, ClientEvent::Threads(vec![row(1, 10, 0, false)]));
            rig.apply(cx, ClientEvent::ThreadUpdated(row(2, 20, 1, false)));
            assert_eq!(rig.order(cx), [2, 1]);

            rig.apply(cx, ClientEvent::Threads(vec![row(3, 5, 0, false)]));
            assert_eq!(rig.order(cx), [3], "the core's list is the whole list");
        }

        #[gpui::test]
        fn a_thread_message_appends_edits_in_place_and_is_deleted_like_a_chat_message(
            cx: &mut TestAppContext,
        ) {
            let rig = Rig::new(cx);
            rig.open_thread_page(cx, 1);
            rig.take_events();
            let thread = thread_chat(1);
            let timeline = |change| StoreEvent::Timeline {
                chat: thread.clone(),
                change,
            };
            let delta = |appended, touched| {
                timeline(TimelineChange::Delta {
                    prepended: 0,
                    appended,
                    touched,
                })
            };

            rig.apply(cx, thread_message(1, reply(1, 3, "c")));
            assert_eq!(rig.take_events(), [delta(1, vec![])]);
            let stamps = |ms: &[Message]| ms.iter().map(|m| m.timestamp).collect::<Vec<_>>();
            assert_eq!(stamps(&rig.messages(cx, &thread)), [1, 2, 3]);

            let mut edited = reply(1, 2, "B");
            edited.edited = true;
            rig.apply(cx, thread_message(1, edited));
            assert_eq!(rig.take_events(), [delta(0, vec![1])]);
            let messages = rig.messages(cx, &thread);
            assert_eq!(messages[1].body, MessageBody::Text("B".into()));
            assert!(messages[1].edited);
            assert_eq!(messages.len(), 3);

            // The same message again: nothing changes, nothing is emitted.
            rig.apply(cx, thread_message(1, messages[1].clone()));
            assert!(rig.take_events().is_empty());

            // A deletion arrives as the message with its placeholder body.
            let mut gone = reply(1, 3, "c");
            gone.body = MessageBody::Deleted;
            rig.apply(cx, thread_message(1, gone));
            assert_eq!(rig.take_events(), [delta(0, vec![2])]);
            assert_eq!(rig.messages(cx, &thread)[2].body, MessageBody::Deleted);
        }

        #[gpui::test]
        fn a_message_of_a_thread_that_is_not_loaded_makes_up_no_timeline(cx: &mut TestAppContext) {
            let rig = Rig::new(cx);
            rig.apply(cx, thread_message(1, reply(1, 3, "c")));
            assert!(rig.take_events().is_empty());
            assert!(
                rig.store
                    .read_with(cx, |s, _| s.timeline(&thread_chat(1)).is_none())
            );
        }

        fn chat_row(tag: &str, unread: u32, muted: bool) -> ChatSummary {
            ChatSummary {
                id: ChatId(tag.into()),
                kind: ChatKind::Group,
                title: format!("chat {tag}"),
                avatar: None,
                last_message: None,
                unread,
                muted,
                pinned_rank: None,
                partner: None,
                pinned_message: None,
                pin_action_ts: None,
                description: None,
                rights: Default::default(),
                meeting: None,
            }
        }

        #[gpui::test]
        fn nothing_of_the_thread_list_reaches_the_chat_list_or_the_badge(cx: &mut TestAppContext) {
            let rig = Rig::new(cx);
            let chat = ChatId("a".into());
            rig.apply(
                cx,
                ClientEvent::ChatsReplaced(vec![chat_row("a", 3, false), chat_row("m", 50, true)]),
            );
            rig.apply(
                cx,
                ClientEvent::History(HistoryChunk {
                    chat: chat.clone(),
                    messages: vec![msg(1, "x")],
                    reached_start: true,
                    replaces: None,
                    payloads: vec![],
                }),
            );
            let snapshot = |cx: &mut TestAppContext| {
                rig.store.read_with(cx, |s, _| {
                    (
                        s.visible_chats("", ChatFilter::All)
                            .iter()
                            .map(|c| (c.id.clone(), c.unread, c.last_message.clone()))
                            .collect::<Vec<_>>(),
                        s.chat_count(),
                        s.badge_count(),
                        s.timeline(&ChatId("a".into()))
                            .map(|t| t.messages.clone())
                            .unwrap_or_default(),
                    )
                })
            };
            let before = snapshot(cx);
            assert_eq!((before.1, before.2), (2, 3));

            rig.open_thread_page(cx, 1);
            rig.apply(
                cx,
                ClientEvent::Threads(vec![row(1, 10, 4, false), row(2, 5, 9, false)]),
            );
            rig.apply(cx, ClientEvent::ThreadUpdated(row(1, 20, 5, false)));
            rig.apply(cx, thread_message(1, reply(1, 3, "new")));
            rig.apply(cx, ClientEvent::ThreadsFailed);
            assert_eq!(snapshot(cx), before);
        }

        #[gpui::test]
        fn a_failed_load_sets_the_error_and_a_request_or_a_list_clears_it(cx: &mut TestAppContext) {
            let rig = Rig::new(cx);
            rig.apply(cx, ClientEvent::ThreadsFailed);
            let (loaded, error) = rig
                .store
                .read_with(cx, |s, _| (s.threads().loaded, s.threads().error));
            assert_eq!((loaded, error), (false, true));

            rig.store.update(cx, |s, cx| s.load_threads(cx));
            assert_eq!(rig.commands(), [Command::LoadThreads]);
            assert!(rig.store.read_with(cx, |s, _| !s.threads().error));

            rig.apply(cx, ClientEvent::ThreadsFailed);
            rig.apply(cx, ClientEvent::Threads(vec![row(1, 10, 0, false)]));
            assert!(rig.store.read_with(cx, |s, _| !s.threads().error));

            // A list already shown stays when a later load fails.
            rig.apply(cx, ClientEvent::ThreadsFailed);
            assert_eq!(rig.order(cx), [1]);
            assert!(rig.store.read_with(cx, |s, _| s.threads().error));
        }

        #[gpui::test]
        fn the_start_up_request_is_one_load_threads_that_no_chat_list_adds_to(
            cx: &mut TestAppContext,
        ) {
            // With no chat cached the first list may never come: the request does not wait for it.
            let rig = Rig::new(cx);
            assert!(rig.commands().is_empty());
            rig.store.update(cx, |s, _| s.ask_threads());
            assert_eq!(rig.commands(), [Command::LoadThreads]);
            assert!(rig.store.read_with(cx, |s, _| !s.threads().loaded));

            rig.apply(
                cx,
                ClientEvent::ChatsReplaced(vec![chat_row("a", 0, false)]),
            );
            rig.apply(cx, ClientEvent::Threads(vec![row(1, 10, 2, false)]));
            assert!(rig.commands().is_empty(), "a chat list asks nothing");
            assert_eq!(
                rig.store.read_with(cx, |s, _| s.threads().unread_total()),
                2
            );
        }

        #[gpui::test]
        fn opening_a_thread_asks_the_core_once_and_closing_it_opens_the_selected_chat_again(
            cx: &mut TestAppContext,
        ) {
            let rig = Rig::new(cx);
            let chat = ChatId("a".into());
            rig.apply(
                cx,
                ClientEvent::ChatsReplaced(vec![chat_row("a", 0, false)]),
            );
            rig.store.update(cx, |s, cx| s.select(chat.clone(), cx));
            assert_eq!(rig.commands(), [Command::OpenChat(chat.clone())]);

            rig.store.update(cx, |s, cx| s.select_thread(tid(1), cx));
            assert_eq!(rig.commands(), [Command::OpenThread(tid(1))]);
            rig.store.update(cx, |s, cx| s.select_thread(tid(1), cx));
            assert!(
                rig.commands().is_empty(),
                "the same thread is not asked twice"
            );
            let (thread, selected) = rig.store.read_with(cx, |s, _| {
                (s.selected_thread().cloned(), s.selected().cloned())
            });
            assert_eq!((thread, selected), (Some(tid(1)), Some(chat.clone())));

            rig.store.update(cx, |s, cx| s.close_thread(cx));
            assert_eq!(rig.commands(), [Command::OpenChat(chat)]);
            assert!(
                rig.store
                    .read_with(cx, |s, _| s.selected_thread().is_none())
            );
            rig.store.update(cx, |s, cx| s.close_thread(cx));
            assert!(rig.commands().is_empty());

            // With no chat selected there is nothing to go back to: the core is told so.
            let rig = Rig::new(cx);
            rig.store.update(cx, |s, cx| s.select_thread(tid(2), cx));
            rig.store.update(cx, |s, cx| s.close_thread(cx));
            assert_eq!(
                rig.commands(),
                [Command::OpenThread(tid(2)), Command::CloseThread]
            );
        }

        #[gpui::test]
        fn selecting_the_selected_chat_while_a_thread_is_open_opens_it_in_the_core_again(
            cx: &mut TestAppContext,
        ) {
            let rig = Rig::new(cx);
            let chat = ChatId("a".into());
            rig.apply(
                cx,
                ClientEvent::ChatsReplaced(vec![chat_row("a", 0, false)]),
            );
            rig.store.update(cx, |s, cx| s.select(chat.clone(), cx));
            rig.store.update(cx, |s, cx| s.select_thread(tid(1), cx));
            rig.commands();

            rig.store.update(cx, |s, cx| s.select(chat.clone(), cx));
            assert_eq!(rig.commands(), [Command::OpenChat(chat)]);
            assert!(
                rig.store
                    .read_with(cx, |s, _| s.selected_thread().is_none())
            );
        }

        #[gpui::test]
        fn sign_out_and_account_switch_forget_the_threads(cx: &mut TestAppContext) {
            let rig = Rig::new(cx);
            for event in [ClientEvent::SignedOut, ClientEvent::AccountSwitched] {
                rig.apply(cx, ClientEvent::Threads(vec![row(1, 10, 2, false)]));
                rig.open_thread_page(cx, 1);
                rig.store.update(cx, |s, cx| s.select_thread(tid(1), cx));
                rig.apply(cx, event);
                assert!(rig.rows(cx).is_empty());
                let (loaded, error, open, timeline) = rig.store.read_with(cx, |s, _| {
                    (
                        s.threads().loaded,
                        s.threads().error,
                        s.selected_thread().cloned(),
                        s.timeline(&thread_chat(1)).is_some(),
                    )
                });
                assert_eq!((loaded, error, open, timeline), (false, false, None, false));
            }
        }
    }
}
