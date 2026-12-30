//! Headless UI tests: the real `ChatStore` and `Desktop` driven through channels, inspected via debug bounds.

use crate::alerts::fake::{self as alerts_fake, NotifierCall};
use crate::alerts::{Notification, Permission};
use crate::desktop::{
    AccountMenu, CopySelection, Desktop, Dismiss, Preview, Search, SelectAllText, ToggleLog,
    ViewerNext, ViewerPrev, chat_preview,
};
use crate::format::{Clock, fit_thumbnail};
use crate::logging::{LogBuffer, LogLine};
use crate::new_chat::Mode;
use crate::player::fake::{self, Fake};
use crate::search_results::StatusLine;
use crate::store::{
    ChatFilter, ChatStore, DownloadState, MESSAGE_GONE, REACTORS_REFRESH_DELAY, ReactorsState,
    SEARCH_DEBOUNCE, SearchStatus, SessionState,
};
use crate::timeline::{clamp_rows, gallery_columns};
use async_channel::{Receiver, Sender};
use bt_chat_core::model::*;
use bt_chat_core::reactions::{KNOWN, ReactionCode, ReactionCount, Reactions};
use gpui::{
    AppContext, Bounds, ClipboardItem, Context, Entity, KeyBinding, ListState, Modifiers,
    MouseButton, MouseDownEvent, Pixels, Point, ScrollDelta, ScrollWheelEvent, TestAppContext,
    VisualTestContext, point, px, size,
};
use std::ops::Range;
use std::path::PathBuf;
use std::time::Duration;

mod common_chats;
mod own_status;
mod presence_chain;
mod status_form;
mod user_card_presence;

const PNG_1X1: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4,
    0x89, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0xf8, 0xcf, 0xc0, 0xf0,
    0x1f, 0x00, 0x05, 0x00, 0x01, 0xff, 0x89, 0x99, 0x3d, 0x1d, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45,
    0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

/// Fixture message `i` has timestamp `i` microseconds, so its debug selectors (`msg-<ts>`) can be literals:
/// `debug_bounds` only takes `&'static str`.
fn ts(i: i64) -> MessageTs {
    i
}

/// The server's sequence number of fixture message `i`.
fn seq_of(i: i64) -> i64 {
    1000 + i
}

macro_rules! msg {
    ($ts:literal) => {
        concat!("msg-", $ts)
    };
    ($ts:literal, $part:literal) => {
        concat!("msg-", $ts, "-", $part)
    };
}

macro_rules! row {
    ($id:literal) => {
        concat!("chat-", $id, "-row")
    };
}

macro_rules! part {
    ($id:literal, $part:literal) => {
        concat!("chat-", $id, "-", $part)
    };
}

mod threads_read;

fn chat(id: &str, kind: ChatKind, title: &str, last: Option<i64>) -> ChatSummary {
    ChatSummary {
        id: ChatId(id.into()),
        kind,
        title: title.into(),
        avatar: None,
        last_message: last.map(|i| MessagePreview {
            author: None,
            text: format!("превью {i}"),
            timestamp: ts(i),
        }),
        unread: 0,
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

fn message(chat: &str, i: i64, author: &str, outgoing: bool, body: MessageBody) -> Message {
    Message {
        chat: ChatId(chat.into()),
        timestamp: ts(i),
        author: UserId(author.into()),
        author_name: Some(author.to_uppercase()),
        author_avatar: None,
        outgoing,
        body,
        edited: false,
        reply_to: None,
        forwarded_from: None,
        delivery: bt_chat_core::model::Delivery::Sent,
        reactions: Default::default(),
        important: false,
        seq: Some(seq_of(i)),
        thread: None,
    }
}

fn text(chat_id: &str, i: i64) -> Message {
    message(
        chat_id,
        i,
        "alice",
        false,
        MessageBody::Text(format!("сообщение {i}")),
    )
}

fn chunk(chat_id: &str, range: std::ops::RangeInclusive<i64>, reached_start: bool) -> ClientEvent {
    ClientEvent::History(HistoryChunk {
        chat: ChatId(chat_id.into()),
        messages: range.map(|i| text(chat_id, i)).collect(),
        reached_start,
        replaces: None,
        payloads: Vec::new(),
    })
}

fn history(chat_id: &str, messages: Vec<Message>, reached_start: bool) -> ClientEvent {
    ClientEvent::History(HistoryChunk {
        chat: ChatId(chat_id.into()),
        messages,
        reached_start,
        replaces: None,
        payloads: Vec::new(),
    })
}

fn media(id: &str, kind: MediaKind) -> MediaRef {
    MediaRef {
        id: id.into(),
        kind,
    }
}

struct Harness {
    events: Sender<ClientEvent>,
    commands: Receiver<Command>,
    store: Entity<ChatStore>,
    desktop: Entity<Desktop>,
    /// The script of the registered audio output.
    fake: Fake,
    /// The script of the registered Dock badge.
    alerts: alerts_fake::Fake,
}

fn harness(cx: &mut TestAppContext) -> (Harness, &mut VisualTestContext) {
    harness_with(cx, vec![], |_, _| {})
}

/// Marks that the app's key bindings are installed in this test app.
struct KeysBound;

impl gpui::Global for KeysBound {}

/// `debug_bounds` entries are never removed once painted, so "not shown" is only meaningful in a window
/// that never painted the element: tests of absence start from `events` and `setup` applied before the first frame.
fn harness_with(
    cx: &mut TestAppContext,
    events: Vec<ClientEvent>,
    setup: impl FnOnce(&mut Desktop, &mut Context<Desktop>) + 'static,
) -> (Harness, &mut VisualTestContext) {
    build_harness(cx, events, setup, AlertsSetup::Full)
}

/// What the app registers as its `AlertsFactory`.
#[derive(Clone, Copy)]
enum AlertsSetup {
    /// No factory: the app has no alerts.
    None,
    /// A badge and a notifier.
    Full,
    /// A badge only: a process that cannot show notifications.
    BadgeOnly,
}

fn build_harness(
    cx: &mut TestAppContext,
    events: Vec<ClientEvent>,
    setup: impl FnOnce(&mut Desktop, &mut Context<Desktop>) + 'static,
    alerts_setup: AlertsSetup,
) -> (Harness, &mut VisualTestContext) {
    let fake = fake::reset();
    cx.update(fake::install);
    let alerts = alerts_fake::reset();
    match alerts_setup {
        AlertsSetup::None => {}
        AlertsSetup::Full => cx.update(alerts_fake::install),
        AlertsSetup::BadgeOnly => cx.update(alerts_fake::install_without_notifier),
    }
    cx.update(|cx| {
        if !cx.has_global::<KeysBound>() {
            crate::input::bind(cx);
            cx.bind_keys([
                KeyBinding::new("escape", Dismiss, Some("BlazingTelesram")),
                KeyBinding::new("secondary-c", CopySelection, Some("BlazingTelesram")),
                KeyBinding::new("secondary-a", SelectAllText, Some("BlazingTelesram")),
                KeyBinding::new("left", ViewerPrev, Some("BlazingTelesram")),
                KeyBinding::new("right", ViewerNext, Some("BlazingTelesram")),
            ]);
            cx.set_global(KeysBound);
        }
    });
    let (events_tx, event_rx) = async_channel::unbounded();
    let (command_tx, commands) = async_channel::unbounded();
    let store = cx.new(|cx| ChatStore::new(event_rx, command_tx, cx));
    for event in events {
        store.update(cx, |s, cx| s.apply(event, cx));
    }
    let clock = Clock::fixed(ts(10_000), 0);
    let (desktop, vcx) = cx.add_window_view({
        let store = store.clone();
        move |window, cx| {
            let mut desktop = Desktop::new(store, clock, window, cx);
            setup(&mut desktop, cx);
            desktop
        }
    });
    vcx.simulate_resize(size(px(1200.), px(1400.)));
    (
        Harness {
            events: events_tx,
            commands,
            store,
            desktop,
            fake,
            alerts,
        },
        vcx,
    )
}

impl Harness {
    fn feed(&self, cx: &mut VisualTestContext, events: impl IntoIterator<Item = ClientEvent>) {
        for event in events {
            self.events.try_send(event).unwrap();
        }
        cx.run_until_parked();
    }

    fn commands(&self) -> Vec<Command> {
        std::iter::from_fn(|| self.commands.try_recv().ok()).collect()
    }

    fn list(&self, cx: &mut VisualTestContext) -> ListState {
        self.desktop
            .read_with(cx, |d, _| d.list_state().expect("a chat is open").clone())
    }
}

fn bounds(cx: &mut VisualTestContext, selector: &'static str) -> Option<Bounds<Pixels>> {
    cx.debug_bounds(selector)
}

fn shown(cx: &mut VisualTestContext, selector: &'static str) -> bool {
    bounds(cx, selector).is_some()
}

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let b = bounds(cx, selector).unwrap_or_else(|| panic!("{selector} is not on screen"));
    cx.simulate_click(b.center(), Modifiers::none());
}

fn scroll(cx: &mut VisualTestContext, dy: f32) {
    let b = bounds(cx, "timeline").expect("timeline is on screen");
    cx.simulate_event(ScrollWheelEvent {
        position: b.center(),
        delta: ScrollDelta::Pixels(point(px(0.), px(dy))),
        ..Default::default()
    });
}

fn y(cx: &mut VisualTestContext, selector: &'static str) -> f32 {
    f32::from(
        bounds(cx, selector)
            .unwrap_or_else(|| panic!("{selector} is not on screen"))
            .origin
            .y,
    )
}

fn scroll_to_top(h: &Harness, cx: &mut VisualTestContext) {
    // Unmeasured items above the viewport have no height yet, so one wheel burst may stop short.
    for _ in 0..10 {
        scroll(cx, 1_000_000.);
        cx.run_until_parked();
        if h.list(cx).logical_scroll_top().item_ix == 0 {
            return;
        }
    }
    panic!("could not reach the top of the timeline");
}

fn loading_older(h: &Harness, cx: &mut VisualTestContext, chat: &str) -> bool {
    h.store.read_with(cx, |s, _| {
        s.timeline(&ChatId(chat.into())).unwrap().loading_older
    })
}

// ---- 6.1 store ----

#[gpui::test]
fn store_applies_events_and_issues_commands(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    h.store.read_with(cx, |s, _| {
        assert!(!s.chats_loaded());
        assert_eq!(s.connection(), ConnectionState::Connecting);
    });

    let mut a = chat("a", ChatKind::Private, "Анна", Some(1));
    a.avatar = Some(media("av-a", MediaKind::Avatar));
    h.feed(
        cx,
        [ClientEvent::ChatsReplaced(vec![
            a.clone(),
            chat("b", ChatKind::Group, "Группа", None),
        ])],
    );
    h.feed(
        cx,
        [
            ClientEvent::ChatUpdated(a),
            ClientEvent::Connection(ConnectionState::Online),
        ],
    );
    h.store.read_with(cx, |s, _| {
        assert!(s.chats_loaded());
        assert_eq!(s.chat_count(), 2);
        assert_eq!(s.connection(), ConnectionState::Online);
    });
    assert_eq!(
        h.commands(),
        [Command::FetchMedia(media("av-a", MediaKind::Avatar))],
        "avatar requested once"
    );

    h.store.update(cx, |s, cx| s.select(ChatId("b".into()), cx));
    h.store.update(cx, |s, cx| s.select(ChatId("b".into()), cx));
    assert_eq!(h.commands(), [Command::OpenChat(ChatId("b".into()))]);

    h.feed(cx, [chunk("b", 1..=3, true)]);
    let mut edited = text("b", 2);
    edited.edited = true;
    h.feed(
        cx,
        [
            ClientEvent::MessageUpserted(text("b", 4)),
            ClientEvent::MessageUpserted(edited),
            ClientEvent::MessageDeleted {
                chat: ChatId("b".into()),
                timestamp: ts(1),
            },
            // Never opened: ignored.
            ClientEvent::MessageUpserted(text("a", 9)),
        ],
    );
    h.store.read_with(cx, |s, _| {
        let tl = s.timeline(&ChatId("b".into())).unwrap();
        assert_eq!(
            tl.messages.iter().map(|m| m.timestamp).collect::<Vec<_>>(),
            [1, 2, 3, 4]
        );
        assert_eq!(tl.messages[0].body, MessageBody::Deleted);
        assert!(tl.messages[1].edited);
        assert!(s.timeline(&ChatId("a".into())).is_none());
    });

    let path = PathBuf::from("/tmp/av-a.png");
    h.feed(
        cx,
        [ClientEvent::MediaReady {
            media: media("av-a", MediaKind::Avatar),
            path: path.clone(),
        }],
    );
    h.store.read_with(cx, |s, _| {
        assert_eq!(
            s.media_path(&media("av-a", MediaKind::Avatar)),
            Some(path.as_path())
        );
    });

    h.feed(cx, [ClientEvent::SessionExpired]);
    h.store
        .read_with(cx, |s, _| assert_eq!(s.session(), SessionState::Expired));
    h.feed(cx, [ClientEvent::SignedOut]);
    h.store.read_with(cx, |s, _| {
        assert_eq!(s.session(), SessionState::SignedOut);
        assert_eq!(s.chat_count(), 0);
        assert!(s.selected().is_none());
    });
    assert!(h.commands().is_empty(), "nothing else was sent");
}

#[gpui::test]
fn unavailable_media_is_requested_again_on_the_next_refresh(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    let avatar = media("deleted_user", MediaKind::Avatar);
    let mut a = chat("a", ChatKind::Private, "Анна", None);
    a.avatar = Some(avatar.clone());
    h.feed(cx, [ClientEvent::ChatsReplaced(vec![a.clone()])]);
    assert_eq!(h.commands(), [Command::FetchMedia(avatar.clone())]);
    h.feed(cx, [ClientEvent::ChatsReplaced(vec![a.clone()])]);
    assert!(h.commands().is_empty(), "still in flight");

    h.feed(cx, [ClientEvent::MediaUnavailable(avatar.clone())]);
    assert!(
        h.commands().is_empty(),
        "no retry loop: waits for the next refresh"
    );
    h.feed(cx, [ClientEvent::ChatUpdated(a)]);
    assert_eq!(h.commands(), [Command::FetchMedia(avatar)]);
}

#[gpui::test]
fn catch_up_drops_messages_deleted_beyond_the_returned_span(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    h.store.update(cx, |s, cx| s.select(ChatId("b".into()), cx));
    h.feed(cx, [chunk("b", 1..=3, true)]);
    let stamps = |h: &Harness, cx: &mut VisualTestContext| {
        h.store.read_with(cx, |s, _| {
            s.timeline(&ChatId("b".into()))
                .unwrap()
                .messages
                .iter()
                .map(|m| m.timestamp)
                .collect::<Vec<_>>()
        })
    };
    // Messages 2 and 3 were deleted while offline; the core replaced everything from 1 on.
    let catch_up = |messages, replaces| {
        ClientEvent::History(HistoryChunk {
            chat: ChatId("b".into()),
            messages,
            reached_start: false,
            replaces,
            payloads: Vec::new(),
        })
    };
    h.feed(
        cx,
        [catch_up(vec![text("b", 1)], Some((Some(ts(1)), None)))],
    );
    assert_eq!(stamps(&h, cx), [ts(1)]);
    // An empty chunk that replaced the whole history clears it.
    h.feed(cx, [catch_up(vec![], Some((None, None)))]);
    assert!(stamps(&h, cx).is_empty());
}

#[gpui::test]
fn replacement_over_a_gap_reopens_older_loading(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    let b = ChatId("b".into());
    h.store.update(cx, |s, cx| s.select(b.clone(), cx));
    h.feed(cx, [chunk("b", 1..=2, true)]);
    assert!(
        h.commands()
            .iter()
            .all(|c| !matches!(c, Command::LoadOlder { .. })),
        "start known: no paging"
    );
    // The core dropped the cached history: the new chunk does not reach the start, so the
    // short timeline pages backwards again.
    h.feed(
        cx,
        [ClientEvent::History(HistoryChunk {
            chat: b.clone(),
            messages: vec![text("b", 5), text("b", 6)],
            reached_start: false,
            replaces: Some((None, None)),
            payloads: Vec::new(),
        })],
    );
    assert!(h.commands().contains(&Command::LoadOlder {
        chat: b,
        before: ts(5)
    }));
}

// ---- 6.2 chat list ----

#[gpui::test]
fn empty_account_shows_empty_state(cx: &mut TestAppContext) {
    let list_or_empty = |cx: &mut TestAppContext, events: Vec<ClientEvent>| {
        let (_h, cx) = harness_with(cx, events, |_, _| {});
        (shown(cx, "chat-list"), shown(cx, "chat-list-empty"))
    };
    assert_eq!(
        list_or_empty(cx, vec![]),
        (false, true),
        "placeholder while loading"
    );
    assert_eq!(
        list_or_empty(cx, vec![ClientEvent::ChatsReplaced(vec![])]),
        (false, true)
    );
    let one = vec![ClientEvent::ChatsReplaced(vec![chat(
        "a",
        ChatKind::Private,
        "Анна",
        Some(1),
    )])];
    assert_eq!(list_or_empty(cx, one), (true, false));
}

#[gpui::test]
fn rows_show_avatar_badges_and_markers(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    let mut loud = chat("loud", ChatKind::Private, "Анна Петрова", Some(2));
    loud.unread = 3;
    loud.avatar = Some(media("av-loud", MediaKind::Avatar));
    let mut quiet = chat("quiet", ChatKind::Group, "Команда", Some(1));
    quiet.unread = 120;
    quiet.muted = true;
    quiet.pinned_rank = Some(0);
    let plain = chat("plain", ChatKind::Channel, "Новости", None);
    h.feed(cx, [ClientEvent::ChatsReplaced(vec![loud, quiet, plain])]);

    assert!(shown(cx, part!("loud", "badge")));
    assert!(!shown(cx, part!("loud", "badge-muted")));
    assert!(!shown(cx, part!("loud", "muted")));
    assert!(!shown(cx, part!("loud", "pinned")));
    assert!(shown(cx, part!("quiet", "badge-muted")));
    assert!(shown(cx, part!("quiet", "muted")));
    assert!(shown(cx, part!("quiet", "pinned")));
    assert!(!shown(cx, part!("plain", "badge")));
    assert!(!shown(cx, part!("plain", "badge-muted")));

    // Initials until the image arrives.
    assert!(shown(cx, part!("loud", "avatar-initials")));
    assert!(shown(cx, part!("plain", "avatar-initials")));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("loud.png");
    std::fs::write(&path, PNG_1X1).unwrap();
    h.feed(
        cx,
        [ClientEvent::MediaReady {
            media: media("av-loud", MediaKind::Avatar),
            path,
        }],
    );
    assert!(shown(cx, part!("loud", "avatar-image")));
    assert!(!shown(cx, part!("loud", "avatar-initials")));
    assert!(shown(cx, part!("plain", "avatar-initials")));
}

#[gpui::test]
fn rows_are_ordered_and_reorder_on_activity(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    let mut pinned_second = chat("c", ChatKind::Private, "C", Some(20));
    pinned_second.pinned_rank = Some(1);
    let mut pinned_first = chat("d", ChatKind::Private, "D", Some(5));
    pinned_first.pinned_rank = Some(0);
    h.feed(
        cx,
        [ClientEvent::ChatsReplaced(vec![
            chat("a", ChatKind::Private, "A", Some(10)),
            chat("b", ChatKind::Private, "B", Some(30)),
            pinned_second,
            pinned_first,
        ])],
    );
    let order = |cx: &mut VisualTestContext| {
        let mut rows = [
            ('a', y(cx, row!("a"))),
            ('b', y(cx, row!("b"))),
            ('c', y(cx, row!("c"))),
            ('d', y(cx, row!("d"))),
        ];
        rows.sort_by(|l, r| l.1.total_cmp(&r.1));
        rows.into_iter().map(|(id, _)| id).collect::<String>()
    };
    assert_eq!(order(cx), "dcba");

    h.feed(
        cx,
        [ClientEvent::ChatUpdated(chat(
            "a",
            ChatKind::Private,
            "A",
            Some(40),
        ))],
    );
    assert_eq!(
        order(cx),
        "dcab",
        "newer activity moves an unpinned chat up, but not above pinned ones"
    );
}

fn rendered_rows(
    cx: &mut TestAppContext,
    query: &'static str,
    filter: ChatFilter,
) -> (Vec<&'static str>, bool) {
    let mut unread = chat("g", ChatKind::Group, "Команда", Some(3));
    unread.unread = 1;
    let chats = vec![
        chat("p1", ChatKind::Private, "Анна Петрова", Some(1)),
        chat("p2", ChatKind::Private, "Пётр", Some(2)),
        unread,
        chat("ch", ChatKind::Channel, "Новости", Some(4)),
    ];
    let (_h, cx) = harness_with(cx, vec![ClientEvent::ChatsReplaced(chats)], move |d, cx| {
        d.filter = filter;
        d.search.update(cx, |input, cx| input.set_text(query, cx));
    });
    let rows = [
        ("p1", row!("p1")),
        ("p2", row!("p2")),
        ("g", row!("g")),
        ("ch", row!("ch")),
    ]
    .into_iter()
    .filter(|(_, selector)| shown(cx, *selector))
    .map(|(id, _)| id)
    .collect();
    (rows, shown(cx, "chat-list-empty"))
}

#[gpui::test]
fn search_and_filters_narrow_the_list(cx: &mut TestAppContext) {
    use ChatFilter::*;
    // Rows are reported in the fixed order p1, p2, g, ch (not screen order).
    assert_eq!(
        rendered_rows(cx, "", All),
        (vec!["p1", "p2", "g", "ch"], false)
    );
    assert_eq!(
        rendered_rows(cx, "ПЕТР", All).0,
        ["p1"],
        "case-insensitive substring match"
    );
    assert_eq!(rendered_rows(cx, "нет такого", All), (vec![], true));
    assert_eq!(rendered_rows(cx, "", Unread).0, ["g"]);
    assert_eq!(rendered_rows(cx, "", Private).0, ["p1", "p2"]);
    assert_eq!(rendered_rows(cx, "", Groups).0, ["g"]);
    assert_eq!(rendered_rows(cx, "", Channels).0, ["ch"]);
    assert_eq!(
        rendered_rows(cx, "команда", Private),
        (vec![], true),
        "search and filter combine"
    );
}

#[gpui::test]
fn filter_chips_select_one_filter(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    h.feed(
        cx,
        [ClientEvent::ChatsReplaced(vec![chat(
            "a",
            ChatKind::Private,
            "Анна",
            Some(1),
        )])],
    );
    let filter = |cx: &mut VisualTestContext| h.desktop.read_with(cx, |d, _| d.filter);
    assert_eq!(filter(cx), ChatFilter::All);
    click(cx, "filter-unread");
    assert_eq!(filter(cx), ChatFilter::Unread);
    click(cx, "filter-private");
    assert_eq!(filter(cx), ChatFilter::Private);
    click(cx, "filter-groups");
    assert_eq!(filter(cx), ChatFilter::Groups);
    click(cx, "filter-channels");
    assert_eq!(filter(cx), ChatFilter::Channels);
    click(cx, "filter-all");
    assert_eq!(filter(cx), ChatFilter::All);
}

#[gpui::test]
fn clicking_a_row_opens_the_chat_without_marking_it_read(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    let mut c = chat("c", ChatKind::Private, "Анна", Some(1));
    c.unread = 2;
    h.feed(cx, [ClientEvent::ChatsReplaced(vec![c])]);
    assert!(!shown(cx, "chat-header"));
    assert!(shown(cx, "no-chat"));
    assert!(!shown(cx, "composer"));

    click(cx, row!("c"));
    assert_eq!(h.commands(), [Command::OpenChat(ChatId("c".into()))]);
    assert!(shown(cx, "chat-header"));
    assert!(shown(cx, "timeline-loading-initial"));
    h.feed(cx, [chunk("c", 1..=2, true)]);
    assert!(shown(cx, "timeline"));
    assert!(shown(cx, part!("c", "badge")), "unread counter stays");
    h.store.read_with(cx, |s, _| {
        assert_eq!(s.chat(&ChatId("c".into())).unwrap().unread, 2)
    });
    assert!(h.commands().is_empty());
}

// ---- global search ----

fn search_chats() -> Vec<ChatSummary> {
    vec![
        chat("g", ChatKind::Group, "Команда", Some(1)),
        chat("a", ChatKind::Private, "Анна", Some(2)),
    ]
}

fn search_hits() -> SearchHits {
    SearchHits {
        chats: vec![ChatHit {
            id: ChatId("srv".into()),
            kind: ChatKind::Group,
            title: "Сервер".into(),
            avatar: None,
        }],
        people: vec![PersonHit {
            user: UserId("u1".into()),
            name: "Борис".into(),
            avatar: None,
            chat: None,
        }],
        messages: vec![MessageHit {
            chat: ChatId("g".into()),
            chat_title: "Команда".into(),
            timestamp: ts(7),
            author_name: Some("Анна".into()),
            text: "найденный текст".into(),
        }],
    }
}

fn search_command(id: u64, query: &str) -> Command {
    Command::Search {
        id: SearchId(id),
        query: query.into(),
    }
}

/// Types into the search field: the `Search` action focuses it first.
fn type_search(cx: &mut VisualTestContext, text: &str) {
    cx.dispatch_action(Search);
    cx.simulate_input(text);
}

fn pass(cx: &mut VisualTestContext, time: Duration) {
    cx.executor().advance_clock(time);
    cx.run_until_parked();
}

fn search_status(h: &Harness, cx: &mut VisualTestContext) -> Option<StatusLine> {
    h.desktop.read_with(cx, |d, cx| {
        d.search_listing(cx).and_then(|view| view.status)
    })
}

fn search_sections(h: &Harness, cx: &mut VisualTestContext) -> Vec<&'static str> {
    h.desktop.read_with(cx, |d, cx| {
        d.search_listing(cx)
            .map(|view| view.sections.iter().map(|s| s.title).collect())
            .unwrap_or_default()
    })
}

fn online_with_chats(cx: &mut TestAppContext) -> (Harness, &mut VisualTestContext) {
    let (h, cx) = harness(cx);
    h.feed(
        cx,
        [
            ClientEvent::ChatsReplaced(search_chats()),
            ClientEvent::Connection(ConnectionState::Online),
        ],
    );
    (h, cx)
}

#[gpui::test]
fn a_short_query_sends_nothing_and_two_characters_send_one_search_after_the_pause(
    cx: &mut TestAppContext,
) {
    let (h, cx) = online_with_chats(cx);
    type_search(cx, "a");
    pass(cx, SEARCH_DEBOUNCE * 3);
    assert!(
        h.commands().is_empty(),
        "one character is below the minimum"
    );
    type_search(cx, "   ");
    pass(cx, SEARCH_DEBOUNCE * 3);
    assert!(
        h.commands().is_empty(),
        "the minimum counts the trimmed text"
    );

    // Keystrokes inside the pause restart it: only the last text is sent, once, 300 ms after the last keystroke.
    cx.simulate_keystrokes("secondary-a backspace");
    type_search(cx, "a");
    pass(cx, Duration::from_millis(200));
    type_search(cx, "b");
    pass(cx, Duration::from_millis(200));
    type_search(cx, "c");
    pass(cx, SEARCH_DEBOUNCE - Duration::from_millis(1));
    assert!(h.commands().is_empty(), "still inside the pause");
    pass(cx, Duration::from_millis(1));
    assert_eq!(h.commands(), [search_command(1, "abc")]);
    pass(cx, SEARCH_DEBOUNCE * 3);
    assert!(h.commands().is_empty(), "exactly one request");
    h.store.read_with(cx, |s, _| {
        assert_eq!(
            s.search_state().map(|s| s.status),
            Some(SearchStatus::Loading)
        )
    });
    assert_eq!(search_status(&h, cx), Some(StatusLine::Loading));
}

#[gpui::test]
fn the_query_is_sent_trimmed(cx: &mut TestAppContext) {
    let (h, cx) = online_with_chats(cx);
    type_search(cx, "  ab ");
    pass(cx, SEARCH_DEBOUNCE);
    assert_eq!(h.commands(), [search_command(1, "ab")]);
}

#[gpui::test]
fn results_list_below_the_local_rows_and_clearing_cancels_the_search(cx: &mut TestAppContext) {
    let (h, cx) = online_with_chats(cx);
    type_search(cx, "ан");
    pass(cx, SEARCH_DEBOUNCE);
    assert_eq!(h.commands(), [search_command(1, "ан")]);
    h.feed(
        cx,
        [ClientEvent::SearchResults {
            id: SearchId(1),
            hits: search_hits(),
        }],
    );
    assert!(shown(cx, row!("a")), "the local name match stays listed");
    assert!(shown(cx, "search-section-Чаты"));
    assert!(shown(cx, "search-section-Люди"));
    assert!(shown(cx, "search-section-Сообщения"));
    assert!(
        y(cx, "search-section-Сообщения") > y(cx, row!("a")),
        "server results sit below the local rows"
    );
    assert_eq!(search_sections(&h, cx), ["Чаты", "Люди", "Сообщения"]);
    assert_eq!(search_status(&h, cx), None);

    cx.simulate_keystrokes("secondary-a backspace");
    assert_eq!(
        h.commands(),
        [Command::CancelSearch],
        "an empty query cancels at once, without waiting"
    );
    assert_eq!(
        search_sections(&h, cx),
        Vec::<&str>::new(),
        "the sections are gone"
    );
    h.store
        .read_with(cx, |s, _| assert!(s.search_state().is_none()));
    pass(cx, SEARCH_DEBOUNCE * 3);
    assert!(h.commands().is_empty());
}

#[gpui::test]
fn shortening_the_query_cancels_the_search_and_a_pending_timer(cx: &mut TestAppContext) {
    let (h, cx) = online_with_chats(cx);
    type_search(cx, "ab");
    pass(cx, SEARCH_DEBOUNCE);
    assert_eq!(h.commands(), [search_command(1, "ab")]);
    h.feed(
        cx,
        [ClientEvent::SearchResults {
            id: SearchId(1),
            hits: search_hits(),
        }],
    );

    type_search(cx, "c");
    cx.simulate_keystrokes("backspace backspace");
    assert_eq!(h.commands(), [Command::CancelSearch]);
    pass(cx, SEARCH_DEBOUNCE * 3);
    assert!(
        h.commands().is_empty(),
        "the timer of the longer text never fires"
    );
    assert_eq!(search_sections(&h, cx), Vec::<&str>::new());
}

#[gpui::test]
fn offline_sends_nothing_and_says_a_connection_is_needed(cx: &mut TestAppContext) {
    let (h, cx) = harness_with(
        cx,
        vec![
            ClientEvent::ChatsReplaced(search_chats()),
            ClientEvent::Connection(ConnectionState::Offline),
        ],
        |d, cx| d.search.update(cx, |input, cx| input.set_text("анн", cx)),
    );
    pass(cx, SEARCH_DEBOUNCE * 3);
    assert!(h.commands().is_empty(), "nothing is sent while offline");
    assert_eq!(search_status(&h, cx), Some(StatusLine::Offline));
    assert!(shown(cx, "search-status"));
    assert!(shown(cx, row!("a")), "local name matches still filter");
    assert!(!shown(cx, row!("g")));
}

#[gpui::test]
fn going_online_sends_the_query_that_waited_for_a_connection(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    h.feed(
        cx,
        [
            ClientEvent::ChatsReplaced(search_chats()),
            ClientEvent::Connection(ConnectionState::Offline),
        ],
    );
    type_search(cx, "ab");
    pass(cx, SEARCH_DEBOUNCE);
    assert!(h.commands().is_empty());
    assert_eq!(search_status(&h, cx), Some(StatusLine::Offline));

    h.feed(cx, [ClientEvent::Connection(ConnectionState::Online)]);
    assert_eq!(h.commands(), [search_command(1, "ab")]);
    assert_eq!(search_status(&h, cx), Some(StatusLine::Loading));

    // A connection event while the answer is awaited, or after it, does not repeat the request.
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Online)]);
    assert!(h.commands().is_empty());
}

#[gpui::test]
fn a_stale_result_after_a_newer_query_changes_nothing(cx: &mut TestAppContext) {
    let (h, cx) = online_with_chats(cx);
    type_search(cx, "ab");
    pass(cx, SEARCH_DEBOUNCE);
    type_search(cx, "c");
    pass(cx, SEARCH_DEBOUNCE);
    assert_eq!(
        h.commands(),
        [search_command(1, "ab"), search_command(2, "abc")]
    );

    h.feed(
        cx,
        [ClientEvent::SearchResults {
            id: SearchId(1),
            hits: search_hits(),
        }],
    );
    h.store.read_with(cx, |s, _| {
        let state = s.search_state().unwrap();
        assert_eq!(
            (state.id, state.status, state.hits.clone()),
            (SearchId(2), SearchStatus::Loading, SearchHits::default())
        );
    });
    assert_eq!(search_sections(&h, cx), Vec::<&str>::new());

    h.feed(
        cx,
        [ClientEvent::SearchResults {
            id: SearchId(2),
            hits: search_hits(),
        }],
    );
    assert_eq!(search_sections(&h, cx), ["Чаты", "Люди", "Сообщения"]);
}

#[gpui::test]
fn clicking_a_message_hit_opens_its_chat_without_marking_it_read(cx: &mut TestAppContext) {
    let (h, cx) = online_with_chats(cx);
    type_search(cx, "ab");
    pass(cx, SEARCH_DEBOUNCE);
    h.feed(
        cx,
        [ClientEvent::SearchResults {
            id: SearchId(1),
            hits: search_hits(),
        }],
    );
    h.commands();

    click(cx, "search-message-g-7-row");
    assert_eq!(
        h.commands(),
        [Command::OpenChat(ChatId("g".into()))],
        "opening the chat is the only effect"
    );
    h.store.read_with(cx, |s, _| {
        assert_eq!(s.selected(), Some(&ChatId("g".into())))
    });
    assert!(shown(cx, "chat-header"));
}

#[gpui::test]
fn a_failed_search_keeps_the_local_rows(cx: &mut TestAppContext) {
    let (h, cx) = online_with_chats(cx);
    type_search(cx, "ан");
    pass(cx, SEARCH_DEBOUNCE);
    h.feed(
        cx,
        [ClientEvent::SearchFailed {
            id: SearchId(1),
            reason: SearchFailure::Failed,
        }],
    );
    assert_eq!(search_status(&h, cx), Some(StatusLine::Failed));
    assert!(shown(cx, "search-status"));
    assert!(shown(cx, row!("a")), "the local match is still listed");
    assert_eq!(
        h.commands(),
        [search_command(1, "ан")],
        "a failure is not retried by itself"
    );
}

#[gpui::test]
fn every_local_match_stays_above_the_server_results(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    let chats = (0..8)
        .map(|i| {
            chat(
                &format!("c{i}"),
                ChatKind::Group,
                &format!("Чат {i}"),
                Some(i + 1),
            )
        })
        .collect();
    h.feed(
        cx,
        [
            ClientEvent::ChatsReplaced(chats),
            ClientEvent::Connection(ConnectionState::Online),
        ],
    );
    type_search(cx, "чат");
    pass(cx, SEARCH_DEBOUNCE);
    h.feed(
        cx,
        [ClientEvent::SearchResults {
            id: SearchId(1),
            hits: search_hits(),
        }],
    );
    for row in [
        row!("c0"),
        row!("c1"),
        row!("c2"),
        row!("c3"),
        row!("c4"),
        row!("c5"),
        row!("c6"),
        row!("c7"),
    ] {
        assert!(shown(cx, row), "{row} is listed");
        assert!(
            y(cx, row) < y(cx, "search-section-Сообщения"),
            "{row} is above the server sections"
        );
    }
}

#[gpui::test]
fn a_reply_arriving_while_the_next_query_waits_for_its_pause_is_dropped(cx: &mut TestAppContext) {
    let (h, cx) = online_with_chats(cx);
    type_search(cx, "ab");
    pass(cx, SEARCH_DEBOUNCE);
    h.feed(
        cx,
        [ClientEvent::SearchResults {
            id: SearchId(1),
            hits: search_hits(),
        }],
    );
    type_search(cx, "c");
    pass(cx, SEARCH_DEBOUNCE);
    assert_eq!(
        h.commands(),
        [search_command(1, "ab"), search_command(2, "abc")]
    );

    // The reply to "abc" is in flight; the text changes again and the new request is still waiting.
    type_search(cx, "d");
    let late = SearchHits {
        messages: search_hits().messages,
        ..SearchHits::default()
    };
    h.feed(
        cx,
        [ClientEvent::SearchResults {
            id: SearchId(2),
            hits: late.clone(),
        }],
    );
    h.store.read_with(cx, |s, _| {
        let state = s.search_state().unwrap();
        assert_eq!(
            (state.status, state.hits.clone()),
            (SearchStatus::Loading, search_hits()),
            "the old reply changed nothing"
        );
    });
    assert_eq!(
        search_sections(&h, cx),
        ["Чаты", "Люди", "Сообщения"],
        "what was shown stays"
    );

    pass(cx, SEARCH_DEBOUNCE);
    let commands = h.commands();
    let [Command::Search { id, query }] = commands.as_slice() else {
        panic!("one request expected: {commands:?}")
    };
    assert_eq!(query, "abcd");
    h.feed(
        cx,
        [ClientEvent::SearchResults {
            id: *id,
            hits: late,
        }],
    );
    assert_eq!(
        search_sections(&h, cx),
        ["Сообщения"],
        "the reply to the current text is shown"
    );
}

// ---- 6.3 timeline ----

fn open_group(h: &Harness, cx: &mut VisualTestContext) {
    h.feed(
        cx,
        [ClientEvent::ChatsReplaced(vec![
            chat("g", ChatKind::Group, "Команда", Some(1)),
            chat("p", ChatKind::Private, "Анна", Some(1)),
            chat("ch", ChatKind::Channel, "Новости", Some(1)),
        ])],
    );
    click(cx, row!("g"));
    h.commands();
}

#[gpui::test]
fn opens_at_newest_message(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_group(&h, cx);
    h.feed(cx, [chunk("g", 41..=100, false)]);
    assert!(shown(cx, msg!(100)));
    assert!(!shown(cx, msg!(41)), "older messages are off screen");
    assert!(y(cx, msg!(100)) > y(cx, msg!(99)));
    let list = h.list(cx);
    assert_eq!(list.item_count(), 60);
    assert_eq!(list.logical_scroll_top().item_ix, 60, "pinned to the end");
}

#[gpui::test]
fn reaching_the_top_loads_older_and_keeps_the_anchor(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_group(&h, cx);
    h.feed(cx, [chunk("g", 41..=100, false)]);
    assert!(
        h.commands().is_empty(),
        "no loading while the top is off screen"
    );

    scroll_to_top(&h, cx);
    assert_eq!(
        h.commands(),
        [Command::LoadOlder {
            chat: ChatId("g".into()),
            before: ts(41)
        }]
    );
    assert!(shown(cx, "timeline-loading"));
    assert!(loading_older(&h, cx, "g"));
    // Staying at the top must not request the same page again.
    scroll(cx, 10.);
    assert!(h.commands().is_empty());

    h.feed(cx, [chunk("g", 21..=40, false)]);
    assert!(!loading_older(&h, cx, "g"));
    let list = h.list(cx);
    assert_eq!(list.item_count(), 80);
    assert_eq!(
        list.logical_scroll_top().item_ix,
        20,
        "the message that was on top is still the anchor"
    );
    let anchor = list
        .bounds_for_item(20)
        .expect("anchor message is laid out");
    let top = bounds(cx, "timeline").unwrap().origin.y;
    assert_eq!(
        anchor.origin.y, top,
        "and stays at the same place on screen"
    );
    assert!(h.commands().is_empty());

    scroll_to_top(&h, cx);
    assert_eq!(
        h.commands(),
        [Command::LoadOlder {
            chat: ChatId("g".into()),
            before: ts(21)
        }]
    );
}

#[gpui::test]
fn start_of_history_stops_loading(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_group(&h, cx);
    h.feed(cx, [chunk("g", 21..=80, false)]);
    scroll_to_top(&h, cx);
    assert_eq!(h.commands().len(), 1);
    h.feed(cx, [chunk("g", 1..=20, true)]);
    assert!(!loading_older(&h, cx, "g"));

    scroll_to_top(&h, cx);
    assert!(shown(cx, msg!(1)), "first message is on screen");
    assert!(h.commands().is_empty(), "nothing left to load");
    assert!(!loading_older(&h, cx, "g"), "no loading indicator remains");
    h.store.read_with(cx, |s, _| {
        assert!(s.timeline(&ChatId("g".into())).unwrap().reached_start)
    });
}

#[gpui::test]
fn short_history_asks_for_more_until_the_start(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_group(&h, cx);
    h.feed(cx, [chunk("g", 10..=12, false)]);
    assert_eq!(
        h.commands(),
        [Command::LoadOlder {
            chat: ChatId("g".into()),
            before: ts(10)
        }],
        "everything fits on screen, so the top is already in view"
    );
    // An empty page means there is nothing older.
    h.feed(cx, [history("g", Vec::new(), false)]);
    assert!(h.commands().is_empty());
    assert!(!shown(cx, "timeline-loading"));
}

// ---- call events (CALL 2.5) ----
#[gpui::test]
fn calls_are_inert_lines_between_bubbles(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    let personal = |outcome| CallEntry::Personal {
        video: outcome == CallOutcome::Missed,
        outcome,
        duration_secs: Some(312),
    };
    let mut messages = vec![text("g", 1)];
    for (i, entry) in [
        personal(CallOutcome::Completed),
        personal(CallOutcome::Missed),
        personal(CallOutcome::Declined),
        CallEntry::Group(GroupCall::Started),
        CallEntry::Group(GroupCall::Ended),
        personal(CallOutcome::Unknown),
    ]
    .into_iter()
    .enumerate()
    {
        messages.push(message(
            "g",
            i as i64 + 2,
            "alice",
            false,
            MessageBody::Call(entry),
        ));
    }
    messages[1].outgoing = true;
    messages[1].reactions = reactions_of(&[(100101, 1)], Some(100101));
    messages.push(text("g", 8));
    open_group(&h, cx);
    crate::widgets::painted::clear();
    h.feed(cx, [history("g", messages, true)]);
    let lines = crate::widgets::painted::take();
    for expected in [
        "Звонок завершён · 5 мин 12 с",
        "Пропущенный видеозвонок",
        "Звонок отклонён",
        "ALICE начал(а) групповой звонок",
        "Групповой звонок завершился",
        "Звонок",
    ] {
        assert!(lines.iter().any(|line| matches!(line, crate::widgets::painted::Entry::Painted { kept, .. } if kept == expected)), "{expected}");
    }
    assert!(shown(cx, msg!(1, "avatar")));
    assert!(shown(cx, msg!(8, "author")));
    for selector in [
        msg!(2, "call"),
        msg!(3, "call"),
        msg!(4, "call"),
        msg!(5, "call"),
        msg!(6, "call"),
        msg!(7, "call"),
    ] {
        let line = bounds(cx, selector).expect("call line");
        assert_eq!(line.size.height, px(20.));
        assert!((line.center().x - bounds(cx, "timeline").unwrap().center().x).abs() <= px(1.));
    }
    assert_eq!(y(cx, msg!(3, "call")) - y(cx, msg!(2, "call")), 26.);
    for selector in [
        msg!(2),
        msg!(2, "avatar"),
        msg!(2, "author"),
        msg!(2, "unsupported"),
        msg!(2, "sent"),
        msg!(2, "reaction-100101"),
    ] {
        assert!(!shown(cx, selector));
    }
    right_click(cx, msg!(2, "call"));
    assert!(!menu_is_open(&h, cx));
    assert!(h.commands().is_empty());
}

#[gpui::test]
fn calls_are_skipped_by_both_kinds_of_selection(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    let call = message(
        "g",
        2,
        "alice",
        false,
        MessageBody::Call(CallEntry::Group(GroupCall::Ended)),
    );
    open_with(&h, cx, vec![plain(1, "before"), call, plain(3, "after")]);
    let at = glyph_at(cx, msg!(1, "text"), 3., 0);
    press(cx, at, 1, Modifiers::none());
    release(cx, at);
    cx.simulate_keystrokes("secondary-a secondary-c");
    assert_eq!(
        clipboard(cx),
        Some(format!("{}\nbefore\n\n{}\nafter", header(1), header(3)))
    );
    primary_click(cx, msg!(1));
    cx.simulate_keystrokes("secondary-a");
    assert_eq!(marked(&h, cx), Some(vec![1, 3]));
}

#[gpui::test]
fn call_notification_uses_the_preview_without_duration(cx: &mut TestAppContext) {
    let (h, cx) = notify_rig(cx);
    let body = MessageBody::Call(CallEntry::Personal {
        video: false,
        outcome: CallOutcome::Completed,
        duration_secs: Some(312),
    });
    cx.deactivate_window();
    arrive(&h, cx, private_p(1), None, &body.preview_text(), 5);
    assert_eq!(notes(&h)[0].body, "Звонок завершён");
}

#[gpui::test]
fn author_lines_avatars_and_bubble_sides(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_group(&h, cx);
    let mut reply = message("g", 2, "alice", false, MessageBody::Text("ответ".into()));
    reply.reply_to = Some(ReplyQuote {
        author: Some("BOB".into()),
        text: "исходное".into(),
        timestamp: Some(ts(0)),
        partial: false,
    });
    reply.forwarded_from = Some("Новости".into());
    let mut edited = message("g", 3, "bob", false, MessageBody::Text("правка".into()));
    edited.edited = true;
    h.feed(
        cx,
        [history(
            "g",
            vec![
                message(
                    "g",
                    1,
                    "alice",
                    false,
                    MessageBody::Text("первая\nвторая строка".into()),
                ),
                reply,
                edited,
                message("g", 4, "me", true, MessageBody::Text("мой ответ".into())),
                message("g", 5, "me", true, MessageBody::Deleted),
                message(
                    "g",
                    6,
                    "bob",
                    false,
                    MessageBody::Unsupported("sticker".into()),
                ),
            ],
            true,
        )],
    );

    // Group of alice's two messages: name on the first, avatar on the last.
    assert!(shown(cx, msg!(1, "author")));
    assert!(!shown(cx, msg!(2, "author")));
    assert!(!shown(cx, msg!(1, "avatar")));
    assert!(shown(cx, msg!(2, "avatar-initials")));
    // A different author starts a new group.
    assert!(shown(cx, msg!(3, "author")));
    assert!(shown(cx, msg!(3, "avatar")));
    // Own messages: no author, no avatar, right side.
    assert!(!shown(cx, msg!(4, "author")));
    assert!(!shown(cx, msg!(4, "avatar")));
    let timeline = bounds(cx, "timeline").unwrap();
    let own = bounds(cx, msg!(4)).unwrap();
    let theirs = bounds(cx, msg!(3)).unwrap();
    assert_eq!(own.right(), timeline.right() - px(16.));
    assert!(theirs.left() < own.left());
    assert!(theirs.right() < timeline.right() - px(100.));

    assert!(shown(cx, msg!(2, "reply")));
    assert!(shown(cx, msg!(2, "forwarded")));
    assert!(!shown(cx, msg!(1, "reply")) && !shown(cx, msg!(1, "forwarded")));
    assert!(shown(cx, msg!(3, "edited")));
    assert!(!shown(cx, msg!(1, "edited")));
    assert!(shown(cx, msg!(5, "deleted")));
    assert!(shown(cx, msg!(6, "unsupported")));
    assert!(
        shown(cx, msg!(1, "day")),
        "date separator before the first message of a day"
    );
    assert!(!shown(cx, msg!(2, "day")));
}

#[gpui::test]
fn long_text_wraps_inside_its_own_row(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_group(&h, cx);
    let url = format!(
        "https://gitlab.com/signax/hub/-/merge_requests/{}",
        "a1b2c3".repeat(60)
    );
    let words =
        "длинное сообщение из обычных слов, которое не помещается в одну строку пузыря ".repeat(6);
    let image = MessageBody::Image {
        media: media("m1", MediaKind::Thumbnail),
        width: 800,
        height: 600,
        caption: Some(words.clone()),
        name: None,
    };
    h.feed(
        cx,
        [history(
            "g",
            vec![
                message("g", 1, "alice", false, MessageBody::Text(url)),
                message("g", 2, "bob", false, MessageBody::Text(words)),
                message("g", 3, "alice", false, image),
                message("g", 4, "bob", false, MessageBody::Text("после".into())),
            ],
            true,
        )],
    );

    let bubbles = [msg!(1), msg!(2), msg!(3), msg!(4)]
        .map(|s| bounds(cx, s).unwrap_or_else(|| panic!("{s} on screen")));
    for pair in bubbles.windows(2) {
        assert!(
            pair[0].bottom() <= pair[1].top(),
            "bubble {:?} overlaps the next one {:?}",
            pair[0],
            pair[1]
        );
    }
    assert!(
        bubbles[0].size.height > px(80.),
        "an unbreakable URL wraps over several lines: {:?}",
        bubbles[0]
    );
    assert!(
        bubbles[1].size.height > px(80.),
        "long text wraps at word boundaries: {:?}",
        bubbles[1]
    );
    assert!(
        bubbles[0].size.width <= px(480.),
        "the URL bubble keeps the max width: {:?}",
        bubbles[0]
    );
    assert!(
        bubbles[3].size.width < px(120.),
        "a short message keeps a narrow bubble: {:?}",
        bubbles[3]
    );
}

#[gpui::test]
fn private_chats_and_channels_do_not_label_authors(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_group(&h, cx);

    click(cx, row!("p"));
    h.feed(
        cx,
        [history(
            "p",
            vec![message(
                "p",
                11,
                "alice",
                false,
                MessageBody::Text("привет".into()),
            )],
            true,
        )],
    );
    assert!(shown(cx, msg!(11)));
    assert!(!shown(cx, msg!(11, "author")));
    assert!(!shown(cx, msg!(11, "avatar")));

    click(cx, row!("ch"));
    h.feed(
        cx,
        [history(
            "ch",
            vec![message(
                "ch",
                12,
                "alice",
                false,
                MessageBody::Text("новость".into()),
            )],
            true,
        )],
    );
    assert!(shown(cx, msg!(12)));
    assert!(!shown(cx, msg!(12, "author")));
    assert!(!shown(cx, msg!(12, "avatar")));
}

#[gpui::test]
fn live_updates_follow_only_at_the_bottom(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_group(&h, cx);
    h.feed(cx, [chunk("g", 1..=3, true)]);

    h.feed(cx, [ClientEvent::MessageUpserted(text("g", 4))]);
    assert!(shown(cx, msg!(4)), "new message appears at the bottom");
    let mut edited = text("g", 2);
    edited.body = MessageBody::Text("новый текст".into());
    edited.edited = true;
    h.feed(cx, [ClientEvent::MessageUpserted(edited)]);
    assert!(shown(cx, msg!(2, "edited")));
    h.feed(
        cx,
        [ClientEvent::MessageDeleted {
            chat: ChatId("g".into()),
            timestamp: ts(3),
        }],
    );
    assert!(shown(cx, msg!(3, "deleted")));
    assert!(h.commands().is_empty());

    // Long timeline, scrolled away from the bottom: the view stays put.
    h.feed(cx, [chunk("g", 5..=80, true)]);
    scroll(cx, 800.);
    let list = h.list(cx);
    let before = list.logical_scroll_top();
    assert!(before.item_ix < list.item_count(), "scrolled up");
    h.feed(cx, [ClientEvent::MessageUpserted(text("g", 81))]);
    assert!(!shown(cx, msg!(81)));
    assert_eq!(h.list(cx).logical_scroll_top().item_ix, before.item_ix);
    scroll(cx, -1_000_000.);
    assert!(shown(cx, msg!(81)));
}

#[gpui::test]
fn activity_in_another_chat_updates_its_row_only(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_group(&h, cx);
    h.feed(cx, [chunk("g", 1..=3, true)]);
    let mut updated = chat("p", ChatKind::Private, "Анна", Some(50));
    updated.unread = 1;
    assert!(!shown(cx, part!("p", "badge")));
    h.feed(
        cx,
        [
            ClientEvent::MessageUpserted(text("p", 50)),
            ClientEvent::ChatUpdated(updated),
        ],
    );
    assert!(shown(cx, part!("p", "badge")));
    assert!(
        y(cx, row!("p")) < y(cx, row!("g")),
        "moved above the older chat"
    );
    assert!(!shown(cx, msg!(50)), "the open timeline is untouched");
}

// ---- 6.4 media ----

#[gpui::test]
fn image_thumbnails_keep_aspect_ratio_and_load_lazily(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_group(&h, cx);
    let landscape = media("img-wide", MediaKind::Thumbnail);
    let portrait = media("img-tall", MediaKind::Thumbnail);
    let mut with_avatar = text("g", 3);
    with_avatar.author_avatar = Some(media("av-alice", MediaKind::Avatar));
    h.feed(
        cx,
        [history(
            "g",
            vec![
                message(
                    "g",
                    1,
                    "bob",
                    false,
                    MessageBody::Image {
                        media: landscape.clone(),
                        width: 1600,
                        height: 800,
                        caption: Some("подпись".into()),
                        name: None,
                    },
                ),
                message(
                    "g",
                    2,
                    "bob",
                    true,
                    MessageBody::Image {
                        media: portrait.clone(),
                        width: 600,
                        height: 1200,
                        caption: None,
                        name: None,
                    },
                ),
                with_avatar,
                message(
                    "g",
                    4,
                    "bob",
                    false,
                    MessageBody::File {
                        media: media("doc", MediaKind::File),
                        name: "отчёт.pdf".into(),
                        size: 3_500_000,
                    },
                ),
            ],
            true,
        )],
    );

    let commands = h.commands();
    assert!(commands.contains(&Command::FetchMedia(landscape.clone())));
    assert!(commands.contains(&Command::FetchMedia(portrait.clone())));
    assert!(commands.contains(&Command::FetchMedia(media("av-alice", MediaKind::Avatar))));
    assert_eq!(commands.len(), 3, "files are not downloaded");

    let size_of = |cx: &mut VisualTestContext, selector: &'static str| {
        let b = bounds(cx, selector).unwrap_or_else(|| panic!("{selector} missing"));
        (f32::from(b.size.width), f32::from(b.size.height))
    };
    assert_eq!(
        size_of(cx, msg!(1, "image")),
        fit_thumbnail(1600, 800, 320.0)
    );
    assert_eq!(size_of(cx, msg!(1, "image")), (320.0, 160.0));
    assert_eq!(size_of(cx, msg!(2, "image")), (160.0, 320.0));
    assert!(!shown(cx, msg!(1, "image-loaded")));
    assert!(shown(cx, msg!(4, "file")));
    assert!(!shown(cx, msg!(4, "image")));

    let dir = tempfile::tempdir().unwrap();
    let write = |name: &str| {
        let path = dir.path().join(name);
        std::fs::write(&path, PNG_1X1).unwrap();
        path
    };
    h.feed(
        cx,
        [
            ClientEvent::MediaReady {
                media: landscape,
                path: write("wide.png"),
            },
            ClientEvent::MediaReady {
                media: media("av-alice", MediaKind::Avatar),
                path: write("alice.png"),
            },
        ],
    );
    assert!(shown(cx, msg!(1, "image-loaded")));
    assert!(
        !shown(cx, msg!(2, "image-loaded")),
        "portrait is still downloading"
    );
    assert_eq!(
        size_of(cx, msg!(1, "image")),
        (320.0, 160.0),
        "row size does not change when the file arrives"
    );
    assert!(shown(cx, msg!(3, "avatar-image")));
}

// ---- 6.5 connection, sign-out ----

fn indicator_shown(cx: &mut TestAppContext, state: ConnectionState) -> bool {
    let (_h, cx) = harness_with(cx, vec![ClientEvent::Connection(state)], |_, _| {});
    shown(cx, "connection-indicator")
}

#[gpui::test]
fn connection_indicator_follows_state(cx: &mut TestAppContext) {
    let (h, vcx) = harness(cx);
    assert!(shown(vcx, "connection-indicator"), "connecting at startup");
    h.feed(vcx, [ClientEvent::Connection(ConnectionState::Offline)]);
    assert!(shown(vcx, "connection-indicator"));
    let top_offline = y(vcx, "menu-button");
    h.feed(vcx, [ClientEvent::Connection(ConnectionState::Online)]);
    assert!(
        y(vcx, "menu-button") < top_offline,
        "the banner is gone and the header moved up"
    );

    assert!(indicator_shown(cx, ConnectionState::Connecting));
    assert!(indicator_shown(cx, ConnectionState::Offline));
    assert!(!indicator_shown(cx, ConnectionState::Online));
}

#[gpui::test]
fn sign_out_asks_for_confirmation_then_sends_the_command(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    h.feed(
        cx,
        [ClientEvent::ChatsReplaced(vec![chat(
            "a",
            ChatKind::Private,
            "Анна",
            Some(1),
        )])],
    );
    assert!(!shown(cx, "menu-sign-out"));
    click(cx, "menu-button");
    assert!(shown(cx, "menu-sign-out"));
    click(cx, "menu-sign-out");
    assert!(shown(cx, "sign-out-dialog"));
    assert!(h.commands().is_empty(), "confirmation first");

    click(cx, "cancel-sign-out");
    assert_eq!(h.desktop.read_with(cx, |d, _| d.menu), AccountMenu::Closed);
    assert!(h.commands().is_empty());

    click(cx, "menu-button");
    click(cx, "menu-sign-out");
    click(cx, "confirm-sign-out");
    assert_eq!(h.commands(), [Command::SignOut]);
    assert_eq!(h.desktop.read_with(cx, |d, _| d.menu), AccountMenu::Closed);

    h.feed(cx, [ClientEvent::SignedOut]);
    assert!(shown(cx, "signed-out"));
    h.store.read_with(cx, |s, _| assert_eq!(s.chat_count(), 0));
}

#[gpui::test]
fn expired_session_blocks_the_window_and_offers_sign_out(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    h.feed(
        cx,
        [ClientEvent::ChatsReplaced(vec![chat(
            "a",
            ChatKind::Private,
            "Анна",
            Some(1),
        )])],
    );
    h.feed(cx, [ClientEvent::SessionExpired]);
    assert!(shown(cx, "session-expired"));
    click(cx, row!("a"));
    assert!(
        h.commands().is_empty(),
        "the overlay swallows clicks on the list"
    );
    click(cx, "expired-sign-out");
    assert_eq!(h.commands(), [Command::SignOut]);
}

fn log_line(text: &str) -> LogLine {
    LogLine {
        time_us: ts(1_000),
        level: tracing::Level::WARN,
        target: "yandex_proto::xiva".into(),
        text: text.into(),
    }
}

#[gpui::test]
fn log_window_opens_by_shortcut_follows_new_records_and_copies(cx: &mut TestAppContext) {
    let buffer = LogBuffer::default();
    buffer.push(log_line("disconnected reason=closed"));
    cx.update(|cx| {
        cx.set_global(buffer.clone());
        cx.bind_keys(crate::keys::bindings(
            crate::keys::Shortcut::ToggleLog,
            ToggleLog,
            Some("BlazingTelesram"),
        ));
    });
    let (h, cx) = harness(cx);
    let text = |cx: &mut VisualTestContext| h.desktop.read_with(cx, |d, _| d.log_text());
    assert_eq!(text(cx), None);

    cx.simulate_keystrokes("secondary-shift-l");
    assert!(shown(cx, "log-view"));
    assert_eq!(
        text(cx).unwrap(),
        "00:00:00.001 WARN  yandex_proto::xiva disconnected reason=closed\n"
    );

    buffer.push(log_line("connecting"));
    cx.executor().advance_clock(Duration::from_millis(300));
    cx.run_until_parked();
    assert!(
        text(cx)
            .unwrap()
            .ends_with("yandex_proto::xiva connecting\n"),
        "picked up without reopening"
    );

    click(cx, "log-copy");
    let copied = cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied, text(cx));

    click(cx, "log-close");
    assert_eq!(text(cx), None);
}

// ---- add-sending helpers ----

fn chat_g() -> ChatId {
    ChatId("g".into())
}

fn own(chat_id: &str, i: i64, body: &str) -> Message {
    message(chat_id, i, "me", true, MessageBody::Text(body.into()))
}

fn pending(chat_id: &str, i: i64, payload: &str, body: &str) -> Message {
    let mut m = own(chat_id, i, body);
    m.delivery = Delivery::Pending(PayloadId(payload.into()));
    m
}

fn failed(chat_id: &str, i: i64, payload: &str, body: &str, reason: &str) -> Message {
    let mut m = own(chat_id, i, body);
    m.delivery = Delivery::Failed {
        payload: PayloadId(payload.into()),
        reason: reason.into(),
    };
    m
}

fn send_command(body: &str, reply_to: Option<ReplyTarget>) -> Command {
    Command::Send {
        chat: chat_g(),
        text: body.into(),
        reply_to,
    }
}

/// Everything the UI asked of the core except typing notices, which every composer edit produces.
fn writes(h: &Harness) -> Vec<Command> {
    h.commands()
        .into_iter()
        .filter(|c| !matches!(c, Command::Typing(_)))
        .collect()
}

/// Opens the group chat "g" and loads `messages` as its newest chunk; pending commands are dropped.
fn open_with(h: &Harness, cx: &mut VisualTestContext, messages: Vec<Message>) {
    open_group(h, cx);
    h.feed(cx, [history("g", messages, true)]);
    h.commands();
}

fn composer_text(h: &Harness, cx: &mut VisualTestContext) -> String {
    h.desktop
        .read_with(cx, |d, cx| d.composer_input().read(cx).content.to_string())
}

fn composer_reply(h: &Harness, cx: &mut VisualTestContext) -> Option<ReplyTarget> {
    h.desktop.read_with(cx, |d, _| d.composer_reply().cloned())
}

fn composer_cursor(h: &Harness, cx: &mut VisualTestContext) -> usize {
    h.desktop
        .read_with(cx, |d, cx| d.composer_input().read(cx).cursor())
}

fn composer_height(cx: &mut VisualTestContext) -> Pixels {
    bounds(cx, "composer-input")
        .expect("composer is on screen")
        .size
        .height
}

fn right_click(cx: &mut VisualTestContext, selector: &'static str) {
    let b = bounds(cx, selector).unwrap_or_else(|| panic!("{selector} is not on screen"));
    cx.simulate_mouse_down(b.center(), MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(b.center(), MouseButton::Right, Modifiers::none());
}

fn activate(cx: &mut VisualTestContext) {
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
}

fn stamps(h: &Harness, cx: &mut VisualTestContext) -> Vec<i64> {
    h.store.read_with(cx, |s, _| {
        s.timeline(&chat_g())
            .unwrap()
            .messages
            .iter()
            .map(|m| m.timestamp)
            .collect()
    })
}

fn delivery_of(h: &Harness, cx: &mut VisualTestContext, i: i64) -> Delivery {
    h.store.read_with(cx, |s, _| {
        s.timeline(&chat_g())
            .unwrap()
            .messages
            .iter()
            .find(|m| m.timestamp == ts(i))
            .unwrap()
            .delivery
            .clone()
    })
}

fn reply_target_2() -> ReplyTarget {
    ReplyTarget {
        timestamp: ts(2),
        author: Some("ALICE".into()),
        text: "сообщение 2".into(),
        partial: false,
    }
}

fn choose_reply_to_2(cx: &mut VisualTestContext) {
    right_click(cx, msg!(2));
    click(cx, "menu-reply");
}

// ---- 5.1 composer ----

#[gpui::test]
fn enter_sends_the_typed_text_and_empties_the_composer(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![text("g", 1)]);
    cx.simulate_input("привет");
    assert_eq!(composer_text(&h, cx), "привет");
    cx.simulate_keystrokes("enter");
    assert_eq!(writes(&h), [send_command("привет", None)]);
    assert_eq!(composer_text(&h, cx), "");
}

#[gpui::test]
fn the_send_button_sends_like_enter(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![text("g", 1)]);
    click(cx, "composer-send");
    assert!(writes(&h).is_empty(), "nothing to send yet");
    cx.simulate_input("привет");
    click(cx, "composer-send");
    assert_eq!(writes(&h), [send_command("привет", None)]);
    assert_eq!(composer_text(&h, cx), "");
}

#[gpui::test]
fn shift_enter_inserts_a_line_break_and_sends_nothing(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![text("g", 1)]);
    cx.simulate_input("раз");
    cx.simulate_keystrokes("shift-enter");
    cx.simulate_input("два");
    assert_eq!(composer_text(&h, cx), "раз\nдва");
    assert!(writes(&h).is_empty());
    cx.simulate_keystrokes("enter");
    assert_eq!(
        writes(&h),
        [send_command("раз\nдва", None)],
        "line breaks inside the text are kept"
    );
}

#[gpui::test]
fn blank_text_is_not_sent_and_the_rest_is_trimmed(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![text("g", 1)]);
    cx.simulate_input("   ");
    cx.simulate_keystrokes("shift-enter enter");
    assert!(writes(&h).is_empty(), "spaces and line breaks only");
    assert_eq!(composer_text(&h, cx), "   \n");

    cx.simulate_keystrokes("secondary-a backspace");
    cx.simulate_input("  привет \n");
    cx.simulate_keystrokes("enter");
    assert_eq!(writes(&h), [send_command("привет", None)]);
}

#[gpui::test]
fn composer_wraps_and_grows_up_to_eight_rows(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![text("g", 1)]);
    let one_row = composer_height(cx);
    assert_eq!(one_row, px(22.));

    cx.simulate_input(&"слово ".repeat(60));
    cx.run_until_parked();
    let wrapped = composer_height(cx);
    assert!(
        wrapped > one_row && wrapped < px(22. * 8.),
        "wrapped text takes a few rows: {wrapped:?}"
    );
    assert_eq!(f32::from(wrapped) % 22., 0., "whole rows");

    cx.simulate_keystrokes("secondary-a backspace");
    cx.simulate_input("x");
    for _ in 0..19 {
        cx.simulate_keystrokes("shift-enter");
        cx.simulate_input("x");
    }
    cx.run_until_parked();
    assert_eq!(
        composer_height(cx),
        px(22. * 8.),
        "twenty rows are capped and scroll inside"
    );

    // Backspace until empty: the field shrinks back to one row.
    cx.simulate_keystrokes("secondary-a backspace");
    cx.run_until_parked();
    assert_eq!(composer_height(cx), one_row);
}

#[gpui::test]
fn clicks_and_vertical_keys_move_the_caret_between_rows(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![text("g", 1)]);
    h.desktop.update(cx, |d, cx| {
        d.composer_input()
            .update(cx, |input, cx| input.set_text("aaa\naa", cx))
    });
    cx.run_until_parked();
    assert_eq!(composer_cursor(&h, cx), 6);

    cx.simulate_keystrokes("up");
    assert_eq!(composer_cursor(&h, cx), 2, "same column one row up");
    cx.simulate_keystrokes("down");
    assert_eq!(composer_cursor(&h, cx), 6);
    cx.simulate_keystrokes("home");
    assert_eq!(composer_cursor(&h, cx), 4, "row start");
    cx.simulate_keystrokes("up end");
    assert_eq!(composer_cursor(&h, cx), 3, "row end");

    let field = bounds(cx, "composer-input").unwrap();
    cx.simulate_click(
        point(field.left() + px(1.), field.top() + px(22. + 11.)),
        Modifiers::none(),
    );
    assert_eq!(
        composer_cursor(&h, cx),
        4,
        "a click on the second row lands in it"
    );
    cx.simulate_click(
        point(field.right() - px(1.), field.top() + px(11.)),
        Modifiers::none(),
    );
    assert_eq!(
        composer_cursor(&h, cx),
        3,
        "a click past the end of the first row lands at its end"
    );
}

// ---- 5.2 delivery states ----

#[gpui::test]
fn a_sent_message_is_pending_then_confirmed_exactly_once(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![text("g", 1), text("g", 2)]);
    h.feed(
        cx,
        [ClientEvent::MessageUpserted(pending(
            "g",
            50,
            "p1",
            "привет",
        ))],
    );
    assert!(shown(cx, msg!(50, "pending")));
    assert!(
        y(cx, msg!(50)) > y(cx, msg!(2)),
        "at the bottom of the timeline at once"
    );
    assert!(h.commands().is_empty());

    let settled = ClientEvent::PendingSettled {
        chat: chat_g(),
        payload: PayloadId("p1".into()),
    };
    let server = ClientEvent::MessageUpserted(own("g", 60, "привет"));
    h.feed(cx, [settled.clone(), server.clone()]);
    assert!(shown(cx, msg!(60, "sent")));
    assert_eq!(
        stamps(&h, cx),
        [1, 2, 60],
        "one copy: the pending one is gone"
    );

    h.feed(cx, [settled, server]);
    assert_eq!(
        stamps(&h, cx),
        [1, 2, 60],
        "a repeated signal changes nothing"
    );
}

#[gpui::test]
fn the_echo_may_come_first_and_still_leaves_one_copy(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![text("g", 1)]);
    h.feed(
        cx,
        [ClientEvent::MessageUpserted(pending(
            "g",
            50,
            "p1",
            "привет",
        ))],
    );
    h.feed(
        cx,
        [
            ClientEvent::PendingSettled {
                chat: chat_g(),
                payload: PayloadId("p1".into()),
            },
            ClientEvent::MessageUpserted(own("g", 40, "привет")),
        ],
    );
    assert_eq!(
        stamps(&h, cx),
        [1, 40],
        "the server copy may sort before the local time"
    );
    assert_eq!(delivery_of(&h, cx, 40), Delivery::Sent);
    assert!(shown(cx, msg!(40, "sent")));
}

#[gpui::test]
fn a_new_pending_message_scrolls_into_view(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, (1..=80).map(|i| text("g", i)).collect());
    scroll(cx, 800.);
    let list = h.list(cx);
    assert!(
        list.logical_scroll_top().item_ix < list.item_count(),
        "scrolled up"
    );
    h.feed(
        cx,
        [ClientEvent::MessageUpserted(pending(
            "g",
            90,
            "p1",
            "привет",
        ))],
    );
    assert!(
        shown(cx, msg!(90, "pending")),
        "the user's own message is brought into view"
    );
}

#[gpui::test]
fn a_rejected_message_shows_the_reason_and_retry_sends_it_again(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![text("g", 1)]);
    h.feed(
        cx,
        [ClientEvent::MessageUpserted(pending(
            "g",
            50,
            "p1",
            "привет",
        ))],
    );
    h.feed(
        cx,
        [ClientEvent::MessageUpserted(failed(
            "g",
            50,
            "p1",
            "привет",
            "нет прав",
        ))],
    );
    assert!(shown(cx, msg!(50, "failed")));
    assert!(shown(cx, msg!(50, "failed-reason")));
    assert_eq!(
        stamps(&h, cx),
        [1, 50],
        "the failed message replaces the pending one in place"
    );

    click(cx, msg!(50, "retry"));
    assert_eq!(h.commands(), [Command::Retry(PayloadId("p1".into()))]);
}

// ---- 5.3 reply ----

#[gpui::test]
fn reply_quotes_the_chosen_message_in_the_sent_one(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![text("g", 1), text("g", 2)]);
    choose_reply_to_2(cx);
    assert!(shown(cx, "reply-bar"));
    assert_eq!(composer_reply(&h, cx), Some(reply_target_2()));

    cx.simulate_input("ответ");
    cx.simulate_keystrokes("enter");
    assert_eq!(writes(&h), [send_command("ответ", Some(reply_target_2()))]);
    assert_eq!(
        composer_reply(&h, cx),
        None,
        "the bar goes away once the message is sent"
    );
}

#[gpui::test]
fn escape_and_the_close_button_cancel_the_reply(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![text("g", 1), text("g", 2)]);
    choose_reply_to_2(cx);
    cx.simulate_keystrokes("escape");
    assert_eq!(composer_reply(&h, cx), None);
    cx.simulate_input("без цитаты");
    cx.simulate_keystrokes("enter");
    assert_eq!(writes(&h), [send_command("без цитаты", None)]);

    choose_reply_to_2(cx);
    click(cx, "reply-bar-close");
    assert_eq!(composer_reply(&h, cx), None);
    cx.simulate_input("после закрытия");
    cx.simulate_keystrokes("enter");
    assert_eq!(
        writes(&h),
        [send_command("после закрытия", None)],
        "the composer keeps focus after the click"
    );
}

// ---- 5.4 drafts ----

#[gpui::test]
fn text_and_reply_target_are_restored_after_a_chat_switch(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![text("g", 1), text("g", 2)]);
    choose_reply_to_2(cx);
    cx.simulate_input("черновик");

    click(cx, row!("p"));
    let commands = h.commands();
    let draft = Draft {
        chat: chat_g(),
        text: "черновик".into(),
        reply_to: Some(reply_target_2()),
    };
    assert!(
        commands.contains(&Command::SaveDraft(draft)),
        "saved when the chat is left: {commands:?}"
    );
    assert_eq!(
        composer_text(&h, cx),
        "",
        "the other chat starts with an empty composer"
    );
    assert_eq!(composer_reply(&h, cx), None);

    click(cx, row!("g"));
    assert_eq!(composer_text(&h, cx), "черновик");
    assert_eq!(composer_reply(&h, cx), Some(reply_target_2()));
}

#[gpui::test]
fn another_account_drops_the_composer_without_saving_it_as_a_draft(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![text("g", 1), text("g", 2)]);
    choose_reply_to_2(cx);
    cx.simulate_input("черновик аккаунта А");
    h.commands();

    h.feed(cx, [ClientEvent::AccountSwitched]);
    assert_eq!(composer_text(&h, cx), "");
    assert_eq!(composer_reply(&h, cx), None);
    assert_eq!(
        writes(&h),
        [],
        "nothing of account A is saved into account B's cache"
    );

    // The save that was pending when the account changed does not fire either.
    cx.executor().advance_clock(Duration::from_secs(2));
    cx.run_until_parked();
    assert_eq!(writes(&h), []);
}

#[gpui::test]
fn a_chat_with_a_draft_shows_it_instead_of_the_last_message(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![text("g", 1)]);
    cx.simulate_input("привет\nмир");
    click(cx, row!("p"));
    assert!(shown(cx, part!("g", "draft")));
    h.store.read_with(cx, |s, _| {
        let summary = s.chat(&chat_g()).unwrap();
        assert_eq!(
            chat_preview(s, summary),
            Preview::Draft("привет мир".into())
        );
    });

    click(cx, row!("g"));
    cx.simulate_keystrokes("secondary-a backspace");
    click(cx, row!("p"));
    h.store.read_with(cx, |s, _| {
        let summary = s.chat(&chat_g()).unwrap();
        assert_eq!(
            chat_preview(s, summary),
            Preview::Message("превью 1".into()),
            "an emptied draft is gone"
        );
    });
}

#[gpui::test]
fn a_draft_is_saved_one_second_after_the_last_keystroke(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![text("g", 1)]);
    let saved = |h: &Harness| {
        writes(h).into_iter().find_map(|c| {
            if let Command::SaveDraft(d) = c {
                Some(d.text)
            } else {
                None
            }
        })
    };

    cx.simulate_input("а");
    cx.executor().advance_clock(Duration::from_millis(900));
    cx.run_until_parked();
    assert_eq!(saved(&h), None);
    cx.simulate_input("б");
    cx.executor().advance_clock(Duration::from_millis(900));
    cx.run_until_parked();
    assert_eq!(saved(&h), None, "every keystroke restarts the wait");
    cx.executor().advance_clock(Duration::from_millis(200));
    cx.run_until_parked();
    assert_eq!(saved(&h), Some("аб".into()));
}

#[gpui::test]
fn sending_discards_the_draft_without_a_second_command(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![text("g", 1)]);
    cx.simulate_input("привет");
    cx.executor().advance_clock(Duration::from_secs(2));
    cx.run_until_parked();
    h.commands();
    cx.simulate_keystrokes("enter");
    assert_eq!(writes(&h), [send_command("привет", None)]);
    h.store
        .read_with(cx, |s, _| assert!(s.draft(&chat_g()).is_none()));
    cx.executor().advance_clock(Duration::from_secs(2));
    cx.run_until_parked();
    assert!(
        writes(&h).is_empty(),
        "the core deletes the draft when it takes the message"
    );
}

#[gpui::test]
fn persisted_drafts_fill_the_composer_and_the_chat_row(cx: &mut TestAppContext) {
    let draft = Draft {
        chat: chat_g(),
        text: "из прошлого".into(),
        reply_to: None,
    };
    let events = vec![
        ClientEvent::ChatsReplaced(vec![chat("g", ChatKind::Group, "Команда", Some(1))]),
        ClientEvent::Drafts(vec![draft]),
    ];
    let (h, cx) = harness_with(cx, events, |_, _| {});
    assert!(shown(cx, part!("g", "draft")));
    click(cx, row!("g"));
    assert_eq!(composer_text(&h, cx), "из прошлого");
}

#[gpui::test]
fn a_draft_that_arrives_late_fills_an_untouched_composer_only(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![text("g", 1)]);
    let draft = |text: &str| {
        ClientEvent::Drafts(vec![Draft {
            chat: chat_g(),
            text: text.into(),
            reply_to: None,
        }])
    };
    h.feed(cx, [draft("пришёл позже")]);
    assert_eq!(composer_text(&h, cx), "пришёл позже");

    cx.simulate_keystrokes("secondary-a backspace");
    cx.simulate_input("мой текст");
    h.feed(cx, [draft("чужой")]);
    assert_eq!(
        composer_text(&h, cx),
        "мой текст",
        "typed text is never overwritten"
    );
}

// ---- 5.5 message menu, edit, delete ----

#[gpui::test]
fn own_message_menu_offers_reply_edit_copy_and_delete(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![own("g", 1, "мой")]);
    right_click(cx, msg!(1));
    for item in ["menu-reply", "menu-copy", "menu-edit", "menu-delete"] {
        assert!(shown(cx, item), "{item}");
    }
}

#[gpui::test]
fn other_users_message_menu_offers_reply_and_copy_only(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![text("g", 1)]);
    right_click(cx, msg!(1));
    assert!(shown(cx, "menu-reply") && shown(cx, "menu-copy"));
    assert!(!shown(cx, "menu-edit") && !shown(cx, "menu-delete"));
}

#[gpui::test]
fn a_pending_message_menu_offers_copy_only(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![pending("g", 5, "p1", "жду")]);
    right_click(cx, msg!(5));
    assert!(shown(cx, "menu-copy"));
    assert!(!shown(cx, "menu-reply") && !shown(cx, "menu-edit") && !shown(cx, "menu-delete"));
}

#[gpui::test]
fn copy_text_puts_the_message_on_the_clipboard(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![text("g", 1)]);
    right_click(cx, msg!(1));
    click(cx, "menu-copy");
    assert_eq!(
        cx.read_from_clipboard().and_then(|item| item.text()),
        Some("сообщение 1".into())
    );
    assert!(!h.desktop.read_with(cx, |d, _| d.menu_is_open()));
}

#[gpui::test]
fn escape_and_an_outside_click_close_the_menu(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![text("g", 1)]);
    let open =
        |h: &Harness, cx: &mut VisualTestContext| h.desktop.read_with(cx, |d, _| d.menu_is_open());
    right_click(cx, msg!(1));
    assert!(open(&h, cx));
    cx.simulate_keystrokes("escape");
    assert!(!open(&h, cx));

    right_click(cx, msg!(1));
    assert!(open(&h, cx));
    click(cx, "chat-header");
    assert!(!open(&h, cx));
    assert!(h.commands().is_empty(), "closing the menu changes nothing");
}

#[gpui::test]
fn edit_loads_the_message_and_enter_saves_the_new_text(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![text("g", 1), own("g", 2, "старый")]);
    right_click(cx, msg!(2));
    click(cx, "menu-edit");
    assert!(shown(cx, "edit-bar"));
    assert_eq!(
        h.desktop.read_with(cx, |d, _| d.composer_editing()),
        Some(ts(2))
    );
    assert_eq!(composer_text(&h, cx), "старый");

    cx.simulate_keystrokes("secondary-a");
    cx.simulate_input("новый");
    assert!(h.commands().is_empty(), "no typing notice while editing");
    cx.simulate_keystrokes("enter");
    assert_eq!(
        h.commands(),
        [Command::Edit {
            chat: chat_g(),
            timestamp: ts(2),
            text: "новый".into()
        }]
    );
    assert_eq!(h.desktop.read_with(cx, |d, _| d.composer_editing()), None);
    assert_eq!(composer_text(&h, cx), "");

    let mut edited = own("g", 2, "новый");
    edited.edited = true;
    h.feed(cx, [ClientEvent::MessageUpserted(edited)]);
    assert!(shown(cx, msg!(2, "edited")));
}

#[gpui::test]
fn saving_an_unchanged_text_sends_no_edit(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![own("g", 2, "как было")]);
    right_click(cx, msg!(2));
    click(cx, "menu-edit");
    cx.simulate_keystrokes("enter");
    assert!(h.commands().is_empty());
    assert_eq!(h.desktop.read_with(cx, |d, _| d.composer_editing()), None);
}

#[gpui::test]
fn up_in_an_empty_composer_edits_the_newest_own_sent_message(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    let messages = vec![
        own("g", 2, "первое"),
        text("g", 3),
        own("g", 4, "второе"),
        pending("g", 9, "p1", "жду"),
    ];
    open_with(&h, cx, messages);
    cx.simulate_keystrokes("up");
    assert_eq!(
        h.desktop.read_with(cx, |d, _| d.composer_editing()),
        Some(ts(4)),
        "pending messages are skipped"
    );
    assert_eq!(composer_text(&h, cx), "второе");
    assert!(shown(cx, "edit-bar"));

    cx.simulate_keystrokes("escape");
    cx.simulate_input("а");
    cx.simulate_keystrokes("up");
    assert_eq!(
        h.desktop.read_with(cx, |d, _| d.composer_editing()),
        None,
        "with text in the composer Up only moves the caret"
    );
}

#[gpui::test]
fn escape_cancels_an_edit_and_brings_back_the_draft(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![own("g", 2, "старый")]);
    cx.simulate_input("черновик");
    right_click(cx, msg!(2));
    click(cx, "menu-edit");
    assert_eq!(composer_text(&h, cx), "старый");

    cx.simulate_keystrokes("escape");
    assert_eq!(composer_text(&h, cx), "черновик");
    assert_eq!(h.desktop.read_with(cx, |d, _| d.composer_editing()), None);
    assert!(
        !h.commands()
            .iter()
            .any(|c| matches!(c, Command::Edit { .. })),
        "the message stays unchanged"
    );
}

#[gpui::test]
fn delete_asks_for_confirmation_and_then_deletes(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![text("g", 1), own("g", 2, "мой")]);
    right_click(cx, msg!(2));
    click(cx, "menu-delete");
    assert!(shown(cx, "delete-dialog"));
    assert!(h.commands().is_empty(), "confirmation first");

    click(cx, "confirm-delete");
    assert_eq!(
        h.commands(),
        [Command::Delete {
            chat: chat_g(),
            timestamp: ts(2)
        }]
    );
    assert!(!h.desktop.read_with(cx, |d, _| d.delete_is_pending()));

    h.feed(
        cx,
        [ClientEvent::MessageDeleted {
            chat: chat_g(),
            timestamp: ts(2),
        }],
    );
    assert!(shown(cx, msg!(2, "deleted")));
}

#[gpui::test]
fn cancelling_the_confirmation_keeps_the_message(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![own("g", 2, "мой")]);
    right_click(cx, msg!(2));
    click(cx, "menu-delete");
    click(cx, "cancel-delete");
    assert!(!h.desktop.read_with(cx, |d, _| d.delete_is_pending()));
    assert!(h.commands().is_empty());
    assert_eq!(stamps(&h, cx), [2]);

    right_click(cx, msg!(2));
    click(cx, "menu-delete");
    cx.simulate_keystrokes("escape");
    assert!(
        !h.desktop.read_with(cx, |d, _| d.delete_is_pending()),
        "Escape also cancels"
    );
}

#[gpui::test]
fn a_rejected_edit_or_deletion_shows_the_reason_for_a_while(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![own("g", 2, "старый")]);
    h.feed(
        cx,
        [ClientEvent::ActionFailed {
            chat: chat_g(),
            reason: "слишком поздно".into(),
        }],
    );
    assert!(shown(cx, "toast"));
    assert_eq!(
        h.desktop
            .read_with(cx, |d, _| d.toast_text().map(str::to_string)),
        Some("слишком поздно".into())
    );
    assert_eq!(stamps(&h, cx), [2]);
    assert_eq!(
        h.store
            .read_with(cx, |s, _| s.timeline(&chat_g()).unwrap().messages[0]
                .body
                .clone()),
        MessageBody::Text("старый".into())
    );

    cx.executor().advance_clock(Duration::from_secs(6));
    cx.run_until_parked();
    assert_eq!(
        h.desktop
            .read_with(cx, |d, _| d.toast_text().map(str::to_string)),
        None
    );
}

// ---- 6.1 read markers ----

#[gpui::test]
fn the_newest_visible_message_is_reported_once_while_the_window_is_active(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_group(&h, cx);
    h.feed(cx, [chunk("g", 1..=3, true)]);
    assert!(
        h.commands().is_empty(),
        "an inactive window reports nothing"
    );

    activate(cx);
    assert_eq!(
        h.commands(),
        [Command::MarkRead {
            chat: chat_g(),
            timestamp: ts(3),
            seq: seq_of(3)
        }]
    );

    h.feed(cx, [ClientEvent::MessageUpserted(text("g", 4))]);
    assert_eq!(
        h.commands(),
        [Command::MarkRead {
            chat: chat_g(),
            timestamp: ts(4),
            seq: seq_of(4)
        }]
    );
    let mut edited = text("g", 4);
    edited.edited = true;
    h.feed(cx, [ClientEvent::MessageUpserted(edited)]);
    assert!(
        h.commands().is_empty(),
        "the same position is not reported twice"
    );

    cx.deactivate_window();
    h.feed(cx, [ClientEvent::MessageUpserted(text("g", 5))]);
    assert!(
        h.commands().is_empty(),
        "nothing is reported while the window is in the background"
    );
    activate(cx);
    assert_eq!(
        h.commands(),
        [Command::MarkRead {
            chat: chat_g(),
            timestamp: ts(5),
            seq: seq_of(5)
        }]
    );
}

#[gpui::test]
fn only_messages_in_view_are_reported_when_scrolled_up(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_group(&h, cx);
    h.feed(cx, [chunk("g", 1..=80, true)]);
    scroll(cx, 800.);
    activate(cx);
    let marks = h.commands();
    let [Command::MarkRead { timestamp, .. }] = marks.as_slice() else {
        panic!("one marker expected: {marks:?}")
    };
    assert!(
        (1..80).contains(timestamp),
        "a message above the newest one: {timestamp}"
    );

    scroll(cx, -1_000_000.);
    cx.run_until_parked();
    assert_eq!(
        h.commands(),
        [Command::MarkRead {
            chat: chat_g(),
            timestamp: ts(80),
            seq: seq_of(80)
        }]
    );
}

#[gpui::test]
fn pending_and_failed_messages_are_never_reported(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_group(&h, cx);
    h.feed(
        cx,
        [history(
            "g",
            vec![
                text("g", 1),
                pending("g", 9, "p1", "жду"),
                failed("g", 10, "p2", "не вышло", "нет прав"),
            ],
            true,
        )],
    );
    activate(cx);
    assert_eq!(
        h.commands(),
        [Command::MarkRead {
            chat: chat_g(),
            timestamp: ts(1),
            seq: seq_of(1)
        }]
    );
}

// ---- 6.2 typing ----

fn typing_event(
    cx: &mut VisualTestContext,
    chat_id: &str,
    user: &str,
    name: Option<&str>,
    secs: u64,
) -> ClientEvent {
    ClientEvent::Typing {
        chat: ChatId(chat_id.into()),
        user: UserId(user.into()),
        name: name.map(str::to_string),
        until: cx.executor().now() + Duration::from_secs(secs),
    }
}

fn typing_text(h: &Harness, cx: &mut VisualTestContext, chat_id: &str) -> Option<String> {
    h.store
        .read_with(cx, |s, _| s.typing_text(&ChatId(chat_id.into())))
}

#[gpui::test]
fn every_composer_edit_notifies_the_core(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![text("g", 1)]);
    cx.simulate_input("а");
    assert_eq!(h.commands(), [Command::Typing(chat_g())]);
    cx.simulate_keystrokes("backspace");
    assert_eq!(h.commands(), [Command::Typing(chat_g())]);
}

#[gpui::test]
fn typing_is_withheld_while_newer_messages_are_unseen(cx: &mut TestAppContext) {
    // The server treats an outgoing typing as reading the chat, so it must not go out over unseen messages.
    let (h, cx) = harness(cx);
    open_group(&h, cx);
    h.feed(cx, [chunk("g", 1..=80, true)]);
    scroll_to_top(&h, cx);
    // What the core reports once messages 79 and 80 arrived while the user was up here.
    let mut unseen = chat("g", ChatKind::Group, "Команда", Some(80));
    unseen.unread = 2;
    h.feed(cx, [ClientEvent::ChatUpdated(unseen)]);
    activate(cx);
    h.commands();

    cx.simulate_input("а");
    cx.simulate_keystrokes("backspace");
    assert!(h.commands().is_empty(), "no typing over unseen messages");
    assert_eq!(composer_text(&h, cx), "");

    cx.simulate_input("привет");
    cx.executor().advance_clock(Duration::from_secs(2));
    cx.run_until_parked();
    let draft = Draft {
        chat: chat_g(),
        text: "привет".into(),
        reply_to: None,
    };
    assert_eq!(
        h.commands(),
        [Command::SaveDraft(draft)],
        "the draft is still saved"
    );

    scroll(cx, -1_000_000.);
    cx.run_until_parked();
    assert_eq!(
        h.commands(),
        [Command::MarkRead {
            chat: chat_g(),
            timestamp: ts(80),
            seq: seq_of(80)
        }]
    );
    h.feed(
        cx,
        [ClientEvent::ChatUpdated(chat(
            "g",
            ChatKind::Group,
            "Команда",
            Some(80),
        ))],
    );
    cx.simulate_input("!");
    assert_eq!(
        h.commands(),
        [Command::Typing(chat_g())],
        "typing resumes once the newest message is read"
    );
}

#[gpui::test]
fn typing_shows_in_the_header_and_the_chat_row_and_then_expires(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![text("g", 1)]);
    let event = typing_event(cx, "g", "alice", Some("Алиса"), 5);
    h.feed(cx, [event]);
    assert!(shown(cx, "header-typing"));
    assert!(shown(cx, part!("g", "typing")));
    assert_eq!(typing_text(&h, cx, "g"), Some("Алиса печатает…".into()));

    cx.executor().advance_clock(Duration::from_secs(4));
    cx.run_until_parked();
    assert_eq!(
        typing_text(&h, cx, "g"),
        Some("Алиса печатает…".into()),
        "still typing before the timeout"
    );
    cx.executor().advance_clock(Duration::from_secs(2));
    cx.run_until_parked();
    assert_eq!(typing_text(&h, cx, "g"), None);
    h.store.read_with(cx, |s, _| {
        assert_eq!(
            chat_preview(s, s.chat(&chat_g()).unwrap()),
            Preview::Message("превью 1".into())
        );
    });
}

#[gpui::test]
fn typing_text_names_the_typists(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_group(&h, cx);
    let alice = typing_event(cx, "g", "alice", Some("Алиса"), 5);
    let bob = typing_event(cx, "g", "bob", Some("Боб"), 5);
    let nameless = typing_event(cx, "ch", "carol", None, 5);
    let private = typing_event(cx, "p", "dave", Some("Дэйв"), 5);
    h.feed(cx, [alice, bob, nameless, private]);
    assert_eq!(
        typing_text(&h, cx, "g"),
        Some("Алиса и ещё 1 печатают…".into())
    );
    assert_eq!(typing_text(&h, cx, "ch"), Some("Кто-то печатает…".into()));
    assert_eq!(
        typing_text(&h, cx, "p"),
        Some("печатает…".into()),
        "a private chat needs no name"
    );
}

#[gpui::test]
fn a_message_from_the_typist_ends_the_indicator(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![text("g", 1)]);
    let alice = typing_event(cx, "g", "alice", Some("Алиса"), 5);
    let bob = typing_event(cx, "g", "bob", Some("Боб"), 5);
    h.feed(cx, [alice, bob]);
    h.feed(cx, [ClientEvent::MessageUpserted(text("g", 2))]);
    assert_eq!(
        typing_text(&h, cx, "g"),
        Some("Боб печатает…".into()),
        "only alice stopped"
    );
}

#[gpui::test]
fn an_already_expired_typing_event_is_ignored(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_group(&h, cx);
    let event = typing_event(cx, "g", "alice", Some("Алиса"), 0);
    h.feed(cx, [event]);
    assert_eq!(typing_text(&h, cx, "g"), None);
}

// ---- review fixes: overlays, refused sends, read markers, editable rules ----

/// Installs the log buffer and the log-toggle binding the real app has (this platform's).
fn with_log_shortcut(cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.set_global(LogBuffer::default());
        cx.bind_keys(crate::keys::bindings(
            crate::keys::Shortcut::ToggleLog,
            ToggleLog,
            Some("BlazingTelesram"),
        ));
    });
}

fn log_is_open(h: &Harness, cx: &mut VisualTestContext) -> bool {
    h.desktop.read_with(cx, |d, _| d.log_text().is_some())
}

#[gpui::test]
fn the_log_view_takes_the_keyboard_from_the_composer(cx: &mut TestAppContext) {
    with_log_shortcut(cx);
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![text("g", 1)]);
    cx.simulate_input("привет");
    h.commands();

    cx.simulate_keystrokes("secondary-shift-l");
    cx.simulate_keystrokes("enter");
    cx.simulate_input("ещё");
    assert!(
        h.commands().is_empty(),
        "neither a send nor a typing notice while the log is open"
    );
    assert_eq!(composer_text(&h, cx), "привет");

    click(cx, "log-close");
    cx.simulate_input("!");
    assert_eq!(
        composer_text(&h, cx),
        "привет!",
        "the composer has the keyboard again"
    );
    assert_eq!(h.commands(), [Command::Typing(chat_g())]);
}

#[gpui::test]
fn escape_closes_the_log_before_touching_the_reply(cx: &mut TestAppContext) {
    with_log_shortcut(cx);
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![text("g", 1), text("g", 2)]);
    choose_reply_to_2(cx);
    cx.simulate_keystrokes("secondary-shift-l");
    assert!(log_is_open(&h, cx));
    cx.simulate_keystrokes("escape");
    assert!(!log_is_open(&h, cx));
    assert_eq!(composer_reply(&h, cx), Some(reply_target_2()));
}

#[gpui::test]
fn escape_closes_the_account_menu_and_changes_nothing_else(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![text("g", 1), text("g", 2)]);
    choose_reply_to_2(cx);
    h.commands();
    click(cx, "menu-button");
    assert_eq!(account_menu(&h, cx), AccountMenu::Open);
    cx.simulate_keystrokes("escape");
    assert_eq!(account_menu(&h, cx), AccountMenu::Closed);
    assert!(!dialog_open(&h, cx) && !profile_open(&h, cx));
    assert!(h.commands().is_empty(), "closing the menu sends nothing");
    assert_eq!(selected_chat(&h, cx), Some(chat_g()));
    assert_eq!(
        composer_reply(&h, cx),
        Some(reply_target_2()),
        "the reply is not touched by the Escape that closed the menu"
    );

    cx.simulate_keystrokes("escape");
    assert_eq!(
        composer_reply(&h, cx),
        None,
        "the next Escape is the old one"
    );
}

#[gpui::test]
fn escape_with_the_menu_closed_still_cancels_the_reply_first(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![text("g", 1), text("g", 2)]);
    choose_reply_to_2(cx);
    cx.simulate_keystrokes("escape");
    assert_eq!(composer_reply(&h, cx), None);
    assert_eq!(account_menu(&h, cx), AccountMenu::Closed);
    assert_eq!(selected_chat(&h, cx), Some(chat_g()));
}

#[gpui::test]
fn escape_closes_the_sign_out_confirmation_and_sends_nothing(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![text("g", 1)]);
    h.commands();
    click(cx, "menu-button");
    click(cx, "menu-sign-out");
    assert_eq!(account_menu(&h, cx), AccountMenu::ConfirmSignOut);
    cx.simulate_keystrokes("escape");
    assert_eq!(account_menu(&h, cx), AccountMenu::Closed);
    assert!(h.commands().is_empty());
}

#[gpui::test]
fn escape_closes_a_modal_and_never_reopens_the_account_menu(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    go_online(&h, cx);
    // The dialog, opened from the menu: the menu is already closed by the choice.
    press_creation_entry(cx, Mode::Group);
    assert!(dialog_open(&h, cx));
    cx.simulate_keystrokes("escape");
    assert!(!dialog_open(&h, cx));
    assert_eq!(account_menu(&h, cx), AccountMenu::Closed);

    // The profile.
    h.commands();
    click(cx, "menu-button");
    click(cx, "menu-profile");
    assert!(profile_open(&h, cx));
    cx.simulate_keystrokes("escape");
    assert!(!profile_open(&h, cx));
    assert_eq!(account_menu(&h, cx), AccountMenu::Closed);

    // The user card.
    h.commands();
    click(cx, "menu-button");
    open_card(&h, cx, "anna", "Анна");
    assert_eq!(
        account_menu(&h, cx),
        AccountMenu::Closed,
        "opening it closed the menu"
    );
    assert!(card_is_open(&h, cx));
    cx.simulate_keystrokes("escape");
    assert!(!card_is_open(&h, cx));
    assert_eq!(account_menu(&h, cx), AccountMenu::Closed);
}

#[gpui::test]
fn escape_closes_the_delete_confirmation_before_an_account_menu_left_open(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![own("g", 2, "мой")]);
    click(cx, "menu-button");
    right_click(cx, msg!(2));
    click(cx, "menu-delete");
    let pending = |h: &Harness, cx: &mut VisualTestContext| {
        h.desktop.read_with(cx, |d, _| d.delete_is_pending())
    };
    assert!(pending(&h, cx));
    cx.simulate_keystrokes("escape");
    assert!(
        !pending(&h, cx),
        "the confirmation is on top, it closes first"
    );
    assert_eq!(account_menu(&h, cx), AccountMenu::Open);
    cx.simulate_keystrokes("escape");
    assert_eq!(account_menu(&h, cx), AccountMenu::Closed);
}

/// A right click passes through the sidebar menu's panel (it covers only the sidebar), so the message menu
/// opens over an account menu that stays open; the popup is drawn above it and closes first.
#[gpui::test]
fn escape_closes_a_message_menu_over_the_account_menu_first(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![text("g", 1)]);
    click(cx, "menu-button");
    right_click(cx, msg!(1));
    assert!(menu_is_open(&h, cx));
    assert_eq!(account_menu(&h, cx), AccountMenu::Open);
    cx.simulate_keystrokes("escape");
    assert!(!menu_is_open(&h, cx), "the topmost layer closes first");
    assert_eq!(account_menu(&h, cx), AccountMenu::Open);
    cx.simulate_keystrokes("escape");
    assert_eq!(account_menu(&h, cx), AccountMenu::Closed);
}

#[gpui::test]
fn escape_closes_the_reactor_list_over_the_account_menu_first(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![reacted(1, &[(LIKE, 2)], None)]);
    click(cx, "menu-button");
    right_click(cx, msg!(1));
    click(cx, "menu-reactors");
    assert!(reactors_popover_open(&h, cx));
    assert_eq!(account_menu(&h, cx), AccountMenu::Open);
    cx.simulate_keystrokes("escape");
    assert!(
        !reactors_popover_open(&h, cx),
        "the topmost layer closes first"
    );
    assert_eq!(account_menu(&h, cx), AccountMenu::Open);
    cx.simulate_keystrokes("escape");
    assert_eq!(account_menu(&h, cx), AccountMenu::Closed);
}

#[gpui::test]
fn a_click_on_the_menu_button_closes_the_message_menu_and_opens_no_account_menu(
    cx: &mut TestAppContext,
) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![text("g", 1)]);
    right_click(cx, msg!(1));
    assert!(menu_is_open(&h, cx));
    click(cx, "menu-button");
    assert!(!menu_is_open(&h, cx));
    assert_eq!(account_menu(&h, cx), AccountMenu::Closed);
}

#[gpui::test]
fn a_click_on_the_menu_button_closes_the_reactor_list_and_opens_no_account_menu(
    cx: &mut TestAppContext,
) {
    let (h, cx) = harness(cx);
    open_reactors_popover(&h, cx);
    assert!(reactors_popover_open(&h, cx));
    click(cx, "menu-button");
    assert!(!reactors_popover_open(&h, cx));
    assert_eq!(account_menu(&h, cx), AccountMenu::Closed);
}

#[gpui::test]
fn confirmation_dialogs_take_the_keyboard_from_the_composer(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![own("g", 2, "мой")]);
    cx.simulate_input("привет");
    h.commands();

    right_click(cx, msg!(2));
    click(cx, "menu-delete");
    cx.simulate_keystrokes("enter");
    cx.simulate_input("ещё");
    assert!(h.commands().is_empty());
    assert_eq!(composer_text(&h, cx), "привет");
    click(cx, "cancel-delete");
    cx.simulate_input("!");
    assert_eq!(composer_text(&h, cx), "привет!");
    h.commands();

    click(cx, "menu-button");
    click(cx, "menu-sign-out");
    cx.simulate_keystrokes("enter");
    cx.simulate_input("ещё");
    assert!(h.commands().is_empty());
    assert_eq!(composer_text(&h, cx), "привет!");
    click(cx, "cancel-sign-out");
    cx.simulate_input("?");
    assert_eq!(composer_text(&h, cx), "привет!?");
}

fn refused(body: &str, reply_to: Option<ReplyTarget>) -> ClientEvent {
    ClientEvent::SendRefused {
        draft: Draft {
            chat: chat_g(),
            text: body.into(),
            reply_to,
        },
        reason: "диск переполнен".into(),
    }
}

fn toast(h: &Harness, cx: &mut VisualTestContext) -> Option<String> {
    h.desktop
        .read_with(cx, |d, _| d.toast_text().map(str::to_string))
}

#[gpui::test]
fn a_refused_send_puts_text_and_reply_back_in_an_empty_composer(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![text("g", 1), text("g", 2)]);
    choose_reply_to_2(cx);
    cx.simulate_input("привет");
    cx.simulate_keystrokes("enter");
    assert_eq!(writes(&h), [send_command("привет", Some(reply_target_2()))]);
    assert_eq!(composer_text(&h, cx), "");
    assert_eq!(composer_reply(&h, cx), None);

    h.feed(cx, [refused("привет", Some(reply_target_2()))]);
    assert_eq!(composer_text(&h, cx), "привет");
    assert_eq!(composer_reply(&h, cx), Some(reply_target_2()));
    assert_eq!(toast(&h, cx), Some("диск переполнен".into()));
}

#[gpui::test]
fn a_refused_send_goes_in_front_of_what_was_typed_since(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![text("g", 1), text("g", 2)]);
    choose_reply_to_2(cx);
    cx.simulate_input("первое");
    cx.simulate_keystrokes("enter");
    h.commands();
    cx.simulate_input("второе");
    h.commands();

    h.feed(cx, [refused("первое", Some(reply_target_2()))]);
    assert_eq!(composer_text(&h, cx), "первое\nвторое");
    assert_eq!(
        composer_reply(&h, cx),
        Some(reply_target_2()),
        "no reply was chosen since, so the refused one returns"
    );
    assert_eq!(toast(&h, cx), Some("диск переполнен".into()));
    cx.executor().advance_clock(Duration::from_secs(2));
    cx.run_until_parked();
    let draft = Draft {
        chat: chat_g(),
        text: "первое\nвторое".into(),
        reply_to: Some(reply_target_2()),
    };
    assert_eq!(
        writes(&h),
        [Command::SaveDraft(draft)],
        "both texts survive the autosave"
    );
}

#[gpui::test]
fn a_refused_send_keeps_the_reply_target_chosen_since(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![text("g", 1), text("g", 2)]);
    cx.simulate_input("первое");
    cx.simulate_keystrokes("enter");
    choose_reply_to_2(cx);
    cx.simulate_input("второе");

    let other = ReplyTarget {
        timestamp: ts(1),
        author: Some("ALICE".into()),
        text: "сообщение 1".into(),
        partial: false,
    };
    h.feed(cx, [refused("первое", Some(other))]);
    assert_eq!(composer_text(&h, cx), "первое\nвторое");
    assert_eq!(composer_reply(&h, cx), Some(reply_target_2()));
}

#[gpui::test]
fn a_refused_send_joins_the_saved_draft_of_a_chat_that_is_not_open(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![text("g", 1)]);
    cx.simulate_input("первое");
    cx.simulate_keystrokes("enter");
    cx.simulate_input("второе");
    click(cx, row!("p"));
    h.commands();

    h.feed(cx, [refused("первое", None)]);
    let draft = Draft {
        chat: chat_g(),
        text: "первое\nвторое".into(),
        reply_to: None,
    };
    h.store
        .read_with(cx, |s, _| assert_eq!(s.draft(&chat_g()), Some(&draft)));
    assert_eq!(writes(&h), [Command::SaveDraft(draft)]);
    assert_eq!(composer_text(&h, cx), "", "the open chat is untouched");

    click(cx, row!("g"));
    assert_eq!(composer_text(&h, cx), "первое\nвторое");
}

#[gpui::test]
fn a_refused_send_for_a_chat_that_is_not_open_becomes_its_draft(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![text("g", 1), text("g", 2)]);
    cx.simulate_input("первое");
    cx.simulate_keystrokes("enter");
    click(cx, row!("p"));
    h.commands();

    h.feed(cx, [refused("первое", Some(reply_target_2()))]);
    let draft = Draft {
        chat: chat_g(),
        text: "первое".into(),
        reply_to: Some(reply_target_2()),
    };
    assert_eq!(writes(&h), [Command::SaveDraft(draft)]);
}

#[gpui::test]
fn a_refused_send_during_an_edit_comes_back_when_the_edit_ends(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![own("g", 2, "старый")]);
    cx.simulate_input("первое");
    cx.simulate_keystrokes("enter");
    cx.simulate_keystrokes("up");
    assert_eq!(
        h.desktop.read_with(cx, |d, _| d.composer_editing()),
        Some(ts(2))
    );

    h.feed(cx, [refused("первое", None)]);
    assert_eq!(composer_text(&h, cx), "старый", "the edit is not disturbed");
    cx.simulate_keystrokes("escape");
    assert_eq!(composer_text(&h, cx), "первое");
}

#[gpui::test]
fn a_refused_send_during_an_edit_joins_the_draft_saved_before_it(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![own("g", 2, "старый")]);
    cx.simulate_input("второе");
    right_click(cx, msg!(2));
    click(cx, "menu-edit");
    assert_eq!(
        h.desktop.read_with(cx, |d, _| d.composer_editing()),
        Some(ts(2))
    );

    h.feed(cx, [refused("первое", None)]);
    assert_eq!(composer_text(&h, cx), "старый", "the edit is not disturbed");
    cx.simulate_keystrokes("escape");
    assert_eq!(composer_text(&h, cx), "первое\nвторое");
}

#[gpui::test]
fn a_refused_send_during_an_edit_saves_the_merged_pre_edit_draft_at_once(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![own("g", 2, "старый")]);
    cx.simulate_input("второе");
    right_click(cx, msg!(2));
    click(cx, "menu-edit");
    assert_eq!(
        h.desktop.read_with(cx, |d, _| d.composer_editing()),
        Some(ts(2))
    );
    h.commands();

    h.feed(cx, [refused("первое", None)]);
    let draft = Draft {
        chat: chat_g(),
        text: "первое\nвторое".into(),
        reply_to: None,
    };
    assert_eq!(
        writes(&h),
        [Command::SaveDraft(draft.clone())],
        "persisted without further typing"
    );
    h.store
        .read_with(cx, |s, _| assert_eq!(s.draft(&chat_g()), Some(&draft)));
    assert_eq!(composer_text(&h, cx), "старый", "the edit is not disturbed");
}

fn tall_own(i: i64) -> Message {
    own(
        "g",
        i,
        &(0..150)
            .map(|n| format!("строка {n}"))
            .collect::<Vec<_>>()
            .join("\n"),
    )
}

#[gpui::test]
fn a_message_taller_than_the_viewport_counts_as_seen_once_its_bottom_is_visible(
    cx: &mut TestAppContext,
) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![tall_own(2)]);
    scroll(cx, 2_000.);
    cx.run_until_parked();
    activate(cx);
    assert!(
        h.commands().is_empty(),
        "only the top of the message is visible"
    );

    scroll(cx, -1_000_000.);
    cx.run_until_parked();
    assert_eq!(
        h.commands(),
        [Command::MarkRead {
            chat: chat_g(),
            timestamp: ts(2),
            seq: seq_of(2)
        }]
    );
}

#[gpui::test]
fn a_row_clipped_at_the_top_counts_as_seen_while_its_bottom_is_visible(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    let mut messages = vec![own("g", 1, "первое")];
    messages.extend((10..90).map(|i| pending("g", i, &format!("p{i}"), "жду")));
    open_with(&h, cx, messages);
    scroll_to_top(&h, cx);
    scroll(cx, -10.);
    cx.run_until_parked();
    let list = h.list(cx);
    let row = list.bounds_for_item(0).expect("the first row is laid out");
    let viewport = list.viewport_bounds();
    assert!(
        row.top() < viewport.top() && row.bottom() > viewport.top(),
        "clipped at the top: {row:?} in {viewport:?}"
    );

    activate(cx);
    assert_eq!(
        h.commands(),
        [Command::MarkRead {
            chat: chat_g(),
            timestamp: ts(1),
            seq: seq_of(1)
        }]
    );
}

#[gpui::test]
fn opening_the_log_closes_an_open_message_menu(cx: &mut TestAppContext) {
    with_log_shortcut(cx);
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![text("g", 1), own("g", 2, "мой")]);
    cx.simulate_input("черновик");
    h.commands();
    right_click(cx, msg!(2));
    assert!(h.desktop.read_with(cx, |d, _| d.menu_is_open()));

    cx.simulate_keystrokes("secondary-shift-l");
    assert!(log_is_open(&h, cx));
    assert!(
        !h.desktop.read_with(cx, |d, _| d.menu_is_open()),
        "no menu above the log"
    );
    cx.simulate_keystrokes("enter");
    cx.simulate_input("ещё");
    assert!(h.commands().is_empty());
    assert_eq!(composer_text(&h, cx), "черновик");
    assert_eq!(h.desktop.read_with(cx, |d, _| d.composer_editing()), None);

    click(cx, "log-close");
    assert!(
        !h.desktop.read_with(cx, |d, _| d.menu_is_open()),
        "the menu does not come back"
    );
}

#[gpui::test]
fn a_sent_message_above_a_viewport_of_pending_ones_is_not_reported(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_group(&h, cx);
    let mut messages = vec![text("g", 1)];
    messages.extend((10..90).map(|i| pending("g", i, &format!("p{i}"), "жду")));
    h.feed(cx, [history("g", messages, true)]);
    h.commands();
    activate(cx);
    assert!(
        h.commands().is_empty(),
        "the only sent message is far above the viewport"
    );

    scroll_to_top(&h, cx);
    assert_eq!(
        h.commands(),
        [Command::MarkRead {
            chat: chat_g(),
            timestamp: ts(1),
            seq: seq_of(1)
        }]
    );
}

#[gpui::test]
fn nothing_is_reported_while_the_log_covers_the_chat(cx: &mut TestAppContext) {
    with_log_shortcut(cx);
    let (h, cx) = harness(cx);
    open_group(&h, cx);
    h.feed(cx, [chunk("g", 1..=3, true)]);
    activate(cx);
    assert_eq!(
        h.commands(),
        [Command::MarkRead {
            chat: chat_g(),
            timestamp: ts(3),
            seq: seq_of(3)
        }]
    );

    cx.simulate_keystrokes("secondary-shift-l");
    h.feed(cx, [ClientEvent::MessageUpserted(text("g", 4))]);
    assert!(
        h.commands().is_empty(),
        "the message arrived behind the log"
    );

    click(cx, "log-close");
    assert_eq!(
        h.commands(),
        [Command::MarkRead {
            chat: chat_g(),
            timestamp: ts(4),
            seq: seq_of(4)
        }]
    );
}

#[gpui::test]
fn a_history_chunk_carrying_the_payload_replaces_the_local_copy(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![text("g", 1), pending("g", 9, "p1", "жду")]);
    h.feed(
        cx,
        [ClientEvent::History(HistoryChunk {
            chat: chat_g(),
            messages: vec![text("g", 1), own("g", 5, "жду")],
            reached_start: true,
            replaces: None,
            payloads: vec![PayloadId("p1".into())],
        })],
    );
    assert_eq!(stamps(&h, cx), [1, 5]);
}

fn forwarded_own(i: i64) -> Message {
    let mut m = own("g", i, "пересланное");
    m.forwarded_from = Some("Анна".into());
    m
}

fn reply_without_id() -> Message {
    let mut m = own("g", 1, "ответ");
    m.reply_to = Some(ReplyQuote {
        author: None,
        text: "цитата".into(),
        timestamp: None,
        partial: false,
    });
    m
}

#[gpui::test]
fn a_forwarded_own_message_cannot_be_edited(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![forwarded_own(1)]);
    right_click(cx, msg!(1));
    assert!(shown(cx, "menu-delete") && shown(cx, "menu-copy"));
    assert!(!shown(cx, "menu-edit"));
}

#[gpui::test]
fn a_reply_without_a_quoted_message_id_cannot_be_edited(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![reply_without_id()]);
    right_click(cx, msg!(1));
    assert!(shown(cx, "menu-delete"));
    assert!(!shown(cx, "menu-edit"));
}

#[gpui::test]
fn a_reply_with_a_quoted_message_id_can_be_edited(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    let mut reply = reply_without_id();
    reply.reply_to = Some(ReplyQuote {
        author: None,
        text: "цитата".into(),
        timestamp: Some(ts(1)),
        partial: false,
    });
    reply.timestamp = ts(2);
    open_with(&h, cx, vec![text("g", 1), reply]);
    right_click(cx, msg!(2));
    assert!(shown(cx, "menu-edit"));
}

#[gpui::test]
fn up_skips_own_messages_that_cannot_be_edited(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    let mut unquotable = reply_without_id();
    unquotable.timestamp = ts(5);
    open_with(
        &h,
        cx,
        vec![own("g", 2, "первое"), forwarded_own(4), unquotable],
    );
    cx.simulate_keystrokes("up");
    assert_eq!(
        h.desktop.read_with(cx, |d, _| d.composer_editing()),
        Some(ts(2))
    );
    assert_eq!(composer_text(&h, cx), "первое");
}

// ---- download (store) ----

fn original(id: &str) -> MediaRef {
    media(id, MediaKind::File)
}

fn download_state(
    h: &Harness,
    cx: &mut VisualTestContext,
    original: &MediaRef,
) -> Option<DownloadState> {
    h.store
        .read_with(cx, |s, _| s.download_state(original).cloned())
}

#[gpui::test]
fn download_sends_one_command_and_shows_running(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Online)]);
    let file = original("disk/1");
    h.store.update(cx, |s, cx| {
        s.download(file.clone(), Some("report.pdf".into()), cx)
    });
    assert_eq!(
        h.commands(),
        [Command::Download {
            media: file.clone(),
            name: Some("report.pdf".into())
        }]
    );
    assert_eq!(
        download_state(&h, cx, &file),
        Some(DownloadState::Running {
            received: 0,
            total: None
        })
    );

    h.store.update(cx, |s, cx| {
        s.download(file.clone(), Some("report.pdf".into()), cx)
    });
    assert!(
        h.commands().is_empty(),
        "a running download is not started twice"
    );
}

#[gpui::test]
fn download_events_update_the_state(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Online)]);
    let file = original("disk/1");
    let other = original("disk/2");
    h.store
        .update(cx, |s, cx| s.download(file.clone(), None, cx));
    h.commands();

    h.feed(
        cx,
        [ClientEvent::DownloadProgress {
            media: file.clone(),
            received: 10,
            total: Some(40),
        }],
    );
    assert_eq!(
        download_state(&h, cx, &file),
        Some(DownloadState::Running {
            received: 10,
            total: Some(40)
        })
    );
    assert_eq!(
        download_state(&h, cx, &other),
        None,
        "other files are untouched"
    );

    let saved = PathBuf::from("/tmp/Downloads/report (1).pdf");
    h.feed(
        cx,
        [ClientEvent::Downloaded {
            media: file.clone(),
            path: saved.clone(),
        }],
    );
    assert_eq!(
        download_state(&h, cx, &file),
        Some(DownloadState::Saved(saved))
    );

    h.feed(
        cx,
        [ClientEvent::DownloadFailed {
            media: file.clone(),
            reason: DownloadFailure::Disk,
        }],
    );
    assert_eq!(
        download_state(&h, cx, &file),
        Some(DownloadState::Failed(DownloadFailure::Disk))
    );

    // A retry after a failure starts again from zero.
    h.store
        .update(cx, |s, cx| s.download(file.clone(), None, cx));
    assert_eq!(
        h.commands(),
        [Command::Download {
            media: file.clone(),
            name: None
        }]
    );
    assert_eq!(
        download_state(&h, cx, &file),
        Some(DownloadState::Running {
            received: 0,
            total: None
        })
    );
    // Saved files can be fetched again.
    h.feed(
        cx,
        [ClientEvent::Downloaded {
            media: file.clone(),
            path: PathBuf::from("/tmp/a"),
        }],
    );
    h.store
        .update(cx, |s, cx| s.download(file.clone(), None, cx));
    assert_eq!(h.commands().len(), 1);
}

#[gpui::test]
fn download_while_not_online_fails_without_a_command(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    let file = original("disk/1");
    for state in [ConnectionState::Connecting, ConnectionState::Offline] {
        h.feed(cx, [ClientEvent::Connection(state)]);
        h.store
            .update(cx, |s, cx| s.download(file.clone(), None, cx));
        assert!(h.commands().is_empty(), "{state:?}: nothing is sent");
        assert_eq!(
            download_state(&h, cx, &file),
            Some(DownloadState::Failed(DownloadFailure::Offline))
        );
        h.feed(cx, [ClientEvent::DownloadCancelled(file.clone())]);
    }
}

#[gpui::test]
fn cancel_download_asks_the_core_and_waits_for_its_answer(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Online)]);
    let file = original("disk/1");
    h.store
        .update(cx, |s, cx| s.download(file.clone(), None, cx));
    h.commands();

    h.store.read_with(cx, |s, _| s.cancel_download(&file));
    assert_eq!(h.commands(), [Command::CancelDownload(file.clone())]);
    assert_eq!(
        download_state(&h, cx, &file),
        Some(DownloadState::Running {
            received: 0,
            total: None
        }),
        "cleared by the answer"
    );
    h.feed(cx, [ClientEvent::DownloadCancelled(file.clone())]);
    assert_eq!(download_state(&h, cx, &file), None);

    h.store.read_with(cx, |s, _| s.cancel_download(&file));
    assert!(h.commands().is_empty(), "nothing runs, nothing to cancel");
}

#[gpui::test]
fn sign_out_clears_download_states(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Online)]);
    let file = original("disk/1");
    h.store
        .update(cx, |s, cx| s.download(file.clone(), None, cx));
    h.feed(
        cx,
        [
            ClientEvent::Downloaded {
                media: original("disk/2"),
                path: PathBuf::from("/tmp/b"),
            },
            ClientEvent::SignedOut,
        ],
    );
    assert_eq!(download_state(&h, cx, &file), None);
    assert_eq!(download_state(&h, cx, &original("disk/2")), None);
}

#[gpui::test]
fn a_gallery_requests_every_thumbnail_once_and_never_an_original(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    let item = |id: &str| GalleryItem {
        media: media(id, MediaKind::Thumbnail),
        width: 4,
        height: 3,
        name: Some(format!("{id}.jpg")),
    };
    let gallery = MessageBody::Gallery {
        items: vec![item("g/1"), item("g/2"), item("g/3")],
        caption: None,
    };
    let single = MessageBody::Image {
        media: media("s/1", MediaKind::Thumbnail),
        width: 4,
        height: 3,
        caption: None,
        name: None,
    };
    let file = MessageBody::File {
        media: original("f/1"),
        name: "a.zip".into(),
        size: 5,
    };
    let messages = vec![
        message("a", 1, "alice", false, gallery.clone()),
        message("a", 2, "alice", false, single),
        message("a", 3, "alice", false, file),
    ];
    h.feed(cx, [history("a", messages, true)]);
    assert_eq!(
        h.commands(),
        [
            Command::FetchMedia(media("g/1", MediaKind::Thumbnail)),
            Command::FetchMedia(media("g/2", MediaKind::Thumbnail)),
            Command::FetchMedia(media("g/3", MediaKind::Thumbnail)),
            Command::FetchMedia(media("s/1", MediaKind::Thumbnail)),
        ]
    );

    // The same gallery arriving again (a live edit or a refresh) asks for nothing new.
    h.feed(
        cx,
        [ClientEvent::MessageUpserted(message(
            "a", 1, "alice", false, gallery,
        ))],
    );
    assert!(h.commands().is_empty());
}

// ---- image viewer ----

fn picture(id: &str) -> GalleryItem {
    GalleryItem {
        media: media(id, MediaKind::Thumbnail),
        width: 1600,
        height: 800,
        name: Some(format!("{id}.jpg")),
    }
}

/// Message 2 of chat "g": four pictures `v/1` … `v/4`.
fn four_pictures() -> Message {
    let items = ["v/1", "v/2", "v/3", "v/4"].map(picture).to_vec();
    message(
        "g",
        2,
        "alice",
        false,
        MessageBody::Gallery {
            items,
            caption: None,
        },
    )
}

fn open_viewer(h: &Harness, cx: &mut VisualTestContext, ts: MessageTs, index: usize) {
    h.desktop
        .update(cx, |d, cx| d.open_viewer(chat_g(), ts, index, cx));
    cx.run_until_parked();
}

fn viewer_at(h: &Harness, cx: &mut VisualTestContext) -> Option<(MessageTs, usize)> {
    h.desktop.read_with(cx, |d, _| d.viewer_at())
}

fn blocked(h: &Harness, cx: &mut VisualTestContext) -> bool {
    h.desktop.read_with(cx, |d, cx| d.blocked(cx))
}

#[gpui::test]
fn the_viewer_opens_at_the_chosen_picture_with_its_position(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![text("g", 1), four_pictures()]);
    assert_eq!(viewer_at(&h, cx), None);
    open_viewer(&h, cx, ts(2), 2);
    assert_eq!(viewer_at(&h, cx), Some((ts(2), 2)));
    assert!(shown(cx, "viewer"));
    assert!(shown(cx, "viewer-pos-3-4"));
    assert!(shown(cx, "viewer-prev") && shown(cx, "viewer-next"));
    assert!(
        h.commands().is_empty(),
        "opening the viewer downloads nothing and asks for nothing"
    );
}

fn inside(outer: Bounds<Pixels>, inner: Bounds<Pixels>) -> bool {
    let slack = px(0.5);
    inner.left() >= outer.left() - slack
        && inner.right() <= outer.right() + slack
        && inner.top() >= outer.top() - slack
        && inner.bottom() <= outer.bottom() + slack
}

#[gpui::test]
fn the_viewer_fits_the_smallest_window(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    cx.simulate_resize(size(px(850.), px(560.)));
    let sized = |id: &str, width, height| GalleryItem {
        width,
        height,
        ..picture(id)
    };
    let items = vec![
        sized("v/1", 3000, 4000),
        sized("v/2", 4000, 1000),
        sized("v/3", 4000, 4000),
    ];
    open_with(
        &h,
        cx,
        vec![message(
            "g",
            2,
            "alice",
            false,
            MessageBody::Gallery {
                items,
                caption: None,
            },
        )],
    );
    open_viewer(&h, cx, ts(2), 0);

    for index in 0..3 {
        let overlay = bounds(cx, "viewer").expect("the viewer is on screen");
        assert_eq!(
            overlay.size,
            size(px(850.), px(560.)),
            "the overlay covers the window"
        );
        let picture = bounds(cx, "viewer-image").unwrap();
        for selector in [
            "viewer-image",
            "viewer-prev",
            "viewer-next",
            "viewer-close",
            "viewer-download",
        ] {
            let part =
                bounds(cx, selector).unwrap_or_else(|| panic!("{selector} is not on screen"));
            assert!(
                inside(overlay, part),
                "picture {index}: {selector} {part:?} leaves the window {overlay:?}"
            );
        }
        let (prev, next) = (
            bounds(cx, "viewer-prev").unwrap(),
            bounds(cx, "viewer-next").unwrap(),
        );
        assert!(
            prev.right() <= picture.left() && picture.right() <= next.left(),
            "picture {index} overlaps an arrow"
        );
        let (close, download) = (
            bounds(cx, "viewer-close").unwrap(),
            bounds(cx, "viewer-download").unwrap(),
        );
        assert!(
            close.bottom() <= picture.top() && picture.bottom() <= download.top(),
            "picture {index} overlaps a bar"
        );
        cx.simulate_keystrokes("right");
    }
}

#[gpui::test]
fn the_viewer_picture_follows_the_window_size(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![four_pictures()]);
    open_viewer(&h, cx, ts(2), 0);
    let width =
        |cx: &mut VisualTestContext| f32::from(bounds(cx, "viewer-image").unwrap().size.width);
    assert!((width(cx) - 800.0).abs() < 0.5);
    cx.simulate_resize(size(px(850.), px(560.)));
    cx.run_until_parked();
    let expected = 850.0 - 32.0 - 2.0 * 64.0; // what the padding and the two arrows leave
    assert!(
        (width(cx) - expected).abs() < 0.5,
        "{} != {expected}",
        width(cx)
    );
}

#[gpui::test]
fn the_viewer_ignores_what_it_cannot_show(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![text("g", 1), four_pictures()]);
    open_viewer(&h, cx, ts(2), 4);
    open_viewer(&h, cx, ts(1), 0);
    open_viewer(&h, cx, ts(99), 0);
    h.desktop.update(cx, |d, cx| {
        d.open_viewer(ChatId("other".into()), ts(2), 0, cx)
    });
    assert_eq!(viewer_at(&h, cx), None);
}

#[gpui::test]
fn right_and_left_move_between_pictures_and_stop_at_the_ends(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![four_pictures()]);
    open_viewer(&h, cx, ts(2), 2);

    cx.simulate_keystrokes("right");
    assert_eq!(viewer_at(&h, cx), Some((ts(2), 3)));
    assert!(shown(cx, "viewer-pos-4-4"));
    cx.simulate_keystrokes("right");
    assert_eq!(viewer_at(&h, cx), Some((ts(2), 3)), "the end does not wrap");

    for _ in 0..5 {
        cx.simulate_keystrokes("left");
    }
    assert_eq!(
        viewer_at(&h, cx),
        Some((ts(2), 0)),
        "the start does not wrap"
    );
    assert!(shown(cx, "viewer-pos-1-4"));
}

#[gpui::test]
fn the_arrow_controls_step_through_the_pictures(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![four_pictures()]);
    open_viewer(&h, cx, ts(2), 1);
    click(cx, "viewer-next");
    assert_eq!(viewer_at(&h, cx), Some((ts(2), 2)));
    click(cx, "viewer-prev");
    click(cx, "viewer-prev");
    assert_eq!(viewer_at(&h, cx), Some((ts(2), 0)));
    click(cx, "viewer-prev");
    assert_eq!(viewer_at(&h, cx), Some((ts(2), 0)), "inert at the start");
}

#[gpui::test]
fn escape_and_the_close_control_close_the_viewer(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![four_pictures()]);
    open_viewer(&h, cx, ts(2), 0);
    cx.simulate_keystrokes("escape");
    assert_eq!(viewer_at(&h, cx), None);
    assert!(!blocked(&h, cx));

    open_viewer(&h, cx, ts(2), 1);
    click(cx, "viewer-close");
    assert_eq!(viewer_at(&h, cx), None);
}

#[gpui::test]
fn escape_closes_the_viewer_before_touching_the_reply(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![text("g", 1), text("g", 2)]);
    choose_reply_to_2(cx);
    h.feed(cx, [ClientEvent::MessageUpserted(four_pictures_at(3))]);
    open_viewer(&h, cx, ts(3), 0);
    cx.simulate_keystrokes("escape");
    assert_eq!(viewer_at(&h, cx), None);
    assert_eq!(composer_reply(&h, cx), Some(reply_target_2()));
}

fn four_pictures_at(i: i64) -> Message {
    let mut m = four_pictures();
    m.timestamp = ts(i);
    m
}

#[gpui::test]
fn a_single_image_has_no_previous_or_next(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    let single = MessageBody::Image {
        media: media("s/1", MediaKind::Thumbnail),
        width: 600,
        height: 1200,
        caption: None,
        name: None,
    };
    open_with(&h, cx, vec![message("g", 2, "alice", false, single)]);
    open_viewer(&h, cx, ts(2), 0);
    assert!(shown(cx, "viewer-pos-1-1"));
    assert!(shown(cx, "viewer-image"));
    assert!(!shown(cx, "viewer-prev") && !shown(cx, "viewer-next"));
    cx.simulate_keystrokes("right");
    assert_eq!(viewer_at(&h, cx), Some((ts(2), 0)));
}

#[gpui::test]
fn the_preview_replaces_the_placeholder_when_it_arrives(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![four_pictures()]);
    open_viewer(&h, cx, ts(2), 1);
    let b = bounds(cx, "viewer-image").expect("the placeholder is shown");
    assert_eq!(
        (f32::from(b.size.width), f32::from(b.size.height)),
        (800.0, 400.0)
    );
    assert!(!shown(cx, "viewer-image-loaded"));

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("v2.png");
    std::fs::write(&path, PNG_1X1).unwrap();
    h.feed(
        cx,
        [ClientEvent::MediaReady {
            media: media("v/2", MediaKind::Thumbnail),
            path,
        }],
    );
    assert!(shown(cx, "viewer-image-loaded"));
    let b = bounds(cx, "viewer-image").unwrap();
    assert_eq!(
        (f32::from(b.size.width), f32::from(b.size.height)),
        (800.0, 400.0),
        "the box does not change"
    );
}

#[gpui::test]
fn deleting_the_message_closes_the_viewer(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![text("g", 1), four_pictures()]);
    open_viewer(&h, cx, ts(2), 1);
    h.feed(
        cx,
        [ClientEvent::MessageDeleted {
            chat: chat_g(),
            timestamp: ts(2),
        }],
    );
    assert_eq!(viewer_at(&h, cx), None);
    assert!(!blocked(&h, cx));
}

#[gpui::test]
fn a_body_without_pictures_closes_the_viewer_and_fewer_pictures_step_back(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![four_pictures()]);
    open_viewer(&h, cx, ts(2), 3);
    let two = MessageBody::Gallery {
        items: vec![picture("v/1"), picture("v/2")],
        caption: None,
    };
    h.feed(
        cx,
        [ClientEvent::MessageUpserted(message(
            "g", 2, "alice", false, two,
        ))],
    );
    assert_eq!(
        viewer_at(&h, cx),
        Some((ts(2), 1)),
        "the last picture that is left"
    );
    assert!(shown(cx, "viewer-pos-2-2"));

    h.feed(
        cx,
        [ClientEvent::MessageUpserted(message(
            "g",
            2,
            "alice",
            false,
            MessageBody::Deleted,
        ))],
    );
    assert_eq!(viewer_at(&h, cx), None);
}

#[gpui::test]
fn an_open_viewer_blocks_the_composer_and_read_markers(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![text("g", 1), four_pictures()]);
    cx.simulate_input("привет");
    h.commands();

    open_viewer(&h, cx, ts(2), 0);
    assert!(blocked(&h, cx));
    cx.simulate_keystrokes("enter");
    cx.simulate_input("ещё");
    activate(cx);
    assert!(
        h.commands().is_empty(),
        "no send, no typing notice, nothing read while the viewer is open"
    );
    assert_eq!(composer_text(&h, cx), "привет");

    cx.simulate_keystrokes("escape");
    assert_eq!(
        h.commands(),
        [Command::MarkRead {
            chat: chat_g(),
            timestamp: ts(2),
            seq: seq_of(2)
        }],
        "reading resumes after it closes"
    );
    cx.simulate_input("!");
    assert_eq!(
        composer_text(&h, cx),
        "привет!",
        "the composer has the keyboard again"
    );
}

#[gpui::test]
fn the_download_button_saves_the_original_under_the_items_name(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Online)]);
    open_with(&h, cx, vec![four_pictures()]);
    open_viewer(&h, cx, ts(2), 2);
    let file = original("v/3");

    click(cx, "viewer-download");
    assert_eq!(
        h.commands(),
        [Command::Download {
            media: file.clone(),
            name: Some("v/3.jpg".into())
        }]
    );
    assert_eq!(
        download_state(&h, cx, &file),
        Some(DownloadState::Running {
            received: 0,
            total: None
        })
    );

    h.feed(
        cx,
        [ClientEvent::DownloadProgress {
            media: file.clone(),
            received: 10,
            total: Some(40),
        }],
    );
    click(cx, "viewer-cancel");
    assert_eq!(h.commands(), [Command::CancelDownload(file.clone())]);
    h.feed(cx, [ClientEvent::DownloadCancelled(file.clone())]);
    assert_eq!(download_state(&h, cx, &file), None);
}

#[gpui::test]
fn the_viewer_shows_saved_and_failed_downloads_of_its_item(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Online)]);
    open_with(&h, cx, vec![four_pictures()]);
    open_viewer(&h, cx, ts(2), 0);
    let file = original("v/1");

    h.feed(
        cx,
        [ClientEvent::DownloadFailed {
            media: file.clone(),
            reason: DownloadFailure::Network,
        }],
    );
    assert!(shown(cx, "viewer-retry"));
    click(cx, "viewer-retry");
    assert_eq!(
        h.commands(),
        [Command::Download {
            media: file.clone(),
            name: Some("v/1.jpg".into())
        }]
    );

    h.feed(
        cx,
        [ClientEvent::Downloaded {
            media: file.clone(),
            path: PathBuf::from("/tmp/Downloads/v (1).jpg"),
        }],
    );
    assert!(shown(cx, "viewer-saved"));
    click(cx, "viewer-download");
    assert_eq!(
        h.commands().len(),
        1,
        "a saved picture can be fetched again"
    );

    h.feed(
        cx,
        [ClientEvent::DownloadProgress {
            media: original("v/2"),
            received: 1,
            total: None,
        }],
    );
    assert_eq!(
        h.commands(),
        [],
        "another picture's download does not touch this one"
    );
}

#[gpui::test]
fn the_download_button_is_disabled_without_a_connection(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Offline)]);
    open_with(&h, cx, vec![four_pictures()]);
    open_viewer(&h, cx, ts(2), 0);
    assert!(shown(cx, "viewer-download"));
    assert!(shown(cx, "viewer-status"));
    click(cx, "viewer-download");
    assert!(h.commands().is_empty());
    assert_eq!(download_state(&h, cx, &original("v/1")), None);
}

// ---- file card and gallery grid ----

fn file_message(i: i64) -> Message {
    message(
        "g",
        i,
        "bob",
        false,
        MessageBody::File {
            media: original("doc"),
            name: "отчёт.pdf".into(),
            size: 3_500_000,
        },
    )
}

fn dims(cx: &mut VisualTestContext, selector: &'static str) -> (f32, f32) {
    let b = bounds(cx, selector).unwrap_or_else(|| panic!("{selector} is not on screen"));
    (f32::from(b.size.width), f32::from(b.size.height))
}

fn origin(cx: &mut VisualTestContext, selector: &'static str) -> (f32, f32) {
    let b = bounds(cx, selector).unwrap_or_else(|| panic!("{selector} is not on screen"));
    (f32::from(b.origin.x), f32::from(b.origin.y))
}

/// Message 2 of chat "g": `n` pictures `v/1` … `v/n`.
fn pictures(n: usize) -> Message {
    let items = (1..=n).map(|i| picture(&format!("v/{i}"))).collect();
    message(
        "g",
        2,
        "alice",
        false,
        MessageBody::Gallery {
            items,
            caption: None,
        },
    )
}

const CELLS: [&str; 5] = [
    "msg-2-image-0",
    "msg-2-image-1",
    "msg-2-image-2",
    "msg-2-image-3",
    "msg-2-image-4",
];

#[test]
fn the_grid_has_one_two_or_three_columns() {
    let columns: Vec<usize> = (1..=10).map(gallery_columns).collect();
    assert_eq!(columns, [1, 2, 3, 2, 3, 3, 3, 3, 3, 3]);
}

#[gpui::test]
fn the_file_card_offers_download_and_follows_the_transfer(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Online)]);
    open_with(&h, cx, vec![file_message(5)]);
    let file = original("doc");
    assert!(shown(cx, msg!(5, "download")));
    let idle = dims(cx, msg!(5, "file"));

    click(cx, msg!(5, "download"));
    assert_eq!(
        h.commands(),
        [Command::Download {
            media: file.clone(),
            name: Some("отчёт.pdf".into())
        }]
    );
    assert_eq!(
        download_state(&h, cx, &file),
        Some(DownloadState::Running {
            received: 0,
            total: None
        })
    );
    assert!(
        shown(cx, msg!(5, "cancel")),
        "a running download offers Cancel"
    );

    h.feed(
        cx,
        [ClientEvent::DownloadProgress {
            media: file.clone(),
            received: 10,
            total: Some(40),
        }],
    );
    assert!(
        shown(cx, msg!(5, "status")),
        "the progress is written next to the button"
    );
    click(cx, msg!(5, "cancel"));
    assert_eq!(h.commands(), [Command::CancelDownload(file.clone())]);
    h.feed(cx, [ClientEvent::DownloadCancelled(file.clone())]);
    assert_eq!(download_state(&h, cx, &file), None);

    h.feed(
        cx,
        [ClientEvent::Downloaded {
            media: file.clone(),
            path: PathBuf::from("/tmp/Downloads/отчёт (1).pdf"),
        }],
    );
    assert!(shown(cx, msg!(5, "saved")), "the saved name is shown");
    click(cx, msg!(5, "download"));
    assert_eq!(h.commands().len(), 1, "a saved file can be fetched again");

    h.feed(
        cx,
        [ClientEvent::DownloadFailed {
            media: file.clone(),
            reason: DownloadFailure::Network,
        }],
    );
    assert!(shown(cx, msg!(5, "retry")));
    click(cx, msg!(5, "retry"));
    assert_eq!(
        h.commands(),
        [Command::Download {
            media: file.clone(),
            name: Some("отчёт.pdf".into())
        }]
    );
    assert_eq!(
        download_state(&h, cx, &file),
        Some(DownloadState::Running {
            received: 0,
            total: None
        })
    );

    assert_eq!(
        dims(cx, msg!(5, "file")),
        idle,
        "the card keeps its size in every state"
    );
}

#[gpui::test]
fn the_file_card_cannot_start_a_download_without_a_connection(cx: &mut TestAppContext) {
    let (h, cx) = harness_with(
        cx,
        vec![ClientEvent::Connection(ConnectionState::Offline)],
        |_, _| {},
    );
    open_with(&h, cx, vec![file_message(5)]);
    assert!(shown(cx, msg!(5, "download")));
    assert!(
        shown(cx, msg!(5, "status")),
        "the reason is written next to the button"
    );
    click(cx, msg!(5, "download"));
    assert!(h.commands().is_empty());
    assert_eq!(download_state(&h, cx, &original("doc")), None);
}

#[gpui::test]
fn the_file_card_shows_the_reason_a_download_failed(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Online)]);
    open_with(&h, cx, vec![file_message(5)]);
    h.feed(
        cx,
        [ClientEvent::DownloadFailed {
            media: original("doc"),
            reason: DownloadFailure::NotFound,
        }],
    );
    assert!(shown(cx, msg!(5, "retry")));
    assert!(shown(cx, msg!(5, "status")));
    assert!(!shown(cx, msg!(5, "saved")));
}

#[gpui::test]
fn a_gallery_renders_square_cells_in_order_and_keeps_its_height(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![pictures(4)]);
    assert!(
        !shown(cx, msg!(2, "image")),
        "a gallery is not a single image"
    );
    let side = (456.0 - 4.0) / 2.0;
    for cell in &CELLS[..4] {
        assert_eq!(dims(cx, cell), (side, side), "{cell}");
    }
    let at: Vec<_> = CELLS[..4].iter().map(|c| origin(cx, c)).collect();
    assert_eq!(at[0].1, at[1].1, "first row");
    assert!(at[0].0 < at[1].0, "reading order");
    assert_eq!(at[2].1, at[3].1, "second row");
    assert!(at[2].1 > at[0].1);
    assert_eq!((at[2].0, at[3].0), (at[0].0, at[1].0), "two columns");
    assert!(!shown(cx, CELLS[4]));

    let before = dims(cx, msg!(2));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("v2.png");
    std::fs::write(&path, PNG_1X1).unwrap();
    h.feed(
        cx,
        [ClientEvent::MediaReady {
            media: media("v/2", MediaKind::Thumbnail),
            path,
        }],
    );
    assert!(shown(cx, "msg-2-image-1-loaded"));
    assert!(!shown(cx, "msg-2-image-0-loaded"));
    assert_eq!(
        dims(cx, msg!(2)),
        before,
        "the row height does not change when a preview arrives"
    );
    assert_eq!(dims(cx, CELLS[1]), (side, side));
}

#[gpui::test]
fn the_last_row_of_a_grid_is_left_aligned(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![pictures(5)]);
    let side = (456.0 - 8.0) / 3.0;
    for cell in &CELLS {
        let (w, h) = dims(cx, cell);
        assert!(
            (w - side).abs() < 1.0 && (h - side).abs() < 1.0,
            "{cell}: {w}x{h}"
        );
    }
    let at: Vec<_> = CELLS.iter().map(|c| origin(cx, c)).collect();
    assert_eq!((at[1].1, at[2].1), (at[0].1, at[0].1), "first row");
    assert_eq!(at[4].1, at[3].1, "second row");
    assert!(at[3].1 > at[0].1);
    assert_eq!(
        (at[3].0, at[4].0),
        (at[0].0, at[1].0),
        "the short row starts at the left edge"
    );
}

#[gpui::test]
fn a_lone_picture_keeps_its_aspect_ratio_and_the_caption_goes_below(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    let one = MessageBody::Gallery {
        items: vec![picture("v/1")],
        caption: Some("подпись".into()),
    };
    open_with(&h, cx, vec![message("g", 2, "alice", false, one)]);
    assert_eq!(dims(cx, msg!(2, "image")), fit_thumbnail(1600, 800, 320.0));
    assert!(!shown(cx, CELLS[0]));
    assert!(
        y(cx, msg!(2, "caption")) >= y(cx, msg!(2, "image")) + 160.0,
        "the caption sits below the picture"
    );
}

#[gpui::test]
fn the_caption_of_a_gallery_sits_below_the_last_row(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    let items = ["v/1", "v/2", "v/3", "v/4"].map(picture).to_vec();
    let captioned = MessageBody::Gallery {
        items,
        caption: Some("подпись".into()),
    };
    open_with(&h, cx, vec![message("g", 2, "alice", false, captioned)]);
    assert!(
        y(cx, msg!(2, "caption")) >= y(cx, CELLS[2]) + 226.0,
        "the caption sits below the last row"
    );
}

#[gpui::test]
fn clicking_a_cell_or_the_single_image_opens_the_viewer_at_it(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    let single = MessageBody::Image {
        media: media("s/1", MediaKind::Thumbnail),
        width: 600,
        height: 1200,
        caption: None,
        name: None,
    };
    open_with(
        &h,
        cx,
        vec![message("g", 1, "alice", false, single), pictures(4)],
    );
    assert_eq!(viewer_at(&h, cx), None);

    click(cx, CELLS[2]);
    assert_eq!(viewer_at(&h, cx), Some((ts(2), 2)));
    assert!(shown(cx, "viewer-pos-3-4"));
    cx.simulate_keystrokes("escape");
    click(cx, CELLS[0]);
    assert_eq!(viewer_at(&h, cx), Some((ts(2), 0)));
    cx.simulate_keystrokes("escape");

    click(cx, msg!(1, "image"));
    assert_eq!(viewer_at(&h, cx), Some((ts(1), 0)));
    assert!(shown(cx, "viewer-pos-1-1"));
    assert!(
        h.commands().is_empty(),
        "opening the viewer asks for nothing"
    );
}

// ---- add-message-reactions 5.4: chips, menu row, refusals ----
//
// Debug bounds say where an element is, not what it is filled with or which glyph it shows. The own
// reaction (chip and menu button fill) is therefore asserted through the store state both views read
// (`Reactions::mine`), and the neutral glyph through the chip being there and clickable for a code
// outside `KNOWN`. Bounds are also never removed once painted, so every "no such element" case runs in
// a window that never painted it.

const LIKE: i64 = 100102;
const FIRE: i64 = 100104;
const HEART: i64 = 100109;
const NOT_IN_TABLE: i64 = 424_242;

/// One selector per `KNOWN` type, in picker order; `debug_bounds` only takes `&'static str`.
const MENU_REACTIONS: [&str; 8] = [
    "menu-reaction-100109",
    "menu-reaction-100104",
    "menu-reaction-100102",
    "menu-reaction-100103",
    "menu-reaction-100106",
    "menu-reaction-100105",
    "menu-reaction-100110",
    "menu-reaction-100101",
];

fn reactions_of(counts: &[(i64, u32)], mine: Option<i64>) -> Reactions {
    let counts = counts
        .iter()
        .map(|&(code, count)| ReactionCount {
            code: ReactionCode(code),
            count,
        })
        .collect();
    Reactions {
        counts,
        mine: mine.map(ReactionCode),
        version: Some(1),
    }
}

/// An incoming message with reactions.
fn reacted(i: i64, counts: &[(i64, u32)], mine: Option<i64>) -> Message {
    let mut m = text("g", i);
    m.reactions = reactions_of(counts, mine);
    m
}

fn toggle_command(i: i64, code: i64) -> Command {
    Command::ToggleReaction {
        chat: chat_g(),
        timestamp: ts(i),
        code: ReactionCode(code),
    }
}

fn reactions_in_store(h: &Harness, cx: &mut VisualTestContext, i: i64) -> Reactions {
    h.store.read_with(cx, |s, _| {
        s.timeline(&chat_g())
            .unwrap()
            .messages
            .iter()
            .find(|m| m.timestamp == ts(i))
            .unwrap()
            .reactions
            .clone()
    })
}

fn menu_is_open(h: &Harness, cx: &mut VisualTestContext) -> bool {
    h.desktop.read_with(cx, |d, _| d.menu_is_open())
}

/// The menu surface is repainted (its bounds overwritten) every time a menu opens, unlike its entries
/// that stay in the debug map after they are closed.
fn menu_height(cx: &mut VisualTestContext) -> f32 {
    f32::from(
        bounds(cx, "message-menu")
            .expect("a menu was painted")
            .size
            .height,
    )
}

#[gpui::test]
fn chips_show_one_chip_per_type_in_the_server_order_inside_the_bubble(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    let counts = [(LIKE, 3), (FIRE, 1000), (NOT_IN_TABLE, 2)];
    open_with(&h, cx, vec![text("g", 1), reacted(2, &counts, Some(FIRE))]);

    let chips = [
        msg!(2, "reaction-100102"),
        msg!(2, "reaction-100104"),
        msg!(2, "reaction-424242"),
    ];
    let bubble = bounds(cx, msg!(2)).unwrap();
    for chip in chips {
        assert!(
            inside(
                bubble,
                bounds(cx, chip).unwrap_or_else(|| panic!("{chip} is not on screen"))
            ),
            "{chip} sits in the bubble"
        );
    }
    assert!(
        origin(cx, chips[0]).0 < origin(cx, chips[1]).0
            && origin(cx, chips[1]).0 < origin(cx, chips[2]).0,
        "server order"
    );
    assert!(
        !shown(cx, msg!(2, "reaction-100109")),
        "a type nobody chose has no chip"
    );
    assert!(
        !shown(cx, msg!(1, "reaction-100102")),
        "a message without reactions has no chips"
    );
    assert!(
        dims(cx, chips[1]).0 > dims(cx, chips[0]).0 + 10.,
        "the count is part of the chip: 1000 is wider than 3"
    );
    assert!(
        h.commands().is_empty(),
        "showing reactions asks for nothing"
    );
}

#[gpui::test]
fn a_type_outside_the_table_is_still_a_clickable_chip(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![reacted(2, &[(NOT_IN_TABLE, 1)], None)]);
    assert!(
        bt_chat_core::reactions::emoji(ReactionCode(NOT_IN_TABLE)).is_none(),
        "drawn with the neutral glyph"
    );
    click(cx, msg!(2, "reaction-424242"));
    assert_eq!(h.commands(), [toggle_command(2, NOT_IN_TABLE)]);
}

#[gpui::test]
fn clicking_a_chip_sends_a_toggle_with_its_code_and_opens_no_menu(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(
        &h,
        cx,
        vec![reacted(2, &[(LIKE, 3), (FIRE, 1)], Some(FIRE))],
    );
    click(cx, msg!(2, "reaction-100102"));
    assert_eq!(
        h.commands(),
        [toggle_command(2, LIKE)],
        "another type replaces the own one"
    );
    click(cx, msg!(2, "reaction-100104"));
    assert_eq!(
        h.commands(),
        [toggle_command(2, FIRE)],
        "the own type goes through the same command: the core removes it"
    );
    assert!(!menu_is_open(&h, cx));
    assert_eq!(
        reactions_in_store(&h, cx, 2),
        reactions_of(&[(LIKE, 3), (FIRE, 1)], Some(FIRE)),
        "the UI waits for the core's overlay"
    );
}

#[gpui::test]
fn the_own_type_follows_the_account_reaction_in_the_store(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(
        &h,
        cx,
        vec![reacted(2, &[(LIKE, 3), (FIRE, 1)], Some(FIRE))],
    );
    // The chip and the menu button of a type are filled when `mine` is that type (see the header note).
    assert_eq!(reactions_in_store(&h, cx, 2).mine, Some(ReactionCode(FIRE)));

    let moved = Reactions {
        version: Some(2),
        ..reactions_of(&[(LIKE, 4)], Some(LIKE))
    };
    h.feed(
        cx,
        [ClientEvent::ReactionsChanged {
            chat: chat_g(),
            timestamp: ts(2),
            reactions: moved,
        }],
    );
    assert_eq!(reactions_in_store(&h, cx, 2).mine, Some(ReactionCode(LIKE)));

    let removed = Reactions {
        version: Some(3),
        ..reactions_of(&[(LIKE, 3)], None)
    };
    h.feed(
        cx,
        [ClientEvent::ReactionsChanged {
            chat: chat_g(),
            timestamp: ts(2),
            reactions: removed,
        }],
    );
    assert_eq!(reactions_in_store(&h, cx, 2).mine, None);
    assert!(h.commands().is_empty());
}

#[gpui::test]
fn a_server_update_adds_chips_in_place(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![text("g", 1), text("g", 2)]);
    assert!(!shown(cx, msg!(2, "reaction-100104")));

    h.feed(
        cx,
        [ClientEvent::ReactionsChanged {
            chat: chat_g(),
            timestamp: ts(2),
            reactions: reactions_of(&[(FIRE, 2)], None),
        }],
    );
    assert!(shown(cx, msg!(2, "reaction-100104")));
    assert_eq!(
        stamps(&h, cx),
        [1, 2],
        "no message was added or moved in the list"
    );
    assert!(h.commands().is_empty());
}

#[gpui::test]
fn deleted_pending_and_failed_messages_show_no_chips(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    let busy = reactions_of(&[(LIKE, 2)], None);
    let mut deleted = message("g", 2, "alice", false, MessageBody::Deleted);
    deleted.reactions = busy.clone();
    let mut waiting = pending("g", 3, "p1", "жду");
    waiting.reactions = busy.clone();
    let mut broken = failed("g", 4, "p2", "не вышло", "нет прав");
    broken.reactions = busy;
    open_with(
        &h,
        cx,
        vec![reacted(1, &[(LIKE, 2)], None), deleted, waiting, broken],
    );

    assert!(
        shown(cx, msg!(1, "reaction-100102")),
        "the control message shows its chip"
    );
    assert!(
        shown(cx, msg!(2)) && shown(cx, msg!(3)) && shown(cx, msg!(4)),
        "the other rows are on screen"
    );
    assert!(!shown(cx, msg!(2, "reaction-100102")), "deleted");
    assert!(!shown(cx, msg!(3, "reaction-100102")), "pending");
    assert!(!shown(cx, msg!(4, "reaction-100102")), "failed");
}

#[gpui::test]
fn the_menu_row_has_one_button_per_known_type_in_one_line_above_the_entries(
    cx: &mut TestAppContext,
) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![own("g", 1, "мой")]);
    // The non-empty table is the 3.3 outcome these cases are written for.
    assert!(!KNOWN.is_empty());
    assert_eq!(KNOWN.len(), MENU_REACTIONS.len());
    for (known, selector) in KNOWN.iter().zip(MENU_REACTIONS) {
        assert_eq!(
            selector,
            format!("menu-reaction-{}", known.code.0),
            "the selector table follows KNOWN"
        );
    }

    right_click(cx, msg!(1));
    assert!(shown(cx, "menu-reactions"));
    let row_y = y(cx, MENU_REACTIONS[0]);
    let mut left = f32::MIN;
    for selector in MENU_REACTIONS {
        assert_eq!(y(cx, selector), row_y, "{selector} is on the first line");
        assert!(
            origin(cx, selector).0 > left,
            "{selector} follows the previous button"
        );
        left = origin(cx, selector).0;
        assert!(
            inside(
                bounds(cx, "message-menu").unwrap(),
                bounds(cx, selector).unwrap()
            ),
            "{selector} fits the menu"
        );
    }
    assert!(row_y < y(cx, "menu-reply"), "the row is above the entries");
    assert!(h.commands().is_empty());
}

#[gpui::test]
fn choosing_a_type_in_the_menu_toggles_it_and_closes_the_menu(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(
        &h,
        cx,
        vec![text("g", 1), reacted(2, &[(LIKE, 1)], Some(LIKE))],
    );
    right_click(cx, msg!(2));
    click(cx, "menu-reaction-100104");
    assert_eq!(h.commands(), [toggle_command(2, FIRE)]);
    assert!(!menu_is_open(&h, cx));

    // The own type is marked from the state; choosing it again is the same command, the core removes it.
    assert_eq!(reactions_in_store(&h, cx, 2).mine, Some(ReactionCode(LIKE)));
    right_click(cx, msg!(2));
    click(cx, "menu-reaction-100102");
    assert_eq!(h.commands(), [toggle_command(2, LIKE)]);
    assert!(!menu_is_open(&h, cx));

    right_click(cx, msg!(1));
    click(cx, "menu-reaction-100109");
    assert_eq!(
        h.commands(),
        [toggle_command(1, HEART)],
        "an incoming message without reactions can be reacted to"
    );
}

#[gpui::test]
fn a_message_with_only_a_reaction_row_still_opens_the_menu(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(
        &h,
        cx,
        vec![message(
            "g",
            1,
            "bob",
            false,
            MessageBody::Unsupported("sticker".into()),
        )],
    );
    right_click(cx, msg!(1));
    assert!(menu_is_open(&h, cx));
    assert!(shown(cx, "menu-reactions"));
    for entry in ["menu-reply", "menu-copy", "menu-edit", "menu-delete"] {
        assert!(!shown(cx, entry), "{entry}: nothing else applies to it");
    }
    click(cx, "menu-reaction-100101");
    assert_eq!(h.commands(), [toggle_command(1, 100101)]);
}

#[gpui::test]
fn pending_and_failed_menus_have_no_reaction_row_and_a_deleted_message_has_no_menu(
    cx: &mut TestAppContext,
) {
    let (h, cx) = harness(cx);
    let deleted = message("g", 2, "alice", false, MessageBody::Deleted);
    let mut own_deleted = own("g", 6, "x");
    own_deleted.body = MessageBody::Deleted;
    open_with(
        &h,
        cx,
        vec![
            pending("g", 1, "p1", "жду"),
            deleted,
            failed("g", 3, "p2", "не вышло", "нет прав"),
            own_deleted,
        ],
    );

    right_click(cx, msg!(1));
    assert!(menu_is_open(&h, cx));
    assert!(shown(cx, "menu-copy"));
    cx.simulate_keystrokes("escape");
    right_click(cx, msg!(3));
    assert!(menu_is_open(&h, cx));
    cx.simulate_keystrokes("escape");
    assert!(
        !shown(cx, "menu-reactions"),
        "neither a pending nor a failed message offers reactions"
    );

    right_click(cx, msg!(2));
    assert!(!menu_is_open(&h, cx), "a deleted message has no menu");
    right_click(cx, msg!(6));
    assert!(!menu_is_open(&h, cx), "not even its own author's");
    assert!(!shown(cx, "menu-reactions"));
    assert!(h.commands().is_empty());
}

#[gpui::test]
fn a_toggle_for_a_chat_that_is_not_open_or_while_blocked_is_ignored(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![reacted(2, &[(LIKE, 1)], None)]);
    let ask = |h: &Harness, cx: &mut VisualTestContext, chat: &str| {
        h.desktop.update(cx, |d, cx| {
            d.toggle_reaction(ChatId(chat.into()), ts(2), ReactionCode(LIKE), cx)
        });
    };
    ask(&h, cx, "p");
    assert!(h.commands().is_empty(), "the chat is not the open one");
    ask(&h, cx, "g");
    assert_eq!(h.commands(), [toggle_command(2, LIKE)]);

    h.feed(cx, [ClientEvent::SessionExpired]);
    assert!(blocked(&h, cx));
    ask(&h, cx, "g");
    assert!(
        h.commands().is_empty(),
        "an expired session asks for nothing"
    );
}

#[gpui::test]
fn a_refused_reaction_rolls_back_the_overlay_and_shows_the_reason_for_a_while(
    cx: &mut TestAppContext,
) {
    let (h, cx) = harness(cx);
    let confirmed = reactions_of(&[(LIKE, 3)], None);
    open_with(&h, cx, vec![text("g", 1), reacted(2, &[(LIKE, 3)], None)]);

    click(cx, msg!(2, "reaction-100102"));
    assert_eq!(h.commands(), [toggle_command(2, LIKE)]);
    // What the core answers: the overlay at once, then the rollback with the reason when the server refuses.
    let overlay = reactions_of(&[(LIKE, 4)], Some(LIKE));
    h.feed(
        cx,
        [ClientEvent::ReactionsChanged {
            chat: chat_g(),
            timestamp: ts(2),
            reactions: overlay.clone(),
        }],
    );
    assert_eq!(reactions_in_store(&h, cx, 2), overlay);
    assert!(!shown(cx, "toast"));

    h.feed(
        cx,
        [
            ClientEvent::ReactionsChanged {
                chat: chat_g(),
                timestamp: ts(2),
                reactions: confirmed.clone(),
            },
            ClientEvent::ActionFailed {
                chat: chat_g(),
                reason: "NO_PERMISSION".into(),
            },
        ],
    );
    assert_eq!(
        reactions_in_store(&h, cx, 2),
        confirmed,
        "back to the confirmed state"
    );
    assert!(shown(cx, "toast"));
    assert_eq!(
        h.desktop
            .read_with(cx, |d, _| d.toast_text().map(str::to_string)),
        Some("NO_PERMISSION".into())
    );

    cx.executor().advance_clock(Duration::from_secs(6));
    cx.run_until_parked();
    assert_eq!(
        h.desktop
            .read_with(cx, |d, _| d.toast_text().map(str::to_string)),
        None
    );
}

/// Observation from 5.3: right-clicking a pending message right after closing another message's menu
/// seemed to open the menu "as if Sent". Not a bug, two test-side effects: the entries of a closed menu stay
/// in the debug map (`shown("menu-reply")` is true from the earlier menu whatever is open now), and the
/// open menu (192 px below the click) covers the message below it, so a right click there lands on the
/// menu or its overlay and closes it instead of opening a second one. The check therefore goes through
/// what every opening repaints, the height of the menu surface, and through what a click does; the
/// pending message sits below the menu's reach.
#[gpui::test]
fn a_menu_opened_after_another_one_closed_offers_what_its_own_message_offers(
    cx: &mut TestAppContext,
) {
    let (h, cx) = harness(cx);
    let mut messages = vec![own("g", 1, "мой")];
    messages.extend((2..=9).map(|i| text("g", i)));
    messages.push(pending("g", 10, "p1", "жду"));
    open_with(&h, cx, messages);

    right_click(cx, msg!(10));
    let copy_only = menu_height(cx);
    cx.simulate_keystrokes("escape");
    right_click(cx, msg!(1));
    let full = menu_height(cx);
    assert!(
        full > copy_only * 2.,
        "the sent message's menu is the long one: {full} against {copy_only}"
    );
    assert!(
        y(cx, msg!(10)) > y(cx, "message-menu") + full,
        "the pending message is outside the open menu"
    );

    // Closed with Escape, then the pending message.
    cx.simulate_keystrokes("escape");
    right_click(cx, msg!(10));
    assert!(menu_is_open(&h, cx));
    assert_eq!(menu_height(cx), copy_only, "after Escape");
    cx.simulate_keystrokes("escape");

    // Closed by an outside click.
    right_click(cx, msg!(1));
    click(cx, "chat-header");
    right_click(cx, msg!(10));
    assert_eq!(menu_height(cx), copy_only, "after an outside click");
    cx.simulate_keystrokes("escape");

    // A right click on another message while a menu is open only closes that menu.
    right_click(cx, msg!(1));
    right_click(cx, msg!(10));
    assert!(!menu_is_open(&h, cx));
    right_click(cx, msg!(10));
    assert!(menu_is_open(&h, cx));
    assert_eq!(
        menu_height(cx),
        copy_only,
        "after a right click on the occluded message"
    );

    click(cx, "menu-copy");
    assert_eq!(
        cx.read_from_clipboard().and_then(|item| item.text()),
        Some("жду".into())
    );
    assert!(
        h.commands().is_empty(),
        "no reply, edit, delete or reaction came out of it"
    );
    assert_eq!(composer_reply(&h, cx), None);
    assert_eq!(h.desktop.read_with(cx, |d, _| d.composer_editing()), None);
}

// ---- chat info panel (CM 4.1) ----

fn member(guid: &str, name: &str, role: MemberRole, me: bool) -> Member {
    Member {
        user: UserId(guid.into()),
        name: Some(name.into()),
        avatar: None,
        role,
        me,
    }
}

fn members_of(chat_id: &str, users: Vec<Member>, partial: bool) -> ClientEvent {
    ClientEvent::Members(ChatMembers {
        chat: ChatId(chat_id.into()),
        users,
        partial,
    })
}

fn members_failed(chat_id: &str, reason: &str, offline: bool) -> ClientEvent {
    ClientEvent::MembersFailed {
        chat: ChatId(chat_id.into()),
        reason: reason.into(),
        offline,
    }
}

/// Brings the client online the way the core does: a state is announced only when it changes.
fn go_online(h: &Harness, cx: &mut VisualTestContext) {
    if h.store.read_with(cx, |s, _| s.connection()) != ConnectionState::Online {
        h.feed(cx, [ClientEvent::Connection(ConnectionState::Online)]);
    }
}

/// Opens the group "g" with one message and its info panel; the drained commands are the member request.
fn open_info(h: &Harness, cx: &mut VisualTestContext) {
    go_online(h, cx);
    open_with(h, cx, vec![text("g", 1)]);
    click(cx, "chat-header");
    assert_eq!(
        h.commands(),
        [Command::LoadMembers(chat_g())],
        "opening asks for the members, nothing else"
    );
}

fn info_open(h: &Harness, cx: &mut VisualTestContext) -> bool {
    h.desktop.read_with(cx, |d, _| d.info_is_open())
}

#[gpui::test]
fn the_panel_lists_the_users_of_a_group_and_marks_admins_only(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_info_list(&h, cx);
    assert!(shown(cx, "info-panel"));
    assert!(
        shown(cx, "info-loading"),
        "a loading state, not an empty list"
    );
    assert!(!shown(cx, "info-count"));
    assert!(!shown(cx, "member-a"));

    h.feed(
        cx,
        [members_of(
            "g",
            vec![
                member("b", "Борис", MemberRole::Member, false),
                member("a", "Алиса", MemberRole::Admin, false),
                member("m", "Я", MemberRole::Member, true),
            ],
            false,
        )],
    );
    assert!(shown(cx, "info-count"));
    assert!(!shown(cx, "info-partial"));
    for row in ["member-a", "member-b", "member-m"] {
        assert!(shown(cx, row), "{row}");
    }
    assert!(shown(cx, "member-a-avatar"));
    assert!(shown(cx, "member-a-admin"), "the admin role is marked");
    assert!(!shown(cx, "member-b-admin"), "a plain member is not");
    assert!(!shown(cx, "member-m-admin"));
    assert!(
        y(cx, "member-b") < y(cx, "member-a"),
        "the order of the list is the server's, admins are not moved up"
    );
    assert!(h.commands().is_empty(), "viewing sends no other request");
}

#[gpui::test]
fn a_failed_load_shows_the_reason_and_retries(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_info_list(&h, cx);
    h.feed(cx, [members_failed("g", "сервер ответил ошибкой", false)]);
    assert!(shown(cx, "info-error"));
    assert!(shown(cx, "info-error-reason"));
    assert!(!shown(cx, "info-count"), "no list is presented");
    assert!(!shown(cx, "info-empty"));
    assert!(!shown(cx, "info-offline"));

    click(cx, "info-retry");
    assert_eq!(h.commands(), [Command::LoadMembers(chat_g())]);
    let state = |h: &Harness, cx: &mut VisualTestContext| {
        h.store
            .read_with(cx, |s, _| s.members_state(&chat_g()).cloned())
    };
    assert_eq!(state(&h, cx), Some(crate::store::MembersState::Loading));
    h.feed(
        cx,
        [members_of(
            "g",
            vec![member("a", "Алиса", MemberRole::Member, false)],
            false,
        )],
    );
    assert!(shown(cx, "member-a"));
    assert!(
        info_open(&h, cx),
        "the chat itself keeps working: the panel stays and the timeline is there"
    );
    assert!(shown(cx, msg!(1)));
}

#[gpui::test]
fn a_refused_list_says_so_and_is_not_an_empty_list(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_group(&h, cx);
    click(cx, row!("ch"));
    h.feed(cx, [chunk("ch", 1..=2, true)]);
    h.commands();
    click(cx, "chat-header");
    assert_eq!(h.commands(), [Command::LoadMembers(ChatId("ch".into()))]);
    h.feed(
        cx,
        [members_failed(
            "ch",
            "список участников недоступен для этой учётной записи",
            false,
        )],
    );
    click(cx, "info-row-members");
    assert!(shown(cx, "info-error-reason"));
    assert!(!shown(cx, "info-empty"));
    assert!(!shown(cx, "info-count"));
    assert!(shown(cx, "timeline"), "the chat keeps working");
}

#[gpui::test]
fn offline_the_panel_says_the_list_is_unavailable(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_info_list(&h, cx);
    h.feed(cx, [members_failed("g", "Нет соединения", true)]);
    assert!(shown(cx, "info-offline"));
    assert!(!shown(cx, "info-error"), "an offline notice, not an error");
    assert!(!shown(cx, "info-count"));
}

#[gpui::test]
fn a_loaded_list_gives_way_to_the_offline_notice_when_the_connection_drops(
    cx: &mut TestAppContext,
) {
    let (h, cx) = harness(cx);
    open_info_list(&h, cx);
    h.feed(
        cx,
        [members_of(
            "g",
            vec![member("a", "Алиса", MemberRole::Member, false)],
            false,
        )],
    );
    assert!(shown(cx, "info-count"));
    assert!(shown(cx, "member-a"));
    assert!(!shown(cx, "info-offline"));

    h.feed(cx, [ClientEvent::Connection(ConnectionState::Offline)]);
    assert!(
        shown(cx, "info-offline"),
        "an offline notice instead of the stale list"
    );
    assert!(!shown(cx, "info-error"));
    h.store.read_with(cx, |s, _| {
        let body = crate::info_panel::body(s.members_state(&chat_g()), s.connection());
        assert_eq!(body, crate::info_panel::Body::Offline);
    });
    assert!(h.commands().is_empty(), "going offline sends nothing");
}

#[gpui::test]
fn a_list_that_arrives_after_the_connection_dropped_is_not_shown(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_info_list(&h, cx);
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Offline)]);
    h.feed(
        cx,
        [members_of(
            "g",
            vec![member("a", "Алиса", MemberRole::Member, false)],
            false,
        )],
    );
    assert!(
        shown(cx, "info-offline"),
        "the late answer does not repaint the list"
    );
    assert!(!shown(cx, "info-count"));
    assert!(!shown(cx, "member-a"));
}

#[gpui::test]
fn coming_back_online_asks_for_the_list_again(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_info_list(&h, cx);
    h.feed(
        cx,
        [members_of(
            "g",
            vec![member("a", "Алиса", MemberRole::Member, false)],
            false,
        )],
    );
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Offline)]);
    assert!(h.commands().is_empty());

    h.feed(cx, [ClientEvent::Connection(ConnectionState::Connecting)]);
    assert!(
        h.commands().is_empty(),
        "nothing is asked while still connecting"
    );
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Online)]);
    assert_eq!(
        h.commands(),
        [Command::LoadMembers(chat_g())],
        "the list from before the drop is not shown as current"
    );
    assert!(shown(cx, "info-loading"));
    h.feed(
        cx,
        [members_of(
            "g",
            vec![member("a", "Алиса", MemberRole::Member, false)],
            false,
        )],
    );
    assert!(shown(cx, "info-count"));
}

fn members_now(h: &Harness, cx: &mut VisualTestContext) -> Option<crate::store::MembersState> {
    h.store
        .read_with(cx, |s, _| s.members_state(&chat_g()).cloned())
}

fn alice_list(name: &str) -> ClientEvent {
    members_of(
        "g",
        vec![member("a", name, MemberRole::Member, false)],
        false,
    )
}

fn flap(h: &Harness, cx: &mut VisualTestContext) {
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Offline)]);
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Online)]);
}

#[gpui::test]
fn a_list_requested_before_the_reconnect_is_not_shown_and_is_read_once_more(
    cx: &mut TestAppContext,
) {
    let (h, cx) = harness(cx);
    open_info_list(&h, cx);
    flap(&h, cx);
    assert!(
        h.commands().is_empty(),
        "the request is still out: no second one beside it"
    );
    assert_eq!(
        members_now(&h, cx),
        Some(crate::store::MembersState::Loading)
    );

    h.feed(cx, [alice_list("Старая")]);
    assert_eq!(
        h.commands(),
        [Command::LoadMembers(chat_g())],
        "the answer predates the reconnect: exactly one read after it"
    );
    assert_eq!(
        members_now(&h, cx),
        Some(crate::store::MembersState::Loading)
    );
    assert!(shown(cx, "info-loading"));
    assert!(!shown(cx, "member-a"), "the old answer is not shown");

    h.feed(cx, [alice_list("Новая")]);
    assert!(h.commands().is_empty());
    assert!(shown(cx, "member-a"));
    h.store
        .read_with(cx, |s, _| match s.members_state(&chat_g()) {
            Some(crate::store::MembersState::Ready(m)) => {
                assert_eq!(m.users[0].name.as_deref(), Some("Новая"))
            }
            other => panic!("{other:?}"),
        });
}

#[gpui::test]
fn a_failure_of_a_request_from_before_the_reconnect_is_read_again_too(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_info_list(&h, cx);
    flap(&h, cx);
    h.feed(cx, [members_failed("g", "Нет соединения", true)]);
    assert_eq!(h.commands(), [Command::LoadMembers(chat_g())]);
    assert_eq!(
        members_now(&h, cx),
        Some(crate::store::MembersState::Loading)
    );
    h.feed(cx, [alice_list("Алиса")]);
    assert!(shown(cx, "member-a"));
}

#[gpui::test]
fn a_second_drop_during_the_re_read_reads_again_after_it(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_info_list(&h, cx);
    h.feed(cx, [alice_list("Первая")]);
    flap(&h, cx);
    assert_eq!(
        h.commands(),
        [Command::LoadMembers(chat_g())],
        "the re-read"
    );

    flap(&h, cx);
    assert!(
        h.commands().is_empty(),
        "the re-read is still out: nothing is sent beside it"
    );
    h.feed(cx, [alice_list("Вторая")]);
    assert_eq!(
        h.commands(),
        [Command::LoadMembers(chat_g())],
        "the answer predates the second reconnect"
    );
    assert!(!shown(cx, "member-a"));

    h.feed(cx, [alice_list("Третья")]);
    assert!(h.commands().is_empty());
    h.store
        .read_with(cx, |s, _| match s.members_state(&chat_g()) {
            Some(crate::store::MembersState::Ready(m)) => {
                assert_eq!(m.users[0].name.as_deref(), Some("Третья"))
            }
            other => panic!("{other:?}"),
        });
}

#[gpui::test]
fn a_drop_during_the_re_read_whose_answer_comes_while_offline_reads_again_on_return(
    cx: &mut TestAppContext,
) {
    let (h, cx) = harness(cx);
    open_info_list(&h, cx);
    h.feed(cx, [alice_list("Первая")]);
    flap(&h, cx);
    h.commands();
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Offline)]);
    h.feed(cx, [alice_list("Вторая")]);
    assert!(shown(cx, "info-offline"), "not shown while offline");
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Online)]);
    assert_eq!(
        h.commands(),
        [Command::LoadMembers(chat_g())],
        "a list that arrived before the return is read again"
    );
}

#[gpui::test]
fn repeated_reconnects_and_retries_never_run_two_member_loads_at_once(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_info_list(&h, cx);
    flap(&h, cx);
    flap(&h, cx);
    h.desktop.update(cx, |d, cx| d.reload_info(cx));
    h.store.update(cx, |s, cx| s.load_members(chat_g(), cx));
    assert!(h.commands().is_empty(), "one request is out, no more");

    h.feed(cx, [alice_list("Старая")]);
    assert_eq!(
        h.commands(),
        [Command::LoadMembers(chat_g())],
        "one re-read, however many reconnects"
    );
    h.feed(cx, [alice_list("Новая")]);
    assert!(h.commands().is_empty());
    assert!(shown(cx, "member-a"));
}

#[test]
fn the_panel_body_follows_the_state_and_the_connection() {
    use crate::info_panel::{Body, body};
    use crate::store::MembersState;
    let users = vec![member("a", "А", MemberRole::Member, false)];
    let ready = MembersState::Ready(ChatMembers {
        chat: chat_g(),
        users,
        partial: true,
    });
    assert_eq!(
        body(Some(&ready), ConnectionState::Online),
        Body::Ready {
            shown: 1,
            partial: true
        }
    );
    assert_eq!(body(Some(&ready), ConnectionState::Offline), Body::Offline);
    assert_eq!(
        body(Some(&ready), ConnectionState::Connecting),
        Body::Offline
    );
    assert_eq!(
        body(Some(&MembersState::Loading), ConnectionState::Offline),
        Body::Loading
    );
    let failed = MembersState::Failed {
        reason: "r".into(),
        offline: false,
    };
    assert_eq!(
        body(Some(&failed), ConnectionState::Offline),
        Body::Failed("r".into())
    );
}

#[gpui::test]
fn a_bounded_list_says_how_many_are_shown_and_that_more_may_exist(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_info_list(&h, cx);
    h.feed(
        cx,
        [members_of(
            "g",
            vec![member("a", "Алиса", MemberRole::Member, false)],
            true,
        )],
    );
    assert!(shown(cx, "info-partial"));
    assert!(
        !shown(cx, "info-count"),
        "a bounded list is not presented as the full one"
    );
    assert!(shown(cx, "member-a"));

    assert_eq!(
        crate::info_panel::count_text(1000, true),
        "Показано участников: 1000. Список может быть неполным"
    );
    assert_eq!(crate::info_panel::count_text(58, false), "Участников: 58");
}

#[gpui::test]
fn a_private_chat_shows_its_partner_without_group_parts(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    go_online(&h, cx);
    open_group(&h, cx);
    click(cx, row!("p"));
    h.feed(cx, [chunk("p", 1..=2, true)]);
    h.commands();
    click(cx, "chat-header");
    let private = ChatId("p".into());
    assert_eq!(
        h.commands(),
        [Command::LoadMembers(private)],
        "the core answers from the chat row, the panel sends nothing else"
    );
    h.feed(
        cx,
        [members_of(
            "p",
            vec![member("anna", "Анна", MemberRole::Member, false)],
            false,
        )],
    );
    assert!(shown(cx, "member-anna"));
    assert!(
        !shown(cx, "member-anna-admin"),
        "no role information, no marker"
    );
    assert!(!shown(cx, "info-partial"));
    assert!(!shown(cx, "info-empty"));
}

#[gpui::test]
fn a_private_chat_without_a_named_partner_lists_nobody(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    go_online(&h, cx);
    open_group(&h, cx);
    click(cx, row!("p"));
    h.feed(cx, [chunk("p", 1..=2, true)]);
    h.commands();
    click(cx, "chat-header");
    h.feed(cx, [members_of("p", Vec::new(), false)]);
    assert!(shown(cx, "info-empty"));
    assert!(
        !shown(cx, "info-members"),
        "no participant rows, none invented"
    );
}

#[gpui::test]
fn the_panel_closes_by_header_button_escape_and_chat_switch(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_info(&h, cx);
    assert!(info_open(&h, cx));
    h.feed(
        cx,
        [members_of(
            "g",
            vec![member("a", "Алиса", MemberRole::Member, false)],
            false,
        )],
    );

    click(cx, "chat-header");
    assert!(!info_open(&h, cx), "the header toggles");
    assert!(h.commands().is_empty(), "closing sends nothing");

    click(cx, "chat-header");
    assert_eq!(
        h.commands(),
        [Command::LoadMembers(chat_g())],
        "a re-open asks again"
    );
    click(cx, "info-close");
    assert!(!info_open(&h, cx), "the close button");

    click(cx, "chat-header");
    h.commands();
    cx.simulate_keystrokes("escape");
    assert!(!info_open(&h, cx), "Escape");

    click(cx, "chat-header");
    h.commands();
    assert!(info_open(&h, cx));
    click(cx, row!("p"));
    assert!(!info_open(&h, cx), "another chat closes the panel");
    assert!(
        h.commands()
            .iter()
            .all(|c| !matches!(c, Command::LoadMembers(_))),
        "and asks for nothing"
    );
}

#[gpui::test]
fn closing_the_panel_keeps_the_timeline_scroll(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, (1..=80).map(|i| text("g", i)).collect());
    scroll(cx, 800.);
    let before = h.list(cx).logical_scroll_top();
    assert!(before.item_ix < h.list(cx).item_count(), "scrolled up");

    click(cx, "chat-header");
    h.feed(
        cx,
        [members_of(
            "g",
            vec![member("a", "Алиса", MemberRole::Admin, false)],
            false,
        )],
    );
    assert!(shown(cx, "info-panel"));
    click(cx, "info-close");
    cx.run_until_parked();
    let after = h.list(cx).logical_scroll_top();
    assert_eq!(
        (after.item_ix, after.offset_in_item),
        (before.item_ix, before.offset_in_item)
    );
}

#[gpui::test]
fn a_covered_chat_does_not_open_the_panel(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![text("g", 1)]);
    h.desktop.update(cx, |d, cx| d.toggle_log(cx));
    h.desktop.update(cx, |d, cx| d.toggle_info(cx));
    assert!(!info_open(&h, cx));
    assert!(h.commands().is_empty());
}

// ---- read-only profile (CM 4.2) ----

fn profile_of(name: Option<&str>, status: Option<&str>) -> Profile {
    Profile {
        user: UserId("me".into()),
        name: name.map(Into::into),
        avatar: None,
        status_text: status.map(Into::into),
    }
}

fn profile_state(h: &Harness, cx: &mut VisualTestContext) -> Option<crate::store::ProfileState> {
    h.store.read_with(cx, |s, _| s.profile_state().cloned())
}

fn profile_open(h: &Harness, cx: &mut VisualTestContext) -> bool {
    h.desktop.read_with(cx, |d, _| d.profile_is_open())
}

/// Opens the profile through the account menu; the drained commands are the profile request.
fn open_profile(h: &Harness, cx: &mut VisualTestContext) {
    go_online(h, cx);
    click(cx, "menu-button");
    click(cx, "menu-profile");
    assert_eq!(
        h.commands(),
        [Command::LoadProfile],
        "opening asks for the profile, nothing else"
    );
}

#[gpui::test]
fn the_account_menu_opens_the_profile_with_name_avatar_and_status(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    go_online(&h, cx);
    assert!(!shown(cx, "profile-view"));
    click(cx, "menu-button");
    assert!(shown(cx, "menu-profile"));
    click(cx, "menu-profile");
    assert_eq!(h.commands(), [Command::LoadProfile]);
    assert!(profile_open(&h, cx));
    assert_eq!(
        h.desktop.read_with(cx, |d, _| d.menu),
        AccountMenu::Closed,
        "the menu closes"
    );
    assert!(shown(cx, "profile-view"));
    assert!(
        shown(cx, "profile-loading"),
        "a loading state, not an empty profile"
    );
    assert!(!shown(cx, "profile-name"));

    h.feed(
        cx,
        [ClientEvent::Profile(profile_of(
            Some("Иван Петров"),
            Some("в отпуске до пятницы"),
        ))],
    );
    assert!(shown(cx, "profile-name"));
    assert!(shown(cx, "profile-avatar"));
    assert!(
        shown(cx, "profile-avatar-initials"),
        "initials while there is no picture"
    );
    assert!(
        shown(cx, "profile-status"),
        "the status text is shown when the server gave one"
    );
    assert!(!shown(cx, "profile-error"));
    assert!(!shown(cx, "profile-offline"));
    assert!(h.commands().is_empty(), "viewing sends no other request");
}

#[gpui::test]
fn the_profile_avatar_is_the_downloaded_picture(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_profile(&h, cx);
    let mut profile = profile_of(Some("Иван"), None);
    profile.avatar = Some(media("me-av", MediaKind::Avatar));
    h.feed(cx, [ClientEvent::Profile(profile)]);
    assert_eq!(
        h.commands(),
        [Command::FetchMedia(media("me-av", MediaKind::Avatar))]
    );
    assert!(shown(cx, "profile-avatar-initials"));
    h.feed(
        cx,
        [ClientEvent::MediaReady {
            media: media("me-av", MediaKind::Avatar),
            path: PathBuf::from("/tmp/me-av.png"),
        }],
    );
    assert!(shown(cx, "profile-avatar-image"));
}

#[gpui::test]
fn no_status_information_shows_no_status_line(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_profile(&h, cx);
    h.feed(
        cx,
        [ClientEvent::Profile(profile_of(Some("Иван Петров"), None))],
    );
    assert!(shown(cx, "profile-name"));
    assert!(!shown(cx, "profile-status"), "an empty status is no line");
}

#[gpui::test]
fn a_failed_profile_load_says_so_and_retries(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_profile(&h, cx);
    h.feed(
        cx,
        [ClientEvent::ProfileFailed {
            reason: "сервер ответил ошибкой".into(),
            offline: false,
        }],
    );
    assert!(shown(cx, "profile-error"));
    assert!(shown(cx, "profile-error-reason"));
    assert!(shown(cx, "profile-retry"));
    assert!(!shown(cx, "profile-offline"));
    assert!(
        !shown(cx, "profile-name"),
        "no name, avatar or status from anywhere else"
    );
    assert!(!shown(cx, "profile-avatar"));
    assert!(!shown(cx, "profile-status"));

    click(cx, "profile-retry");
    assert_eq!(h.commands(), [Command::LoadProfile]);
    assert_eq!(
        profile_state(&h, cx),
        Some(crate::store::ProfileState::Loading)
    );
    h.feed(cx, [ClientEvent::Profile(profile_of(Some("Иван"), None))]);
    assert!(shown(cx, "profile-name"));
    assert!(profile_open(&h, cx));
}

#[gpui::test]
fn offline_the_profile_says_it_could_not_be_loaded(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_profile(&h, cx);
    h.feed(
        cx,
        [ClientEvent::ProfileFailed {
            reason: "Нет соединения".into(),
            offline: true,
        }],
    );
    assert!(shown(cx, "profile-offline"));
    assert!(
        !shown(cx, "profile-error"),
        "an offline notice, not an error"
    );
    assert!(!shown(cx, "profile-name"));
    assert!(!shown(cx, "profile-avatar"));
    assert!(!shown(cx, "profile-status"));
}

#[gpui::test]
fn a_loaded_profile_gives_way_to_the_offline_notice_when_the_connection_drops(
    cx: &mut TestAppContext,
) {
    let (h, cx) = harness(cx);
    open_profile(&h, cx);
    h.feed(
        cx,
        [ClientEvent::Profile(profile_of(
            Some("Иван"),
            Some("на связи"),
        ))],
    );
    assert!(shown(cx, "profile-name"));
    assert!(!shown(cx, "profile-offline"));

    h.feed(cx, [ClientEvent::Connection(ConnectionState::Offline)]);
    assert!(
        shown(cx, "profile-offline"),
        "an offline notice instead of the stale profile"
    );
    assert!(!shown(cx, "profile-error"));
    h.store.read_with(cx, |s, _| {
        assert_eq!(
            crate::profile::body(s.profile_state(), s.connection()),
            crate::profile::Body::Offline
        );
    });
    assert!(h.commands().is_empty(), "going offline sends nothing");

    // Back online: the profile is asked for again, the old one is not shown as current.
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Online)]);
    assert_eq!(h.commands(), [Command::LoadProfile]);
    assert_eq!(
        profile_state(&h, cx),
        Some(crate::store::ProfileState::Loading)
    );
    assert!(shown(cx, "profile-loading"));
}

#[gpui::test]
fn a_profile_that_arrives_after_the_connection_dropped_is_not_shown(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_profile(&h, cx);
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Offline)]);
    h.feed(
        cx,
        [ClientEvent::Profile(profile_of(
            Some("Иван"),
            Some("на связи"),
        ))],
    );
    assert!(
        shown(cx, "profile-offline"),
        "the late answer does not repaint the profile"
    );
    assert!(!shown(cx, "profile-name"));
    assert!(!shown(cx, "profile-status"));
}

#[gpui::test]
fn a_profile_requested_before_the_reconnect_is_not_shown_and_is_read_once_more(
    cx: &mut TestAppContext,
) {
    let (h, cx) = harness(cx);
    open_profile(&h, cx);
    flap(&h, cx);
    assert!(
        h.commands().is_empty(),
        "the request is still out: no second one beside it"
    );
    h.store.update(cx, |s, cx| s.load_profile(cx));
    assert!(h.commands().is_empty(), "no duplicate while loading");

    h.feed(cx, [ClientEvent::Profile(profile_of(Some("Старое"), None))]);
    assert_eq!(
        h.commands(),
        [Command::LoadProfile],
        "the answer predates the reconnect: exactly one read after it"
    );
    assert_eq!(
        profile_state(&h, cx),
        Some(crate::store::ProfileState::Loading)
    );
    assert!(shown(cx, "profile-loading"));
    assert!(!shown(cx, "profile-name"));

    h.feed(cx, [ClientEvent::Profile(profile_of(Some("Новое"), None))]);
    assert!(h.commands().is_empty());
    match profile_state(&h, cx) {
        Some(crate::store::ProfileState::Ready(p)) => assert_eq!(p.name.as_deref(), Some("Новое")),
        other => panic!("{other:?}"),
    }
    assert!(shown(cx, "profile-name"));
}

#[gpui::test]
fn a_second_drop_during_the_profile_re_read_reads_again_after_it(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_profile(&h, cx);
    h.feed(cx, [ClientEvent::Profile(profile_of(Some("Первое"), None))]);
    flap(&h, cx);
    assert_eq!(h.commands(), [Command::LoadProfile], "the re-read");

    flap(&h, cx);
    assert!(h.commands().is_empty());
    h.feed(cx, [ClientEvent::Profile(profile_of(Some("Второе"), None))]);
    assert_eq!(h.commands(), [Command::LoadProfile]);
    assert!(!shown(cx, "profile-name"));

    h.feed(cx, [ClientEvent::Profile(profile_of(Some("Третье"), None))]);
    assert!(h.commands().is_empty());
    match profile_state(&h, cx) {
        Some(crate::store::ProfileState::Ready(p)) => assert_eq!(p.name.as_deref(), Some("Третье")),
        other => panic!("{other:?}"),
    }
}

#[gpui::test]
fn every_open_asks_again_and_shows_nothing_from_before(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_profile(&h, cx);
    h.feed(
        cx,
        [ClientEvent::Profile(profile_of(
            Some("Иван"),
            Some("на связи"),
        ))],
    );
    click(cx, "profile-close");
    assert!(!profile_open(&h, cx));
    assert!(h.commands().is_empty(), "closing sends nothing");

    open_profile(&h, cx);
    assert_eq!(
        profile_state(&h, cx),
        Some(crate::store::ProfileState::Loading),
        "the old profile is not current"
    );
    h.store.read_with(cx, |s, _| {
        assert_eq!(
            crate::profile::body(s.profile_state(), s.connection()),
            crate::profile::Body::Loading
        );
    });
}

#[test]
fn the_profile_body_follows_the_state() {
    use crate::profile::{Body, body};
    use crate::store::ProfileState;
    let online = ConnectionState::Online;
    assert_eq!(body(None, online), Body::Loading);
    assert_eq!(body(Some(&ProfileState::Loading), online), Body::Loading);
    assert_eq!(
        body(
            Some(&ProfileState::Failed {
                reason: "r".into(),
                offline: true
            }),
            online
        ),
        Body::Offline
    );
    assert_eq!(
        body(
            Some(&ProfileState::Failed {
                reason: "r".into(),
                offline: false
            }),
            online
        ),
        Body::Failed("r".into())
    );
    assert_eq!(
        body(Some(&ProfileState::Ready(profile_of(None, None))), online),
        Body::Ready {
            name: "Без имени".into(),
            status: None
        }
    );
    assert_eq!(
        body(
            Some(&ProfileState::Ready(profile_of(
                Some("Иван"),
                Some("занят")
            ))),
            online
        ),
        Body::Ready {
            name: "Иван".into(),
            status: Some("занят".into())
        }
    );
    let ready = ProfileState::Ready(profile_of(Some("Иван"), None));
    assert_eq!(body(Some(&ready), ConnectionState::Offline), Body::Offline);
    assert_eq!(
        body(Some(&ready), ConnectionState::Connecting),
        Body::Offline
    );
    assert_eq!(
        body(Some(&ProfileState::Loading), ConnectionState::Offline),
        Body::Loading
    );
}

#[gpui::test]
fn the_profile_has_no_input_and_changes_nothing(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_profile(&h, cx);
    h.feed(
        cx,
        [ClientEvent::Profile(profile_of(
            Some("Иван"),
            Some("на связи"),
        ))],
    );
    for selector in [
        "profile-edit",
        "profile-name-input",
        "profile-status-input",
        "profile-avatar-edit",
    ] {
        assert!(!shown(cx, selector), "{selector}");
    }
    // Clicking the fields and typing reaches no input: nothing changes and nothing is sent.
    click(cx, "profile-name");
    click(cx, "profile-status");
    cx.simulate_input("zzz");
    assert_eq!(composer_text(&h, cx), "");
    assert_eq!(
        h.desktop
            .read_with(cx, |d, cx| d.search.read(cx).content.to_string()),
        ""
    );
    assert_eq!(
        profile_state(&h, cx),
        Some(crate::store::ProfileState::Ready(profile_of(
            Some("Иван"),
            Some("на связи")
        )))
    );
    cx.run_until_parked();
    assert!(h.commands().is_empty());
}

#[gpui::test]
fn the_profile_blocks_the_chat_and_escape_closes_it(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![text("g", 1)]);
    open_profile(&h, cx);
    assert!(
        h.desktop.read_with(cx, |d, cx| d.blocked(cx)),
        "blocks the chat like other overlays"
    );
    h.desktop.update(cx, |d, cx| d.toggle_info(cx));
    assert!(
        !info_open(&h, cx),
        "the info panel does not open under the profile"
    );
    assert!(h.commands().is_empty());

    h.feed(cx, [ClientEvent::Profile(profile_of(Some("Иван"), None))]);
    cx.simulate_keystrokes("escape");
    assert!(!profile_open(&h, cx), "Escape");
    assert!(!h.desktop.read_with(cx, |d, cx| d.blocked(cx)));
    assert!(shown(cx, msg!(1)), "the chat is as it was");

    open_profile(&h, cx);
    click(cx, "profile-close");
    assert!(!profile_open(&h, cx), "the close button");
}

#[gpui::test]
fn an_ended_session_closes_the_profile(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_profile(&h, cx);
    h.feed(cx, [ClientEvent::SessionExpired]);
    assert!(!profile_open(&h, cx));
    assert!(shown(cx, "session-expired"));
}

// ---- new chat flow (CM 4.3) ----

fn person_chat(id: &str, title: &str, partner: &str) -> ChatSummary {
    let mut chat = chat(id, ChatKind::Private, title, Some(1));
    chat.partner = Some(UserId(partner.into()));
    chat
}

/// The group "g", a private chat with Анна (`anna`) and the self chat (partner `me`).
fn people_chats() -> Vec<ChatSummary> {
    vec![
        chat("g", ChatKind::Group, "Команда", Some(1)),
        person_chat("p", "Анна", "anna"),
        person_chat("s", "Избранное", "me"),
    ]
}

/// Online, the group "g" open with one message; the drained commands are the usual opening ones.
fn open_people(h: &Harness, cx: &mut VisualTestContext) {
    h.feed(
        cx,
        [
            ClientEvent::ChatsReplaced(people_chats()),
            ClientEvent::Connection(ConnectionState::Online),
        ],
    );
    click(cx, row!("g"));
    h.feed(cx, [history("g", vec![text("g", 1)], true)]);
    h.commands();
}

/// As `open_people`, with the info panel of "g" showing Алиса, Борис, Анна and the current user.
fn open_people_panel(h: &Harness, cx: &mut VisualTestContext) {
    open_people(h, cx);
    click(cx, "chat-header");
    h.commands();
    h.feed(
        cx,
        [members_of(
            "g",
            vec![
                member("alice", "Алиса", MemberRole::Member, false),
                member("boris", "Борис", MemberRole::Admin, false),
                member("anna", "Анна", MemberRole::Member, false),
                member("me", "Я", MemberRole::Member, true),
            ],
            false,
        )],
    );
    click(cx, "info-row-members");
}

fn dialog_open(h: &Harness, cx: &mut VisualTestContext) -> bool {
    h.desktop.read_with(cx, |d, _| d.new_chat_is_open())
}

/// «≡», then the creation entry of `mode`: how a user opens the dialog. Online only (offline the entry is
/// disabled).
fn press_creation_entry(cx: &mut VisualTestContext, mode: Mode) {
    click(cx, "menu-button");
    click(
        cx,
        match mode {
            Mode::Private => "menu-new-chat",
            Mode::Group => "menu-new-group",
            Mode::Channel => "menu-new-channel",
        },
    );
    cx.run_until_parked();
}

/// Chooses "Новый чат" in the menu; the dialog asks for the profile once (to know who "me" is), nothing
/// else.
fn open_dialog(h: &Harness, cx: &mut VisualTestContext) {
    press_creation_entry(cx, Mode::Private);
    assert!(dialog_open(h, cx));
    assert_eq!(
        h.commands(),
        [Command::LoadProfile],
        "opening reads the profile, creates nothing"
    );
}

fn dialog_is_group(h: &Harness, cx: &mut VisualTestContext) -> bool {
    h.desktop.read_with(cx, |d, _| d.new_chat_is_group())
}

/// Opens the dialog in `mode` through the menu, with nobody chosen. The profile is asked for at most once,
/// nothing is created.
fn open_dialog_as(h: &Harness, cx: &mut VisualTestContext, mode: Mode) {
    press_creation_entry(cx, mode);
    assert!(dialog_open(h, cx));
    let commands = h.commands();
    assert!(
        commands.is_empty() || commands == [Command::LoadProfile],
        "opening reads the profile at most, creates nothing: {commands:?}"
    );
}

fn chosen_person(h: &Harness, cx: &mut VisualTestContext) -> Option<String> {
    h.desktop
        .read_with(cx, |d, _| d.new_chat_choice().map(|c| c.user.0.clone()))
}

fn creation(h: &Harness, cx: &mut VisualTestContext) -> Option<crate::store::CreationState> {
    h.store.read_with(cx, |s, _| s.creation_state().cloned())
}

fn selected_chat(h: &Harness, cx: &mut VisualTestContext) -> Option<ChatId> {
    h.store.read_with(cx, |s, _| s.selected().cloned())
}

fn create_alice() -> Command {
    Command::CreatePrivateChat {
        user: UserId("alice".into()),
    }
}

fn creations(commands: &[Command]) -> usize {
    commands
        .iter()
        .filter(|c| matches!(c, Command::CreatePrivateChat { .. }))
        .count()
}

/// The dialog with Алиса (no chat with her yet) chosen from the open panel, ready to confirm.
fn choose_alice(h: &Harness, cx: &mut VisualTestContext) {
    open_people_panel(h, cx);
    open_dialog(h, cx);
    click(cx, "candidate-alice");
    assert_eq!(chosen_person(h, cx).as_deref(), Some("alice"));
    assert!(h.commands().is_empty(), "choosing a person sends nothing");
}

fn account_menu(h: &Harness, cx: &mut VisualTestContext) -> AccountMenu {
    h.desktop.read_with(cx, |d, _| d.menu)
}

/// The people fixture with the connection in `state`, nothing open.
fn with_connection(
    cx: &mut TestAppContext,
    state: ConnectionState,
) -> (Harness, &mut VisualTestContext) {
    harness_with(
        cx,
        vec![
            ClientEvent::ChatsReplaced(people_chats()),
            ClientEvent::Connection(state),
        ],
        |_, _| {},
    )
}

#[gpui::test]
fn the_menu_lists_the_creation_entries_a_separator_and_the_account_entries_in_order(
    cx: &mut TestAppContext,
) {
    let (h, cx) = with_connection(cx, ConnectionState::Online);
    click(cx, "menu-button");
    let order = [
        "menu-new-chat",
        "menu-new-group",
        "menu-new-channel",
        "menu-separator",
        "menu-profile",
        "menu-sign-out",
    ]
    .map(|selector| y(cx, selector));
    assert!(
        order.windows(2).all(|pair| pair[0] < pair[1]),
        "from the top: {order:?}"
    );
    assert!(h.commands().is_empty(), "opening the menu sends nothing");
}

/// `debug_bounds` entries are never removed, so each connection is looked at in a window of its own.
#[gpui::test]
fn there_is_no_new_chat_button_beside_the_search_field_and_it_gave_its_room_to_the_search(
    cx: &mut TestAppContext,
) {
    for state in [ConnectionState::Online, ConnectionState::Offline] {
        let (_h, cx) = with_connection(cx, state);
        assert!(!shown(cx, "new-chat-button"), "{state:?}");
        let (search, log) = (
            bounds(cx, "search").unwrap(),
            bounds(cx, "log-button").unwrap(),
        );
        // The header's gap is 8 px; the old button (a 13 px label, 10 px padding each side, two gaps) stood
        // in between, so the search field now ends within that gap of the log button.
        assert!(
            log.left() - search.right() <= px(9.),
            "the search field reaches the log button: {search:?} {log:?} ({state:?})"
        );
    }
}

#[gpui::test]
fn online_the_entries_close_the_menu_and_open_their_variant(cx: &mut TestAppContext) {
    let (h, cx) = with_connection(cx, ConnectionState::Online);
    click(cx, "menu-button");
    assert_eq!(account_menu(&h, cx), AccountMenu::Open);
    click(cx, "menu-new-chat");
    cx.run_until_parked();
    assert_eq!(account_menu(&h, cx), AccountMenu::Closed);
    assert!(dialog_open(&h, cx) && !dialog_is_group(&h, cx));
    assert!(shown(cx, "new-chat-view") && shown(cx, "new-chat-search"));
    assert_eq!(
        h.commands(),
        [Command::LoadProfile],
        "the dialog reads the profile; nothing is created"
    );
    assert!(shown(cx, row!("p")), "the chat list is unchanged");
    assert_eq!(h.store.read_with(cx, |s, _| s.chat_count()), 3);

    click(cx, "new-chat-cancel");
    assert!(!dialog_open(&h, cx));
    click(cx, "menu-button");
    click(cx, "menu-new-group");
    cx.run_until_parked();
    assert_eq!(account_menu(&h, cx), AccountMenu::Closed);
    assert!(dialog_open(&h, cx) && dialog_is_group(&h, cx));
    assert!(shown(cx, "new-chat-title"));
    let commands = h.commands();
    assert!(
        commands.iter().all(|c| *c == Command::LoadProfile),
        "nothing is created: {commands:?}"
    );
    assert_eq!(h.store.read_with(cx, |s, _| s.chat_count()), 3);
}

#[gpui::test]
fn online_the_channel_entry_closes_the_menu_and_opens_the_channel_dialog(cx: &mut TestAppContext) {
    let (h, cx) = with_connection(cx, ConnectionState::Online);
    click(cx, "menu-button");
    click(cx, "menu-new-channel");
    cx.run_until_parked();
    assert_eq!(account_menu(&h, cx), AccountMenu::Closed);
    assert_eq!(dialog_mode(&h, cx), Some(Mode::Channel));
    assert!(shown(cx, "new-chat-view") && shown(cx, "new-chat-title"));
    assert!(
        h.commands().is_empty(),
        "opening sends nothing, not even a read"
    );
    assert_eq!(h.store.read_with(cx, |s, _| s.chat_count()), 3);
}

#[gpui::test]
fn offline_and_connecting_the_creation_entries_do_nothing_and_the_account_entries_work(
    cx: &mut TestAppContext,
) {
    for state in [ConnectionState::Offline, ConnectionState::Connecting] {
        let (h, cx) = with_connection(cx, state);
        click(cx, "menu-button");
        for entry in ["menu-new-chat", "menu-new-group", "menu-new-channel"] {
            click(cx, entry);
            cx.run_until_parked();
            assert_eq!(
                account_menu(&h, cx),
                AccountMenu::Open,
                "{entry} leaves the menu open ({state:?})"
            );
            assert!(!dialog_open(&h, cx), "{entry} ({state:?})");
            assert!(h.commands().is_empty(), "{entry} ({state:?})");
        }
        click(cx, "menu-sign-out");
        assert_eq!(account_menu(&h, cx), AccountMenu::ConfirmSignOut);
        assert!(h.commands().is_empty(), "confirmation first");
        click(cx, "cancel-sign-out");
        assert_eq!(account_menu(&h, cx), AccountMenu::Closed);

        click(cx, "menu-button");
        click(cx, "menu-profile");
        assert!(
            profile_open(&h, cx),
            "the profile does not depend on the connection ({state:?})"
        );
        assert_eq!(account_menu(&h, cx), AccountMenu::Closed);
        assert!(!dialog_open(&h, cx));
    }
}

#[gpui::test]
fn the_entries_follow_the_connection_while_the_menu_stays_open(cx: &mut TestAppContext) {
    let (h, cx) = with_connection(cx, ConnectionState::Online);
    click(cx, "menu-button");
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Offline)]);
    assert_eq!(
        account_menu(&h, cx),
        AccountMenu::Open,
        "a drop does not close the menu"
    );
    click(cx, "menu-new-chat");
    cx.run_until_parked();
    assert_eq!(account_menu(&h, cx), AccountMenu::Open);
    assert!(!dialog_open(&h, cx));
    assert!(h.commands().is_empty());

    h.feed(cx, [ClientEvent::Connection(ConnectionState::Online)]);
    assert_eq!(account_menu(&h, cx), AccountMenu::Open);
    click(cx, "menu-new-group");
    cx.run_until_parked();
    assert_eq!(account_menu(&h, cx), AccountMenu::Closed);
    assert!(dialog_open(&h, cx) && dialog_is_group(&h, cx));
}

#[test]
fn a_disabled_menu_entry_is_muted_without_hover_or_pointer() {
    use crate::desktop::{MenuEntryStyle, menu_entry_style};
    assert_eq!(
        menu_entry_style(true),
        MenuEntryStyle {
            muted: false,
            interactive: true
        }
    );
    assert_eq!(
        menu_entry_style(false),
        MenuEntryStyle {
            muted: true,
            interactive: false
        }
    );
}

#[gpui::test]
fn the_menu_panel_is_inside_the_smallest_window_also_with_the_connection_banner(
    cx: &mut TestAppContext,
) {
    for state in [ConnectionState::Online, ConnectionState::Offline] {
        let (_h, cx) = with_connection(cx, state);
        cx.simulate_resize(size(px(850.), px(560.)));
        click(cx, "menu-button");
        let last = bounds(cx, "menu-sign-out").unwrap();
        assert!(
            last.bottom() + px(6.) <= px(560.),
            "the panel's bottom (last row and 6 px padding) is in the window: {last:?} ({state:?})"
        );
    }
}

/// The connection banner pushes the header down; the panel must follow it, or it would cover «≡» and the
/// button could not close the menu.
#[gpui::test]
fn the_menu_button_closes_an_open_menu_with_or_without_the_connection_banner(
    cx: &mut TestAppContext,
) {
    for state in [
        ConnectionState::Online,
        ConnectionState::Offline,
        ConnectionState::Connecting,
    ] {
        let (h, cx) = with_connection(cx, state);
        click(cx, "menu-button");
        assert_eq!(account_menu(&h, cx), AccountMenu::Open, "{state:?}");
        let button = bounds(cx, "menu-button").unwrap();
        assert!(
            bounds(cx, "menu-new-chat").unwrap().top() >= button.bottom(),
            "the panel starts below «≡», it does not cover it ({state:?})"
        );
        click(cx, "menu-button");
        assert_eq!(account_menu(&h, cx), AccountMenu::Closed, "{state:?}");
        assert!(!dialog_open(&h, cx), "{state:?}");
        assert!(h.commands().is_empty(), "{state:?}");
    }
}

#[gpui::test]
fn the_dialog_offers_known_people_without_the_current_user_or_duplicates(cx: &mut TestAppContext) {
    use crate::new_chat::candidates;
    let (h, cx) = harness(cx);
    open_people_panel(&h, cx);
    let names = |h: &Harness, cx: &mut VisualTestContext, panel: Option<ChatId>| -> Vec<String> {
        h.store.read_with(cx, |s, _| {
            candidates(s, panel.as_ref())
                .into_iter()
                .map(|c| c.name)
                .collect()
        })
    };
    assert_eq!(
        names(&h, cx, Some(chat_g())),
        ["Алиса", "Анна", "Борис"],
        "private partners and the open panel's members, once each; not the self chat, not the `me` member"
    );
    assert_eq!(
        names(&h, cx, None),
        ["Анна"],
        "without the panel only the partners of private chats are known"
    );
    assert_eq!(
        names(&h, cx, Some(ChatId("p".into()))),
        ["Анна"],
        "a panel without a loaded list adds nobody"
    );

    open_dialog(&h, cx);
    for row in ["candidate-alice", "candidate-boris", "candidate-anna"] {
        assert!(shown(cx, row), "{row}");
    }
    assert!(!shown(cx, "candidate-me"), "never the current user");

    // The loaded profile names the current user even when no member list does.
    h.feed(cx, [ClientEvent::Profile(profile_of(Some("Я"), None))]);
    h.store
        .read_with(cx, |s, _| assert_eq!(candidates(s, None).len(), 1));
}

#[gpui::test]
fn a_closed_panel_adds_no_candidates(cx: &mut TestAppContext) {
    use crate::new_chat::candidates;
    let (h, cx) = harness(cx);
    open_people_panel(&h, cx);
    click(cx, "info-close");
    open_dialog(&h, cx);
    assert!(shown(cx, "candidate-anna"));
    assert!(
        !shown(cx, "candidate-alice"),
        "members of a chat whose panel is closed are not offered"
    );
    h.store
        .read_with(cx, |s, _| assert_eq!(candidates(s, None).len(), 1));
}

#[gpui::test]
fn typing_narrows_the_people_and_enter_creates_nothing(cx: &mut TestAppContext) {
    use crate::new_chat::{candidates, matching};
    let (h, cx) = harness(cx);
    open_people_panel(&h, cx);
    open_dialog(&h, cx);
    cx.simulate_input("бор");
    assert_eq!(
        h.desktop
            .read_with(cx, |d, cx| d.new_chat_query(cx))
            .as_deref(),
        Some("бор")
    );
    h.store.read_with(cx, |s, _| {
        let all = candidates(s, Some(&chat_g()));
        assert_eq!(
            matching(&all, " БОР ")
                .iter()
                .map(|c| c.name.as_str())
                .collect::<Vec<_>>(),
            ["Борис"]
        );
        assert_eq!(matching(&all, "").len(), 3);
    });
    assert_eq!(composer_text(&h, cx), "", "the text went to the dialog");

    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(
        h.commands().is_empty(),
        "Enter in the search field sends nothing"
    );
    assert!(dialog_open(&h, cx));
    assert_eq!(creation(&h, cx), None);

    // Also with a person chosen: only the button creates.
    click(cx, "candidate-boris");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(chosen_person(&h, cx).as_deref(), Some("boris"));
    assert!(h.commands().is_empty());
    assert_eq!(creation(&h, cx), None);

    cx.simulate_input("яяя");
    assert!(
        shown(cx, "new-chat-nomatch"),
        "a query nobody matches says so"
    );
}

#[gpui::test]
fn an_account_with_nobody_known_says_so(cx: &mut TestAppContext) {
    let (h, cx) = harness_with(
        cx,
        vec![
            ClientEvent::ChatsReplaced(vec![chat("g", ChatKind::Group, "Команда", Some(1))]),
            ClientEvent::Connection(ConnectionState::Online),
        ],
        |_, _| {},
    );
    open_dialog(&h, cx);
    h.feed(cx, [ClientEvent::Profile(profile_of(Some("Я"), None))]);
    assert!(
        shown(cx, "new-chat-empty"),
        "the identity is known now, and nobody else is"
    );
    assert!(!shown(cx, "new-chat-participant"));
}

#[gpui::test]
fn the_self_chat_is_not_offered_before_the_identity_is_known(cx: &mut TestAppContext) {
    let (h, cx) = harness_with(
        cx,
        vec![
            ClientEvent::ChatsReplaced(people_chats()),
            ClientEvent::Connection(ConnectionState::Online),
        ],
        |_, _| {},
    );
    // Cold start: no profile and no member list, so nobody can tell which partner is the current user.
    open_dialog(&h, cx);
    assert!(
        shown(cx, "new-chat-identity"),
        "the dialog says it is still loading"
    );
    for row in ["candidate-me", "candidate-anna"] {
        assert!(!shown(cx, row), "{row} waits for the identity");
    }
    h.store.read_with(cx, |s, _| {
        assert!(crate::new_chat::candidates(s, None).is_empty())
    });

    // The profile fails: the self chat stays out and the dialog says why.
    h.feed(
        cx,
        [ClientEvent::ProfileFailed {
            reason: "Нет соединения".into(),
            offline: true,
        }],
    );
    assert!(shown(cx, "new-chat-identity"));
    assert!(!shown(cx, "candidate-me") && !shown(cx, "candidate-anna"));
    h.store.read_with(cx, |s, _| {
        assert!(matches!(
            s.profile_state(),
            Some(crate::store::ProfileState::Failed { .. })
        ));
        assert!(!crate::new_chat::identity_known(s));
        assert!(
            crate::new_chat::candidates(s, None).is_empty(),
            "a failed profile leaves the self chat out"
        );
    });
    assert_eq!(h.commands(), [], "nothing is created or retried by itself");

    // The profile arrives on another try: the others are offered, the current user never.
    h.store.update(cx, |s, cx| s.load_profile(cx));
    h.feed(cx, [ClientEvent::Profile(profile_of(Some("Я"), None))]);
    h.store
        .read_with(cx, |s, _| assert!(crate::new_chat::identity_known(s)));
    assert!(shown(cx, "candidate-anna"));
    assert!(!shown(cx, "candidate-me"));
}

#[gpui::test]
fn the_confirmation_lists_the_participant_and_one_confirm_sends_one_command(
    cx: &mut TestAppContext,
) {
    let (h, cx) = harness(cx);
    open_people_panel(&h, cx);
    open_dialog(&h, cx);
    assert!(!shown(cx, "new-chat-participant"), "nobody is chosen yet");
    assert!(shown(cx, "new-chat-create") && shown(cx, "new-chat-cancel"));
    click(cx, "new-chat-create");
    assert!(
        h.commands().is_empty(),
        "nothing to create before a person is chosen"
    );

    click(cx, "candidate-alice");
    assert!(
        shown(cx, "new-chat-participant"),
        "the participant is listed"
    );
    assert!(shown(cx, "new-chat-participant-avatar"));
    assert_eq!(creation(&h, cx), None);
    assert!(h.commands().is_empty());

    click(cx, "new-chat-create");
    click(cx, "new-chat-create");
    cx.run_until_parked();
    assert_eq!(
        h.commands(),
        [create_alice()],
        "one command per confirm, also on a double click"
    );
    assert_eq!(
        creation(&h, cx),
        Some(crate::store::CreationState::InFlight)
    );
    assert!(shown(cx, "new-chat-sending"));
    h.store.read_with(cx, |s, _| {
        assert!(
            !crate::new_chat::can_create(true, s.creation_state()),
            "the button is disabled while in flight"
        );
    });
    click(cx, "candidate-boris");
    assert_eq!(
        chosen_person(&h, cx).as_deref(),
        Some("alice"),
        "the choice is locked while in flight"
    );
    assert!(h.commands().is_empty());
}

#[gpui::test]
fn a_created_chat_closes_the_dialog_and_is_opened(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    choose_alice(&h, cx);
    click(cx, "new-chat-create");
    assert_eq!(h.commands(), [create_alice()]);
    let mut chats = people_chats();
    chats.push(person_chat("n", "Алиса", "alice"));
    h.feed(
        cx,
        [
            ClientEvent::ChatsReplaced(chats),
            ClientEvent::ChatCreated {
                chat: Some(ChatId("n".into())),
                existing: false,
            },
        ],
    );
    assert!(!dialog_open(&h, cx));
    assert_eq!(creation(&h, cx), None);
    assert_eq!(
        selected_chat(&h, cx),
        Some(ChatId("n".into())),
        "the created chat is opened"
    );
    assert_eq!(
        h.commands(),
        [Command::OpenChat(ChatId("n".into()))],
        "nothing is created a second time"
    );
    assert!(shown(cx, row!("n")), "it is in the list");
}

#[gpui::test]
fn a_created_chat_the_list_does_not_name_closes_the_dialog_and_is_opened_once_listed(
    cx: &mut TestAppContext,
) {
    let (h, cx) = harness(cx);
    choose_alice(&h, cx);
    click(cx, "new-chat-create");
    h.commands();
    h.feed(
        cx,
        [ClientEvent::ChatCreated {
            chat: None,
            existing: false,
        }],
    );
    assert!(!dialog_open(&h, cx));
    assert_eq!(
        selected_chat(&h, cx),
        Some(chat_g()),
        "nothing to open yet, the open chat stays"
    );
    assert!(h.commands().is_empty());

    // The list later shows the private chat with that person: it is opened (spec "New private chat").
    let mut chats = people_chats();
    chats.push(person_chat("n", "Алиса", "alice"));
    h.feed(cx, [ClientEvent::ChatsReplaced(chats)]);
    assert_eq!(selected_chat(&h, cx), Some(ChatId("n".into())));
    assert_eq!(h.commands(), [Command::OpenChat(ChatId("n".into()))]);
}

#[gpui::test]
fn a_person_with_a_chat_opens_that_chat_without_a_command(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_people_panel(&h, cx);
    open_dialog(&h, cx);
    click(cx, "candidate-anna");
    assert!(!dialog_open(&h, cx), "no confirmation: nothing is created");
    assert_eq!(selected_chat(&h, cx), Some(ChatId("p".into())));
    let commands = h.commands();
    assert_eq!(creations(&commands), 0);
    assert_eq!(commands, [Command::OpenChat(ChatId("p".into()))]);
    assert_eq!(creation(&h, cx), None);
}

/// The chats of the account as the adapter turns them into rows, for the registry `users`.
fn adapted_private_chats(
    entries: &[(&str, Option<&str>, &str)],
    users: &[(&str, &str)],
) -> Vec<ChatSummary> {
    use yandex_proto::wire::{WireChat, WireChatKind, WireUser};
    let users: std::collections::HashMap<String, WireUser> = users
        .iter()
        .map(|(guid, name)| {
            let user = WireUser {
                guid: (*guid).into(),
                display_name: Some((*name).into()),
                avatar_id: None,
                uid: None,
            };
            ((*guid).into(), user)
        })
        .collect();
    entries
        .iter()
        .map(|(id, title, partner)| {
            let wire = WireChat {
                id: (*id).into(),
                kind: WireChatKind::Private,
                title: title.map(Into::into),
                avatar_id: None,
                partner_guid: Some((*partner).into()),
                last_activity: Some(1),
                unread: 0,
                muted: false,
                last_message: None,
                pinned: None,
                pin_action_ts: None,
                rights: None,
                version: None,
                description: None,
                raw: serde_json::Value::Null,
                meeting: None,
            };
            crate::yandex_backend::summary(&wire, "me", &users)
        })
        .collect()
}

#[gpui::test]
fn the_dialog_offers_a_person_by_the_looked_up_name_and_still_offers_one_without_a_name(
    cx: &mut TestAppContext,
) {
    use crate::new_chat::candidates;
    let chats = adapted_private_chats(
        &[
            ("n1", Some("Unknown"), "ivan"),
            ("n2", None, "ghost"),
            ("s", Some("Избранное"), "me"),
        ],
        &[("ivan", "Иван Петров")],
    );
    let (h, cx) = harness_with(
        cx,
        vec![
            ClientEvent::ChatsReplaced(chats),
            ClientEvent::Connection(ConnectionState::Online),
        ],
        |_, _| {},
    );
    open_dialog(&h, cx);
    h.feed(cx, [ClientEvent::Profile(profile_of(Some("Я"), None))]);
    let names: Vec<_> = h.store.read_with(cx, |s, _| {
        candidates(s, None).into_iter().map(|c| c.name).collect()
    });
    assert_eq!(names, ["Без названия", "Иван Петров"]);
    for row in ["candidate-ivan", "candidate-ghost"] {
        assert!(shown(cx, row), "{row}");
    }
    assert!(!shown(cx, "candidate-me"));
    // The row of the chat list carries the same name.
    h.store.read_with(cx, |s, _| {
        let titles: Vec<_> = s
            .visible_chats("", ChatFilter::All)
            .iter()
            .map(|c| c.title.as_str())
            .collect();
        assert!(titles.contains(&"Иван Петров") && !titles.contains(&"Unknown"));
    });

    // The person has a chat: choosing opens it and creates nothing.
    click(cx, "candidate-ivan");
    assert!(!dialog_open(&h, cx));
    assert_eq!(selected_chat(&h, cx), Some(ChatId("n1".into())));
    let commands = h.commands();
    assert_eq!(creations(&commands), 0);
    assert_eq!(commands, [Command::OpenChat(ChatId("n1".into()))]);
}

#[gpui::test]
fn a_chat_that_appeared_meanwhile_is_opened_instead_of_created(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    choose_alice(&h, cx);
    let mut chats = people_chats();
    chats.push(person_chat("n", "Алиса", "alice"));
    h.feed(cx, [ClientEvent::ChatsReplaced(chats)]);
    click(cx, "new-chat-create");
    assert!(!dialog_open(&h, cx));
    assert_eq!(selected_chat(&h, cx), Some(ChatId("n".into())));
    assert_eq!(
        creations(&h.commands()),
        0,
        "the existing chat is opened, no request goes out"
    );
}

#[gpui::test]
fn a_rejection_shows_the_reason_keeps_the_data_and_never_retries(cx: &mut TestAppContext) {
    use crate::new_chat::{Notice, notice};
    let (h, cx) = harness(cx);
    choose_alice(&h, cx);
    cx.simulate_input("али");
    click(cx, "new-chat-create");
    assert_eq!(h.commands(), [create_alice()]);
    h.feed(
        cx,
        [ClientEvent::CreationFailed {
            reason: "сервер отказал: нельзя создать чат".into(),
            unknown: false,
        }],
    );
    assert!(shown(cx, "new-chat-error"));
    assert!(!shown(cx, "new-chat-unknown"));
    assert!(dialog_open(&h, cx), "the dialog stays open");
    assert_eq!(
        chosen_person(&h, cx).as_deref(),
        Some("alice"),
        "the choice is kept"
    );
    assert_eq!(
        h.desktop
            .read_with(cx, |d, cx| d.new_chat_query(cx))
            .as_deref(),
        Some("али"),
        "so is the typed text"
    );
    h.store.read_with(cx, |s, _| {
        assert_eq!(
            notice(s.creation_state()),
            Notice::Failed("сервер отказал: нельзя создать чат".into())
        );
        assert!(
            crate::new_chat::can_create(true, s.creation_state()),
            "another explicit attempt is possible"
        );
    });
    cx.run_until_parked();
    assert!(h.commands().is_empty(), "nothing is sent by itself");

    click(cx, "new-chat-create");
    assert_eq!(
        h.commands(),
        [create_alice()],
        "only the user's press tries again"
    );
    assert_eq!(
        creation(&h, cx),
        Some(crate::store::CreationState::InFlight)
    );
}

#[gpui::test]
fn an_unknown_result_is_said_honestly_and_not_retried(cx: &mut TestAppContext) {
    use crate::new_chat::{Notice, notice};
    let (h, cx) = harness(cx);
    choose_alice(&h, cx);
    click(cx, "new-chat-create");
    h.commands();
    h.feed(
        cx,
        [
            ClientEvent::ChatsReplaced(people_chats()),
            ClientEvent::CreationFailed {
                reason: "Результат неизвестен: чат мог быть создан".into(),
                unknown: true,
            },
        ],
    );
    assert!(shown(cx, "new-chat-unknown"));
    assert!(
        !shown(cx, "new-chat-error"),
        "not presented as a plain failure"
    );
    assert!(dialog_open(&h, cx));
    assert_eq!(chosen_person(&h, cx).as_deref(), Some("alice"));
    h.store.read_with(cx, |s, _| {
        assert_eq!(
            notice(s.creation_state()),
            Notice::Unknown("Результат неизвестен: чат мог быть создан".into())
        );
    });
    cx.run_until_parked();
    assert!(h.commands().is_empty(), "no second request");
}

#[gpui::test]
fn an_unverified_result_says_the_list_could_not_be_read_and_the_next_attempt_is_the_users(
    cx: &mut TestAppContext,
) {
    use crate::new_chat::{Notice, notice};
    let (h, cx) = harness(cx);
    choose_alice(&h, cx);
    click(cx, "new-chat-create");
    h.commands();
    h.feed(
        cx,
        [ClientEvent::CreationUnverified {
            reason: "Результат неизвестен: список не обновлён".into(),
        }],
    );
    assert!(shown(cx, "new-chat-unverified"));
    assert!(
        !shown(cx, "new-chat-unknown"),
        "the list was not refreshed, the dialog must not say it was"
    );
    assert!(!shown(cx, "new-chat-error"));
    assert!(dialog_open(&h, cx));
    assert_eq!(chosen_person(&h, cx).as_deref(), Some("alice"));
    h.store.read_with(cx, |s, _| {
        assert_eq!(
            notice(s.creation_state()),
            Notice::Unverified("Результат неизвестен: список не обновлён".into())
        );
        assert!(crate::new_chat::can_create(true, s.creation_state()));
    });
    cx.run_until_parked();
    assert!(h.commands().is_empty(), "no second request by itself");

    click(cx, "new-chat-create");
    assert_eq!(
        h.commands(),
        [create_alice()],
        "the core owes the list check; the press is the user's"
    );
    assert_eq!(
        creation(&h, cx),
        Some(crate::store::CreationState::InFlight)
    );
}

#[gpui::test]
fn a_chat_that_appeared_after_an_unknown_result_is_opened(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    choose_alice(&h, cx);
    click(cx, "new-chat-create");
    h.commands();
    let mut chats = people_chats();
    chats.push(person_chat("n", "Алиса", "alice"));
    h.feed(
        cx,
        [
            ClientEvent::ChatsReplaced(chats),
            ClientEvent::ChatCreated {
                chat: Some(ChatId("n".into())),
                existing: true,
            },
        ],
    );
    assert!(!dialog_open(&h, cx));
    assert_eq!(selected_chat(&h, cx), Some(ChatId("n".into())));
    assert_eq!(creations(&h.commands()), 0);
}

#[gpui::test]
fn offline_the_refusal_is_shown_and_the_data_kept(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    choose_alice(&h, cx);
    cx.simulate_input("али");
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Offline)]);
    assert!(
        dialog_open(&h, cx),
        "losing the connection does not close the dialog"
    );
    click(cx, "new-chat-create");
    // The core refuses at once, without a request to the server; the dialog says so.
    h.feed(
        cx,
        [ClientEvent::CreationFailed {
            reason: "Нет соединения".into(),
            unknown: false,
        }],
    );
    assert!(shown(cx, "new-chat-error"));
    assert!(dialog_open(&h, cx));
    assert_eq!(chosen_person(&h, cx).as_deref(), Some("alice"));
    assert_eq!(
        h.desktop
            .read_with(cx, |d, cx| d.new_chat_query(cx))
            .as_deref(),
        Some("али")
    );
    assert_eq!(
        creation(&h, cx),
        Some(crate::store::CreationState::Failed {
            reason: "Нет соединения".into(),
            unknown: false
        })
    );
    assert_eq!(
        creations(&h.commands()),
        1,
        "the one command of the press; the core answered it offline"
    );
}

#[gpui::test]
fn cancel_and_escape_close_the_dialog_without_sending(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    choose_alice(&h, cx);
    click(cx, "new-chat-cancel");
    assert!(!dialog_open(&h, cx));
    assert!(h.commands().is_empty());
    assert_eq!(creation(&h, cx), None);

    open_dialog_again(&h, cx);
    click(cx, "candidate-alice");
    cx.simulate_keystrokes("escape");
    assert!(!dialog_open(&h, cx), "Escape");
    assert!(h.commands().is_empty());
    assert!(
        info_open(&h, cx),
        "Escape closed the dialog, the panel under it stays"
    );

    // A failure is forgotten with the dialog.
    open_dialog_again(&h, cx);
    click(cx, "candidate-alice");
    click(cx, "new-chat-create");
    h.commands();
    h.feed(
        cx,
        [ClientEvent::CreationFailed {
            reason: "нельзя".into(),
            unknown: false,
        }],
    );
    click(cx, "new-chat-cancel");
    assert!(!dialog_open(&h, cx));
    assert_eq!(creation(&h, cx), None);
}

/// A second opening in the same window: the profile is known by now, so nothing is requested.
fn open_dialog_again(h: &Harness, cx: &mut VisualTestContext) {
    h.feed(cx, [ClientEvent::Profile(profile_of(Some("Я"), None))]);
    press_creation_entry(cx, Mode::Private);
    assert!(dialog_open(h, cx));
}

#[gpui::test]
fn a_creation_in_flight_keeps_the_dialog_until_its_outcome_is_shown(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    choose_alice(&h, cx);
    click(cx, "new-chat-create");
    h.commands();
    click(cx, "new-chat-cancel");
    cx.simulate_keystrokes("escape");
    assert!(
        dialog_open(&h, cx),
        "a request that is out cannot be recalled; its outcome has to reach the user"
    );
    h.feed(
        cx,
        [ClientEvent::CreationFailed {
            reason: "нельзя".into(),
            unknown: false,
        }],
    );
    assert!(shown(cx, "new-chat-error"));
    cx.simulate_keystrokes("escape");
    assert!(!dialog_open(&h, cx));
}

fn create_group(title: &str, users: &[&str]) -> Command {
    Command::CreateGroupChat {
        title: title.into(),
        users: users.iter().map(|u| UserId((*u).into())).collect(),
    }
}

fn group_creations(commands: &[Command]) -> usize {
    commands
        .iter()
        .filter(|c| matches!(c, Command::CreateGroupChat { .. }))
        .count()
}

fn members_chosen(h: &Harness, cx: &mut VisualTestContext) -> Vec<String> {
    h.desktop.read_with(cx, |d, _| d.new_chat_members())
}

fn group_title(h: &Harness, cx: &mut VisualTestContext) -> String {
    h.desktop
        .read_with(cx, |d, cx| d.new_chat_title(cx))
        .unwrap_or_default()
}

/// The dialog in its group variant over the panel of "g" (Алиса, Борис, Анна offered); the title field has
/// the focus. Nothing was sent.
fn open_group_dialog(h: &Harness, cx: &mut VisualTestContext) {
    open_people_panel(h, cx);
    open_dialog_as(h, cx, Mode::Group);
    assert!(dialog_is_group(h, cx));
}

/// The group dialog with a title and Алиса and Борис picked, ready to confirm.
fn fill_group(h: &Harness, cx: &mut VisualTestContext) {
    open_group_dialog(h, cx);
    cx.simulate_input("Дружба");
    click(cx, "candidate-alice");
    click(cx, "candidate-boris");
    assert_eq!(group_title(h, cx), "Дружба");
    assert_eq!(members_chosen(h, cx), ["alice", "boris"]);
}

#[test]
fn the_dialog_heading_names_its_variant() {
    assert_eq!(Mode::Private.heading(), "Новый чат");
    assert_eq!(Mode::Group.heading(), "Новая группа");
    assert_eq!(Mode::Channel.heading(), "Новый канал");
}

/// `debug_bounds` entries are never removed, so each variant is looked at in a window of its own.
#[gpui::test]
fn the_group_variant_opens_directly_with_its_own_fields_and_no_tabs(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_group_dialog(&h, cx);
    assert!(shown(cx, "new-chat-heading"));
    assert!(
        shown(cx, "new-chat-title") && shown(cx, "new-chat-search"),
        "a group has a title and a search that narrows its people"
    );
    assert!(shown(cx, "new-chat-members-empty"), "nobody is in yet");
    assert!(
        !shown(cx, "new-chat-mode-private") && !shown(cx, "new-chat-mode-group"),
        "no control switches the variant"
    );
    assert!(h.commands().is_empty());
}

#[gpui::test]
fn the_private_variant_opens_directly_with_its_own_fields_and_no_tabs(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_people_panel(&h, cx);
    open_dialog_as(&h, cx, Mode::Private);
    assert!(!dialog_is_group(&h, cx));
    assert!(shown(cx, "new-chat-heading"));
    assert!(shown(cx, "new-chat-search"));
    assert!(!shown(cx, "new-chat-title"), "a private chat has no title");
    assert!(!shown(cx, "new-chat-members-empty"));
    assert!(
        !shown(cx, "new-chat-mode-private") && !shown(cx, "new-chat-mode-group"),
        "no control switches the variant"
    );
    assert!(h.commands().is_empty());
}

#[gpui::test]
fn a_person_passed_to_a_group_dialog_is_not_carried_into_it(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_people_panel(&h, cx);
    h.desktop.update(cx, |d, cx| {
        d.open_new_chat(Mode::Group, Some(person("zoya", "Зоя")), cx)
    });
    cx.run_until_parked();
    assert!(dialog_open(&h, cx) && dialog_is_group(&h, cx));
    assert_eq!(chosen_person(&h, cx), None);
    assert!(members_chosen(&h, cx).is_empty());
}

#[gpui::test]
fn the_first_field_of_the_variant_has_the_focus_when_the_dialog_opens(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_people_panel(&h, cx);
    open_dialog_as(&h, cx, Mode::Private);
    cx.simulate_input("бор");
    assert_eq!(
        h.desktop
            .read_with(cx, |d, cx| d.new_chat_query(cx))
            .as_deref(),
        Some("бор"),
        "a private chat starts in the search field"
    );
    assert_eq!(group_title(&h, cx), "");
    assert_eq!(composer_text(&h, cx), "");
    click(cx, "new-chat-cancel");

    open_dialog_as(&h, cx, Mode::Group);
    cx.simulate_input("Дружба");
    assert_eq!(group_title(&h, cx), "Дружба", "a group starts in the title");
    assert_eq!(
        h.desktop
            .read_with(cx, |d, cx| d.new_chat_query(cx))
            .as_deref(),
        Some(""),
        "the search field got nothing"
    );
    assert_eq!(composer_text(&h, cx), "");
    assert!(h.commands().is_empty());
}

#[gpui::test]
fn a_click_selects_and_deselects_and_a_cross_removes_a_participant(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_group_dialog(&h, cx);
    for row in ["candidate-alice", "candidate-boris", "candidate-anna"] {
        assert!(shown(cx, row), "{row}");
    }
    assert!(!shown(cx, "candidate-alice-check"));

    click(cx, "candidate-alice");
    assert_eq!(members_chosen(&h, cx), ["alice"]);
    assert!(shown(cx, "candidate-alice-check"), "the row is marked");
    assert!(shown(cx, "new-chat-member-alice"), "and listed");
    assert!(shown(cx, "new-chat-member-alice-avatar"));
    assert!(dialog_open(&h, cx), "choosing never closes the dialog");

    click(cx, "candidate-alice");
    assert!(
        members_chosen(&h, cx).is_empty(),
        "a second click takes them out"
    );
    assert!(shown(cx, "new-chat-members-empty"));

    click(cx, "candidate-boris");
    click(cx, "candidate-alice");
    click(cx, "candidate-anna");
    assert_eq!(
        members_chosen(&h, cx),
        ["boris", "alice", "anna"],
        "in the order they were picked"
    );
    click(cx, "new-chat-remove-alice");
    assert_eq!(members_chosen(&h, cx), ["boris", "anna"]);
    assert!(shown(cx, "candidate-boris-check") && shown(cx, "candidate-anna-check"));
    assert_eq!(
        chosen_person(&h, cx),
        None,
        "the private choice is separate"
    );
    assert!(
        h.commands().is_empty(),
        "selecting and removing send nothing"
    );
}

#[gpui::test]
fn a_known_private_chat_is_not_opened_from_the_group_variant(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_group_dialog(&h, cx);
    click(cx, "candidate-anna");
    assert!(
        dialog_open(&h, cx),
        "a person with a private chat is just a participant"
    );
    assert_eq!(members_chosen(&h, cx), ["anna"]);
    assert_eq!(selected_chat(&h, cx), Some(chat_g()));
    assert!(h.commands().is_empty(), "no chat is opened");

    cx.simulate_input("Свои");
    click(cx, "new-chat-create");
    assert_eq!(
        h.commands(),
        [create_group("Свои", &["anna"])],
        "a group is created even with someone a private chat exists with"
    );
}

#[gpui::test]
fn create_is_disabled_without_a_usable_title_or_a_participant(cx: &mut TestAppContext) {
    use crate::new_chat::{can_create_group, title_ok};
    let (h, cx) = harness(cx);
    open_group_dialog(&h, cx);
    assert!(shown(cx, "new-chat-create"));

    // Nothing at all.
    click(cx, "new-chat-create");
    assert!(h.commands().is_empty());

    // A participant, no title.
    click(cx, "candidate-alice");
    click(cx, "new-chat-create");
    assert!(h.commands().is_empty(), "no title");

    // A blank title is no title.
    cx.simulate_input("   ");
    assert_eq!(group_title(&h, cx), "   ");
    click(cx, "new-chat-create");
    assert!(h.commands().is_empty(), "a title of spaces");
    assert_eq!(creation(&h, cx), None);

    // A title, no participant.
    cx.simulate_input("Дружба");
    click(cx, "new-chat-remove-alice");
    assert!(members_chosen(&h, cx).is_empty());
    click(cx, "new-chat-create");
    assert!(h.commands().is_empty(), "nobody else in the group");

    // Too long a title.
    click(cx, "candidate-alice");
    let long = "я".repeat(251);
    h.desktop.update(cx, |d, cx| {
        d.new_chat_set_title(&long, cx);
    });
    assert!(shown(cx, "new-chat-title-long"), "the dialog says why");
    click(cx, "new-chat-create");
    assert!(h.commands().is_empty(), "over the limit");
    h.desktop
        .update(cx, |d, cx| d.new_chat_set_title(&"я".repeat(250), cx));
    click(cx, "new-chat-create");
    assert_eq!(group_creations(&h.commands()), 1, "250 characters are fine");

    // The pure rule behind the button.
    let idle = None;
    assert!(can_create_group("Дружба", 1, idle));
    assert!(!can_create_group("Дружба", 0, idle));
    assert!(!can_create_group("", 1, idle));
    assert!(!can_create_group(" \t ", 1, idle));
    assert!(!can_create_group(
        "Дружба",
        1,
        Some(&crate::store::CreationState::InFlight)
    ));
    assert!(title_ok(&"я".repeat(250)) && !title_ok(&"я".repeat(251)));
}

#[gpui::test]
fn enter_in_the_title_or_search_field_never_creates_a_group(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    fill_group(&h, cx);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(h.commands().is_empty(), "Enter in the title sends nothing");
    assert_eq!(
        group_title(&h, cx).trim(),
        "Дружба",
        "at most the platform's line break text is added, which the title rule trims"
    );
    assert_eq!(creation(&h, cx), None);

    click(cx, "new-chat-search");
    cx.simulate_input("бор");
    assert_eq!(
        h.desktop
            .read_with(cx, |d, cx| d.new_chat_query(cx))
            .as_deref(),
        Some("бор"),
        "the search field has the focus now"
    );
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(
        h.commands().is_empty(),
        "Enter in the search field sends nothing"
    );
    assert!(dialog_open(&h, cx));
    assert_eq!(members_chosen(&h, cx), ["alice", "boris"]);
    assert_eq!(creation(&h, cx), None);

    // Only the button creates, and the title goes out trimmed.
    click(cx, "new-chat-create");
    assert_eq!(h.commands(), [create_group("Дружба", &["alice", "boris"])]);
}

#[gpui::test]
fn one_confirm_sends_one_group_command_with_the_trimmed_title_and_the_participants_in_order(
    cx: &mut TestAppContext,
) {
    let (h, cx) = harness(cx);
    open_group_dialog(&h, cx);
    cx.simulate_input("  Дружба  ");
    click(cx, "candidate-boris");
    click(cx, "candidate-alice");
    assert!(h.commands().is_empty());

    click(cx, "new-chat-create");
    click(cx, "new-chat-create");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        h.commands(),
        [create_group("Дружба", &["boris", "alice"])],
        "one command per confirm, also on a double click"
    );
    assert_eq!(
        creation(&h, cx),
        Some(crate::store::CreationState::InFlight)
    );
    assert!(shown(cx, "new-chat-sending"));

    // Everything is locked until the outcome is shown.
    click(cx, "candidate-anna");
    click(cx, "new-chat-remove-alice");
    assert_eq!(members_chosen(&h, cx), ["boris", "alice"]);
    assert!(h.desktop.read_with(cx, |d, _| d.new_chat_is_group()));
    click(cx, "new-chat-cancel");
    cx.simulate_keystrokes("escape");
    assert!(dialog_open(&h, cx));
    assert!(h.commands().is_empty());
}

#[gpui::test]
fn a_created_group_closes_the_dialog_and_is_opened(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    fill_group(&h, cx);
    click(cx, "new-chat-create");
    assert_eq!(h.commands(), [create_group("Дружба", &["alice", "boris"])]);
    let mut chats = people_chats();
    chats.push(chat("n", ChatKind::Group, "Дружба", Some(1)));
    h.feed(
        cx,
        [
            ClientEvent::ChatsReplaced(chats),
            ClientEvent::ChatCreated {
                chat: Some(ChatId("n".into())),
                existing: false,
            },
        ],
    );
    assert!(!dialog_open(&h, cx));
    assert_eq!(creation(&h, cx), None);
    assert_eq!(selected_chat(&h, cx), Some(ChatId("n".into())));
    assert_eq!(h.commands(), [Command::OpenChat(ChatId("n".into()))]);
    assert!(shown(cx, row!("n")));
}

#[gpui::test]
fn a_failed_group_keeps_the_title_and_participants_and_only_the_user_retries(
    cx: &mut TestAppContext,
) {
    let (h, cx) = harness(cx);
    fill_group(&h, cx);
    click(cx, "new-chat-create");
    h.commands();
    h.feed(
        cx,
        [ClientEvent::CreationFailed {
            reason: "сервер отказал".into(),
            unknown: false,
        }],
    );
    assert!(shown(cx, "new-chat-error"));
    assert!(dialog_open(&h, cx));
    assert_eq!(group_title(&h, cx), "Дружба");
    assert_eq!(members_chosen(&h, cx), ["alice", "boris"]);
    cx.run_until_parked();
    assert!(h.commands().is_empty(), "nothing is sent by itself");

    // Changing the group forgets the failure; the next press is a new attempt.
    click(cx, "new-chat-remove-boris");
    assert_eq!(creation(&h, cx), None);
    click(cx, "new-chat-create");
    assert_eq!(h.commands(), [create_group("Дружба", &["alice"])]);
}

#[gpui::test]
fn an_unknown_or_unverified_group_result_is_said_honestly_and_not_retried(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    fill_group(&h, cx);
    click(cx, "new-chat-create");
    h.commands();
    h.feed(
        cx,
        [ClientEvent::CreationFailed {
            reason: "Результат неизвестен: группа могла быть создана".into(),
            unknown: true,
        }],
    );
    assert!(shown(cx, "new-chat-unknown") && !shown(cx, "new-chat-error"));
    assert!(dialog_open(&h, cx));
    assert_eq!(group_title(&h, cx), "Дружба");
    assert_eq!(members_chosen(&h, cx), ["alice", "boris"]);
    cx.run_until_parked();
    assert!(h.commands().is_empty(), "no second request by itself");

    click(cx, "new-chat-create");
    assert_eq!(group_creations(&h.commands()), 1, "the press is the user's");
    h.feed(
        cx,
        [ClientEvent::CreationUnverified {
            reason: "Результат неизвестен: список не обновлён".into(),
        }],
    );
    assert!(shown(cx, "new-chat-unverified"));
    assert!(!shown(cx, "new-chat-error"));
    assert!(matches!(
        creation(&h, cx),
        Some(crate::store::CreationState::Unverified { .. })
    ));
    assert!(dialog_open(&h, cx));
    assert_eq!(members_chosen(&h, cx), ["alice", "boris"]);
    cx.run_until_parked();
    assert!(h.commands().is_empty());
}

#[gpui::test]
fn a_group_created_but_not_named_by_the_list_closes_the_dialog_with_a_toast(
    cx: &mut TestAppContext,
) {
    let (h, cx) = harness(cx);
    fill_group(&h, cx);
    click(cx, "new-chat-create");
    h.commands();
    h.feed(
        cx,
        [ClientEvent::ChatCreated {
            chat: None,
            existing: false,
        }],
    );
    assert!(!dialog_open(&h, cx));
    assert_eq!(selected_chat(&h, cx), Some(chat_g()), "nothing to open yet");
    assert!(
        shown(cx, "toast"),
        "the user is told it will show up in the list"
    );
    assert!(h.commands().is_empty());
}

#[gpui::test]
fn the_group_dialog_fits_the_smallest_window_with_several_participants(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    cx.simulate_resize(size(px(850.), px(560.)));
    open_people_panel(&h, cx);
    open_dialog_as(&h, cx, Mode::Group);
    cx.simulate_input("Дружба");
    for row in ["candidate-alice", "candidate-boris", "candidate-anna"] {
        click(cx, row);
    }
    assert_eq!(members_chosen(&h, cx), ["alice", "boris", "anna"]);

    let window = px(560.);
    let card = bounds(cx, "new-chat-card").expect("the card is on screen");
    assert!(
        card.top() >= px(0.) && card.bottom() <= window - px(16.),
        "the card is capped to the window with a margin: {card:?}"
    );
    for selector in ["new-chat-create", "new-chat-cancel", "new-chat-heading"] {
        let b = bounds(cx, selector).unwrap();
        assert!(
            b.top() >= px(0.) && b.bottom() <= window,
            "{selector} is inside the window: {b:?}"
        );
        assert!(b.bottom() <= card.bottom(), "{selector} is inside the card");
    }

    // It can still be confirmed.
    click(cx, "new-chat-create");
    assert_eq!(
        h.commands(),
        [create_group("Дружба", &["alice", "boris", "anna"])]
    );
}

#[gpui::test]
fn cancel_before_confirming_a_group_sends_nothing_and_the_next_dialog_of_every_variant_starts_empty(
    cx: &mut TestAppContext,
) {
    let (h, cx) = harness(cx);
    fill_group(&h, cx);
    click(cx, "new-chat-cancel");
    assert!(!dialog_open(&h, cx));
    assert!(h.commands().is_empty(), "cancel creates nothing");
    assert_eq!(creation(&h, cx), None);

    // Escape does the same, from the group variant.
    h.feed(cx, [ClientEvent::Profile(profile_of(Some("Я"), None))]);
    open_dialog_as(&h, cx, Mode::Group);
    click(cx, "candidate-alice");
    cx.simulate_keystrokes("escape");
    assert!(!dialog_open(&h, cx));
    assert!(h.commands().is_empty());

    // Nothing of the earlier dialogs is left in the next one, whichever variant it opens in.
    for mode in [Mode::Private, Mode::Group] {
        open_dialog_as(&h, cx, mode);
        assert_eq!(dialog_is_group(&h, cx), mode == Mode::Group);
        assert!(members_chosen(&h, cx).is_empty());
        assert_eq!(group_title(&h, cx), "");
        assert_eq!(chosen_person(&h, cx), None);
        click(cx, "new-chat-cancel");
        assert!(!dialog_open(&h, cx));
    }
}

#[gpui::test]
fn offline_a_group_refusal_is_shown_and_the_title_and_participants_kept(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    fill_group(&h, cx);
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Offline)]);
    assert!(
        dialog_open(&h, cx),
        "losing the connection does not close the dialog"
    );
    click(cx, "new-chat-create");
    assert_eq!(
        group_creations(&h.commands()),
        1,
        "the one command of the press; the core answers it offline"
    );
    // The core refuses at once, without a request to the server; the dialog says so.
    h.feed(
        cx,
        [ClientEvent::CreationFailed {
            reason: "Нет соединения".into(),
            unknown: false,
        }],
    );
    assert!(shown(cx, "new-chat-error"));
    assert!(dialog_open(&h, cx));
    assert_eq!(group_title(&h, cx), "Дружба");
    assert_eq!(members_chosen(&h, cx), ["alice", "boris"]);
    assert_eq!(
        creation(&h, cx),
        Some(crate::store::CreationState::Failed {
            reason: "Нет соединения".into(),
            unknown: false
        })
    );
    assert_eq!(h.commands().len(), 0, "nothing is sent by itself");
}

// ---- channel dialog (MENU 3.3) ----

fn create_channel(title: &str) -> Command {
    Command::CreateChannel {
        title: title.into(),
    }
}

fn channel_creations(commands: &[Command]) -> usize {
    commands
        .iter()
        .filter(|c| matches!(c, Command::CreateChannel { .. }))
        .count()
}

fn dialog_mode(h: &Harness, cx: &mut VisualTestContext) -> Option<Mode> {
    h.desktop.read_with(cx, |d, _| d.new_chat_mode())
}

/// The dialog in its channel variant over the panel of "g" (so there are people the dialog could offer and
/// does not); the title field has the focus. Nothing was sent.
fn open_channel_dialog(h: &Harness, cx: &mut VisualTestContext) {
    open_people_panel(h, cx);
    open_dialog_as(h, cx, Mode::Channel);
    assert_eq!(dialog_mode(h, cx), Some(Mode::Channel));
}

/// The channel dialog with a title typed, ready to confirm.
fn fill_channel(h: &Harness, cx: &mut VisualTestContext) {
    open_channel_dialog(h, cx);
    cx.simulate_input("Новости");
    assert_eq!(group_title(h, cx), "Новости");
}

#[gpui::test]
fn the_channel_dialog_has_a_title_and_the_access_line_and_no_people(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_channel_dialog(&h, cx);
    assert!(shown(cx, "new-chat-heading"));
    assert!(shown(cx, "new-chat-title") && shown(cx, "new-chat-access"));
    for absent in [
        "new-chat-search",
        "new-chat-people",
        "new-chat-members",
        "new-chat-members-empty",
        "new-chat-participant",
        "candidate-alice",
        "new-chat-empty",
        "new-chat-identity",
        "new-chat-mode-private",
        "new-chat-mode-group",
    ] {
        assert!(!shown(cx, absent), "a channel has no {absent}");
    }
    assert!(
        h.commands().is_empty(),
        "no people are offered, so the profile is not read either"
    );

    // The title field has the focus; the (hidden) search got nothing.
    cx.simulate_input("Новости");
    assert_eq!(group_title(&h, cx), "Новости");
    assert_eq!(
        h.desktop
            .read_with(cx, |d, cx| d.new_chat_query(cx))
            .as_deref(),
        Some("")
    );
    assert_eq!(composer_text(&h, cx), "");
}

#[test]
fn the_access_line_states_the_value_the_channel_request_carries() {
    use crate::new_chat::access_text;
    use yandex_proto::manage::CHANNEL_IS_PUBLIC;
    assert_eq!(access_text(CHANNEL_IS_PUBLIC), "Публичный канал");
    assert_ne!(access_text(true), access_text(false));
}

#[gpui::test]
fn the_channel_create_button_needs_a_usable_title_and_no_creation_in_flight(
    cx: &mut TestAppContext,
) {
    use crate::new_chat::can_create_channel;
    let (h, cx) = harness(cx);
    open_channel_dialog(&h, cx);

    click(cx, "new-chat-create");
    assert!(h.commands().is_empty(), "no title");
    cx.simulate_input("   ");
    click(cx, "new-chat-create");
    assert!(h.commands().is_empty(), "a title of spaces");
    assert_eq!(creation(&h, cx), None);

    let long = "я".repeat(251);
    h.desktop
        .update(cx, |d, cx| d.new_chat_set_title(&long, cx));
    assert!(shown(cx, "new-chat-title-long"), "the dialog says why");
    click(cx, "new-chat-create");
    assert!(h.commands().is_empty(), "over the limit");

    h.desktop
        .update(cx, |d, cx| d.new_chat_set_title(&"я".repeat(250), cx));
    click(cx, "new-chat-create");
    assert_eq!(
        h.commands(),
        [create_channel(&"я".repeat(250))],
        "250 characters are fine, and no participant is needed"
    );

    let idle = None;
    assert!(can_create_channel("Новости", idle));
    assert!(!can_create_channel("", idle));
    assert!(!can_create_channel(" \t ", idle));
    assert!(!can_create_channel(&"я".repeat(251), idle));
    assert!(!can_create_channel(
        "Новости",
        Some(&crate::store::CreationState::InFlight)
    ));
}

#[gpui::test]
fn enter_in_the_channel_title_never_creates_and_one_confirm_sends_one_command_with_the_trimmed_title(
    cx: &mut TestAppContext,
) {
    let (h, cx) = harness(cx);
    open_channel_dialog(&h, cx);
    cx.simulate_input("  Новости  ");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(h.commands().is_empty(), "Enter in the title sends nothing");
    assert_eq!(creation(&h, cx), None);
    assert!(dialog_open(&h, cx));

    click(cx, "new-chat-create");
    click(cx, "new-chat-create");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        h.commands(),
        [create_channel("Новости")],
        "one command per confirm, also on a double click, with the trimmed title"
    );
    assert_eq!(
        creation(&h, cx),
        Some(crate::store::CreationState::InFlight)
    );
    assert!(shown(cx, "new-chat-sending"));

    // Locked until the outcome is shown.
    click(cx, "new-chat-cancel");
    cx.simulate_keystrokes("escape");
    assert!(dialog_open(&h, cx));
    assert!(h.commands().is_empty());
}

#[gpui::test]
fn a_created_channel_closes_the_dialog_and_is_opened(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    fill_channel(&h, cx);
    click(cx, "new-chat-create");
    assert_eq!(h.commands(), [create_channel("Новости")]);
    let mut chats = people_chats();
    chats.push(chat("n", ChatKind::Channel, "Новости", Some(1)));
    h.feed(
        cx,
        [
            ClientEvent::ChatsReplaced(chats),
            ClientEvent::ChatCreated {
                chat: Some(ChatId("n".into())),
                existing: false,
            },
        ],
    );
    assert!(!dialog_open(&h, cx));
    assert_eq!(creation(&h, cx), None);
    assert_eq!(selected_chat(&h, cx), Some(ChatId("n".into())));
    assert_eq!(h.commands(), [Command::OpenChat(ChatId("n".into()))]);
    assert!(shown(cx, row!("n")));
}

#[gpui::test]
fn a_channel_created_without_a_named_chat_closes_the_dialog_with_the_toast(
    cx: &mut TestAppContext,
) {
    let (h, cx) = harness(cx);
    fill_channel(&h, cx);
    click(cx, "new-chat-create");
    h.commands();
    h.feed(
        cx,
        [ClientEvent::ChatCreated {
            chat: None,
            existing: false,
        }],
    );
    assert!(!dialog_open(&h, cx));
    assert_eq!(selected_chat(&h, cx), Some(chat_g()), "nothing to open yet");
    assert!(shown(cx, "toast"));
    assert_eq!(
        h.desktop
            .read_with(cx, |d, _| d.toast_text().map(str::to_string))
            .as_deref(),
        Some("Канал создан, он появится в списке")
    );
    assert!(h.commands().is_empty());
}

#[gpui::test]
fn a_failed_channel_keeps_the_title_and_only_the_user_retries(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    fill_channel(&h, cx);
    click(cx, "new-chat-create");
    h.commands();
    h.feed(
        cx,
        [ClientEvent::CreationFailed {
            reason: "сервер отказал".into(),
            unknown: false,
        }],
    );
    assert!(shown(cx, "new-chat-error"));
    assert!(dialog_open(&h, cx));
    assert_eq!(group_title(&h, cx), "Новости");
    cx.run_until_parked();
    assert!(h.commands().is_empty(), "nothing is sent by itself");

    click(cx, "new-chat-create");
    assert_eq!(h.commands(), [create_channel("Новости")]);
}

#[gpui::test]
fn an_unknown_or_unverified_channel_result_is_said_honestly_and_not_retried(
    cx: &mut TestAppContext,
) {
    let (h, cx) = harness(cx);
    fill_channel(&h, cx);
    click(cx, "new-chat-create");
    h.commands();
    h.feed(
        cx,
        [ClientEvent::CreationFailed {
            reason: "Результат неизвестен: канал мог быть создан".into(),
            unknown: true,
        }],
    );
    assert!(shown(cx, "new-chat-unknown") && !shown(cx, "new-chat-error"));
    assert!(dialog_open(&h, cx));
    assert_eq!(group_title(&h, cx), "Новости");
    cx.run_until_parked();
    assert!(h.commands().is_empty(), "no second request by itself");

    click(cx, "new-chat-create");
    assert_eq!(
        channel_creations(&h.commands()),
        1,
        "the press is the user's"
    );
    h.feed(
        cx,
        [ClientEvent::CreationUnverified {
            reason: "Результат неизвестен: список не обновлён".into(),
        }],
    );
    assert!(shown(cx, "new-chat-unverified") && !shown(cx, "new-chat-error"));
    assert!(dialog_open(&h, cx));
    assert_eq!(group_title(&h, cx), "Новости");
    cx.run_until_parked();
    assert!(h.commands().is_empty());
}

#[gpui::test]
fn offline_a_channel_refusal_is_shown_and_the_title_kept(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    fill_channel(&h, cx);
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Offline)]);
    assert!(dialog_open(&h, cx));
    click(cx, "new-chat-create");
    assert_eq!(
        channel_creations(&h.commands()),
        1,
        "the core answers it offline"
    );
    h.feed(
        cx,
        [ClientEvent::CreationFailed {
            reason: "Нет соединения".into(),
            unknown: false,
        }],
    );
    assert!(shown(cx, "new-chat-error"));
    assert!(dialog_open(&h, cx));
    assert_eq!(group_title(&h, cx), "Новости");
    assert!(h.commands().is_empty());
}

/// The write guard's refusal (`BT_WRITE_ONLY_CHAT`) reaches the dialog as a failure carrying the backend's
/// reason text, kept as it is. The backend's no-request guarantee is `yandex_backend`'s test
/// `a_guarded_channel_creation_sends_nothing_and_logs_the_kind_only`; the engine's mapping of a `Rejected`
/// to `CreationFailed` is chat-core's. Here the dialog adds nothing to it and sends nothing more.
#[gpui::test]
fn the_guards_refusal_is_shown_and_no_second_request_follows(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    fill_channel(&h, cx);
    click(cx, "new-chat-create");
    assert_eq!(h.commands(), [create_channel("Новости")]);
    h.feed(
        cx,
        [ClientEvent::CreationFailed {
            reason: "создание чатов запрещено BT_WRITE_ONLY_CHAT".into(),
            unknown: false,
        }],
    );
    assert!(shown(cx, "new-chat-error"));
    assert_eq!(
        creation(&h, cx),
        Some(crate::store::CreationState::Failed {
            reason: "создание чатов запрещено BT_WRITE_ONLY_CHAT".into(),
            unknown: false
        })
    );
    assert!(dialog_open(&h, cx));
    assert_eq!(group_title(&h, cx), "Новости");
    cx.run_until_parked();
    assert!(h.commands().is_empty());
}

#[gpui::test]
fn the_channel_dialog_fits_the_smallest_window_and_the_title_stays_in_view(
    cx: &mut TestAppContext,
) {
    let (h, cx) = harness(cx);
    cx.simulate_resize(size(px(850.), px(560.)));
    open_channel_dialog(&h, cx);
    cx.simulate_input("Новости");
    let window = px(560.);
    let card = bounds(cx, "new-chat-card").expect("the card is on screen");
    assert!(
        card.top() >= px(0.) && card.bottom() <= window - px(16.),
        "the card is capped to the window with a margin: {card:?}"
    );
    for selector in [
        "new-chat-create",
        "new-chat-cancel",
        "new-chat-heading",
        "new-chat-title",
        "new-chat-access",
    ] {
        let b = bounds(cx, selector).unwrap();
        assert!(
            b.top() >= card.top() && b.bottom() <= card.bottom(),
            "{selector} is inside the card: {b:?} {card:?}"
        );
    }
    click(cx, "new-chat-create");
    assert_eq!(h.commands(), [create_channel("Новости")]);
}

#[gpui::test]
fn cancel_and_escape_before_confirming_a_channel_send_nothing_and_the_next_dialog_is_empty(
    cx: &mut TestAppContext,
) {
    let (h, cx) = harness(cx);
    fill_channel(&h, cx);
    click(cx, "new-chat-cancel");
    assert!(!dialog_open(&h, cx));
    assert!(h.commands().is_empty(), "cancel creates nothing");
    assert_eq!(creation(&h, cx), None);

    open_dialog_as(&h, cx, Mode::Channel);
    cx.simulate_input("Другой");
    cx.simulate_keystrokes("escape");
    assert!(!dialog_open(&h, cx));
    assert!(h.commands().is_empty());

    for mode in [Mode::Channel, Mode::Group, Mode::Private] {
        open_dialog_as(&h, cx, mode);
        assert_eq!(dialog_mode(&h, cx), Some(mode));
        assert_eq!(group_title(&h, cx), "", "{mode:?}");
        assert!(members_chosen(&h, cx).is_empty());
        assert_eq!(chosen_person(&h, cx), None);
        click(cx, "new-chat-cancel");
        assert!(!dialog_open(&h, cx));
    }
}

#[gpui::test]
fn the_focused_field_stays_in_view_while_the_body_scrolls_in_the_smallest_window(
    cx: &mut TestAppContext,
) {
    let (h, cx) = harness(cx);
    cx.simulate_resize(size(px(850.), px(560.)));
    open_people_panel(&h, cx);
    open_dialog_as(&h, cx, Mode::Group);
    cx.simulate_input("Дружба");
    for row in ["candidate-alice", "candidate-boris", "candidate-anna"] {
        click(cx, row);
    }
    let (title, search) = (
        bounds(cx, "new-chat-title").unwrap(),
        bounds(cx, "new-chat-search").unwrap(),
    );
    let body = bounds(cx, "new-chat-body").unwrap();
    let card = bounds(cx, "new-chat-card").unwrap();
    assert!(
        title.top() >= card.top() && search.bottom() <= body.top(),
        "both fields lie above the scrolling part, inside the card: {title:?} {search:?} {body:?}"
    );

    // Scroll the body to the bottom; the focused title is not moved out of view.
    for _ in 0..5 {
        cx.simulate_event(ScrollWheelEvent {
            position: point(body.center().x, body.bottom() - px(6.)),
            delta: ScrollDelta::Pixels(point(px(0.), px(-400.))),
            ..Default::default()
        });
    }
    assert_eq!(bounds(cx, "new-chat-title").unwrap(), title);
    assert_eq!(bounds(cx, "new-chat-search").unwrap(), search);
    cx.simulate_input("!");
    assert_eq!(group_title(&h, cx), "Дружба!", "typing reaches the title");
    let title = bounds(cx, "new-chat-title").unwrap();
    assert!(
        title.top() >= card.top() && title.bottom() <= body.top(),
        "and the edited field is visible: {title:?}"
    );
}

#[gpui::test]
fn the_dialog_blocks_the_chat_and_yields_to_nothing_under_it(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_people_panel(&h, cx);
    open_dialog(&h, cx);
    assert!(
        h.desktop.read_with(cx, |d, cx| d.blocked(cx)),
        "blocks the chat like other overlays"
    );
    assert_eq!(composer_text(&h, cx), "");
    cx.simulate_input("zzz");
    assert_eq!(
        composer_text(&h, cx),
        "",
        "typing goes to the dialog, not the composer"
    );
    click(cx, "new-chat-cancel");
    assert!(!h.desktop.read_with(cx, |d, cx| d.blocked(cx)));

    h.feed(cx, [ClientEvent::Profile(profile_of(Some("Я"), None))]);
    open_profile(&h, cx);
    h.desktop
        .update(cx, |d, cx| d.open_new_chat(Mode::Private, None, cx));
    assert!(
        !dialog_open(&h, cx),
        "the dialog does not open under another overlay"
    );
}

#[gpui::test]
fn an_ended_session_closes_the_dialog(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    choose_alice(&h, cx);
    h.feed(cx, [ClientEvent::SessionExpired]);
    assert!(!dialog_open(&h, cx));
    assert!(shown(cx, "session-expired"));
}

#[gpui::test]
fn write_on_a_member_row_opens_the_dialog_for_that_person(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_people_panel(&h, cx);
    for row in [
        "member-alice-write",
        "member-boris-write",
        "member-anna-write",
    ] {
        assert!(shown(cx, row), "{row}");
    }
    assert!(shown(cx, "member-me"), "the own row is listed");
    assert!(!shown(cx, "member-me-write"), "but offers no \"Написать\"");
    assert!(h.commands().is_empty(), "showing the action starts nothing");
    assert!(!dialog_open(&h, cx));

    click(cx, "member-alice-write");
    cx.run_until_parked();
    assert!(dialog_open(&h, cx));
    assert_eq!(chosen_person(&h, cx).as_deref(), Some("alice"));
    assert!(
        !dialog_is_group(&h, cx),
        "«Написать» opens the private chat variant"
    );
    assert!(
        shown(cx, "new-chat-participant"),
        "the confirmation is for that person"
    );
    let commands = h.commands();
    assert_eq!(
        commands,
        [Command::LoadProfile],
        "the dialog opens, nothing is created"
    );

    click(cx, "new-chat-create");
    assert_eq!(h.commands(), [create_alice()]);
}

#[gpui::test]
fn write_on_a_member_with_a_chat_opens_it(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_people_panel(&h, cx);
    click(cx, "member-anna-write");
    assert!(!dialog_open(&h, cx));
    assert_eq!(selected_chat(&h, cx), Some(ChatId("p".into())));
    assert_eq!(
        h.commands(),
        [Command::OpenChat(ChatId("p".into()))],
        "no creation, no dialog"
    );
}

#[gpui::test]
fn escape_closes_the_dialog_before_the_panel_under_it(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_people_panel(&h, cx);
    click(cx, "member-boris-write");
    cx.run_until_parked();
    h.commands();
    assert!(dialog_open(&h, cx));
    cx.simulate_keystrokes("escape");
    assert!(!dialog_open(&h, cx));
    assert!(info_open(&h, cx));
    cx.simulate_keystrokes("escape");
    assert!(!info_open(&h, cx));
}

#[test]
fn the_dialog_notice_follows_the_creation_state() {
    use crate::new_chat::{Notice, can_create, notice};
    use crate::store::CreationState;
    assert_eq!(notice(None), Notice::Nothing);
    assert_eq!(notice(Some(&CreationState::InFlight)), Notice::Sending);
    assert_eq!(
        notice(Some(&CreationState::Failed {
            reason: "r".into(),
            unknown: false
        })),
        Notice::Failed("r".into())
    );
    assert_eq!(
        notice(Some(&CreationState::Failed {
            reason: "r".into(),
            unknown: true
        })),
        Notice::Unknown("r".into())
    );
    assert_eq!(
        notice(Some(&CreationState::Unverified { reason: "r".into() })),
        Notice::Unverified("r".into())
    );
    assert!(!can_create(false, None), "nobody chosen");
    assert!(can_create(true, None));
    assert!(!can_create(true, Some(&CreationState::InFlight)));
    assert!(can_create(
        true,
        Some(&CreationState::Failed {
            reason: "r".into(),
            unknown: true
        })
    ));
    assert!(can_create(
        true,
        Some(&CreationState::Unverified { reason: "r".into() })
    ));
}

// ---- write to a person outside the dialog's lists (UC 5.0) ----

fn person(guid: &str, name: &str) -> crate::new_chat::Candidate {
    crate::new_chat::Candidate {
        user: UserId(guid.into()),
        name: name.into(),
        avatar: None,
    }
}

fn write_to(h: &Harness, cx: &mut VisualTestContext, who: Option<crate::new_chat::Candidate>) {
    h.desktop
        .update(cx, |d, cx| d.open_new_chat(Mode::Private, who, cx));
    cx.run_until_parked();
}

/// Online with the group, Анна's private chat and the self chat; no chat open, no panel.
fn online_with_people(cx: &mut TestAppContext) -> (Harness, &mut VisualTestContext) {
    harness_with(
        cx,
        vec![
            ClientEvent::ChatsReplaced(people_chats()),
            ClientEvent::Connection(ConnectionState::Online),
        ],
        |_, _| {},
    )
}

#[gpui::test]
fn a_person_in_none_of_the_lists_opens_the_dialog_chosen_and_named(cx: &mut TestAppContext) {
    let (h, cx) = online_with_people(cx);
    assert!(!info_open(&h, cx), "the panel is closed");
    let zoya = person("zoya", "Зоя");
    write_to(&h, cx, Some(zoya.clone()));
    assert!(dialog_open(&h, cx));
    assert_eq!(
        h.desktop.read_with(cx, |d, _| d.new_chat_choice().cloned()),
        Some(zoya)
    );
    assert!(
        shown(cx, "new-chat-participant"),
        "the confirmation is for that person"
    );
    assert!(
        !shown(cx, "candidate-zoya"),
        "she is in no list: she is chosen, not offered"
    );
    assert_eq!(
        h.commands(),
        [Command::LoadProfile],
        "the dialog opens, nothing is created"
    );
    click(cx, "new-chat-create");
    assert_eq!(
        h.commands(),
        [Command::CreatePrivateChat {
            user: UserId("zoya".into())
        }]
    );
}

#[gpui::test]
fn with_the_profile_loaded_the_person_opens_the_dialog_and_sends_no_command(
    cx: &mut TestAppContext,
) {
    let (h, cx) = online_with_people(cx);
    h.store.update(cx, |s, cx| s.load_profile(cx));
    h.feed(cx, [ClientEvent::Profile(profile_of(Some("Я"), None))]);
    assert_eq!(h.commands(), [Command::LoadProfile], "the setup read");
    let zoya = person("zoya", "Зоя");
    write_to(&h, cx, Some(zoya.clone()));
    assert!(dialog_open(&h, cx));
    assert_eq!(
        h.desktop.read_with(cx, |d, _| d.new_chat_choice().cloned()),
        Some(zoya)
    );
    assert!(shown(cx, "new-chat-participant"));
    assert!(h.commands().is_empty(), "no command is sent");
}

#[gpui::test]
fn a_person_with_a_private_chat_selects_it_and_no_dialog_opens(cx: &mut TestAppContext) {
    let (h, cx) = online_with_people(cx);
    write_to(&h, cx, Some(person("anna", "Анна")));
    assert!(!dialog_open(&h, cx));
    assert_eq!(selected_chat(&h, cx), Some(ChatId("p".into())));
    assert_eq!(h.commands(), [Command::OpenChat(ChatId("p".into()))]);
}

#[gpui::test]
fn the_current_user_opens_nothing(cx: &mut TestAppContext) {
    let (h, cx) = harness_with(
        cx,
        vec![
            ClientEvent::ChatsReplaced(vec![
                chat("g", ChatKind::Group, "Команда", Some(1)),
                person_chat("p", "Анна", "anna"),
            ]),
            ClientEvent::Connection(ConnectionState::Online),
        ],
        |_, _| {},
    );
    h.store.update(cx, |s, cx| s.load_profile(cx));
    h.feed(cx, [ClientEvent::Profile(profile_of(Some("Я"), None))]);
    assert_eq!(h.commands(), [Command::LoadProfile]);
    h.store.read_with(cx, |s, _| {
        assert!(crate::new_chat::is_current_user(s, &UserId("me".into())));
        assert!(!crate::new_chat::is_current_user(s, &UserId("anna".into())));
    });
    write_to(&h, cx, Some(person("me", "Я")));
    assert!(!dialog_open(&h, cx), "no dialog, so no chosen person");
    assert_eq!(selected_chat(&h, cx), None);
    assert!(h.commands().is_empty(), "nothing is read or created");
}

#[gpui::test]
fn no_person_opens_the_empty_dialog_as_before(cx: &mut TestAppContext) {
    let (h, cx) = online_with_people(cx);
    write_to(&h, cx, None);
    assert!(dialog_open(&h, cx));
    assert_eq!(chosen_person(&h, cx), None);
    assert_eq!(h.commands(), [Command::LoadProfile]);
}

// ---- add-reaction-list 6.3: «Кто отреагировал» in the message menu ----
//
// Bounds are never removed once painted, so every "not offered" case runs in a window that never painted
// the entry. The list's rows and states are 6.2's view and 6.7's tests; here the entry, the popover's
// place and closing, and the two buttons the host wires are checked.

fn with_reactions(mut m: Message, counts: &[(i64, u32)]) -> Message {
    m.reactions = reactions_of(counts, None);
    m
}

fn load_reactors(i: i64, before: Option<i64>, request: u64) -> Command {
    Command::LoadReactors {
        chat: chat_g(),
        timestamp: ts(i),
        before,
        request,
    }
}

fn reactors_popover_open(h: &Harness, cx: &mut VisualTestContext) -> bool {
    h.desktop.read_with(cx, |d, _| d.reactors_popover_is_open())
}

fn reactors_list_in_store(h: &Harness, cx: &mut VisualTestContext) -> bool {
    h.store.read_with(cx, |s, _| s.reactors().is_some())
}

/// Opens the popover of the incoming message 1 (two reactions) through the menu entry.
fn open_reactors_popover(h: &Harness, cx: &mut VisualTestContext) {
    open_with(h, cx, vec![reacted(1, &[(LIKE, 2)], None)]);
    right_click(cx, msg!(1));
    click(cx, "menu-reactors");
}

#[gpui::test]
fn the_menu_offers_who_reacted_for_a_sent_message_with_reactions(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![reacted(1, &[(LIKE, 2), (FIRE, 1)], None)]);
    right_click(cx, msg!(1));
    assert!(shown(cx, "menu-reactors"), "another user's message");
    assert!(shown(cx, "menu-reply") && shown(cx, "menu-copy"));
    assert!(!shown(cx, "menu-edit") && !shown(cx, "menu-delete"));
    assert!(
        y(cx, "menu-reactions") < y(cx, "menu-reactors")
            && y(cx, "menu-reactors") < y(cx, "menu-reply"),
        "between the reaction row and the other entries"
    );
    assert!(h.commands().is_empty(), "offering the entry sends nothing");
}

#[gpui::test]
fn the_menu_of_an_own_message_with_reactions_offers_who_reacted_too(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(
        &h,
        cx,
        vec![with_reactions(own("g", 2, "мой"), &[(HEART, 1)])],
    );
    right_click(cx, msg!(2));
    for entry in ["menu-reactors", "menu-reply", "menu-edit", "menu-delete"] {
        assert!(shown(cx, entry), "own message: {entry}");
    }
    assert!(h.commands().is_empty());
}

#[gpui::test]
fn a_message_without_reactions_has_no_who_reacted_entry(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![text("g", 1), own("g", 2, "мой")]);
    for i in [msg!(1), msg!(2)] {
        right_click(cx, i);
        assert!(menu_is_open(&h, cx));
        cx.simulate_keystrokes("escape");
    }
    assert!(!shown(cx, "menu-reactors"));
    assert!(h.commands().is_empty());
}

#[gpui::test]
fn pending_failed_and_deleted_messages_have_no_who_reacted_entry(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    let counts = [(LIKE, 1)];
    let mut deleted = own("g", 6, "x");
    deleted.body = MessageBody::Deleted;
    open_with(
        &h,
        cx,
        vec![
            with_reactions(pending("g", 1, "p1", "жду"), &counts),
            with_reactions(failed("g", 3, "p2", "не вышло", "нет прав"), &counts),
            with_reactions(deleted, &counts),
        ],
    );
    for i in [msg!(1), msg!(3)] {
        right_click(cx, i);
        assert!(menu_is_open(&h, cx), "copy is still offered");
        cx.simulate_keystrokes("escape");
    }
    right_click(cx, msg!(6));
    assert!(!menu_is_open(&h, cx), "a deleted message has no menu");
    assert!(!shown(cx, "menu-reactors"));
    assert!(h.commands().is_empty());
}

#[gpui::test]
fn the_entry_alone_still_opens_the_menu(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    let sticker = message(
        "g",
        1,
        "bob",
        false,
        MessageBody::Unsupported("sticker".into()),
    );
    open_with(&h, cx, vec![with_reactions(sticker, &[(LIKE, 1)])]);
    right_click(cx, msg!(1));
    assert!(menu_is_open(&h, cx));
    assert!(shown(cx, "menu-reactors"));
    for entry in ["menu-reply", "menu-copy", "menu-edit", "menu-delete"] {
        assert!(!shown(cx, entry), "{entry}: nothing else applies to it");
    }
}

#[gpui::test]
fn choosing_the_entry_closes_the_menu_and_opens_the_list_where_the_menu_was(
    cx: &mut TestAppContext,
) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![reacted(1, &[(LIKE, 2)], None)]);
    let anchor = bounds(cx, msg!(1))
        .expect("the message is on screen")
        .center();
    right_click(cx, msg!(1));
    let menu = bounds(cx, "message-menu").expect("the menu is on screen");
    assert!(!reactors_popover_open(&h, cx));
    click(cx, "menu-reactors");

    assert!(!menu_is_open(&h, cx));
    assert!(reactors_popover_open(&h, cx));
    assert!(shown(cx, "reactors-list") && shown(cx, "reactors-loading"));
    assert_eq!(h.commands(), [load_reactors(1, None, 1)]);
    let at = bounds(cx, "reactors-popover").expect("the popover is on screen");
    assert_eq!(
        at.origin.x, menu.origin.x,
        "at the menu's horizontal anchor"
    );
    assert!(
        at.origin.y <= anchor.y && anchor.y <= at.origin.y + at.size.height,
        "the popover covers the point the menu opened at"
    );
}

#[gpui::test]
fn the_list_is_drawn_exactly_at_the_given_anchor(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![reacted(1, &[(LIKE, 2)], None)]);
    h.desktop.update(cx, |d, cx| {
        d.open_reactors(chat_g(), ts(1), point(px(300.), px(200.)), cx)
    });
    cx.run_until_parked();
    let at = bounds(cx, "reactors-popover").expect("the popover is on screen");
    assert_eq!((at.origin.x, at.origin.y), (px(300.), px(200.)));
    assert_eq!(h.commands(), [load_reactors(1, None, 1)]);
}

#[gpui::test]
fn escape_and_an_outside_click_close_the_list_without_a_write(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_reactors_popover(&h, cx);
    h.commands();
    assert!(reactors_popover_open(&h, cx) && reactors_list_in_store(&h, cx));
    cx.simulate_keystrokes("escape");
    assert!(!reactors_popover_open(&h, cx));
    assert!(!reactors_list_in_store(&h, cx), "the store drops the list");

    right_click(cx, msg!(1));
    click(cx, "menu-reactors");
    assert!(reactors_popover_open(&h, cx));
    click(cx, "chat-header");
    assert!(!reactors_popover_open(&h, cx));
    assert!(!reactors_list_in_store(&h, cx));
    assert_eq!(
        h.commands(),
        [load_reactors(1, None, 2)],
        "only the second opening's read; closing and the outside click send nothing"
    );
}

#[gpui::test]
fn a_click_inside_the_list_keeps_it_open(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_reactors_popover(&h, cx);
    click(cx, "reactors-list");
    assert!(reactors_popover_open(&h, cx));
}

#[gpui::test]
fn a_chip_click_still_toggles_and_opens_no_list(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(
        &h,
        cx,
        vec![reacted(2, &[(LIKE, 3), (FIRE, 1)], Some(FIRE))],
    );
    click(cx, msg!(2, "reaction-100102"));
    assert_eq!(h.commands(), [toggle_command(2, LIKE)]);
    assert!(!reactors_popover_open(&h, cx) && !reactors_list_in_store(&h, cx));
    assert!(!menu_is_open(&h, cx));
}

#[gpui::test]
fn an_expired_session_closes_the_list(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_reactors_popover(&h, cx);
    h.feed(cx, [ClientEvent::SessionExpired]);
    assert!(!reactors_popover_open(&h, cx));
    assert!(!reactors_list_in_store(&h, cx));
}

#[gpui::test]
fn the_retry_button_asks_for_the_first_page_again(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_reactors_popover(&h, cx);
    h.commands();
    h.feed(
        cx,
        [ClientEvent::ReactorsFailed {
            chat: chat_g(),
            timestamp: ts(1),
            request: 1,
            reason: "нет прав".into(),
            offline: false,
        }],
    );
    assert!(shown(cx, "reactors-error"));
    click(cx, "reactors-retry");
    assert_eq!(h.commands(), [load_reactors(1, None, 2)]);
    assert!(reactors_popover_open(&h, cx), "retrying does not close it");
}

#[gpui::test]
fn the_more_button_asks_for_the_next_page_from_the_oldest_entry(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_reactors_popover(&h, cx);
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Online)]);
    h.commands();
    h.feed(
        cx,
        [ClientEvent::Reactors(ReactorsPage {
            chat: chat_g(),
            timestamp: ts(1),
            request: 1,
            reactors: vec![Reactor {
                user: UserId("u1".into()),
                name: Some("Анна".into()),
                avatar: None,
                code: ReactionCode(LIKE),
                at: Some(ts(7)),
                me: false,
            }],
            skipped: 0,
            raw: bt_chat_core::client::REACTORS_PAGE,
            oldest: Some(ts(5)),
        })],
    );
    assert!(shown(cx, "reactors-more"));
    click(cx, "reactors-more");
    assert_eq!(h.commands(), [load_reactors(1, Some(5), 2)]);
    assert!(reactors_popover_open(&h, cx));
}

// ---- fix-ui-nits 3.1: `place`, the pure placement of an overlay box ----

fn rect(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
    Bounds::new(point(px(x), px(y)), size(px(w), px(h)))
}

/// `place` in the window (0, 0)-(1000, 560) with the area (0, 56)-(1000, 500) and margin 8.
fn placed_in_area(anchor: (f32, f32), box_size: (f32, f32)) -> (f32, f32) {
    let at = crate::popover::place(
        point(px(anchor.0), px(anchor.1)),
        size(px(box_size.0), px(box_size.1)),
        rect(0., 56., 1000., 444.),
        rect(0., 0., 1000., 560.),
        px(8.),
    );
    (f32::from(at.x), f32::from(at.y))
}

#[test]
fn popover_a_box_that_fits_is_exactly_at_the_anchor() {
    assert_eq!(placed_in_area((100., 100.), (320., 200.)), (100., 100.));
    // As low as it can be: it ends exactly at the area's bottom less the margin.
    assert_eq!(placed_in_area((100., 292.), (320., 200.)), (100., 292.));
}

#[test]
fn popover_an_anchor_near_the_bottom_moves_the_box_up_and_keeps_its_x() {
    // The area ends at 500; the box must end at 492.
    assert_eq!(placed_in_area((100., 400.), (320., 200.)), (100., 292.));
    assert_eq!(placed_in_area((640., 499.), (320., 100.)), (640., 392.));
}

#[test]
fn popover_a_box_as_tall_as_the_area_less_the_margins_starts_at_the_top_margin() {
    // 444 - 16 = 428; the area starts at 56, so the box starts at 64.
    assert_eq!(placed_in_area((100., 300.), (320., 428.)), (100., 64.));
    assert_eq!(placed_in_area((100., 64.), (320., 428.)), (100., 64.));
}

#[test]
fn popover_a_box_taller_than_the_area_starts_at_the_top_margin() {
    assert_eq!(placed_in_area((100., 200.), (320., 500.)), (100., 64.));
    assert_eq!(placed_in_area((100., 490.), (320., 1000.)), (100., 64.));
}

#[test]
fn popover_the_horizontal_rule_is_the_windows() {
    // Right of the window's right edge less the width: the box ends 8 px inside the window.
    assert_eq!(placed_in_area((900., 100.), (320., 100.)), (672., 100.));
    assert_eq!(placed_in_area((681., 100.), (320., 100.)), (672., 100.));
    // A box that fits keeps its x, up to the window's edge.
    assert_eq!(placed_in_area((680., 100.), (320., 100.)), (680., 100.));
    // Left of the window's left edge: 8 px inside it.
    assert_eq!(placed_in_area((-50., 100.), (320., 100.)), (8., 100.));
    // Wider than the window: it starts at the left margin.
    assert_eq!(placed_in_area((300., 100.), (1200., 100.)), (8., 100.));
}

#[test]
fn popover_an_anchor_above_the_area_goes_to_its_top_margin() {
    assert_eq!(placed_in_area((100., 20.), (320., 100.)), (100., 64.));
    assert_eq!(placed_in_area((100., -30.), (320., 100.)), (100., 64.));
}

#[test]
fn popover_an_area_equal_to_the_window_gives_the_window_only_behaviour() {
    let window = rect(0., 0., 1000., 560.);
    let at = |anchor: (f32, f32), box_size: (f32, f32)| {
        let at = crate::popover::place(
            point(px(anchor.0), px(anchor.1)),
            size(px(box_size.0), px(box_size.1)),
            window,
            window,
            px(8.),
        );
        (f32::from(at.x), f32::from(at.y))
    };
    assert_eq!(at((100., 100.), (320., 200.)), (100., 100.));
    assert_eq!(at((100., 500.), (320., 200.)), (100., 352.));
    assert_eq!(at((900., 500.), (320., 200.)), (672., 352.));
    assert_eq!(at((100., 100.), (320., 900.)), (100., 8.));
}

// ---- fix-ui-nits 3.2: the reactors list stays inside the timeline ----

#[test]
fn popover_the_list_is_capped_to_the_area_less_the_margins() {
    use crate::reactors::max_height;
    assert_eq!(max_height(None), px(420.));
    assert_eq!(max_height(Some(rect(0., 56., 800., 1000.))), px(420.));
    assert_eq!(max_height(Some(rect(0., 56., 800., 436.))), px(420.));
    assert_eq!(max_height(Some(rect(0., 56., 800., 400.))), px(384.));
    assert_eq!(max_height(Some(rect(0., 56., 800., 10.))), px(0.));
}

/// `n` people who reacted with a like, in server order (`u0`, `u1`, ...).
fn many_reactors(n: usize) -> Vec<Reactor> {
    (0..n)
        .map(|i| {
            who(
                &format!("u{i}"),
                Some(&format!("Имя {i}")),
                LIKE,
                Some(1_700_000_000_000_000 + i as i64),
                false,
            )
        })
        .collect()
}

/// The group "g" online with messages 1 to 40 and message 41, reacted to, as the newest: it sits in the
/// last row of the timeline, just above the composer.
fn open_with_a_reacted_last_message(h: &Harness, cx: &mut VisualTestContext) {
    let mut messages: Vec<Message> = (1..=40).map(|i| text("g", i)).collect();
    messages.push(reacted(41, &[(LIKE, 20)], None));
    open_with(h, cx, messages);
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Online)]);
}

/// The answer to `request` for message 41 with `n` people.
fn page_of_message_41(n: usize, request: u64) -> ClientEvent {
    ClientEvent::Reactors(ReactorsPage {
        chat: chat_g(),
        timestamp: ts(41),
        request,
        reactors: many_reactors(n),
        skipped: 0,
        raw: n,
        oldest: Some(1_700_000_000_000_000),
    })
}

/// Opens the list of message 41 through the menu and gives it `n` people as the answer to `request`.
fn open_the_list_of_the_last_message(
    h: &Harness,
    cx: &mut VisualTestContext,
    n: usize,
    request: u64,
) {
    right_click(cx, msg!(41));
    click(cx, "menu-reactors");
    h.commands();
    h.feed(cx, [page_of_message_41(n, request)]);
    assert!(shown(cx, "reactors-list") && shown(cx, "reactor-u0"));
}

/// The list lies wholly inside the timeline with the 8 px margin at the top and the bottom, and so
/// above the composer and below the header and the pin bar (a pixel of slack for the rounded offset).
fn assert_the_list_is_in_the_timeline(cx: &mut VisualTestContext, when: &str) {
    let timeline = bounds(cx, "timeline").expect("the timeline");
    let composer = bounds(cx, "composer").expect("the composer");
    let list = bounds(cx, "reactors-popover").expect("the list");
    let slack = px(1.);
    assert!(
        (timeline.bottom() - composer.top()).abs() < px(0.5),
        "{when}: the timeline ends where the composer starts"
    );
    assert!(
        list.top() >= timeline.top() + px(8.) - slack,
        "{when}: the list starts at {:?}, the timeline at {:?}",
        list.top(),
        timeline.top()
    );
    assert!(
        list.bottom() <= composer.top() - px(8.) + slack,
        "{when}: the list ends at {:?}, the composer starts at {:?}",
        list.bottom(),
        composer.top()
    );
    assert!(
        list.size.height <= timeline.size.height - px(16.) + slack,
        "{when}: the list is {:?} tall, the timeline {:?}",
        list.size.height,
        timeline.size.height
    );
}

#[gpui::test]
fn popover_a_list_opened_on_the_last_row_ends_above_the_composer(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with_a_reacted_last_message(&h, cx);
    let composer = bounds(cx, "composer").expect("the composer");
    let message = bounds(cx, msg!(41)).expect("the newest message");
    assert!(
        composer.top() - message.bottom() < px(80.),
        "the message is in the last row of the timeline"
    );
    open_the_list_of_the_last_message(&h, cx, 20, 1);
    assert_the_list_is_in_the_timeline(cx, "at the bottom");
    let list = bounds(cx, "reactors-popover").unwrap();
    assert!(
        list.bottom() <= composer.top() && list.top() >= composer.top() - px(500.),
        "it overlaps no part of the composer"
    );
}

#[gpui::test]
fn popover_a_long_list_in_the_smallest_window_with_a_pin_bar_is_capped_and_scrolls(
    cx: &mut TestAppContext,
) {
    let (h, cx) = harness(cx);
    open_with_a_reacted_last_message(&h, cx);
    h.feed(
        cx,
        [pin_changed(
            "g",
            Some(pin_preview(10, Some("ALICE"), "сообщение 10")),
        )],
    );
    cx.simulate_resize(size(px(850.), px(560.)));
    cx.run_until_parked();
    assert!(shown(cx, "pinned-message"));
    open_the_list_of_the_last_message(&h, cx, 20, 1);
    assert_the_list_is_in_the_timeline(cx, "850 x 560 with a pin bar");
    let (list, bar) = (
        bounds(cx, "reactors-popover").unwrap(),
        bounds(cx, "pinned-message").unwrap(),
    );
    assert!(list.top() >= bar.bottom(), "below the pin bar");

    let first = y(cx, "reactor-u0");
    cx.simulate_event(ScrollWheelEvent {
        position: list.center(),
        delta: ScrollDelta::Pixels(point(px(0.), px(-200.))),
        ..Default::default()
    });
    cx.run_until_parked();
    assert!(
        y(cx, "reactor-u0") < first - 100.,
        "the rows scroll inside the capped list"
    );
}

#[gpui::test]
fn popover_a_taller_composer_pushes_the_list_up(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with_a_reacted_last_message(&h, cx);
    let plain = bounds(cx, "composer").expect("the composer").size.height;
    right_click(cx, msg!(40));
    click(cx, "menu-reply");
    assert!(shown(cx, "reply-bar"));
    let composer = bounds(cx, "composer").expect("the composer");
    assert!(composer.size.height > plain, "the reply bar adds height");
    open_the_list_of_the_last_message(&h, cx, 20, 1);
    assert_the_list_is_in_the_timeline(cx, "with a reply bar");
    let list = bounds(cx, "reactors-popover").unwrap();
    assert!(list.bottom() <= composer.top() - px(7.));
}

#[gpui::test]
fn popover_a_shrinking_window_shrinks_the_open_list_and_growing_restores_it(
    cx: &mut TestAppContext,
) {
    let (h, cx) = harness(cx);
    open_with_a_reacted_last_message(&h, cx);
    h.feed(
        cx,
        [pin_changed(
            "g",
            Some(pin_preview(10, Some("ALICE"), "сообщение 10")),
        )],
    );
    // Opened at a fixed anchor in the large window, where the full height fits.
    h.desktop.update(cx, |d, cx| {
        d.open_reactors(chat_g(), ts(41), point(px(300.), px(200.)), cx)
    });
    h.commands();
    h.feed(cx, [page_of_message_41(20, 1)]);
    assert!(shown(cx, "reactor-u0"));
    assert_the_list_is_in_the_timeline(cx, "1200 x 1400");
    let large = bounds(cx, "reactors-popover").unwrap();
    assert_eq!((large.origin.x, large.origin.y), (px(300.), px(200.)));
    assert!(
        large.size.height > px(400.),
        "the full height fits: {:?}",
        large.size.height
    );

    cx.simulate_resize(size(px(850.), px(560.)));
    cx.run_until_parked();
    assert!(reactors_popover_open(&h, cx), "a resize keeps the list");
    assert_the_list_is_in_the_timeline(cx, "resized to 850 x 560");
    let small = bounds(cx, "reactors-popover").unwrap();
    assert!(small.size.height < large.size.height);

    cx.simulate_resize(size(px(1200.), px(1400.)));
    cx.run_until_parked();
    assert_the_list_is_in_the_timeline(cx, "back to 1200 x 1400");
    let again = bounds(cx, "reactors-popover").unwrap();
    assert_eq!(
        (again.size, again.origin),
        (large.size, large.origin),
        "the natural height at the anchor again"
    );
}

#[gpui::test]
fn popover_a_steady_open_list_causes_no_redraw_of_the_desktop(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with_a_reacted_last_message(&h, cx);
    open_the_list_of_the_last_message(&h, cx, 20, 1);
    let renders = Rc::new(std::cell::Cell::new(0usize));
    let seen = renders.clone();
    let _watch = cx.update(|_, app| app.observe(&h.desktop, move |_, _| seen.set(seen.get() + 1)));
    let frames = |cx: &mut VisualTestContext| {
        for _ in 0..4 {
            cx.update(|window, _| window.refresh());
            cx.run_until_parked();
        }
    };

    frames(cx);
    assert_eq!(
        renders.get(),
        0,
        "the area did not change: nothing is scheduled"
    );

    // A change of the area is noticed once, and settles.
    cx.simulate_resize(size(px(850.), px(560.)));
    cx.run_until_parked();
    let after_resize = renders.get();
    assert!(after_resize >= 1, "the new area asks for a render");
    frames(cx);
    assert_eq!(renders.get(), after_resize, "and then it is steady again");
}

#[gpui::test]
fn popover_the_same_list_opened_twice_is_in_the_same_place(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with_a_reacted_last_message(&h, cx);
    open_the_list_of_the_last_message(&h, cx, 20, 1);
    let first = bounds(cx, "reactors-popover").unwrap();
    cx.simulate_keystrokes("escape");
    assert!(!reactors_popover_open(&h, cx));
    // The second opening asks again for the first page (request 2).
    open_the_list_of_the_last_message(&h, cx, 20, 2);
    assert_eq!(bounds(cx, "reactors-popover").unwrap(), first);
}

#[gpui::test]
fn popover_a_click_on_the_composer_or_the_sidebar_closes_the_list(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with_a_reacted_last_message(&h, cx);
    open_the_list_of_the_last_message(&h, cx, 20, 1);
    click(cx, "composer");
    assert!(!reactors_popover_open(&h, cx), "the composer");

    open_the_list_of_the_last_message(&h, cx, 20, 2);
    assert!(reactors_popover_open(&h, cx));
    click(cx, row!("g"));
    assert!(!reactors_popover_open(&h, cx), "the sidebar");
    assert!(!reactors_list_in_store(&h, cx));
}

#[gpui::test]
fn popover_the_context_menu_keeps_fitting_to_the_window_only(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with_a_reacted_last_message(&h, cx);
    let click_at = bounds(cx, msg!(41)).expect("the newest message").center();
    right_click(cx, msg!(41));
    let menu = bounds(cx, "message-menu").expect("the menu");
    let window = (px(1200.), px(1400.));
    // The window rule of `anchored()` with an 8 px margin: it is not limited to the timeline.
    let x = if click_at.x + menu.size.width > window.0 {
        window.0 - menu.size.width - px(8.)
    } else {
        click_at.x
    };
    let y_ = if click_at.y + menu.size.height > window.1 {
        window.1 - menu.size.height - px(8.)
    } else {
        click_at.y
    };
    assert!(
        (menu.origin.x - x).abs() <= px(1.),
        "{:?} vs {x:?}",
        menu.origin.x
    );
    assert!(
        (menu.origin.y - y_).abs() <= px(1.),
        "{:?} vs {y_:?}",
        menu.origin.y
    );
}

// ---- add-reaction-list 6.7: the list end to end ----
//
// 6.3's tests above cover the entry and the popover's place; these drive the list through the real
// store and window: rows, the loading, failed and «Нет соединения» states with their retry, «Показать
// ещё», the refresh after a reaction change (the fake clock stands in for the delay), late replies,
// and that nothing but `LoadReactors` is ever sent. Bounds are never removed once painted, so what
// went away is checked in the store and what appeared on screen.

/// A full first page (as far as the store can tell, there is a next one).
const FULL_PAGE: usize = bt_chat_core::client::REACTORS_PAGE;

fn who(guid: &str, name: Option<&str>, code: i64, at: Option<i64>, me: bool) -> Reactor {
    Reactor {
        user: UserId(guid.into()),
        name: name.map(Into::into),
        avatar: None,
        code: ReactionCode(code),
        at,
        me,
    }
}

fn page(request: u64, reactors: Vec<Reactor>, raw: usize, oldest: Option<i64>) -> ClientEvent {
    ClientEvent::Reactors(ReactorsPage {
        chat: chat_g(),
        timestamp: ts(1),
        request,
        reactors,
        skipped: 0,
        raw,
        oldest,
    })
}

fn page_failed(request: u64, reason: &str, offline: bool) -> ClientEvent {
    ClientEvent::ReactorsFailed {
        chat: chat_g(),
        timestamp: ts(1),
        request,
        reason: reason.into(),
        offline,
    }
}

fn two_people() -> Vec<Reactor> {
    vec![
        who("u1", Some("Анна"), LIKE, Some(1_700_000_000_000_000), false),
        who("u2", Some("Борис"), FIRE, Some(1_700_000_100_000_000), true),
    ]
}

fn reactors_state(h: &Harness, cx: &mut VisualTestContext) -> Option<ReactorsState> {
    h.store
        .read_with(cx, |s, _| s.reactors().map(|v| v.state.clone()))
}

/// The guids of the shown rows, in order; empty for a list that is not `Ready` or not open.
fn reactor_rows(h: &Harness, cx: &mut VisualTestContext) -> Vec<String> {
    match reactors_state(h, cx) {
        Some(ReactorsState::Ready { rows, .. }) => rows.into_iter().map(|r| r.user.0).collect(),
        _ => Vec::new(),
    }
}

/// Whether the popover or the store's list is still there.
fn reactors_open(h: &Harness, cx: &mut VisualTestContext) -> bool {
    reactors_popover_open(h, cx) || reactors_list_in_store(h, cx)
}

/// The group chat with messages 1 (three reactions, version 1) and 2 (one), the client online and the
/// list of message 1 opened through the menu. The first command is checked and consumed.
fn open_reactors_online(h: &Harness, cx: &mut VisualTestContext) {
    open_with(
        h,
        cx,
        vec![
            reacted(1, &[(LIKE, 2), (FIRE, 1)], None),
            reacted(2, &[(HEART, 1)], None),
        ],
    );
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Online)]);
    right_click(cx, msg!(1));
    click(cx, "menu-reactors");
    assert_eq!(h.commands(), [load_reactors(1, None, 1)]);
    assert_eq!(reactors_state(h, cx), Some(ReactorsState::Loading));
}

/// Reactions of message 1 at `version`.
fn changed(version: i64, counts: &[(i64, u32)]) -> ClientEvent {
    ClientEvent::ReactionsChanged {
        chat: chat_g(),
        timestamp: ts(1),
        reactions: Reactions {
            version: Some(version),
            ..reactions_of(counts, None)
        },
    }
}

const ONE_MS: Duration = Duration::from_millis(1);

#[gpui::test]
fn the_list_shows_each_person_in_server_order_with_the_own_marker(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_reactors_online(&h, cx);
    h.feed(
        cx,
        [page(
            1,
            vec![
                who("u1", Some("Анна"), LIKE, Some(1_700_000_000_000_000), false),
                who("u2", Some("Борис"), FIRE, Some(1_700_000_100_000_000), true),
                who("u3", None, NOT_IN_TABLE, None, false),
            ],
            3,
            Some(1_700_000_000_000_000),
        )],
    );
    assert_eq!(reactor_rows(&h, cx), ["u1", "u2", "u3"]);
    for row in ["reactor-u1", "reactor-u2", "reactor-u3"] {
        assert!(shown(cx, row), "{row}");
    }
    assert!(y(cx, "reactor-u1") < y(cx, "reactor-u2") && y(cx, "reactor-u2") < y(cx, "reactor-u3"));
    assert!(shown(cx, "reactor-u2-own") && !shown(cx, "reactor-u1-own"));
    assert!(shown(cx, "reactor-u3-name"), "a placeholder, not a blank");
    assert!(shown(cx, "reactor-u1-time") && shown(cx, "reactor-u2-time"));
    assert!(!shown(cx, "reactor-u3-time"), "no time was told");
    assert!(shown(cx, "reactor-u1-emoji") && shown(cx, "reactor-u3-emoji"));
    assert!(!shown(cx, "reactors-more"), "a short page is the end");
    assert!(!shown(cx, "reactors-header"), "3 of the 3 known are shown");
    assert!(h.commands().is_empty());
}

#[gpui::test]
fn a_short_list_declares_the_entries_it_misses(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_reactors_online(&h, cx);
    h.feed(cx, [page(1, two_people(), 2, Some(5))]);
    assert!(shown(cx, "reactors-header"), "2 of the 3 known reactions");
    assert!(shown(cx, "reactor-u1") && shown(cx, "reactor-u2"));
    assert!(
        !shown(cx, "reactors-more"),
        "the page, not the count, ends the list"
    );
}

#[gpui::test]
fn a_refused_list_shows_the_reason_and_recovers_through_retry(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_reactors_online(&h, cx);
    h.feed(cx, [page_failed(1, "нет прав", false)]);
    assert!(shown(cx, "reactors-error") && shown(cx, "reactors-error-reason"));
    assert!(shown(cx, "reactors-retry"));
    assert_eq!(
        reactors_state(&h, cx),
        Some(ReactorsState::Failed {
            reason: "нет прав".into(),
            offline: false
        })
    );

    click(cx, "reactors-retry");
    assert_eq!(h.commands(), [load_reactors(1, None, 2)]);
    assert_eq!(reactors_state(&h, cx), Some(ReactorsState::Loading));
    assert!(reactors_popover_open(&h, cx), "retrying does not close it");

    h.feed(cx, [page_failed(1, "поздно", false)]);
    assert_eq!(
        reactors_state(&h, cx),
        Some(ReactorsState::Loading),
        "the first read's failure is superseded"
    );
    h.feed(cx, [page(2, two_people(), 2, Some(5))]);
    assert_eq!(reactor_rows(&h, cx), ["u1", "u2"]);
    assert!(shown(cx, "reactor-u1"));
    assert!(h.commands().is_empty());
}

#[gpui::test]
fn an_offline_failure_shows_no_connection_with_a_retry(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_reactors_online(&h, cx);
    h.feed(cx, [page_failed(1, "нет сети", true)]);
    assert!(shown(cx, "reactors-offline") && shown(cx, "reactors-retry"));
    assert!(!shown(cx, "reactors-error"), "not worded as a refusal");
    assert_eq!(
        reactors_state(&h, cx),
        Some(ReactorsState::Failed {
            reason: "нет сети".into(),
            offline: true
        })
    );

    click(cx, "reactors-retry");
    assert_eq!(h.commands(), [load_reactors(1, None, 2)]);
    h.feed(cx, [page(2, two_people(), 2, Some(5))]);
    assert_eq!(reactor_rows(&h, cx), ["u1", "u2"]);
}

#[gpui::test]
fn a_shown_list_reads_no_connection_while_the_client_is_offline(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_reactors_online(&h, cx);
    h.feed(cx, [page(1, two_people(), 2, Some(5))]);
    assert!(shown(cx, "reactor-u1"));
    assert!(!shown(cx, "reactors-offline"));

    h.feed(cx, [ClientEvent::Connection(ConnectionState::Offline)]);
    assert!(
        shown(cx, "reactors-offline") && shown(cx, "reactors-retry"),
        "rows from before the outage are not presented as current"
    );
    assert_eq!(
        reactor_rows(&h, cx),
        ["u1", "u2"],
        "kept until the re-read answers"
    );

    click(cx, "reactors-retry");
    assert_eq!(h.commands(), [load_reactors(1, None, 2)]);
    h.feed(
        cx,
        [
            ClientEvent::Connection(ConnectionState::Online),
            page(2, vec![two_people().remove(1)], 1, Some(6)),
        ],
    );
    assert_eq!(reactor_rows(&h, cx), ["u2"], "the answer replaces the rows");
    assert!(h.commands().is_empty());
}

#[gpui::test]
fn show_more_appends_the_next_page_without_a_person_twice(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_reactors_online(&h, cx);
    h.feed(cx, [page(1, two_people(), FULL_PAGE, Some(5))]);
    assert!(
        shown(cx, "reactors-more"),
        "a full page may have a next one"
    );

    click(cx, "reactors-more");
    assert_eq!(h.commands(), [load_reactors(1, Some(5), 2)]);
    assert_eq!(
        reactor_rows(&h, cx),
        ["u1", "u2"],
        "the rows stay meanwhile"
    );

    h.feed(
        cx,
        [page(
            2,
            vec![
                two_people().remove(1),
                who(
                    "u3",
                    Some("Вера"),
                    HEART,
                    Some(1_699_999_000_000_000),
                    false,
                ),
            ],
            2,
            Some(3),
        )],
    );
    assert_eq!(
        reactor_rows(&h, cx),
        ["u1", "u2", "u3"],
        "appended, u2 once"
    );
    assert!(shown(cx, "reactor-u3"));
    assert!(matches!(
        reactors_state(&h, cx),
        Some(ReactorsState::Ready {
            exhausted: true,
            loading_more: false,
            ..
        })
    ));
    assert!(h.commands().is_empty());
}

#[gpui::test]
fn a_failed_next_page_keeps_the_rows_and_retries_that_page(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_reactors_online(&h, cx);
    h.feed(cx, [page(1, two_people(), FULL_PAGE, Some(5))]);
    click(cx, "reactors-more");
    assert_eq!(h.commands(), [load_reactors(1, Some(5), 2)]);

    h.feed(cx, [page_failed(2, "сбой", false)]);
    assert_eq!(reactor_rows(&h, cx), ["u1", "u2"]);
    assert!(shown(cx, "reactors-more-error") && shown(cx, "reactors-retry"));
    assert!(!shown(cx, "reactors-error"), "the list itself did not fail");

    click(cx, "reactors-retry");
    assert_eq!(
        h.commands(),
        [load_reactors(1, Some(5), 3)],
        "that page again, fresh token"
    );
    h.feed(
        cx,
        [page(
            3,
            vec![who("u3", Some("Вера"), HEART, None, false)],
            1,
            Some(3),
        )],
    );
    assert_eq!(reactor_rows(&h, cx), ["u1", "u2", "u3"]);
}

#[gpui::test]
fn a_reaction_change_rereads_the_list_from_the_first_page_after_the_delay(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_reactors_online(&h, cx);
    h.feed(cx, [page(1, two_people(), FULL_PAGE, Some(5))]);
    click(cx, "reactors-more");
    assert_eq!(h.commands(), [load_reactors(1, Some(5), 2)]);
    h.feed(
        cx,
        [page(
            2,
            vec![who("u3", Some("Вера"), HEART, None, false)],
            FULL_PAGE,
            Some(3),
        )],
    );
    assert_eq!(reactor_rows(&h, cx), ["u1", "u2", "u3"], "a deep list");

    h.feed(cx, [changed(2, &[(LIKE, 2), (FIRE, 2)])]);
    pass(cx, REACTORS_REFRESH_DELAY / 2);
    h.feed(cx, [changed(3, &[(LIKE, 3), (FIRE, 2)])]);
    pass(cx, REACTORS_REFRESH_DELAY / 2);
    pass(cx, REACTORS_REFRESH_DELAY / 2 - ONE_MS);
    assert!(
        h.commands().is_empty(),
        "each change restarts the delay, nothing is read before it ran out"
    );

    pass(cx, ONE_MS);
    assert_eq!(
        h.commands(),
        [load_reactors(1, None, 3)],
        "one read of the first page for the whole burst"
    );
    assert_eq!(
        reactor_rows(&h, cx),
        ["u1", "u2", "u3"],
        "the rows stay shown until the answer"
    );

    h.feed(
        cx,
        [page(
            3,
            vec![
                who("u4", Some("Глеб"), FIRE, None, false),
                two_people().remove(0),
            ],
            2,
            Some(4),
        )],
    );
    assert_eq!(
        reactor_rows(&h, cx),
        ["u4", "u1"],
        "the answer replaces them"
    );
    assert!(matches!(
        reactors_state(&h, cx),
        Some(ReactorsState::Ready {
            exhausted: true,
            ..
        })
    ));
    pass(cx, REACTORS_REFRESH_DELAY * 3);
    assert!(h.commands().is_empty(), "nothing more is scheduled");
}

#[gpui::test]
fn a_refresh_supersedes_a_next_page_still_out(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_reactors_online(&h, cx);
    h.feed(cx, [page(1, two_people(), FULL_PAGE, Some(5))]);
    click(cx, "reactors-more");
    assert_eq!(h.commands(), [load_reactors(1, Some(5), 2)]);

    h.feed(cx, [changed(2, &[(LIKE, 3), (FIRE, 1)])]);
    pass(cx, REACTORS_REFRESH_DELAY);
    assert_eq!(h.commands(), [load_reactors(1, None, 3)]);

    let late = page(2, vec![who("u3", None, HEART, None, false)], 1, Some(3));
    h.feed(cx, [late.clone()]);
    assert_eq!(
        reactor_rows(&h, cx),
        ["u1", "u2"],
        "the late page changes nothing"
    );
    h.feed(cx, [page(3, vec![two_people().remove(1)], 1, Some(7))]);
    h.feed(cx, [late]);
    assert_eq!(
        reactor_rows(&h, cx),
        ["u2"],
        "nor does it after the refresh's answer"
    );
}

#[gpui::test]
fn a_change_that_does_not_concern_the_open_list_reads_nothing(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_reactors_online(&h, cx);
    h.feed(cx, [page(1, two_people(), 2, Some(5))]);

    h.feed(cx, [changed(1, &[(LIKE, 5)])]);
    h.feed(
        cx,
        [ClientEvent::ReactionsChanged {
            chat: chat_g(),
            timestamp: ts(2),
            reactions: Reactions {
                version: Some(9),
                ..reactions_of(&[(HEART, 2)], None)
            },
        }],
    );
    pass(cx, REACTORS_REFRESH_DELAY * 3);
    assert!(
        h.commands().is_empty(),
        "the version the list was read at, and another message"
    );

    h.feed(cx, [changed(4, &[(LIKE, 5)])]);
    cx.simulate_keystrokes("escape");
    assert!(!reactors_open(&h, cx));
    pass(cx, REACTORS_REFRESH_DELAY * 3);
    h.feed(cx, [changed(5, &[(LIKE, 6)])]);
    pass(cx, REACTORS_REFRESH_DELAY * 3);
    assert!(
        h.commands().is_empty(),
        "closing cancels a waiting refresh and a closed list is not refreshed"
    );
}

#[gpui::test]
fn a_deleted_message_turns_the_list_into_message_gone_and_cancels_the_refresh(
    cx: &mut TestAppContext,
) {
    let (h, cx) = harness(cx);
    open_reactors_online(&h, cx);
    h.feed(cx, [page(1, two_people(), 2, Some(5))]);
    h.feed(cx, [changed(2, &[(LIKE, 3)])]);
    h.feed(
        cx,
        [ClientEvent::MessageDeleted {
            chat: chat_g(),
            timestamp: ts(1),
        }],
    );
    assert!(shown(cx, "reactors-gone"));
    assert_eq!(
        reactors_state(&h, cx),
        Some(ReactorsState::Failed {
            reason: MESSAGE_GONE.into(),
            offline: false
        })
    );
    pass(cx, REACTORS_REFRESH_DELAY * 3);
    assert!(h.commands().is_empty());
}

#[gpui::test]
fn a_reply_after_the_list_closed_changes_nothing(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_reactors_online(&h, cx);
    cx.simulate_keystrokes("escape");
    assert!(!reactors_open(&h, cx));

    h.feed(cx, [page(1, two_people(), 2, Some(5))]);
    assert!(
        !reactors_open(&h, cx),
        "a page for a closed list is dropped"
    );
    h.feed(cx, [page_failed(1, "нет прав", false)]);
    assert!(!reactors_open(&h, cx), "so is a failure");
    assert!(h.commands().is_empty());

    // Reopened while the first read is still out: only the second one's answer counts.
    right_click(cx, msg!(1));
    click(cx, "menu-reactors");
    assert_eq!(h.commands(), [load_reactors(1, None, 2)]);
    h.feed(cx, [page(1, two_people(), 2, Some(5))]);
    assert_eq!(reactors_state(&h, cx), Some(ReactorsState::Loading));
    h.feed(cx, [page_failed(1, "нет прав", false)]);
    assert_eq!(reactors_state(&h, cx), Some(ReactorsState::Loading));
    h.feed(cx, [page(2, vec![two_people().remove(0)], 1, Some(5))]);
    assert_eq!(reactor_rows(&h, cx), ["u1"]);
    assert!(h.commands().is_empty());
}

#[gpui::test]
fn opening_paging_refreshing_and_closing_send_only_reads(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(
        &h,
        cx,
        vec![reacted(1, &[(LIKE, 2), (FIRE, 1)], Some(LIKE))],
    );
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Online)]);
    let mut sent = Vec::new();

    right_click(cx, msg!(1));
    click(cx, "menu-reactors");
    sent.extend(h.commands());
    h.feed(cx, [page(1, two_people(), FULL_PAGE, Some(5))]);

    click(cx, "reactors-more");
    sent.extend(h.commands());
    h.feed(
        cx,
        [page(
            2,
            vec![who("u3", Some("Вера"), HEART, None, false)],
            FULL_PAGE,
            Some(3),
        )],
    );

    let before = sent.len();
    click(cx, "reactor-u1");
    click(cx, "reactor-u2");
    assert!(
        reactors_popover_open(&h, cx),
        "a click on an entry is not a gesture"
    );
    sent.extend(h.commands());
    assert_eq!(sent.len(), before, "a row sends nothing");

    h.feed(
        cx,
        [ClientEvent::ReactionsChanged {
            chat: chat_g(),
            timestamp: ts(1),
            reactions: Reactions {
                version: Some(2),
                ..reactions_of(&[(LIKE, 3), (FIRE, 1)], Some(LIKE))
            },
        }],
    );
    pass(cx, REACTORS_REFRESH_DELAY);
    sent.extend(h.commands());
    h.feed(cx, [page(3, two_people(), 2, Some(5))]);

    cx.simulate_keystrokes("escape");
    assert!(!reactors_open(&h, cx));
    sent.extend(h.commands());

    assert_eq!(
        sent,
        [
            load_reactors(1, None, 1),
            load_reactors(1, Some(5), 2),
            load_reactors(1, None, 3)
        ]
    );
    assert!(
        !sent
            .iter()
            .any(|c| matches!(c, Command::ToggleReaction { .. })),
        "the own reaction was never touched"
    );
    assert_eq!(
        reactions_in_store(&h, cx, 1).mine,
        Some(ReactionCode(LIKE)),
        "and the message's own reaction is as it was"
    );
}

// ---- reveal in Finder (REV 4.1) ----
//
// The tests observe the `StoreEvent::Reveal` the store emits; the platform call lives in `main.rs`, which
// the harness never runs, and the test platform cannot make it.

use crate::store::StoreEvent;
use std::cell::RefCell;
use std::rc::Rc;

/// Every event the store emits from now on, in order.
fn record_store_events(h: &Harness, cx: &mut VisualTestContext) -> Rc<RefCell<Vec<StoreEvent>>> {
    let log = Rc::new(RefCell::new(Vec::new()));
    let sink = log.clone();
    cx.update(|_, app| {
        app.subscribe(&h.store, move |_, event: &StoreEvent, _| {
            sink.borrow_mut().push(event.clone())
        })
        .detach()
    });
    cx.run_until_parked();
    log
}

fn take_events(log: &Rc<RefCell<Vec<StoreEvent>>>) -> Vec<StoreEvent> {
    std::mem::take(&mut *log.borrow_mut())
}

/// A real file in `dir`.
fn saved_file(dir: &tempfile::TempDir, name: &str) -> PathBuf {
    let path = dir.path().join(name);
    std::fs::write(&path, b"saved").unwrap();
    path
}

fn saved(h: &Harness, cx: &mut VisualTestContext, file: &MediaRef, path: &std::path::Path) {
    h.feed(
        cx,
        [ClientEvent::Downloaded {
            media: file.clone(),
            path: path.to_path_buf(),
        }],
    );
}

fn reveal(h: &Harness, cx: &mut VisualTestContext, file: &MediaRef) {
    h.store.update(cx, |s, cx| s.reveal_download(file, cx));
    cx.run_until_parked();
}

#[gpui::test]
fn reveal_emits_the_saved_path_and_sends_no_command(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Online)]);
    let dir = tempfile::tempdir().unwrap();
    let (file, other) = (original("disk/1"), original("disk/2"));
    let (path, other_path) = (saved_file(&dir, "a.pdf"), saved_file(&dir, "b.pdf"));
    saved(&h, cx, &file, &path);
    saved(&h, cx, &other, &other_path);
    h.commands();
    let log = record_store_events(&h, cx);

    reveal(&h, cx, &file);
    assert_eq!(take_events(&log), [StoreEvent::Reveal(path.clone())]);
    assert!(h.commands().is_empty(), "revealing is local: no command");
    assert_eq!(
        download_state(&h, cx, &file),
        Some(DownloadState::Saved(path)),
        "the state is kept"
    );
    assert_eq!(
        download_state(&h, cx, &other),
        Some(DownloadState::Saved(other_path)),
        "another file is untouched"
    );
}

#[gpui::test]
fn reveal_of_a_deleted_file_clears_the_state_and_emits_no_reveal(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Online)]);
    let dir = tempfile::tempdir().unwrap();
    let (file, other) = (original("disk/1"), original("disk/2"));
    let (path, other_path) = (saved_file(&dir, "a.pdf"), saved_file(&dir, "b.pdf"));
    saved(&h, cx, &file, &path);
    saved(&h, cx, &other, &other_path);
    std::fs::remove_file(&path).unwrap();
    h.commands();
    let log = record_store_events(&h, cx);

    reveal(&h, cx, &file);
    assert_eq!(
        take_events(&log),
        [StoreEvent::Download(file.clone())],
        "only the card's state changes"
    );
    assert_eq!(download_state(&h, cx, &file), None);
    assert!(h.commands().is_empty());
    assert_eq!(
        download_state(&h, cx, &other),
        Some(DownloadState::Saved(other_path)),
        "another file is untouched"
    );

    reveal(&h, cx, &file);
    assert!(take_events(&log).is_empty(), "nothing is left to reveal");
}

#[gpui::test]
fn reveal_without_a_saved_state_emits_nothing_and_changes_nothing(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Online)]);
    let file = original("disk/1");
    let log = record_store_events(&h, cx);
    let failures = [
        DownloadFailure::Offline,
        DownloadFailure::NotFound,
        DownloadFailure::Destination,
        DownloadFailure::Disk,
        DownloadFailure::Network,
        DownloadFailure::Other,
    ];
    let mut states = vec![
        None,
        Some(DownloadState::Running {
            received: 10,
            total: Some(40),
        }),
    ];
    states.extend(failures.map(|f| Some(DownloadState::Failed(f))));

    for state in states {
        match &state {
            None => {}
            Some(DownloadState::Running { received, total }) => h.feed(
                cx,
                [ClientEvent::DownloadProgress {
                    media: file.clone(),
                    received: *received,
                    total: *total,
                }],
            ),
            Some(DownloadState::Failed(reason)) => h.feed(
                cx,
                [ClientEvent::DownloadFailed {
                    media: file.clone(),
                    reason: *reason,
                }],
            ),
            Some(DownloadState::Saved(_)) => unreachable!(),
        }
        h.commands();
        take_events(&log);

        reveal(&h, cx, &file);
        assert!(take_events(&log).is_empty(), "{state:?}: no event");
        assert!(h.commands().is_empty(), "{state:?}: no command");
        assert_eq!(download_state(&h, cx, &file), state, "{state:?}: unchanged");
    }
}

#[gpui::test]
fn reveal_works_without_a_connection(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    let dir = tempfile::tempdir().unwrap();
    let file = original("disk/1");
    let path = saved_file(&dir, "a.pdf");
    saved(&h, cx, &file, &path);
    let log = record_store_events(&h, cx);

    for state in [ConnectionState::Offline, ConnectionState::Connecting] {
        h.feed(cx, [ClientEvent::Connection(state)]);
        h.commands();
        take_events(&log);

        reveal(&h, cx, &file);
        assert_eq!(
            take_events(&log),
            [StoreEvent::Reveal(path.clone())],
            "{state:?}"
        );
        assert!(h.commands().is_empty(), "{state:?}: no command");
    }
}

#[gpui::test]
fn reveal_follows_the_latest_download_of_the_same_file(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    let dir = tempfile::tempdir().unwrap();
    let file = original("disk/1");
    let (first, second) = (saved_file(&dir, "a.pdf"), saved_file(&dir, "a (1).pdf"));
    saved(&h, cx, &file, &first);
    saved(&h, cx, &file, &second);
    let log = record_store_events(&h, cx);

    reveal(&h, cx, &file);
    assert_eq!(take_events(&log), [StoreEvent::Reveal(second)]);
}

#[gpui::test]
fn reveal_leaves_the_choice_to_the_platform_when_the_file_cannot_be_checked(
    cx: &mut TestAppContext,
) {
    let (h, cx) = harness(cx);
    let dir = tempfile::tempdir().unwrap();
    let file = original("disk/1");
    // A path below a regular file: the stat fails with "not a directory", which is not "does not exist".
    let path = saved_file(&dir, "a.pdf").join("b.pdf");
    assert!(path.try_exists().is_err());
    saved(&h, cx, &file, &path);
    let log = record_store_events(&h, cx);

    reveal(&h, cx, &file);
    assert_eq!(take_events(&log), [StoreEvent::Reveal(path.clone())]);
    assert_eq!(
        download_state(&h, cx, &file),
        Some(DownloadState::Saved(path))
    );
}

/// Whether the file card of `doc` (message 5) shows the reveal link once `state` is applied before the
/// first frame (`debug_bounds` entries of earlier frames would never disappear).
fn card_shows_reveal(cx: &mut TestAppContext, state: Option<ClientEvent>) -> bool {
    let (h, cx) = harness(cx);
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Online)]);
    h.feed(cx, state);
    open_with(&h, cx, vec![file_message(5)]);
    assert!(shown(cx, msg!(5, "file")), "the card is on screen");
    shown(cx, msg!(5, "reveal"))
}

#[gpui::test]
fn the_file_card_has_no_reveal_link_before_a_download(cx: &mut TestAppContext) {
    assert!(!card_shows_reveal(cx, None));
}

#[gpui::test]
fn the_file_card_has_no_reveal_link_while_running(cx: &mut TestAppContext) {
    let running = ClientEvent::DownloadProgress {
        media: original("doc"),
        received: 10,
        total: Some(40),
    };
    assert!(!card_shows_reveal(cx, Some(running)));
}

#[gpui::test]
fn the_file_card_has_no_reveal_link_after_a_failure(cx: &mut TestAppContext) {
    let failed = ClientEvent::DownloadFailed {
        media: original("doc"),
        reason: DownloadFailure::Network,
    };
    assert!(!card_shows_reveal(cx, Some(failed)));
}

#[gpui::test]
fn the_file_cards_reveal_link_yields_the_event_in_every_connection_state(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Online)]);
    let dir = tempfile::tempdir().unwrap();
    let file = original("doc");
    let path = saved_file(&dir, "отчёт.pdf");
    saved(&h, cx, &file, &path);
    open_with(&h, cx, vec![file_message(5)]);
    assert!(shown(cx, msg!(5, "saved")));
    assert!(shown(cx, msg!(5, "reveal")));
    let log = record_store_events(&h, cx);

    click(cx, msg!(5, "reveal"));
    assert_eq!(take_events(&log), [StoreEvent::Reveal(path.clone())]);
    assert!(h.commands().is_empty(), "revealing is local: no command");

    for state in [ConnectionState::Offline, ConnectionState::Connecting] {
        h.feed(cx, [ClientEvent::Connection(state)]);
        h.commands();
        take_events(&log);
        assert!(shown(cx, msg!(5, "reveal")), "{state:?}: still offered");
        click(cx, msg!(5, "reveal"));
        assert_eq!(
            take_events(&log),
            [StoreEvent::Reveal(path.clone())],
            "{state:?}"
        );
        assert!(h.commands().is_empty(), "{state:?}: no command");
    }

    std::fs::remove_file(&path).unwrap();
    click(cx, msg!(5, "reveal"));
    assert_eq!(
        take_events(&log),
        [StoreEvent::Download(file.clone())],
        "a deleted file is not revealed"
    );
    assert_eq!(download_state(&h, cx, &file), None);
}

/// Whether the viewer of picture `v/1` shows the reveal button once `state` is applied before the first frame.
fn viewer_shows_reveal(cx: &mut TestAppContext, state: Option<ClientEvent>) -> bool {
    let (h, cx) = harness(cx);
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Online)]);
    h.feed(cx, state);
    open_with(&h, cx, vec![four_pictures()]);
    open_viewer(&h, cx, ts(2), 0);
    assert!(shown(cx, "viewer-image"), "the viewer is on screen");
    shown(cx, "viewer-reveal")
}

#[gpui::test]
fn the_viewer_has_no_reveal_button_before_a_download(cx: &mut TestAppContext) {
    assert!(!viewer_shows_reveal(cx, None));
}

#[gpui::test]
fn the_viewer_has_no_reveal_button_while_running(cx: &mut TestAppContext) {
    let running = ClientEvent::DownloadProgress {
        media: original("v/1"),
        received: 10,
        total: Some(40),
    };
    assert!(!viewer_shows_reveal(cx, Some(running)));
}

#[gpui::test]
fn the_viewer_has_no_reveal_button_after_a_failure(cx: &mut TestAppContext) {
    let failed = ClientEvent::DownloadFailed {
        media: original("v/1"),
        reason: DownloadFailure::Network,
    };
    assert!(!viewer_shows_reveal(cx, Some(failed)));
}

#[gpui::test]
fn the_viewers_reveal_button_yields_the_event_of_the_saved_original(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Online)]);
    let dir = tempfile::tempdir().unwrap();
    let file = original("v/1");
    let path = saved_file(&dir, "v (1).jpg");
    saved(&h, cx, &file, &path);
    open_with(&h, cx, vec![four_pictures()]);
    open_viewer(&h, cx, ts(2), 0);
    assert!(shown(cx, "viewer-saved"));
    assert!(shown(cx, "viewer-reveal"));
    h.commands();
    let log = record_store_events(&h, cx);

    click(cx, "viewer-reveal");
    assert_eq!(take_events(&log), [StoreEvent::Reveal(path.clone())]);
    assert!(h.commands().is_empty(), "revealing is local: no command");

    h.feed(cx, [ClientEvent::Connection(ConnectionState::Offline)]);
    h.commands();
    take_events(&log);
    assert!(shown(cx, "viewer-reveal"), "still offered offline");
    click(cx, "viewer-reveal");
    assert_eq!(take_events(&log), [StoreEvent::Reveal(path)]);
    assert!(h.commands().is_empty());
}

// ---- PIN 4.4: pinned-message bar and important marker ----

fn pin_preview(i: i64, author: Option<&str>, text: &str) -> PinnedMessage {
    PinnedMessage {
        timestamp: ts(i),
        preview: Some(MessagePreview {
            author: author.map(str::to_string),
            text: text.into(),
            timestamp: ts(i),
        }),
    }
}

fn pin_changed(chat_id: &str, pinned: Option<PinnedMessage>) -> ClientEvent {
    ClientEvent::PinChanged {
        chat: ChatId(chat_id.into()),
        pinned,
    }
}

fn pin_in_store(h: &Harness, cx: &mut VisualTestContext, chat_id: &str) -> Option<PinnedMessage> {
    h.store.read_with(cx, |s, _| {
        s.chat(&ChatId(chat_id.into()))
            .and_then(|c| c.pinned_message.clone())
    })
}

/// What the bar of `chat_id` shows under its label, as the bar itself builds it from the store's pin.
fn pin_line(h: &Harness, cx: &mut VisualTestContext, chat_id: &str) -> Option<String> {
    h.store.read_with(cx, |s, _| {
        let chat = s.chat(&ChatId(chat_id.into()))?;
        let pinned = chat.pinned_message.as_ref()?;
        crate::desktop::pinned_message_text(chat.kind, pinned.preview.as_ref())
    })
}

fn summary_in_store(h: &Harness, cx: &mut VisualTestContext, chat_id: &str) -> ChatSummary {
    h.store.read_with(cx, |s, _| {
        s.chat(&ChatId(chat_id.into()))
            .cloned()
            .expect("the chat is listed")
    })
}

fn important_message(chat_id: &str, i: i64, outgoing: bool, body: MessageBody) -> Message {
    let mut m = message(
        chat_id,
        i,
        if outgoing { "me" } else { "alice" },
        outgoing,
        body,
    );
    m.important = true;
    m
}

/// Counts the store's notifications: a pin change that does not alter anything must not make one.
fn pin_notifications(
    h: &Harness,
    cx: &mut VisualTestContext,
) -> (std::rc::Rc<std::cell::Cell<usize>>, gpui::Subscription) {
    let count = std::rc::Rc::new(std::cell::Cell::new(0));
    let seen = count.clone();
    let subscription =
        cx.update(|_, app| app.observe(&h.store, move |_, _| seen.set(seen.get() + 1)));
    (count, subscription)
}

fn pin_offset(h: &Harness, cx: &mut VisualTestContext) -> (usize, Pixels) {
    let top = h.list(cx).logical_scroll_top();
    (top.item_ix, top.offset_in_item)
}

/// Where the item at the top of the viewport sits below the top edge of the timeline.
fn pin_anchor(h: &Harness, cx: &mut VisualTestContext) -> f32 {
    let list = h.list(cx);
    let item = list
        .bounds_for_item(list.logical_scroll_top().item_ix)
        .expect("the top item is laid out");
    f32::from(
        item.origin.y
            - bounds(cx, "timeline")
                .expect("timeline is on screen")
                .origin
                .y,
    )
}

fn pin_bar_height(cx: &mut VisualTestContext) -> f32 {
    f32::from(
        bounds(cx, "pinned-message")
            .expect("the bar was painted")
            .size
            .height,
    )
}

fn pin_width(cx: &mut VisualTestContext, selector: &'static str) -> f32 {
    f32::from(
        bounds(cx, selector)
            .unwrap_or_else(|| panic!("{selector} is not on screen"))
            .size
            .width,
    )
}

/// Starts with `summary` as the only chat, opens it and drops the commands of the opening.
fn pin_started(
    cx: &mut TestAppContext,
    summary: ChatSummary,
    extra: Vec<ClientEvent>,
) -> (Harness, &mut VisualTestContext) {
    let mut events = vec![ClientEvent::ChatsReplaced(vec![summary])];
    events.extend(extra);
    let (h, cx) = harness_with(cx, events, |_, _| {});
    click(cx, row!("g"));
    h.commands();
    (h, cx)
}

#[gpui::test]
fn a_pin_change_shows_replaces_and_removes_the_bar_without_scrolling(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_group(&h, cx);
    h.feed(cx, [chunk("g", 41..=100, false)]);
    scroll(cx, 600.);
    let offset = pin_offset(&h, cx);
    assert!(
        offset.0 + 1 < h.list(cx).item_count(),
        "scrolled away from the newest message"
    );
    let anchor = pin_anchor(&h, cx);
    let timeline_top = y(cx, "timeline");
    h.commands();
    assert!(!shown(cx, "pinned-message"), "no pin, no bar");
    let (renders, _subscription) = pin_notifications(&h, cx);

    // Another user pins a message.
    h.feed(
        cx,
        [pin_changed(
            "g",
            Some(pin_preview(50, Some("ALICE"), "сообщение 50")),
        )],
    );
    assert!(shown(cx, "pinned-message") && shown(cx, "pinned-message-text"));
    assert_eq!(pin_line(&h, cx, "g"), Some("ALICE: сообщение 50".into()));
    let full = pin_bar_height(cx);
    assert!(full > 0.);
    assert!(
        (y(cx, "timeline") - timeline_top - full).abs() < 0.5,
        "the bar sits between the header and the timeline"
    );
    assert_eq!(pin_offset(&h, cx), offset, "the timeline did not scroll");
    assert_eq!(pin_anchor(&h, cx), anchor);
    assert_eq!(renders.get(), 1);

    // The same state again changes nothing and wakes nobody; neither does a chat that is not listed.
    h.feed(
        cx,
        [
            pin_changed("g", Some(pin_preview(50, Some("ALICE"), "сообщение 50"))),
            pin_changed("нет-такого", Some(pin_preview(1, None, "x"))),
        ],
    );
    assert_eq!(renders.get(), 1);

    // Replaced by another message.
    h.feed(
        cx,
        [pin_changed(
            "g",
            Some(pin_preview(60, Some("ALICE"), "сообщение 60")),
        )],
    );
    assert_eq!(pin_in_store(&h, cx, "g").map(|p| p.timestamp), Some(ts(60)));
    assert_eq!(pin_line(&h, cx, "g"), Some("ALICE: сообщение 60".into()));
    assert_eq!(pin_bar_height(cx), full);
    assert_eq!(renders.get(), 2);

    // The text of the new pin is not known yet: the label stays alone, a shorter bar.
    h.feed(
        cx,
        [pin_changed(
            "g",
            Some(PinnedMessage {
                timestamp: ts(70),
                preview: None,
            }),
        )],
    );
    assert!(pin_bar_height(cx) < full, "the label alone is one line");
    assert_eq!(pin_line(&h, cx, "g"), None);
    assert_eq!(pin_offset(&h, cx), offset);
    assert_eq!(pin_anchor(&h, cx), anchor);

    // Unpinned: the timeline starts directly under the header again.
    h.feed(cx, [pin_changed("g", None)]);
    assert_eq!(pin_in_store(&h, cx, "g"), None);
    assert!(
        (y(cx, "timeline") - timeline_top).abs() < 0.5,
        "the bar is gone"
    );
    assert_eq!(pin_offset(&h, cx), offset);
    assert_eq!(pin_anchor(&h, cx), anchor);
    assert!(h.commands().is_empty(), "a pin change asks for nothing");
}

#[gpui::test]
fn a_message_pin_never_marks_or_moves_the_chat_row(cx: &mut TestAppContext) {
    let mut with_pin = chat("g", ChatKind::Group, "Команда", Some(20));
    with_pin.unread = 2;
    with_pin.pinned_message = Some(pin_preview(1, Some("ALICE"), "сообщение 1"));
    let mut pinned_chat = chat("c", ChatKind::Private, "C", Some(5));
    pinned_chat.pinned_rank = Some(0);
    let (h, cx) = harness_with(
        cx,
        vec![ClientEvent::ChatsReplaced(vec![
            chat("a", ChatKind::Private, "A", Some(10)),
            chat("b", ChatKind::Private, "B", Some(30)),
            with_pin,
            pinned_chat,
        ])],
        |_, _| {},
    );
    let order = |cx: &mut VisualTestContext| {
        let mut rows = [
            ('a', y(cx, row!("a"))),
            ('b', y(cx, row!("b"))),
            ('c', y(cx, row!("c"))),
            ('g', y(cx, row!("g"))),
        ];
        rows.sort_by(|l, r| l.1.total_cmp(&r.1));
        rows.into_iter().map(|(id, _)| id).collect::<String>()
    };
    // Only the chat's own pin is a marker and a place; a chat with a pinned message keeps its activity order.
    assert_eq!(order(cx), "cbga");
    assert!(shown(cx, part!("c", "pinned")));
    assert!(!shown(cx, part!("g", "pinned")));

    click(cx, row!("g"));
    h.commands();
    let strip = |mut c: ChatSummary| {
        c.pinned_message = None;
        c
    };
    let (g0, b0) = (summary_in_store(&h, cx, "g"), summary_in_store(&h, cx, "b"));
    let rows_y = |cx: &mut VisualTestContext| {
        ["a", "b", "c", "g"].map(|id| match id {
            "a" => y(cx, row!("a")),
            "b" => y(cx, row!("b")),
            "c" => y(cx, row!("c")),
            _ => y(cx, row!("g")),
        })
    };
    let places = rows_y(cx);

    // The open chat's pin is replaced and removed, then the pin of a chat that is not open changes.
    h.feed(
        cx,
        [
            pin_changed("g", Some(pin_preview(7, Some("ALICE"), "сообщение 7"))),
            pin_changed("b", Some(pin_preview(3, None, "чужое"))),
        ],
    );
    assert_eq!(order(cx), "cbga");
    assert_eq!(rows_y(cx), places, "rows did not move");
    h.feed(cx, [pin_changed("g", None), pin_changed("b", None)]);
    assert_eq!(order(cx), "cbga");
    assert_eq!(rows_y(cx), places);

    assert!(!shown(cx, part!("g", "pinned")) && !shown(cx, part!("b", "pinned")));
    assert_eq!(
        strip(summary_in_store(&h, cx, "g")),
        strip(g0),
        "preview, time, unread and the rest of the row are as they were"
    );
    assert_eq!(strip(summary_in_store(&h, cx, "b")), strip(b0));
    assert_eq!(summary_in_store(&h, cx, "c").pinned_rank, Some(0));
    assert!(h.commands().is_empty());
}

#[gpui::test]
fn a_pin_set_in_a_chat_that_is_not_open_shows_when_it_is_opened(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_group(&h, cx);
    h.feed(cx, [chunk("g", 1..=3, true)]);
    h.feed(
        cx,
        [pin_changed(
            "p",
            Some(pin_preview(11, None, "в личном чате")),
        )],
    );
    assert!(!shown(cx, "pinned-message"), "the open chat has no pin");

    click(cx, row!("p"));
    h.feed(cx, [chunk("p", 11..=12, true)]);
    assert!(shown(cx, "pinned-message") && shown(cx, "pinned-message-text"));
}

#[gpui::test]
fn the_bar_shows_the_placeholder_of_a_photo_and_of_a_deleted_message(cx: &mut TestAppContext) {
    let photo = MessageBody::Image {
        media: media("m1", MediaKind::Thumbnail),
        width: 800,
        height: 600,
        caption: None,
        name: None,
    };
    for (body, placeholder) in [(photo, "Фото"), (MessageBody::Deleted, "Сообщение удалено")]
    {
        let mut summary = chat("g", ChatKind::Group, "Команда", Some(2));
        summary.pinned_message = Some(PinnedMessage {
            timestamp: ts(1),
            preview: Some(MessagePreview {
                author: Some("ALICE".into()),
                text: body.preview_text(),
                timestamp: ts(1),
            }),
        });
        let (h, cx) = pin_started(cx, summary, vec![]);
        h.feed(
            cx,
            [history(
                "g",
                vec![message("g", 1, "alice", false, body), text("g", 2)],
                true,
            )],
        );
        assert!(shown(cx, "pinned-message"), "{placeholder}");
        assert!(shown(cx, "pinned-message-text"), "{placeholder}");
        assert_eq!(pin_line(&h, cx, "g"), Some(format!("ALICE: {placeholder}")));
    }
}

#[gpui::test]
fn a_pin_without_a_resolved_text_shows_the_label_alone(cx: &mut TestAppContext) {
    let mut summary = chat("g", ChatKind::Group, "Команда", Some(2));
    summary.pinned_message = Some(PinnedMessage {
        timestamp: ts(1),
        preview: None,
    });
    let (h, cx) = pin_started(cx, summary, vec![]);
    h.feed(cx, [chunk("g", 1..=2, true)]);
    assert!(shown(cx, "pinned-message"));
    assert!(!shown(cx, "pinned-message-text"));
}

/// What the bar's line painted in the latest frame (`ClampedText`, recorded in test builds): the entry whose
/// box lies inside `pinned-message-text`, the newest one; `None` without a line.
fn pin_painted(cx: &mut VisualTestContext) -> Option<crate::timeline::painted::Painted> {
    let line = bounds(cx, "pinned-message-text")?;
    let inside = |b: Bounds<Pixels>| {
        let slack = px(0.5);
        b.origin.x >= line.origin.x - slack
            && b.origin.y >= line.origin.y - slack
            && b.right() <= line.right() + slack
            && b.bottom() <= line.bottom() + slack
    };
    crate::timeline::painted::CLAMPED.with(|all| {
        all.borrow()
            .iter()
            .rev()
            .find(|p| inside(p.bounds))
            .cloned()
    })
}

/// The text the bar painted, as `pin_painted` finds it.
fn pin_shaped_text(cx: &mut VisualTestContext) -> Option<String> {
    pin_painted(cx).map(|p| p.text)
}

const PIN_WINDOWS: [(f32, f32); 2] = [(1200., 1400.), (850., 560.)];

/// The text of a pin that is longer than any line of the bar, at either window size.
const PIN_LONG: &str = "очень длинный текст закреплённого сообщения, который не помещается в одну строку окна даже на большой ширине, и ещё много слов подряд, чтобы точно хватило на любую ширину окна приложения";

/// The bar after a pin push: the painted text, its widest row, the width of the line and the bar's height.
struct PinShown {
    text: String,
    painted_width: f32,
    line_width: f32,
    bar_height: f32,
}

/// Opens `kind` at `window` with a pin that has no text yet, then a `Pin` push brings the text: the live path
/// of the 6.2 check (the message is in the cache, no `history` follows). Returns what the bar painted.
fn pin_shown_after_push(
    cx: &mut TestAppContext,
    window: (f32, f32),
    kind: ChatKind,
    author: Option<&str>,
    body: &str,
) -> PinShown {
    let mut summary = chat("g", kind, "Чат", Some(2));
    summary.pinned_message = Some(PinnedMessage {
        timestamp: ts(1),
        preview: None,
    });
    let (h, cx) = pin_started(cx, summary, vec![]);
    cx.simulate_resize(size(px(window.0), px(window.1)));
    h.feed(cx, [chunk("g", 1..=2, true)]);
    assert!(shown(cx, "pinned-message") && !shown(cx, "pinned-message-text"));
    assert_eq!(pin_shaped_text(cx), None, "the label alone has no line");

    h.feed(cx, [pin_changed("g", Some(pin_preview(1, author, body)))]);
    assert!(shown(cx, "pinned-message-text"));
    let (bar, line) = (
        pin_width(cx, "pinned-message"),
        pin_width(cx, "pinned-message-text"),
    );
    assert_eq!(
        line,
        bar - 32.,
        "the line takes the bar's width inside its padding"
    );
    let painted = pin_painted(cx).expect("the line was painted");
    PinShown {
        text: painted.text,
        painted_width: f32::from(painted.width),
        line_width: line,
        bar_height: pin_bar_height(cx),
    }
}

/// The painted text of `pin_shown_after_push`.
fn pin_text_after_push(
    cx: &mut TestAppContext,
    window: (f32, f32),
    kind: ChatKind,
    author: Option<&str>,
    body: &str,
) -> String {
    pin_shown_after_push(cx, window, kind, author, body).text
}

#[gpui::test]
fn the_bar_paints_the_pinned_text_not_an_ellipsis_at_every_window_size(cx: &mut TestAppContext) {
    for window in PIN_WINDOWS {
        // The private chat of the live check: no author.
        assert_eq!(
            pin_text_after_push(cx, window, ChatKind::Private, None, "bt pin test"),
            "bt pin test",
            "{window:?}"
        );
        // The author's name leads outside private chats.
        assert_eq!(
            pin_text_after_push(cx, window, ChatKind::Group, Some("ALICE"), "bt pin test"),
            "ALICE: bt pin test",
            "{window:?}"
        );
    }
}

#[gpui::test]
fn a_pinned_text_too_long_for_the_bar_still_starts_with_its_own_words(cx: &mut TestAppContext) {
    for window in PIN_WINDOWS {
        let shaped = pin_text_after_push(cx, window, ChatKind::Group, Some("ALICE"), PIN_LONG);
        assert!(
            shaped.starts_with("ALICE: очень длинный текст закреплённого"),
            "{window:?}: {shaped}"
        );
    }
}

#[gpui::test]
fn a_cached_pin_paints_its_text_on_open_and_after_a_resize(cx: &mut TestAppContext) {
    let mut summary = chat("g", ChatKind::Group, "Команда", Some(2));
    summary.pinned_message = Some(pin_preview(1, Some("ALICE"), "сообщение 1"));
    let (h, cx) = pin_started(cx, summary, vec![]);
    assert_eq!(pin_shaped_text(cx).as_deref(), Some("ALICE: сообщение 1"));
    for window in PIN_WINDOWS.into_iter().rev().chain(PIN_WINDOWS) {
        cx.simulate_resize(size(px(window.0), px(window.1)));
        h.feed(cx, [chunk("g", 1..=2, true)]);
        assert_eq!(
            pin_shaped_text(cx).as_deref(),
            Some("ALICE: сообщение 1"),
            "{window:?}"
        );
    }
}

// ---- fix-ui-nits 1.1: the bar's line ends with an ellipsis ----

/// The line is one row of `ClampedText`: nothing on a second row, the text inside the line's width.
fn assert_one_row_inside(shown: &PinShown, context: &str) {
    assert!(!shown.text.contains('\n'), "{context}: {}", shown.text);
    assert!(
        shown.painted_width <= shown.line_width + 0.01,
        "{context}: painted {} px in a line of {} px",
        shown.painted_width,
        shown.line_width
    );
}

#[gpui::test]
fn a_pinned_text_longer_than_the_line_ends_with_an_ellipsis_inside_it(cx: &mut TestAppContext) {
    for window in PIN_WINDOWS {
        for (kind, author) in [(ChatKind::Group, Some("ALICE")), (ChatKind::Private, None)] {
            let prefix = author.map(|a| format!("{a}: ")).unwrap_or_default();
            let shown = pin_shown_after_push(cx, window, kind, author, PIN_LONG);
            let context = format!("{window:?} {kind:?}");
            assert!(shown.text.ends_with('…'), "{context}: {}", shown.text);
            assert!(
                shown.text.starts_with(&format!("{prefix}очень длинный")),
                "{context}: {}",
                shown.text
            );
            assert!(
                shown.text.chars().count() < (prefix.clone() + PIN_LONG).chars().count(),
                "{context}: cut"
            );
            assert_one_row_inside(&shown, &context);
        }
    }
}

#[gpui::test]
fn a_pinned_text_that_fits_is_painted_whole_with_no_ellipsis(cx: &mut TestAppContext) {
    for window in PIN_WINDOWS {
        for (kind, author, expected) in [
            (ChatKind::Group, Some("ALICE"), "ALICE: bt pin test"),
            (ChatKind::Private, None, "bt pin test"),
        ] {
            let shown = pin_shown_after_push(cx, window, kind, author, "bt pin test");
            assert_eq!(shown.text, expected, "{window:?}");
            assert!(!shown.text.contains('…'), "{window:?}");
            assert_one_row_inside(&shown, &format!("{window:?}"));
        }
    }
}

#[gpui::test]
fn a_pinned_text_of_five_thousand_characters_is_one_row_and_does_not_grow_the_bar(
    cx: &mut TestAppContext,
) {
    let huge = "слово ".repeat(834);
    assert!(huge.chars().count() > 5000);
    for window in PIN_WINDOWS {
        for (kind, author) in [(ChatKind::Group, Some("ALICE")), (ChatKind::Private, None)] {
            let short = pin_shown_after_push(cx, window, kind, author, "bt pin test");
            let long = pin_shown_after_push(cx, window, kind, author, &huge);
            let context = format!("{window:?} {kind:?}");
            assert!(long.text.ends_with('…'), "{context}");
            assert_one_row_inside(&long, &context);
            assert_eq!(long.bar_height, short.bar_height, "{context}");
        }
    }
}

#[gpui::test]
fn a_resize_cuts_the_pinned_text_again_for_the_new_width(cx: &mut TestAppContext) {
    let mut summary = chat("g", ChatKind::Group, "Команда", Some(2));
    summary.pinned_message = Some(pin_preview(1, Some("ALICE"), PIN_LONG));
    let (h, cx) = pin_started(cx, summary, vec![]);
    let mut cuts = Vec::new();
    for window in [PIN_WINDOWS[0], PIN_WINDOWS[1], PIN_WINDOWS[0]] {
        cx.simulate_resize(size(px(window.0), px(window.1)));
        h.feed(cx, [chunk("g", 1..=2, true)]);
        let painted = pin_painted(cx).expect("the line was painted");
        assert!(painted.text.ends_with('…'), "{window:?}: {}", painted.text);
        assert!(
            f32::from(painted.width) <= pin_width(cx, "pinned-message-text") + 0.01,
            "{window:?}"
        );
        cuts.push(painted.text);
    }
    let [wide, narrow, wide_again] = &cuts[..] else {
        unreachable!("three sizes")
    };
    assert!(
        narrow.chars().count() < wide.chars().count(),
        "shorter at the narrow width: {narrow} / {wide}"
    );
    assert_eq!(wide, wide_again, "and the same again at the wide one");
}

/// The largest `n` for which `text_of(n)` fits `width` in one row at the bar's font, by the shaper that paints
/// the bar (`text_of` grows by one character with `n`).
fn pin_row_capacity(
    cx: &mut VisualTestContext,
    width: f32,
    text_of: impl Fn(usize) -> String,
) -> usize {
    cx.update(|window, _| {
        let mut style = window.text_style();
        style.font_size = px(13.).into();
        let fits = |n: usize| {
            let text = text_of(n);
            let lines = clamp_rows(window, &text, &style, Some(px(width)), 1);
            lines.len() == 1 && lines[0].text == text
        };
        (1..).take_while(|&n| fits(n)).last().expect("one fits")
    })
}

/// `n` characters as words of four, the last one of two to six.
fn pin_words(n: usize) -> String {
    let k = n.saturating_sub(2) / 5;
    format!("{}{}", "wwww ".repeat(k), "w".repeat(n - 5 * k))
}

/// A row of `n` characters.
type PinRow = fn(usize) -> String;

#[gpui::test]
fn the_ellipsis_takes_room_from_the_last_word_of_a_row_that_was_full(cx: &mut TestAppContext) {
    for window in PIN_WINDOWS {
        let mut summary = chat("g", ChatKind::Private, "Чат", Some(2));
        summary.pinned_message = Some(PinnedMessage {
            timestamp: ts(1),
            preview: None,
        });
        let (h, cx) = pin_started(cx, summary, vec![]);
        cx.simulate_resize(size(px(window.0), px(window.1)));
        h.feed(cx, [chunk("g", 1..=2, true)]);
        h.feed(cx, [pin_changed("g", Some(pin_preview(1, None, "w")))]);
        let line_width = pin_width(cx, "pinned-message-text");

        // Texts whose first row is filled exactly (it fits without `…`, not with it) and which go on after
        // it: words ("wwww wwww ... ww") and one word as wide as the row.
        let shapes: [(&str, PinRow); 2] = [("words", pin_words), ("one word", |n| "w".repeat(n))];
        for (name, row_of) in shapes {
            let capacity = pin_row_capacity(cx, line_width, row_of);
            let row = row_of(capacity);
            h.feed(
                cx,
                [pin_changed(
                    "g",
                    Some(pin_preview(
                        1,
                        None,
                        &format!("{row} more words after that row"),
                    )),
                )],
            );
            let painted = pin_painted(cx).expect("the line was painted");
            let shown = painted
                .text
                .strip_suffix('…')
                .unwrap_or_else(|| panic!("{window:?} {name}: no ellipsis in {}", painted.text));
            assert!(
                row.starts_with(shown) && shown.len() < row.len(),
                "{window:?} {name}: a shorter prefix of the row, not the row whole: {}",
                painted.text
            );
            assert!(
                f32::from(painted.width) <= line_width + 0.01,
                "{window:?} {name}: the ellipsis is inside the line"
            );
            if name == "one word" {
                let given_up = capacity - shown.chars().count();
                assert!(
                    (1..=3).contains(&given_up),
                    "{window:?}: the word is shortened by a few characters: {given_up}"
                );
            }
        }

        // A single word longer than the line is cut inside the word.
        h.feed(
            cx,
            [pin_changed(
                "g",
                Some(pin_preview(1, None, &"x".repeat(300))),
            )],
        );
        let painted = pin_painted(cx).expect("the line was painted");
        let x_count = painted.text.chars().filter(|&c| c == 'x').count();
        assert!(
            painted.text.ends_with('…') && x_count + 1 == painted.text.chars().count(),
            "{window:?}: {}",
            painted.text
        );
        assert!((10..300).contains(&x_count), "{window:?}: {x_count}");
        assert!(f32::from(painted.width) <= line_width + 0.01, "{window:?}");
    }
}

#[gpui::test]
fn a_flood_of_combining_marks_paints_an_ellipsis_alone_in_a_bar_of_the_usual_height(
    cx: &mut TestAppContext,
) {
    let flood = format!("a{}", "\u{301}".repeat(100_000));
    for window in PIN_WINDOWS {
        for (kind, author, expected) in [
            (ChatKind::Group, Some("ALICE"), "ALICE: …"),
            (ChatKind::Private, None, "…"),
        ] {
            let short = pin_shown_after_push(cx, window, kind, author, "bt pin test");
            let shown = pin_shown_after_push(cx, window, kind, author, &flood);
            assert_eq!(shown.text, expected, "{window:?} {kind:?}");
            assert_one_row_inside(&shown, &format!("{window:?} {kind:?}"));
            assert_eq!(shown.bar_height, short.bar_height, "{window:?} {kind:?}");
        }
    }
}

/// 1001-code-point cases of the cap: `letters` repeated, then `tail`.
fn letters_then(n: usize, tail: &str) -> String {
    format!("{}{tail}", "a".repeat(n))
}

#[test]
fn the_bar_cap_keeps_a_text_within_1000_code_points_as_it_is() {
    use crate::desktop::bar_text;
    use std::borrow::Cow;
    for n in [0, 1, 999, 1000] {
        let text = "a".repeat(n);
        assert!(
            matches!(bar_text(&text), Cow::Borrowed(t) if t == text),
            "{n}"
        );
    }
    // 1000 code points whose last cluster is a letter with a mark: no 1001st code point, no `…`.
    let marked = letters_then(998, "e\u{301}");
    assert_eq!(marked.chars().count(), 1000);
    assert_eq!(bar_text(&marked), marked.as_str());
}

#[test]
fn the_bar_cap_cuts_at_1000_code_points_and_marks_the_cut() {
    use crate::desktop::bar_text;
    assert_eq!(
        bar_text(&"a".repeat(1001)),
        format!("{}…", "a".repeat(1000))
    );
    assert_eq!(
        bar_text(&"a".repeat(5000)),
        format!("{}…", "a".repeat(1000))
    );
    // The unit is code points, not bytes: 1000 Cyrillic letters (2 bytes each) are kept.
    assert_eq!(
        bar_text(&"я".repeat(1001)),
        format!("{}…", "я".repeat(1000))
    );
    // A cluster that ends exactly at the 1000th code point stays whole; a plain letter follows it.
    assert_eq!(
        bar_text(&letters_then(998, "e\u{301}b")),
        letters_then(998, "e\u{301}…")
    );
}

#[test]
fn the_bar_cap_never_shows_a_visible_character_in_part() {
    use crate::desktop::bar_text;
    // `n` letters, then `tail`, with the cut inside the last visible character: `kept` letters and `…`.
    let cut_before = |n: usize, tail: &str, kept: usize| {
        let text = letters_then(n, tail);
        assert!(text.chars().count() > 1000, "{tail:?} is cut");
        assert_eq!(bar_text(&text), letters_then(kept, "…"), "{tail:?}");
    };
    // The 1001st code point is the mark of the 1000th character.
    cut_before(999, "e\u{301}", 999);
    cut_before(1000, "\u{301}", 999);
    // A flag is two regional indicators; the cut falls between them.
    cut_before(999, "\u{1F1F7}\u{1F1FA}", 999);
    // A family: the cut falls inside the ZWJ sequence.
    cut_before(998, "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}", 998);
    // A skin-tone modifier is part of its emoji.
    cut_before(999, "\u{1F44D}\u{1F3FD}", 999);
}

#[test]
fn the_bar_cap_bounds_a_flood_of_combining_marks() {
    use crate::desktop::bar_text;
    for marks in [100_000, 1_000_000] {
        let flood = "\u{301}".repeat(marks);
        // One letter that carries all the marks is one cluster, longer than the limit: `…` alone.
        let one_letter = format!("a{flood}");
        let one = bar_text(&one_letter);
        assert_eq!(one, "…", "{marks}");
        // Ten letters: the tenth carries the marks, so the nine before it are kept.
        let ten_letters = format!("{}{flood}", "a".repeat(10));
        let ten = bar_text(&ten_letters);
        assert_eq!(ten, format!("{}…", "a".repeat(9)), "{marks}");
        assert!(ten.chars().count() <= 1001 && one.chars().count() <= 1001);
    }
}

#[gpui::test]
fn the_bar_click_scrolls_to_a_loaded_message_and_otherwise_does_nothing(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_group(&h, cx);
    h.feed(cx, [chunk("g", 41..=100, false)]);
    h.feed(
        cx,
        [pin_changed(
            "g",
            Some(pin_preview(10, Some("ALICE"), "старое")),
        )],
    );
    let offset = pin_offset(&h, cx);
    h.commands();

    // Older than the loaded history: no request, no loading state, no movement.
    click(cx, "pinned-message");
    cx.run_until_parked();
    assert_eq!(pin_offset(&h, cx), offset);
    assert!(h.commands().is_empty());
    assert!(!loading_older(&h, cx, "g"));

    // Loaded: the timeline goes to it (message 45 is the fifth item).
    h.feed(
        cx,
        [pin_changed(
            "g",
            Some(pin_preview(45, Some("ALICE"), "сообщение 45")),
        )],
    );
    click(cx, "pinned-message");
    cx.run_until_parked();
    assert_eq!(h.list(cx).logical_scroll_top().item_ix, 4);
    assert!(h.commands().is_empty());
}

#[gpui::test]
fn a_launch_offline_shows_the_cached_bar_and_marker_with_the_offline_indicator(
    cx: &mut TestAppContext,
) {
    let mut summary = chat("g", ChatKind::Group, "Команда", Some(2));
    summary.pinned_message = Some(pin_preview(1, Some("ALICE"), "сообщение 1"));
    let (h, cx) = harness_with(
        cx,
        vec![
            ClientEvent::ChatsReplaced(vec![summary]),
            ClientEvent::Connection(ConnectionState::Offline),
        ],
        |_, _| {},
    );
    assert!(shown(cx, "connection-indicator"));
    assert!(!shown(cx, "pinned-message"), "no chat is open yet");

    click(cx, row!("g"));
    assert!(
        shown(cx, "pinned-message") && shown(cx, "pinned-message-text"),
        "the bar comes from the cached summary, before any history"
    );
    assert_eq!(pin_line(&h, cx, "g"), Some("ALICE: сообщение 1".into()));
    h.feed(
        cx,
        [history(
            "g",
            vec![
                important_message("g", 1, false, MessageBody::Text("сообщение 1".into())),
                text("g", 2),
            ],
            true,
        )],
    );
    assert!(shown(cx, msg!(1, "important")), "the cached flag is shown");
    assert_eq!(
        pin_line(&h, cx, "g"),
        Some("ALICE: сообщение 1".into()),
        "the cached text is kept"
    );
    assert!(!shown(cx, msg!(2, "important")));
    assert!(shown(cx, "connection-indicator"), "still offline");
    assert_eq!(h.commands(), [Command::OpenChat(chat_g())]);
}

#[gpui::test]
fn the_marker_shows_on_incoming_and_own_messages_of_every_chat_kind_and_not_on_deleted(
    cx: &mut TestAppContext,
) {
    let (h, cx) = harness(cx);
    open_group(&h, cx);
    h.feed(
        cx,
        [history(
            "g",
            vec![
                important_message("g", 1, false, MessageBody::Text("чужое важное".into())),
                important_message("g", 2, true, MessageBody::Text("моё важное".into())),
                important_message("g", 3, false, MessageBody::Deleted),
                text("g", 4),
            ],
            true,
        )],
    );
    assert!(shown(cx, msg!(1, "important")), "incoming");
    assert!(shown(cx, msg!(2, "important")), "own");
    assert!(shown(cx, msg!(3)), "the deleted message is on screen");
    assert!(!shown(cx, msg!(3, "important")), "but has no marker");
    assert!(shown(cx, msg!(4)));
    assert!(!shown(cx, msg!(4, "important")), "an ordinary message");

    click(cx, row!("p"));
    h.feed(
        cx,
        [history(
            "p",
            vec![
                important_message("p", 11, false, MessageBody::Text("личное".into())),
                important_message("p", 12, true, MessageBody::Text("моё личное".into())),
            ],
            true,
        )],
    );
    assert!(shown(cx, msg!(11, "important")), "private chat, incoming");
    assert!(shown(cx, msg!(12, "important")), "private chat, own");

    click(cx, row!("ch"));
    h.feed(
        cx,
        [history(
            "ch",
            vec![important_message(
                "ch",
                21,
                false,
                MessageBody::Text("новость".into()),
            )],
            true,
        )],
    );
    assert!(shown(cx, msg!(21, "important")), "channel");
}

#[gpui::test]
fn a_live_importance_change_updates_the_marker_in_place_without_scrolling(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    // Two short own messages next to each other: their bubbles are as wide as their footers, so a marker
    // in the footer shows as a wider bubble (the debug map keeps the bounds of vanished elements).
    open_with(
        &h,
        cx,
        (41..=100)
            .map(|i| match i {
                89 | 90 => own("g", i, "а"),
                _ => text("g", i),
            })
            .collect(),
    );
    scroll(cx, 200.);
    assert!(shown(cx, msg!(89)) && shown(cx, msg!(90)));
    let ordinary = pin_width(cx, msg!(89));
    assert_eq!(pin_width(cx, msg!(90)), ordinary);
    let offset = pin_offset(&h, cx);
    assert!(offset.0 + 1 < h.list(cx).item_count(), "scrolled up");
    let anchor = pin_anchor(&h, cx);
    let row_top = y(cx, row!("g"));
    let before = summary_in_store(&h, cx, "g");
    let flag = |h: &Harness, cx: &mut VisualTestContext| {
        h.store.read_with(cx, |s, _| {
            s.timeline(&chat_g())
                .unwrap()
                .messages
                .iter()
                .find(|m| m.timestamp == ts(90))
                .unwrap()
                .important
        })
    };

    // Marked as important from another client.
    h.feed(
        cx,
        [ClientEvent::MessageUpserted(important_message(
            "g",
            90,
            true,
            MessageBody::Text("а".into()),
        ))],
    );
    assert!(flag(&h, cx));
    assert!(shown(cx, msg!(90, "important")));
    assert!(
        pin_width(cx, msg!(90)) > ordinary,
        "the marker is in the footer"
    );
    assert!(!shown(cx, msg!(89, "important")));
    assert_eq!(pin_offset(&h, cx), offset, "the view did not scroll");
    assert_eq!(pin_anchor(&h, cx), anchor);

    // The flag removed again.
    h.feed(cx, [ClientEvent::MessageUpserted(own("g", 90, "а"))]);
    assert!(!flag(&h, cx));
    assert_eq!(pin_width(cx, msg!(90)), ordinary, "the marker is gone");
    assert_eq!(pin_offset(&h, cx), offset);
    assert_eq!(pin_anchor(&h, cx), anchor);

    assert_eq!(y(cx, row!("g")), row_top);
    assert_eq!(
        summary_in_store(&h, cx, "g"),
        before,
        "the row is as it was"
    );
    assert!(h.commands().is_empty());
}

#[gpui::test]
fn pins_and_importance_are_display_only(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(
        &h,
        cx,
        vec![
            text("g", 1),
            important_message("g", 2, true, MessageBody::Text("важное".into())),
            own("g", 3, "обычное"),
            text("g", 4),
        ],
    );
    h.feed(
        cx,
        [pin_changed(
            "g",
            Some(pin_preview(1, Some("ALICE"), "сообщение 1")),
        )],
    );
    h.commands();

    // The menu of a pinned or important message is the menu of any message of its kind: same entries.
    right_click(cx, msg!(1));
    let pinned_incoming = menu_height(cx);
    cx.simulate_keystrokes("escape");
    right_click(cx, msg!(4));
    assert_eq!(menu_height(cx), pinned_incoming, "pinned, incoming");
    assert!(shown(cx, "menu-reply") && shown(cx, "menu-copy"));
    assert!(!shown(cx, "menu-edit") && !shown(cx, "menu-delete"));
    cx.simulate_keystrokes("escape");
    right_click(cx, msg!(2));
    let important_own = menu_height(cx);
    cx.simulate_keystrokes("escape");
    right_click(cx, msg!(3));
    assert_eq!(menu_height(cx), important_own, "important, own");
    for item in ["menu-reply", "menu-copy", "menu-edit", "menu-delete"] {
        assert!(shown(cx, item), "{item}");
    }
    for item in [
        "menu-pin",
        "menu-unpin",
        "menu-pinned",
        "menu-important",
        "menu-unimportant",
    ] {
        assert!(!shown(cx, item), "{item}");
    }
    cx.simulate_keystrokes("escape");
    assert!(!menu_is_open(&h, cx));

    // The bar is only a link to the message: no control, no menu, no request.
    click(cx, "pinned-message");
    right_click(cx, "pinned-message");
    assert!(!menu_is_open(&h, cx), "the bar has no menu");
    for control in [
        "pinned-message-unpin",
        "pinned-message-close",
        "pinned-message-menu",
    ] {
        assert!(!shown(cx, control), "{control}");
    }
    cx.run_until_parked();
    assert!(h.commands().is_empty(), "nothing is sent for a pin");
}

#[gpui::test]
fn a_cache_from_before_pins_and_importance_loads_without_bar_marker_or_error(
    cx: &mut TestAppContext,
) {
    // The JSON of rows cached before the fields existed: the keys are not there at all.
    let legacy_chat: ChatSummary = {
        let mut json =
            serde_json::to_value(chat("g", ChatKind::Group, "Команда", Some(1))).unwrap();
        let fields = json.as_object_mut().unwrap();
        fields.remove("pinned_message");
        fields.remove("pin_action_ts");
        serde_json::from_value(json).unwrap()
    };
    let legacy_message: Message = {
        let mut json = serde_json::to_value(text("g", 1)).unwrap();
        json.as_object_mut().unwrap().remove("important");
        serde_json::from_value(json).unwrap()
    };
    assert_eq!(legacy_chat.pinned_message, None);
    assert_eq!(legacy_chat.pin_action_ts, None);
    assert!(!legacy_message.important);

    let (h, cx) = pin_started(cx, legacy_chat, vec![]);
    h.feed(cx, [history("g", vec![legacy_message], true)]);
    assert!(shown(cx, msg!(1)), "the history is shown");
    assert!(!shown(cx, "pinned-message"));
    assert!(!shown(cx, msg!(1, "important")));
    assert_eq!(toast(&h, cx), None);
    assert!(h.commands().is_empty());
}

#[gpui::test]
fn the_bar_line_names_the_author_outside_private_chats_and_is_one_line(_cx: &mut TestAppContext) {
    use crate::desktop::pinned_message_text as line;
    let by = |author: Option<&str>, text: &str| MessagePreview {
        author: author.map(str::to_string),
        text: text.into(),
        timestamp: ts(1),
    };
    let said = by(Some("ALICE"), "привет");
    assert_eq!(
        line(ChatKind::Group, Some(&said)),
        Some("ALICE: привет".into())
    );
    assert_eq!(
        line(ChatKind::Channel, Some(&said)),
        Some("ALICE: привет".into())
    );
    assert_eq!(
        line(ChatKind::Private, Some(&said)),
        Some("привет".into()),
        "no author in a private chat"
    );
    assert_eq!(
        line(ChatKind::Group, Some(&by(None, "привет"))),
        Some("привет".into()),
        "an unknown author is not named"
    );
    assert_eq!(
        line(
            ChatKind::Group,
            Some(&by(Some("ALICE"), "раз\n\n  два   три\n"))
        ),
        Some("ALICE: раз два три".into())
    );

    // The placeholders of a message without text are the ones of the chat row.
    let photo = MessageBody::Image {
        media: media("m1", MediaKind::Thumbnail),
        width: 800,
        height: 600,
        caption: None,
        name: None,
    };
    let placeholder = |body: &MessageBody| by(Some("ALICE"), &body.preview_text());
    assert_eq!(
        line(ChatKind::Group, Some(&placeholder(&photo))),
        Some("ALICE: Фото".into())
    );
    assert_eq!(
        line(ChatKind::Private, Some(&placeholder(&MessageBody::Deleted))),
        Some("Сообщение удалено".into())
    );

    // No text yet: nothing under the label.
    assert_eq!(line(ChatKind::Group, None), None);
    assert_eq!(line(ChatKind::Private, None), None);
}

// ---- voice playback (PB 5.6) ----
//
// The harness registers the scripted `AudioFactory` of `player::fake`, so a click on the circle drives the
// real `Player` and the real store with a fake output; `fake.set_position` plus the executor's clock stand for
// the sound advancing. Debug bounds say where an element is, not which glyph, time or text it shows, so the
// bubble also records what it puts into its elements at render (`timeline::VOICE_SHOWN`, like the pinned
// bar's `timeline::painted::CLAMPED`); `rendered` clears that record before an action and reads it after, so the face asserted
// is the one the row painted after the change.

use crate::player::fake::Call;
use crate::player::{OpenError, PlayFailure, VoiceKey, VoicePhase, VoiceView, failure_label};
use crate::timeline::probe::{VOICE_SHOWN, VoiceShown};

const FOURTEEN: Duration = Duration::from_secs(14);

/// What a voice bubble was rendered with (`timeline::VoiceShown`): the glyph and the time text put into the
/// elements, bars built and bars in the accent colour (`accent`, the lit part), a click handler on the circle.
fn face(glyph: &str, label: &str, accent: usize, enabled: bool) -> VoiceShown {
    VoiceShown {
        glyph: glyph.into(),
        label: label.into(),
        bars: 28,
        accent,
        enabled,
    }
}

/// What bubble `i` was last rendered with.
fn rendered_now(i: i64) -> VoiceShown {
    VOICE_SHOWN
        .with(|shown| shown.borrow().get(&ts(i)).cloned())
        .unwrap_or_else(|| panic!("bubble {i} was never rendered"))
}

/// Runs `act`, then returns what bubble `i` was rendered with. The record is cleared first, so it is
/// there again only if the row really rendered after `act` and a stale one cannot pass.
fn rendered(
    cx: &mut VisualTestContext,
    i: i64,
    act: impl FnOnce(&mut VisualTestContext),
) -> VoiceShown {
    VOICE_SHOWN.with(|shown| shown.borrow_mut().remove(&ts(i)));
    act(cx);
    VOICE_SHOWN
        .with(|shown| shown.borrow().get(&ts(i)).cloned())
        .unwrap_or_else(|| panic!("bubble {i} was not rendered again"))
}

/// A voice message of 14 s in chat "g".
fn voice_message(i: i64, file: &str, name: Option<&str>) -> Message {
    message(
        "g",
        i,
        "bob",
        false,
        MessageBody::Voice {
            media: original(file),
            duration_ms: Some(14_000),
            size: 4_000,
            name: name.map(str::to_owned),
            waveform: Some((0..40).map(|i| (i % 16) as u8).collect()),
        },
    )
}

fn playback_of(file: &str) -> MediaRef {
    original(file).playback()
}

fn voice_view(h: &Harness, cx: &mut VisualTestContext, i: i64) -> VoiceView {
    let key = VoiceKey {
        chat: chat_g(),
        timestamp: ts(i),
    };
    h.desktop
        .read_with(cx, |d, cx| d.player.read(cx).voice(&key))
}

/// A message whose file was opened and that is not playing now: idle at 0, with the length the
/// output measured (the fake's default, 14 s) kept for the bubble.
fn idle_after_open() -> VoiceView {
    VoiceView {
        total: Some(Duration::from_secs(14)),
        ..VoiceView::default()
    }
}

fn voice_phase(h: &Harness, cx: &mut VisualTestContext, i: i64) -> VoicePhase {
    voice_view(h, cx, i).phase
}

/// Online, chat "g" open with `messages`, and an audio output that opens files as 14 s long.
fn voice_chat(
    cx: &mut TestAppContext,
    messages: Vec<Message>,
) -> (Harness, &mut VisualTestContext) {
    let (h, cx) = harness(cx);
    h.fake.open_returns(Ok(FOURTEEN));
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Online)]);
    open_with(&h, cx, messages);
    (h, cx)
}

/// Lets `millis` of the test clock pass and runs what became due.
fn voice_wait(cx: &mut VisualTestContext, millis: u64) {
    cx.executor().advance_clock(Duration::from_millis(millis));
    cx.run_until_parked();
}

/// The playback copy of `file` arrives; returns its path.
fn playback_arrives(
    h: &Harness,
    cx: &mut VisualTestContext,
    dir: &tempfile::TempDir,
    file: &str,
) -> PathBuf {
    let path = saved_file(dir, &format!("{file}.ogg"));
    saved(h, cx, &playback_of(file), &path);
    path
}

macro_rules! voice_parts {
    ($ts:literal) => {
        [
            msg!($ts),
            msg!($ts, "voice"),
            msg!($ts, "voice-toggle"),
            msg!($ts, "voice-bars"),
            msg!($ts, "voice-time"),
        ]
    };
}

/// Where and how big the bubble, its circle, bars and time slot are.
fn voice_layout(
    cx: &mut VisualTestContext,
    parts: [&'static str; 5],
) -> Vec<((f32, f32), (f32, f32))> {
    parts
        .into_iter()
        .map(|part| (origin(cx, part), dims(cx, part)))
        .collect()
}

#[gpui::test]
fn a_voice_body_renders_the_player_and_asks_for_nothing(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Online)]);
    open_group(&h, cx);
    let mut messages: Vec<Message> = (1..=40).map(|i| text("g", i)).collect();
    messages.push(voice_message(41, "vf", Some("v.ogg")));
    messages.extend((42..=44).map(|i| text("g", i)));
    h.feed(cx, [history("g", messages, true)]);
    for part in voice_parts!(41) {
        assert!(shown(cx, part), "{part}");
    }
    assert!(
        !shown(cx, msg!(41, "unsupported")),
        "not the placeholder any more"
    );
    assert!(shown(cx, msg!(41, "download")), "the original's action row");
    assert_eq!(voice_view(&h, cx, 41), VoiceView::default());
    assert_eq!(
        rendered_now(41),
        face("▶", "0:14", 0, true),
        "idle: play glyph, the duration, no bar lit, a clickable circle"
    );

    // Scrolled through and a new voice message arriving: still no request, no file, no sound.
    scroll(cx, 600.);
    scroll(cx, -600.);
    h.feed(
        cx,
        [ClientEvent::MessageUpserted(voice_message(45, "vg", None))],
    );
    assert!(
        shown(cx, msg!(45, "voice")),
        "the new message has its player"
    );
    assert_eq!(h.commands(), [], "nothing is requested");
    for file in ["vf", "vg"] {
        assert_eq!(download_state(&h, cx, &playback_of(file)), None);
        assert_eq!(download_state(&h, cx, &original(file)), None);
    }
    assert_eq!(h.fake.take_calls(), []);
    assert_eq!(h.fake.created(), 0, "no output is even made");
}

#[gpui::test]
fn the_first_click_fetches_the_playback_copy_and_the_sound_follows_the_clock(
    cx: &mut TestAppContext,
) {
    let (h, cx) = voice_chat(cx, vec![voice_message(5, "vf", Some("v.ogg"))]);
    let dir = tempfile::tempdir().unwrap();

    let seen = rendered(cx, 5, |cx| click(cx, msg!(5, "voice-toggle")));
    assert_eq!(
        seen,
        face("…", "0:14", 0, true),
        "loading: the loading glyph, the duration, no bar lit"
    );
    assert_eq!(
        h.commands(),
        [Command::Download {
            media: playback_of("vf"),
            name: Some("v.ogg".into())
        }],
        "the playback copy is asked for, not the original"
    );
    assert_eq!(voice_phase(&h, cx, 5), VoicePhase::Loading);
    assert_eq!(
        download_state(&h, cx, &playback_of("vf")),
        Some(DownloadState::Running {
            received: 0,
            total: None
        })
    );
    assert_eq!(download_state(&h, cx, &original("vf")), None);
    assert!(
        !shown(cx, msg!(5, "cancel")),
        "the action row belongs to the original's download"
    );
    assert_eq!(h.fake.take_calls(), [], "no sound before the copy is here");

    h.feed(
        cx,
        [ClientEvent::DownloadProgress {
            media: playback_of("vf"),
            received: 2_000,
            total: Some(4_000),
        }],
    );
    assert_eq!(voice_phase(&h, cx, 5), VoicePhase::Loading);

    let mut path = None;
    let seen = rendered(cx, 5, |cx| {
        path = Some(playback_arrives(&h, cx, &dir, "vf"))
    });
    let path = path.unwrap();
    assert_eq!(seen, face("⏸", "0:00", 0, true), "playing: the pause glyph");
    assert_eq!(
        voice_view(&h, cx, 5),
        VoiceView {
            phase: VoicePhase::Playing,
            position: Duration::ZERO,
            total: Some(FOURTEEN),
        }
    );
    assert_eq!(h.fake.take_calls(), [Call::Open(path), Call::Play]);

    // The glyph, the elapsed time and the lit bars as rendered, advancing with the clock.
    for (secs, label, lit) in [(2, "0:02", 4), (5, "0:05", 10), (9, "0:09", 18)] {
        let seen = rendered(cx, 5, |cx| {
            h.fake.set_position(Duration::from_secs(secs));
            voice_wait(cx, 200);
        });
        assert_eq!(seen, face("⏸", label, lit, true), "{secs} s");
    }
    assert_eq!(h.commands(), [], "playing sends nothing");
}

#[gpui::test]
fn the_circle_pauses_and_resumes_in_place(cx: &mut TestAppContext) {
    let (h, cx) = voice_chat(cx, vec![voice_message(5, "vf", Some("v.ogg"))]);
    let dir = tempfile::tempdir().unwrap();
    playback_arrives(&h, cx, &dir, "vf");
    click(cx, msg!(5, "voice-toggle"));
    assert_eq!(voice_phase(&h, cx, 5), VoicePhase::Playing);
    h.fake.take_calls();
    h.fake.set_position(Duration::from_secs(5));
    voice_wait(cx, 200);

    let seen = rendered(cx, 5, |cx| click(cx, msg!(5, "voice-toggle")));
    assert_eq!(
        seen,
        face("▶", "0:05", 10, true),
        "paused: play glyph, the elapsed time, the lit part kept"
    );
    let paused = voice_view(&h, cx, 5);
    assert_eq!(paused.phase, VoicePhase::Paused);
    assert_eq!(paused.position, Duration::from_secs(5));
    assert_eq!(h.fake.take_calls(), [Call::Pause]);
    h.fake.set_position(Duration::from_secs(9));
    voice_wait(cx, 1_000);
    assert_eq!(voice_view(&h, cx, 5), paused, "paused stays at 0:05");

    let seen = rendered(cx, 5, |cx| click(cx, msg!(5, "voice-toggle")));
    assert_eq!(seen, face("⏸", "0:05", 10, true), "resumed where it was");
    assert_eq!(voice_phase(&h, cx, 5), VoicePhase::Playing);
    assert_eq!(h.fake.take_calls(), [Call::Play], "resumed, not reopened");
    h.fake.set_position(Duration::from_secs(6));
    let seen = rendered(cx, 5, |cx| voice_wait(cx, 200));
    assert_eq!(seen, face("⏸", "0:06", 12, true));
    assert_eq!(voice_view(&h, cx, 5).position, Duration::from_secs(6));
    assert_eq!(h.commands(), []);
}

#[gpui::test]
fn a_second_voice_message_stops_the_first(cx: &mut TestAppContext) {
    let (h, cx) = voice_chat(
        cx,
        vec![
            voice_message(5, "vf", Some("v.ogg")),
            voice_message(6, "vg", Some("v.ogg")),
            voice_message(7, "vh", Some("v.ogg")),
            voice_message(8, "vi", Some("v.ogg")),
        ],
    );
    let dir = tempfile::tempdir().unwrap();
    playback_arrives(&h, cx, &dir, "vf");
    let second = playback_arrives(&h, cx, &dir, "vg");
    click(cx, msg!(5, "voice-toggle"));
    h.fake.set_position(Duration::from_secs(5));
    voice_wait(cx, 200);
    assert_eq!(voice_view(&h, cx, 5).position, Duration::from_secs(5));
    h.fake.take_calls();

    click(cx, msg!(6, "voice-toggle"));
    assert_eq!(
        voice_view(&h, cx, 5),
        idle_after_open(),
        "the first is back at its start"
    );
    assert_eq!(voice_phase(&h, cx, 6), VoicePhase::Playing);
    assert_eq!(
        h.fake.take_calls(),
        [Call::Stop, Call::Open(second), Call::Play]
    );
    assert_eq!(h.fake.created(), 1, "one output, reused");

    // Starting another while one still loads cancels the fetch of the first.
    click(cx, msg!(7, "voice-toggle"));
    h.commands();
    click(cx, msg!(8, "voice-toggle"));
    assert_eq!(voice_view(&h, cx, 7), VoiceView::default());
    assert_eq!(voice_phase(&h, cx, 8), VoicePhase::Loading);
    assert_eq!(
        h.commands(),
        [
            Command::CancelDownload(playback_of("vh")),
            Command::Download {
                media: playback_of("vi"),
                name: Some("v.ogg".into())
            }
        ]
    );
}

#[gpui::test]
fn the_end_resets_the_bubble_and_play_starts_again_from_the_start(cx: &mut TestAppContext) {
    let (h, cx) = voice_chat(cx, vec![voice_message(5, "vf", Some("v.ogg"))]);
    let dir = tempfile::tempdir().unwrap();
    let path = playback_arrives(&h, cx, &dir, "vf");
    click(cx, msg!(5, "voice-toggle"));
    h.fake.set_position(Duration::from_secs(13));
    let seen = rendered(cx, 5, |cx| voice_wait(cx, 200));
    assert_eq!(seen, face("⏸", "0:13", 26, true));
    assert_eq!(voice_view(&h, cx, 5).position, Duration::from_secs(13));
    h.fake.take_calls();

    h.fake.finish();
    let seen = rendered(cx, 5, |cx| voice_wait(cx, 200));
    assert_eq!(
        seen,
        face("▶", "0:14", 0, true),
        "ended: the duration again, play glyph, no bar lit"
    );
    assert_eq!(
        voice_view(&h, cx, 5),
        idle_after_open(),
        "idle again: the bubble shows the duration"
    );
    assert_eq!(h.fake.take_calls(), [Call::Stop], "no sound continues");
    let reads = h.fake.position_reads();
    voice_wait(cx, 2_000);
    assert_eq!(h.fake.position_reads(), reads, "the timer ended with it");

    let seen = rendered(cx, 5, |cx| click(cx, msg!(5, "voice-toggle")));
    assert_eq!(seen, face("⏸", "0:00", 0, true), "from the start again");
    let view = voice_view(&h, cx, 5);
    assert_eq!(
        (view.phase, view.position),
        (VoicePhase::Playing, Duration::ZERO)
    );
    assert_eq!(h.fake.take_calls(), [Call::Open(path), Call::Play]);
    assert_eq!(h.commands(), [], "the copy is reused");
}

#[gpui::test]
fn switching_chat_stops_the_sound_and_coming_back_does_not_resume_it(cx: &mut TestAppContext) {
    let (h, cx) = voice_chat(cx, vec![voice_message(5, "vf", Some("v.ogg"))]);
    let dir = tempfile::tempdir().unwrap();
    playback_arrives(&h, cx, &dir, "vf");
    click(cx, msg!(5, "voice-toggle"));
    assert_eq!(voice_phase(&h, cx, 5), VoicePhase::Playing);
    h.fake.take_calls();

    click(cx, row!("p"));
    assert_eq!(voice_view(&h, cx, 5), idle_after_open());
    assert_eq!(h.fake.take_calls(), [Call::Stop]);
    let reads = h.fake.position_reads();
    voice_wait(cx, 1_000);
    assert_eq!(h.fake.position_reads(), reads, "no timer is left");

    click(cx, row!("g"));
    assert_eq!(voice_view(&h, cx, 5), idle_after_open());
    assert_eq!(h.fake.take_calls(), [], "nothing resumes by itself");
}

#[gpui::test]
fn a_playing_message_that_is_deleted_stops_and_shows_the_placeholder(cx: &mut TestAppContext) {
    let (h, cx) = voice_chat(
        cx,
        vec![
            voice_message(5, "vf", Some("v.ogg")),
            voice_message(6, "vg", Some("v.ogg")),
        ],
    );
    let dir = tempfile::tempdir().unwrap();
    playback_arrives(&h, cx, &dir, "vf");
    click(cx, msg!(5, "voice-toggle"));
    assert_eq!(voice_phase(&h, cx, 5), VoicePhase::Playing);
    h.fake.take_calls();

    h.feed(
        cx,
        [ClientEvent::MessageDeleted {
            chat: chat_g(),
            timestamp: ts(5),
        }],
    );
    assert_eq!(voice_view(&h, cx, 5), idle_after_open());
    assert_eq!(h.fake.take_calls(), [Call::Stop]);
    assert!(shown(cx, msg!(5, "deleted")));

    // One that is still loading: its fetch is cancelled.
    click(cx, msg!(6, "voice-toggle"));
    assert_eq!(voice_phase(&h, cx, 6), VoicePhase::Loading);
    h.commands();
    h.feed(
        cx,
        [ClientEvent::MessageDeleted {
            chat: chat_g(),
            timestamp: ts(6),
        }],
    );
    assert_eq!(voice_view(&h, cx, 6), VoiceView::default());
    assert_eq!(h.commands(), [Command::CancelDownload(playback_of("vg"))]);
    assert!(shown(cx, msg!(6, "deleted")));
}

#[gpui::test]
fn a_deleted_body_never_gets_a_player(cx: &mut TestAppContext) {
    // The deletion is applied before the first frame: bounds of an earlier frame would never go away.
    let mut deleted = voice_message(5, "vf", Some("v.ogg"));
    deleted.body = MessageBody::Deleted;
    let events = vec![
        ClientEvent::Connection(ConnectionState::Online),
        ClientEvent::ChatsReplaced(vec![chat("g", ChatKind::Group, "Команда", Some(1))]),
        history(
            "g",
            vec![
                deleted,
                voice_message(6, "vg", Some("v.ogg")),
                voice_message(7, "vh", None),
            ],
            true,
        ),
        ClientEvent::MessageDeleted {
            chat: chat_g(),
            timestamp: ts(7),
        },
    ];
    let (h, cx) = harness_with(cx, events, |_, _| {});
    click(cx, row!("g"));
    h.commands();
    assert!(shown(cx, msg!(5, "deleted")));
    assert!(shown(cx, msg!(7, "deleted")));
    for part in [
        msg!(5, "voice"),
        msg!(5, "voice-toggle"),
        msg!(5, "download"),
        msg!(7, "voice"),
        msg!(7, "voice-toggle"),
        msg!(7, "download"),
    ] {
        assert!(!shown(cx, part), "{part}: a deleted message has no player");
    }
    assert!(shown(cx, msg!(6, "voice-toggle")), "a live one has");
}

#[gpui::test]
fn the_session_ending_stops_the_sound(cx: &mut TestAppContext) {
    let (h, cx) = voice_chat(cx, vec![voice_message(5, "vf", Some("v.ogg"))]);
    let dir = tempfile::tempdir().unwrap();
    playback_arrives(&h, cx, &dir, "vf");
    click(cx, msg!(5, "voice-toggle"));
    assert_eq!(voice_phase(&h, cx, 5), VoicePhase::Playing);
    h.fake.take_calls();

    h.feed(cx, [ClientEvent::SessionExpired]);
    assert_eq!(voice_view(&h, cx, 5), VoiceView::default());
    assert_eq!(h.fake.take_calls(), [Call::Stop]);
}

#[gpui::test]
fn signing_out_while_the_audio_loads_clears_the_bubble(cx: &mut TestAppContext) {
    let (h, cx) = voice_chat(cx, vec![voice_message(5, "vf", Some("v.ogg"))]);
    click(cx, msg!(5, "voice-toggle"));
    assert_eq!(voice_phase(&h, cx, 5), VoicePhase::Loading);

    h.feed(cx, [ClientEvent::SignedOut]);
    assert_eq!(voice_view(&h, cx, 5), VoiceView::default());
    assert_eq!(h.fake.take_calls(), []);
}

#[gpui::test]
fn offline_without_a_copy_the_circle_does_nothing_and_asks_for_nothing(cx: &mut TestAppContext) {
    let (h, cx) = harness_with(
        cx,
        vec![ClientEvent::Connection(ConnectionState::Offline)],
        |_, _| {},
    );
    open_with(&h, cx, vec![voice_message(5, "vf", Some("v.ogg"))]);
    assert!(shown(cx, msg!(5, "voice-toggle")));
    assert_eq!(
        rendered_now(5),
        face("▶", "Нет сети", 0, false),
        "before any click: the offline text in place of the duration and no click handler"
    );

    // Unavailable before the click: the click starts nothing and does not even turn into a failure.
    click(cx, msg!(5, "voice-toggle"));
    assert_eq!(h.commands(), []);
    assert_eq!(voice_view(&h, cx, 5), VoiceView::default());
    assert_eq!(download_state(&h, cx, &playback_of("vf")), None);
    assert_eq!(h.fake.created(), 0);
    assert_eq!(h.fake.take_calls(), []);

    // Back online the same bubble plays: nothing was remembered as failed.
    let seen = rendered(cx, 5, |cx| {
        h.feed(cx, [ClientEvent::Connection(ConnectionState::Online)])
    });
    assert_eq!(
        seen,
        face("▶", "0:14", 0, true),
        "connectivity is back: the duration and an enabled circle"
    );
    h.commands();
    click(cx, msg!(5, "voice-toggle"));
    assert_eq!(voice_phase(&h, cx, 5), VoicePhase::Loading);
    assert_eq!(
        h.commands(),
        [Command::Download {
            media: playback_of("vf"),
            name: Some("v.ogg".into())
        }]
    );
}

#[gpui::test]
fn offline_with_a_copy_the_voice_message_plays(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = saved_file(&dir, "vf.ogg");
    let events = vec![
        ClientEvent::Connection(ConnectionState::Online),
        ClientEvent::Downloaded {
            media: playback_of("vf"),
            path: path.clone(),
        },
        ClientEvent::Connection(ConnectionState::Offline),
    ];
    let (h, cx) = harness_with(cx, events, |_, _| {});
    h.fake.open_returns(Ok(FOURTEEN));
    open_with(&h, cx, vec![voice_message(5, "vf", Some("v.ogg"))]);

    click(cx, msg!(5, "voice-toggle"));
    assert_eq!(voice_phase(&h, cx, 5), VoicePhase::Playing);
    assert_eq!(h.fake.take_calls(), [Call::Open(path), Call::Play]);
    assert_eq!(h.commands(), [], "the copy is local: nothing is fetched");
}

#[gpui::test]
fn a_load_started_online_can_still_be_cancelled_after_the_connection_drops(
    cx: &mut TestAppContext,
) {
    let (h, cx) = voice_chat(cx, vec![voice_message(5, "vf", Some("v.ogg"))]);
    click(cx, msg!(5, "voice-toggle"));
    assert_eq!(voice_phase(&h, cx, 5), VoicePhase::Loading);
    h.commands();

    let seen = rendered(cx, 5, |cx| {
        h.feed(cx, [ClientEvent::Connection(ConnectionState::Offline)])
    });
    assert_eq!(
        seen,
        face("…", "0:14", 0, true),
        "offline while loading the circle is still enabled"
    );
    h.commands();
    click(cx, msg!(5, "voice-toggle"));
    assert_eq!(
        h.commands(),
        [Command::CancelDownload(playback_of("vf"))],
        "the circle still cancels offline"
    );
    assert_eq!(voice_view(&h, cx, 5), VoiceView::default());
}

#[gpui::test]
fn playback_goes_on_and_pauses_when_the_connection_is_lost(cx: &mut TestAppContext) {
    let (h, cx) = voice_chat(cx, vec![voice_message(5, "vf", Some("v.ogg"))]);
    let dir = tempfile::tempdir().unwrap();
    playback_arrives(&h, cx, &dir, "vf");
    click(cx, msg!(5, "voice-toggle"));
    h.fake.take_calls();

    h.feed(cx, [ClientEvent::Connection(ConnectionState::Offline)]);
    assert_eq!(voice_phase(&h, cx, 5), VoicePhase::Playing);
    h.fake.set_position(Duration::from_secs(3));
    voice_wait(cx, 200);
    assert_eq!(voice_view(&h, cx, 5).position, Duration::from_secs(3));

    click(cx, msg!(5, "voice-toggle"));
    assert_eq!(voice_phase(&h, cx, 5), VoicePhase::Paused);
    click(cx, msg!(5, "voice-toggle"));
    assert_eq!(voice_phase(&h, cx, 5), VoicePhase::Playing);
    assert_eq!(h.fake.take_calls(), [Call::Pause, Call::Play]);
    assert_eq!(h.commands(), []);
}

#[gpui::test]
fn every_download_failure_has_its_text_and_the_next_click_retries(cx: &mut TestAppContext) {
    let (h, cx) = voice_chat(cx, vec![voice_message(5, "vf", Some("v.ogg"))]);
    let cases = [
        (DownloadFailure::Offline, "Нет сети"),
        (DownloadFailure::Network, "Нет сети"),
        (DownloadFailure::NotFound, "Файл недоступен"),
        (DownloadFailure::Disk, "Файл недоступен"),
        (DownloadFailure::Destination, "Ошибка"),
        (DownloadFailure::Other, "Ошибка"),
    ];
    for (reason, label) in cases {
        click(cx, msg!(5, "voice-toggle"));
        assert_eq!(
            voice_phase(&h, cx, 5),
            VoicePhase::Loading,
            "{reason:?}: the click retries"
        );
        assert_eq!(
            h.commands(),
            [Command::Download {
                media: playback_of("vf"),
                name: Some("v.ogg".into())
            }],
            "{reason:?}"
        );
        let seen = rendered(cx, 5, |cx| {
            h.feed(
                cx,
                [ClientEvent::DownloadFailed {
                    media: playback_of("vf"),
                    reason,
                }],
            )
        });
        let failure = PlayFailure::Download(reason);
        assert_eq!(voice_phase(&h, cx, 5), VoicePhase::Failed(failure));
        assert_eq!(failure_label(failure), label, "{reason:?}");
        assert_eq!(
            seen,
            face("▶", label, 0, true),
            "{reason:?}: its text in place of the time"
        );
    }
    assert!(
        !shown(cx, msg!(5, "retry")),
        "the original's row has no failure of its own"
    );
    assert_eq!(h.fake.take_calls(), []);
}

#[gpui::test]
fn an_unplayable_file_says_so_keeps_download_and_the_next_click_retries(cx: &mut TestAppContext) {
    let (h, cx) = voice_chat(cx, vec![voice_message(5, "vf", Some("v.ogg"))]);
    let dir = tempfile::tempdir().unwrap();
    playback_arrives(&h, cx, &dir, "vf");
    let cases = [
        (
            OpenError::Unsupported,
            PlayFailure::Unsupported,
            "Формат не поддерживается",
        ),
        (
            OpenError::NoOutput,
            PlayFailure::NoOutput,
            "Нет вывода звука",
        ),
        (
            OpenError::Io,
            PlayFailure::Download(DownloadFailure::Disk),
            "Файл недоступен",
        ),
    ];
    for (error, failure, label) in cases {
        h.fake.open_returns(Err(error));
        let seen = rendered(cx, 5, |cx| click(cx, msg!(5, "voice-toggle")));
        assert_eq!(voice_phase(&h, cx, 5), VoicePhase::Failed(failure));
        assert_eq!(failure_label(failure), label);
        assert_eq!(
            seen,
            face("▶", label, 0, true),
            "{error:?}: its text in place of the time"
        );
    }
    assert_eq!(
        h.commands(),
        [],
        "a bad copy is not fetched again by itself"
    );

    // Download of the original is independent of the failure.
    click(cx, msg!(5, "download"));
    assert_eq!(
        h.commands(),
        [Command::Download {
            media: original("vf"),
            name: Some("v.ogg".into())
        }]
    );

    h.fake.open_returns(Ok(FOURTEEN));
    let seen = rendered(cx, 5, |cx| click(cx, msg!(5, "voice-toggle")));
    assert_eq!(seen, face("⏸", "0:00", 0, true), "the retry shows playing");
    assert_eq!(
        voice_phase(&h, cx, 5),
        VoicePhase::Playing,
        "the retry plays"
    );
    assert_eq!(h.commands(), [], "and fetches nothing: the copy is on disk");
}

#[gpui::test]
fn the_bubble_keeps_its_bounds_in_every_state(cx: &mut TestAppContext) {
    let (h, cx) = voice_chat(cx, vec![voice_message(5, "vf", Some("v.ogg"))]);
    let dir = tempfile::tempdir().unwrap();
    let idle = voice_layout(cx, voice_parts!(5));
    assert_eq!(idle[1].1.0, 300.0, "the content is 300 px wide");
    let check = |cx: &mut VisualTestContext, state: &str| {
        assert_eq!(voice_layout(cx, voice_parts!(5)), idle, "{state}");
    };

    click(cx, msg!(5, "voice-toggle"));
    assert_eq!(voice_phase(&h, cx, 5), VoicePhase::Loading);
    check(cx, "loading");
    h.feed(
        cx,
        [ClientEvent::DownloadProgress {
            media: playback_of("vf"),
            received: 1_000,
            total: Some(4_000),
        }],
    );
    check(cx, "loading with progress");

    playback_arrives(&h, cx, &dir, "vf");
    assert_eq!(voice_phase(&h, cx, 5), VoicePhase::Playing);
    check(cx, "playing");
    for secs in [1, 7, 13] {
        h.fake.set_position(Duration::from_secs(secs));
        voice_wait(cx, 200);
        check(cx, "playing, later");
    }

    click(cx, msg!(5, "voice-toggle"));
    assert_eq!(voice_phase(&h, cx, 5), VoicePhase::Paused);
    check(cx, "paused");
    click(cx, msg!(5, "voice-toggle"));
    h.fake.finish();
    voice_wait(cx, 200);
    assert_eq!(voice_phase(&h, cx, 5), VoicePhase::Idle);
    check(cx, "ended");

    h.fake.open_returns(Err(OpenError::Unsupported));
    click(cx, msg!(5, "voice-toggle"));
    assert_eq!(
        voice_phase(&h, cx, 5),
        VoicePhase::Failed(PlayFailure::Unsupported)
    );
    check(cx, "failed to open");

    // Every download failure, started afresh each time (a failure event only settles a loading
    // message): its text takes the place of the time and the bubble is still as big. The first event
    // forgets the saved copy, so the next click has to fetch.
    h.fake.open_returns(Ok(FOURTEEN));
    h.feed(
        cx,
        [ClientEvent::DownloadFailed {
            media: playback_of("vf"),
            reason: DownloadFailure::Other,
        }],
    );
    for reason in [
        DownloadFailure::Offline,
        DownloadFailure::Network,
        DownloadFailure::NotFound,
        DownloadFailure::Disk,
        DownloadFailure::Destination,
        DownloadFailure::Other,
    ] {
        click(cx, msg!(5, "voice-toggle"));
        assert_eq!(voice_phase(&h, cx, 5), VoicePhase::Loading, "{reason:?}");
        check(cx, "loading again");
        h.feed(
            cx,
            [ClientEvent::DownloadFailed {
                media: playback_of("vf"),
                reason,
            }],
        );
        assert_eq!(
            voice_phase(&h, cx, 5),
            VoicePhase::Failed(PlayFailure::Download(reason))
        );
        check(cx, "download failed");
    }
}

#[gpui::test]
fn unavailable_and_available_bubbles_are_the_same_size(cx: &mut TestAppContext) {
    let (h, cx) = harness_with(
        cx,
        vec![ClientEvent::Connection(ConnectionState::Offline)],
        |_, _| {},
    );
    open_with(&h, cx, vec![voice_message(5, "vf", Some("v.ogg"))]);
    let unavailable = voice_layout(cx, voice_parts!(5));
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Online)]);
    assert_eq!(voice_layout(cx, voice_parts!(5)), unavailable);
}

/// Where the timeline's list is scrolled to, comparable (`ListOffset` is not).
fn list_top(h: &Harness, cx: &mut VisualTestContext) -> (usize, Pixels) {
    let top = h.list(cx).logical_scroll_top();
    (top.item_ix, top.offset_in_item)
}

#[gpui::test]
fn a_tick_does_not_scroll_the_timeline_or_move_the_bubble(cx: &mut TestAppContext) {
    let mut messages: Vec<Message> = (1..=40).map(|i| text("g", i)).collect();
    messages.push(voice_message(41, "vf", Some("v.ogg")));
    messages.extend((42..=44).map(|i| text("g", i)));
    let (h, cx) = voice_chat(cx, messages);
    let dir = tempfile::tempdir().unwrap();
    playback_arrives(&h, cx, &dir, "vf");
    scroll(cx, 60.);
    cx.run_until_parked();
    let top = list_top(&h, cx);
    let at = y(cx, msg!(41, "voice"));
    let layout = voice_layout(cx, voice_parts!(41));

    click(cx, msg!(41, "voice-toggle"));
    assert_eq!(voice_phase(&h, cx, 41), VoicePhase::Playing);
    for secs in 1..=5 {
        h.fake.set_position(Duration::from_secs(secs));
        voice_wait(cx, 200);
        assert_eq!(list_top(&h, cx), top, "tick {secs}");
        assert_eq!(y(cx, msg!(41, "voice")), at, "tick {secs}");
    }
    click(cx, msg!(41, "voice-toggle"));
    click(cx, msg!(41, "voice-toggle"));
    h.fake.finish();
    voice_wait(cx, 200);
    assert_eq!(voice_phase(&h, cx, 41), VoicePhase::Idle);
    assert_eq!(list_top(&h, cx), top);
    assert_eq!(voice_layout(cx, voice_parts!(41)), layout);
}

#[gpui::test]
fn the_action_row_downloads_the_original_and_never_offers_the_playback_copy(
    cx: &mut TestAppContext,
) {
    let (h, cx) = voice_chat(
        cx,
        vec![
            voice_message(5, "vf", Some("v.ogg")),
            voice_message(6, "vg", None),
        ],
    );
    let dir = tempfile::tempdir().unwrap();
    click(cx, msg!(5, "download"));
    assert_eq!(
        h.commands(),
        [Command::Download {
            media: original("vf"),
            name: Some("v.ogg".into())
        }],
        "Download sends the original's command"
    );
    assert_eq!(
        voice_phase(&h, cx, 5),
        VoicePhase::Idle,
        "and does not play"
    );
    click(cx, msg!(6, "download"));
    assert_eq!(
        h.commands(),
        [Command::Download {
            media: original("vg"),
            name: Some("Голосовое сообщение".into())
        }],
        "a voice message without a name is offered under the placeholder name"
    );

    let path = saved_file(&dir, "v.ogg");
    saved(&h, cx, &original("vf"), &path);
    assert!(shown(cx, msg!(5, "saved")));
    assert!(shown(cx, msg!(5, "reveal")), "Saved shows the reveal link");
    let log = record_store_events(&h, cx);
    click(cx, msg!(5, "reveal"));
    assert_eq!(take_events(&log), [StoreEvent::Reveal(path)]);
    assert_eq!(h.commands(), []);
}

#[gpui::test]
fn a_playback_copy_is_never_shown_as_a_saved_download(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = saved_file(&dir, "vf.ogg");
    let events = vec![
        ClientEvent::Connection(ConnectionState::Online),
        ClientEvent::Downloaded {
            media: playback_of("vf"),
            path,
        },
    ];
    let (h, cx) = harness_with(cx, events, |_, _| {});
    open_with(&h, cx, vec![voice_message(5, "vf", Some("v.ogg"))]);
    assert!(shown(cx, msg!(5, "voice")));
    assert!(
        shown(cx, msg!(5, "download")),
        "the original is not downloaded"
    );
    assert!(!shown(cx, msg!(5, "saved")));
    assert!(!shown(cx, msg!(5, "reveal")));

    // Playing the copy changes nothing about that.
    click(cx, msg!(5, "voice-toggle"));
    assert_eq!(voice_phase(&h, cx, 5), VoicePhase::Playing);
    assert!(!shown(cx, msg!(5, "saved")));
    assert!(!shown(cx, msg!(5, "reveal")));
    assert_eq!(h.commands(), []);
}

#[gpui::test]
fn a_message_cached_as_unsupported_voice_renders_the_placeholder(cx: &mut TestAppContext) {
    let cached = message(
        "g",
        5,
        "bob",
        false,
        MessageBody::Unsupported("Голосовое сообщение".into()),
    );
    let events = vec![
        ClientEvent::ChatsReplaced(vec![chat("g", ChatKind::Group, "Команда", Some(1))]),
        history("g", vec![cached], true),
    ];
    let (h, cx) = harness_with(cx, events, |_, _| {});
    click(cx, row!("g"));
    assert!(shown(cx, msg!(5, "unsupported")));
    for part in voice_parts!(5).into_iter().skip(1) {
        assert!(!shown(cx, part), "{part}: no player for the cached form");
    }
    assert_eq!(
        h.commands(),
        [Command::OpenChat(chat_g())],
        "opening the chat is all that is sent: a cached placeholder asks for nothing"
    );
}

#[gpui::test]
fn a_chat_row_whose_last_message_is_voice_shows_the_plain_label(cx: &mut TestAppContext) {
    let voice = voice_message(5, "vf", Some("v.ogg"));
    let mut summary = chat("g", ChatKind::Group, "Команда", None);
    summary.last_message = Some(MessagePreview {
        author: None,
        text: voice.body.preview_text(),
        timestamp: ts(5),
    });
    let (h, cx) = harness_with(
        cx,
        vec![ClientEvent::ChatsReplaced(vec![summary])],
        |_, _| {},
    );
    cx.run_until_parked();
    h.store.read_with(cx, |s, _| {
        let summary = s.chat(&chat_g()).unwrap();
        assert_eq!(
            chat_preview(s, summary),
            Preview::Message("Голосовое сообщение".into()),
            "no brackets"
        );
    });
}

// ---- video playback (PB 5.8) ----
//
// A click on a video card's circle drives the real `Player` and the real store; the system hand-off
// itself lives in `main.rs` (the test platform's `open_with_system` is `unimplemented!()`), so the tests
// observe the `PlayerEvent::OpenExternal` the player emits and the commands the store sends. As for voice,
// debug bounds cannot read a glyph or a line, so the card records what it puts into its elements at render
// (`timeline::probe::VIDEO_SHOWN`) and `video_rendered` clears that record before an action and reads it
// after, so a stale record cannot pass. The wire-to-body choice between video card and file card is the
// adapter's (its own tests, MP 3.2); here a `Video` body with no duration is what a `File` named `x.mp4`
// without a hint becomes, and `is_video_name` ties the names used below to the adapter's whitelist.

use crate::player::PlayerEvent;
use crate::timeline::probe::{VIDEO_SHOWN, VideoShown};
use crate::yandex_backend::is_video_name;

const MB: u64 = 1024 * 1024;

/// What a video card was rendered with: the glyph, the name and the size line put into the elements, and
/// whether the circle got its click handler.
fn vface(glyph: &str, name: &str, line: &str, enabled: bool) -> VideoShown {
    VideoShown {
        glyph: glyph.into(),
        name: name.into(),
        line: line.into(),
        enabled,
    }
}

/// What card `i` was last rendered with.
fn video_rendered_now(i: i64) -> VideoShown {
    VIDEO_SHOWN
        .with(|shown| shown.borrow().get(&ts(i)).cloned())
        .unwrap_or_else(|| panic!("video card {i} was never rendered"))
}

/// Runs `act`, then returns what card `i` was rendered with; the record is cleared first, so it is there
/// again only if the row really rendered after `act`.
fn video_rendered(
    cx: &mut VisualTestContext,
    i: i64,
    act: impl FnOnce(&mut VisualTestContext),
) -> VideoShown {
    VIDEO_SHOWN.with(|shown| shown.borrow_mut().remove(&ts(i)));
    act(cx);
    VIDEO_SHOWN
        .with(|shown| shown.borrow().get(&ts(i)).cloned())
        .unwrap_or_else(|| panic!("video card {i} was not rendered again"))
}

/// A video message of 12 MB in chat "g"; `duration_ms` is `None` for a video the server gave no hint for.
fn video_message(i: i64, file: &str, name: &str, duration_ms: Option<u64>) -> Message {
    message(
        "g",
        i,
        "bob",
        false,
        MessageBody::Video {
            media: original(file),
            name: name.into(),
            size: 12 * MB,
            width: if duration_ms.is_some() { 1280 } else { 0 },
            height: if duration_ms.is_some() { 720 } else { 0 },
            duration_ms,
        },
    )
}

/// Online, chat "g" open with `messages`.
fn video_chat(
    cx: &mut TestAppContext,
    messages: Vec<Message>,
) -> (Harness, &mut VisualTestContext) {
    let (h, cx) = harness(cx);
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Online)]);
    open_with(&h, cx, messages);
    (h, cx)
}

fn video_phase(h: &Harness, cx: &mut VisualTestContext, file: &str) -> VoicePhase {
    h.desktop
        .read_with(cx, |d, cx| d.player.read(cx).video(&original(file)))
}

/// Every event the player emits from now on, in order.
fn record_player_events(h: &Harness, cx: &mut VisualTestContext) -> Rc<RefCell<Vec<PlayerEvent>>> {
    let log = Rc::new(RefCell::new(Vec::new()));
    let sink = log.clone();
    let player = h.desktop.read_with(cx, |d, _| d.player.clone());
    cx.update(|_, app| {
        app.subscribe(&player, move |_, event: &PlayerEvent, _| {
            sink.borrow_mut().push(event.clone())
        })
        .detach()
    });
    cx.run_until_parked();
    log
}

fn take_player_events(log: &Rc<RefCell<Vec<PlayerEvent>>>) -> Vec<PlayerEvent> {
    std::mem::take(&mut *log.borrow_mut())
}

fn opens(path: &std::path::Path) -> PlayerEvent {
    PlayerEvent::OpenExternal(path.to_path_buf())
}

fn download_of(file: &str, name: &str) -> Command {
    Command::Download {
        media: playback_of(file),
        name: Some(name.into()),
    }
}

macro_rules! video_parts {
    ($ts:literal) => {
        [
            msg!($ts),
            msg!($ts, "video"),
            msg!($ts, "video-play"),
            msg!($ts, "video-status"),
        ]
    };
}

#[gpui::test]
fn a_video_body_renders_the_card_and_asks_for_nothing(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Online)]);
    open_group(&h, cx);
    let events = record_player_events(&h, cx);
    let mut messages: Vec<Message> = (1..=40).map(|i| text("g", i)).collect();
    messages.push(video_message(41, "vf", "clip.mp4", Some(42_000)));
    messages.push(video_message(42, "vg", "long.mov", None));
    messages.extend((43..=45).map(|i| text("g", i)));
    h.feed(cx, [history("g", messages, true)]);
    for part in video_parts!(41).into_iter().chain(video_parts!(42)) {
        assert!(shown(cx, part), "{part}");
    }
    for part in [
        msg!(41, "file"),
        msg!(41, "voice"),
        msg!(41, "unsupported"),
        msg!(42, "file"),
    ] {
        assert!(!shown(cx, part), "{part}: a video is its own card");
    }
    assert!(shown(cx, msg!(41, "download")), "the Download row");
    assert!(shown(cx, msg!(42, "download")));
    assert_eq!(
        video_rendered_now(41),
        vface("▶", "clip.mp4", "0:42 · 12 МБ", true),
        "play glyph, the name, the duration and the size, a clickable circle"
    );
    assert_eq!(
        video_rendered_now(42),
        vface("▶", "long.mov", "12 МБ", true),
        "no duration: the size alone"
    );

    // Scrolled through and a new video arriving: still nothing requested, nothing opened.
    scroll(cx, 600.);
    scroll(cx, -600.);
    h.feed(
        cx,
        [ClientEvent::MessageUpserted(video_message(
            46,
            "vh",
            "new.mp4",
            Some(5_000),
        ))],
    );
    assert!(shown(cx, msg!(46, "video")), "the new message has its card");
    assert_eq!(h.commands(), [], "nothing is requested");
    for file in ["vf", "vg", "vh"] {
        assert_eq!(download_state(&h, cx, &playback_of(file)), None);
        assert_eq!(download_state(&h, cx, &original(file)), None);
    }
    assert_eq!(take_player_events(&events), []);
    assert_eq!(h.fake.created(), 0, "no audio is touched");
}

#[gpui::test]
fn play_fetches_the_playback_copy_shows_progress_and_opens_the_saved_path(cx: &mut TestAppContext) {
    let (h, cx) = video_chat(cx, vec![video_message(5, "vf", "clip.mp4", Some(42_000))]);
    let events = record_player_events(&h, cx);
    let dir = tempfile::tempdir().unwrap();

    let seen = video_rendered(cx, 5, |cx| click(cx, msg!(5, "video-play")));
    assert_eq!(
        seen,
        vface("✕", "clip.mp4", "Загрузка для просмотра: 0 Б", true),
        "loading: the cancel glyph, nothing received yet"
    );
    assert_eq!(
        h.commands(),
        [download_of("vf", "clip.mp4")],
        "the playback copy is asked for, under the video's own name, not the original"
    );
    assert_eq!(video_phase(&h, cx, "vf"), VoicePhase::Loading);
    assert_eq!(
        download_state(&h, cx, &playback_of("vf")),
        Some(DownloadState::Running {
            received: 0,
            total: None
        })
    );
    assert_eq!(download_state(&h, cx, &original("vf")), None);
    assert!(
        !shown(cx, msg!(5, "cancel")),
        "the action row belongs to the original's download"
    );
    assert_eq!(
        take_player_events(&events),
        [],
        "nothing opens before the copy is here"
    );

    let seen = video_rendered(cx, 5, |cx| {
        h.feed(
            cx,
            [ClientEvent::DownloadProgress {
                media: playback_of("vf"),
                received: 3_355_443,
                total: Some(80 * MB),
            }],
        )
    });
    assert_eq!(
        seen,
        vface(
            "✕",
            "clip.mp4",
            "Загрузка для просмотра: 3,2 МБ из 80 МБ",
            true
        )
    );
    let seen = video_rendered(cx, 5, |cx| {
        h.feed(
            cx,
            [ClientEvent::DownloadProgress {
                media: playback_of("vf"),
                received: 3_355_443,
                total: None,
            }],
        )
    });
    assert_eq!(
        seen,
        vface("✕", "clip.mp4", "Загрузка для просмотра: 3,2 МБ", true),
        "no total: the received size alone"
    );
    assert_eq!(take_player_events(&events), []);

    let path = saved_file(&dir, "vf.mp4");
    let seen = video_rendered(cx, 5, |cx| saved(&h, cx, &playback_of("vf"), &path));
    assert_eq!(
        take_player_events(&events),
        [opens(&path)],
        "the exact saved path is handed over"
    );
    assert_eq!(
        seen,
        vface("▶", "clip.mp4", "0:42 · 12 МБ", true),
        "handed to the system: the card is idle again"
    );
    assert_eq!(video_phase(&h, cx, "vf"), VoicePhase::Idle);
    assert_eq!(h.commands(), []);
    assert_eq!(h.fake.created(), 0, "no audio output is made for a video");
}

#[gpui::test]
fn a_second_play_opens_the_copy_on_disk_without_a_request(cx: &mut TestAppContext) {
    let (h, cx) = video_chat(cx, vec![video_message(5, "vf", "clip.mp4", Some(42_000))]);
    let events = record_player_events(&h, cx);
    let dir = tempfile::tempdir().unwrap();
    click(cx, msg!(5, "video-play"));
    let path = saved_file(&dir, "vf.mp4");
    saved(&h, cx, &playback_of("vf"), &path);
    assert_eq!(take_player_events(&events), [opens(&path)]);
    h.commands();

    for _ in 0..2 {
        let seen = video_rendered(cx, 5, |cx| click(cx, msg!(5, "video-play")));
        assert_eq!(take_player_events(&events), [opens(&path)]);
        assert_eq!(h.commands(), [], "the copy is reused");
        assert_eq!(seen, vface("▶", "clip.mp4", "0:42 · 12 МБ", true));
    }
}

#[gpui::test]
fn the_circle_cancels_a_loading_copy_and_the_next_click_starts_again(cx: &mut TestAppContext) {
    let (h, cx) = video_chat(cx, vec![video_message(5, "vf", "clip.mp4", Some(42_000))]);
    let events = record_player_events(&h, cx);
    click(cx, msg!(5, "video-play"));
    assert_eq!(video_phase(&h, cx, "vf"), VoicePhase::Loading);
    h.commands();

    let seen = video_rendered(cx, 5, |cx| click(cx, msg!(5, "video-play")));
    assert_eq!(
        h.commands(),
        [Command::CancelDownload(playback_of("vf"))],
        "cancel stops the transfer of the playback copy"
    );
    assert_eq!(take_player_events(&events), [], "nothing opens");
    assert_eq!(video_phase(&h, cx, "vf"), VoicePhase::Idle);
    assert_eq!(seen, vface("▶", "clip.mp4", "0:42 · 12 МБ", true));

    // The core confirms; a start after that fetches again.
    h.feed(cx, [ClientEvent::DownloadCancelled(playback_of("vf"))]);
    assert_eq!(download_state(&h, cx, &playback_of("vf")), None);
    let seen = video_rendered(cx, 5, |cx| click(cx, msg!(5, "video-play")));
    assert_eq!(seen.glyph, "✕");
    assert_eq!(h.commands(), [download_of("vf", "clip.mp4")]);
    assert_eq!(take_player_events(&events), []);
}

#[gpui::test]
fn every_failure_has_its_text_on_the_card_and_the_next_click_retries(cx: &mut TestAppContext) {
    let (h, cx) = video_chat(cx, vec![video_message(5, "vf", "clip.mp4", Some(42_000))]);
    let events = record_player_events(&h, cx);
    let cases = [
        (DownloadFailure::Offline, "Нет сети"),
        (DownloadFailure::Network, "Нет сети"),
        (DownloadFailure::NotFound, "Файл недоступен"),
        (DownloadFailure::Disk, "Файл недоступен"),
        (DownloadFailure::Destination, "Ошибка"),
        (DownloadFailure::Other, "Ошибка"),
    ];
    for (reason, label) in cases {
        click(cx, msg!(5, "video-play"));
        assert_eq!(
            video_phase(&h, cx, "vf"),
            VoicePhase::Loading,
            "{reason:?}: the click retries"
        );
        assert_eq!(h.commands(), [download_of("vf", "clip.mp4")], "{reason:?}");
        let seen = video_rendered(cx, 5, |cx| {
            h.feed(
                cx,
                [ClientEvent::DownloadFailed {
                    media: playback_of("vf"),
                    reason,
                }],
            )
        });
        let failure = PlayFailure::Download(reason);
        assert_eq!(video_phase(&h, cx, "vf"), VoicePhase::Failed(failure));
        assert_eq!(failure_label(failure), label, "{reason:?}");
        assert_eq!(
            seen,
            vface("▶", "clip.mp4", label, true),
            "{reason:?}: its reason in the size line, play again offered"
        );
    }
    assert!(
        !shown(cx, msg!(5, "retry")),
        "the original's row has no failure of its own"
    );
    assert_eq!(take_player_events(&events), []);
}

#[gpui::test]
fn a_downloaded_original_is_not_opened_and_its_state_is_independent(cx: &mut TestAppContext) {
    let (h, cx) = video_chat(cx, vec![video_message(5, "vf", "clip.mp4", Some(42_000))]);
    let events = record_player_events(&h, cx);
    let dir = tempfile::tempdir().unwrap();

    click(cx, msg!(5, "download"));
    assert_eq!(
        h.commands(),
        [Command::Download {
            media: original("vf"),
            name: Some("clip.mp4".into())
        }],
        "the row downloads the original"
    );
    assert_eq!(
        video_phase(&h, cx, "vf"),
        VoicePhase::Idle,
        "and does not play"
    );
    assert_eq!(download_state(&h, cx, &playback_of("vf")), None);
    assert_eq!(
        video_rendered_now(5),
        vface("▶", "clip.mp4", "0:42 · 12 МБ", true)
    );

    // Both transfers run at once.
    click(cx, msg!(5, "video-play"));
    assert_eq!(h.commands(), [download_of("vf", "clip.mp4")]);
    assert_eq!(video_phase(&h, cx, "vf"), VoicePhase::Loading);
    assert!(matches!(
        download_state(&h, cx, &original("vf")),
        Some(DownloadState::Running { .. })
    ));

    // The original lands in Downloads: it is shown as saved, and never opened.
    let downloaded = saved_file(&dir, "clip.mp4");
    saved(&h, cx, &original("vf"), &downloaded);
    assert_eq!(
        take_player_events(&events),
        [],
        "a download is never opened"
    );
    assert_eq!(video_phase(&h, cx, "vf"), VoicePhase::Loading);
    assert!(shown(cx, msg!(5, "saved")));
    assert!(shown(cx, msg!(5, "reveal")));

    // Cancelling the playback copy leaves the original as it was.
    click(cx, msg!(5, "video-play"));
    assert_eq!(h.commands(), [Command::CancelDownload(playback_of("vf"))]);
    h.feed(cx, [ClientEvent::DownloadCancelled(playback_of("vf"))]);
    assert_eq!(
        download_state(&h, cx, &original("vf")),
        Some(DownloadState::Saved(downloaded.clone()))
    );

    // Play after the download fetches a second copy and opens that one.
    click(cx, msg!(5, "video-play"));
    assert_eq!(h.commands(), [download_of("vf", "clip.mp4")]);
    assert_eq!(take_player_events(&events), []);
    let copy = saved_file(&dir, "playback.mp4");
    saved(&h, cx, &playback_of("vf"), &copy);
    assert_eq!(take_player_events(&events), [opens(&copy)]);
    assert_eq!(
        download_state(&h, cx, &original("vf")),
        Some(DownloadState::Saved(downloaded.clone())),
        "the playback copy did not touch the download's state"
    );

    // The reveal link is the original's.
    let log = record_store_events(&h, cx);
    click(cx, msg!(5, "reveal"));
    assert_eq!(take_events(&log), [StoreEvent::Reveal(downloaded)]);
    assert_eq!(take_player_events(&events), []);
}

#[gpui::test]
fn a_copy_saved_under_another_extension_is_not_opened_and_the_video_is_fetched_anew(
    cx: &mut TestAppContext,
) {
    let (h, cx) = video_chat(cx, vec![video_message(5, "vf", "clip.mp4", Some(42_000))]);
    let events = record_player_events(&h, cx);
    let dir = tempfile::tempdir().unwrap();

    // The same file was saved earlier for a message that names it otherwise.
    for (n, stale) in [
        "vf.command",
        "vf",
        "vf.app",
        "vf.mp4.command",
        "vf.webm",
        "vf.mkv",
    ]
    .into_iter()
    .enumerate()
    {
        let stale_path = saved_file(&dir, stale);
        saved(&h, cx, &playback_of("vf"), &stale_path);
        h.commands();
        take_player_events(&events);

        let seen = video_rendered(cx, 5, |cx| click(cx, msg!(5, "video-play")));
        assert_eq!(
            take_player_events(&events),
            [],
            "{stale}: the copy is not opened"
        );
        assert_eq!(
            h.commands(),
            [download_of("vf", "clip.mp4")],
            "{stale}: a new copy is asked for under the video's own name"
        );
        assert_eq!(
            seen,
            vface("✕", "clip.mp4", "Загрузка для просмотра: 0 Б", true),
            "{stale}"
        );
        assert_eq!(video_phase(&h, cx, "vf"), VoicePhase::Loading);

        let fresh = saved_file(&dir, &format!("fresh-{n}.mp4"));
        saved(&h, cx, &playback_of("vf"), &fresh);
        assert_eq!(
            take_player_events(&events),
            [opens(&fresh)],
            "{stale}: the new copy is opened"
        );
        assert_eq!(video_phase(&h, cx, "vf"), VoicePhase::Idle);
    }

    // The check is case-insensitive.
    let upper = saved_file(&dir, "vf.MP4");
    saved(&h, cx, &playback_of("vf"), &upper);
    h.commands();
    click(cx, msg!(5, "video-play"));
    assert_eq!(take_player_events(&events), [opens(&upper)]);
    assert_eq!(h.commands(), [], ".MP4 is a video: opened at once");

    // A fresh copy that fails the check is not opened and says so; the next click does not trust it.
    let stale = saved_file(&dir, "vf.command");
    saved(&h, cx, &playback_of("vf"), &stale);
    h.commands();
    click(cx, msg!(5, "video-play"));
    h.commands();
    let bad = saved_file(&dir, "fresh.command");
    let seen = video_rendered(cx, 5, |cx| saved(&h, cx, &playback_of("vf"), &bad));
    assert_eq!(take_player_events(&events), [], "nothing is opened");
    assert_eq!(
        video_phase(&h, cx, "vf"),
        VoicePhase::Failed(PlayFailure::Unsupported)
    );
    assert_eq!(
        seen,
        vface("▶", "clip.mp4", "Формат не поддерживается", true)
    );
    click(cx, msg!(5, "video-play"));
    assert_eq!(take_player_events(&events), []);
    assert_eq!(h.commands(), [download_of("vf", "clip.mp4")]);

    // A copy that vanished from disk is fetched again as well.
    let gone = saved_file(&dir, "gone.mp4");
    saved(&h, cx, &playback_of("vf"), &gone);
    assert_eq!(take_player_events(&events), [opens(&gone)]);
    h.commands();
    std::fs::remove_file(&gone).unwrap();
    click(cx, msg!(5, "video-play"));
    assert_eq!(take_player_events(&events), []);
    assert_eq!(h.commands(), [download_of("vf", "clip.mp4")]);
}

#[gpui::test]
fn offline_without_a_copy_the_video_circle_does_nothing_and_asks_for_nothing(
    cx: &mut TestAppContext,
) {
    let (h, cx) = harness_with(
        cx,
        vec![ClientEvent::Connection(ConnectionState::Offline)],
        |_, _| {},
    );
    open_with(
        &h,
        cx,
        vec![video_message(5, "vf", "clip.mp4", Some(42_000))],
    );
    let events = record_player_events(&h, cx);
    assert_eq!(
        video_rendered_now(5),
        vface("▶", "clip.mp4", "Нет сети", false),
        "before any click: the offline text and no click handler"
    );

    click(cx, msg!(5, "video-play"));
    assert_eq!(h.commands(), []);
    assert_eq!(take_player_events(&events), []);
    assert_eq!(video_phase(&h, cx, "vf"), VoicePhase::Idle);
    assert_eq!(download_state(&h, cx, &playback_of("vf")), None);

    let seen = video_rendered(cx, 5, |cx| {
        h.feed(cx, [ClientEvent::Connection(ConnectionState::Online)])
    });
    assert_eq!(
        seen,
        vface("▶", "clip.mp4", "0:42 · 12 МБ", true),
        "back online: the line and an enabled circle"
    );
    click(cx, msg!(5, "video-play"));
    assert_eq!(h.commands(), [download_of("vf", "clip.mp4")]);
}

#[gpui::test]
fn offline_with_a_copy_the_video_opens_and_a_lost_or_unfit_copy_is_unavailable(
    cx: &mut TestAppContext,
) {
    let dir = tempfile::tempdir().unwrap();
    let good = saved_file(&dir, "vf.mp4");
    let unfit = saved_file(&dir, "vg.command");
    let events = vec![
        ClientEvent::Connection(ConnectionState::Online),
        ClientEvent::Downloaded {
            media: playback_of("vf"),
            path: good.clone(),
        },
        ClientEvent::Downloaded {
            media: playback_of("vg"),
            path: unfit,
        },
        ClientEvent::Connection(ConnectionState::Offline),
    ];
    let (h, cx) = harness_with(cx, events, |_, _| {});
    open_with(
        &h,
        cx,
        vec![
            video_message(5, "vf", "clip.mp4", Some(42_000)),
            video_message(6, "vg", "other.mp4", Some(42_000)),
        ],
    );
    let log = record_player_events(&h, cx);
    assert_eq!(
        video_rendered_now(5),
        vface("▶", "clip.mp4", "0:42 · 12 МБ", true),
        "a usable copy: offline plays"
    );
    assert_eq!(
        video_rendered_now(6),
        vface("▶", "other.mp4", "Нет сети", false),
        "only a copy that fails the check: unavailable before any click"
    );

    click(cx, msg!(5, "video-play"));
    assert_eq!(take_player_events(&log), [opens(&good)]);
    assert_eq!(h.commands(), [], "the copy is local: nothing is fetched");
    click(cx, msg!(6, "video-play"));
    assert_eq!(take_player_events(&log), []);
    assert_eq!(h.commands(), []);
    assert_eq!(video_phase(&h, cx, "vg"), VoicePhase::Idle);

    // The copy is deleted from disk: offline there is nothing to open.
    std::fs::remove_file(&good).unwrap();
    let seen = video_rendered(cx, 5, |cx| {
        h.feed(cx, [ClientEvent::Connection(ConnectionState::Online)]);
        h.feed(cx, [ClientEvent::Connection(ConnectionState::Offline)]);
    });
    assert_eq!(seen, vface("▶", "clip.mp4", "Нет сети", false));
    click(cx, msg!(5, "video-play"));
    assert_eq!(take_player_events(&log), []);
    assert_eq!(h.commands(), []);
}

#[gpui::test]
fn a_video_load_started_online_can_still_be_cancelled_after_the_connection_drops(
    cx: &mut TestAppContext,
) {
    let (h, cx) = video_chat(cx, vec![video_message(5, "vf", "clip.mp4", Some(42_000))]);
    click(cx, msg!(5, "video-play"));
    h.commands();
    let seen = video_rendered(cx, 5, |cx| {
        h.feed(cx, [ClientEvent::Connection(ConnectionState::Offline)])
    });
    assert_eq!(
        seen,
        vface("✕", "clip.mp4", "Загрузка для просмотра: 0 Б", true),
        "offline while loading the circle still cancels"
    );
    click(cx, msg!(5, "video-play"));
    assert_eq!(h.commands(), [Command::CancelDownload(playback_of("vf"))]);
    assert_eq!(video_phase(&h, cx, "vf"), VoicePhase::Idle);
}

#[gpui::test]
fn only_a_whitelisted_name_is_a_video_card_the_rest_stay_file_cards(cx: &mut TestAppContext) {
    for name in ["x.mp4", "X.MOV", "clip.Mp4"] {
        assert!(is_video_name(name), "{name}");
    }
    for name in [
        "x.mkv",
        "x.webm",
        "x.m4v",
        "x.avi",
        "x.app",
        "x.command",
        "a.mp4.command",
        "x",
    ] {
        assert!(!is_video_name(name), "{name}");
    }

    // What the adapter makes of them: a `Video` (with no duration when there is no hint) or a `File`.
    let file = |i: i64, name: &str| {
        message(
            "g",
            i,
            "bob",
            false,
            MessageBody::File {
                media: original(&format!("f{i}")),
                name: name.into(),
                size: 12 * MB,
            },
        )
    };
    let events = vec![
        ClientEvent::Connection(ConnectionState::Online),
        ClientEvent::ChatsReplaced(vec![chat("g", ChatKind::Group, "Команда", Some(1))]),
        history(
            "g",
            vec![
                video_message(5, "f5", "x.mp4", None),
                file(6, "x.mkv"),
                file(7, "x.webm"),
                file(8, "a.mp4.command"),
                // A `File` body is the adapter's decision: the UI never reclassifies it by extension.
                file(9, "x.mp4"),
                file(10, "a.MOV"),
            ],
            true,
        ),
    ];
    let (h, cx) = harness_with(cx, events, |_, _| {});
    click(cx, row!("g"));
    h.commands();
    assert!(shown(cx, msg!(5, "video")));
    assert!(!shown(cx, msg!(5, "file")));
    assert_eq!(
        video_rendered_now(5),
        vface("▶", "x.mp4", "12 МБ", true),
        "a video without a hint: a card without a duration"
    );
    for part in [
        msg!(6, "file"),
        msg!(7, "file"),
        msg!(8, "file"),
        msg!(9, "file"),
        msg!(10, "file"),
    ] {
        assert!(shown(cx, part), "{part}");
    }
    for part in [
        msg!(6, "video"),
        msg!(6, "video-play"),
        msg!(7, "video"),
        msg!(8, "video"),
        msg!(9, "video"),
        msg!(9, "video-play"),
        msg!(9, "video-status"),
        msg!(10, "video"),
        msg!(10, "video-play"),
        msg!(10, "video-status"),
    ] {
        assert!(!shown(cx, part), "{part}: a file card has no play control");
    }
    for i in [6, 7, 8, 9, 10] {
        assert!(
            VIDEO_SHOWN.with(|shown| !shown.borrow().contains_key(&ts(i))),
            "{i}: a file card records no video face"
        );
    }
}

#[gpui::test]
fn a_video_playback_copy_is_never_shown_as_a_saved_download(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = saved_file(&dir, "vf.mp4");
    let events = vec![
        ClientEvent::Connection(ConnectionState::Online),
        ClientEvent::Downloaded {
            media: playback_of("vf"),
            path: path.clone(),
        },
    ];
    let (h, cx) = harness_with(cx, events, |_, _| {});
    open_with(
        &h,
        cx,
        vec![video_message(5, "vf", "clip.mp4", Some(42_000))],
    );
    let log = record_player_events(&h, cx);
    assert!(shown(cx, msg!(5, "video")));
    assert!(
        shown(cx, msg!(5, "download")),
        "the original is not downloaded"
    );
    assert!(!shown(cx, msg!(5, "saved")));
    assert!(!shown(cx, msg!(5, "reveal")));

    // Opening the copy changes nothing about that.
    click(cx, msg!(5, "video-play"));
    assert_eq!(take_player_events(&log), [opens(&path)]);
    assert!(!shown(cx, msg!(5, "saved")));
    assert!(!shown(cx, msg!(5, "reveal")));
    assert_eq!(h.commands(), []);
}

#[gpui::test]
fn the_video_card_keeps_its_bounds_in_every_state(cx: &mut TestAppContext) {
    let (h, cx) = video_chat(cx, vec![video_message(5, "vf", "clip.mp4", Some(42_000))]);
    let dir = tempfile::tempdir().unwrap();
    let layout = |cx: &mut VisualTestContext| {
        video_parts!(5)
            .into_iter()
            .map(|part| (origin(cx, part), dims(cx, part)))
            .collect::<Vec<_>>()
    };
    let idle = layout(cx);
    assert_eq!(idle[1].1.0, 300.0, "the card is 300 px wide");

    click(cx, msg!(5, "video-play"));
    assert_eq!(layout(cx), idle, "loading");
    h.feed(
        cx,
        [ClientEvent::DownloadProgress {
            media: playback_of("vf"),
            received: 3_355_443,
            total: Some(80 * MB),
        }],
    );
    assert_eq!(layout(cx), idle, "loading with progress");
    h.feed(
        cx,
        [ClientEvent::DownloadFailed {
            media: playback_of("vf"),
            reason: DownloadFailure::Other,
        }],
    );
    assert_eq!(layout(cx), idle, "failed");
    click(cx, msg!(5, "video-play"));
    let path = saved_file(&dir, "vf.mp4");
    saved(&h, cx, &playback_of("vf"), &path);
    assert_eq!(layout(cx), idle, "handed to the system");
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Offline)]);
    assert_eq!(layout(cx), idle, "offline");
}

#[gpui::test]
fn a_lost_voice_copy_offline_is_unavailable_at_render_not_after_a_click(cx: &mut TestAppContext) {
    let (h, cx) = voice_chat(cx, vec![voice_message(5, "vf", Some("v.ogg"))]);
    let dir = tempfile::tempdir().unwrap();
    let path = playback_arrives(&h, cx, &dir, "vf");
    h.commands();

    // The copy is on disk: offline the bubble plays.
    let seen = rendered(cx, 5, |cx| {
        h.feed(cx, [ClientEvent::Connection(ConnectionState::Offline)])
    });
    assert_eq!(
        seen,
        face("▶", "0:14", 0, true),
        "a copy on disk plays offline"
    );
    let seen = rendered(cx, 5, |cx| {
        h.feed(cx, [ClientEvent::Connection(ConnectionState::Online)])
    });
    assert_eq!(seen, face("▶", "0:14", 0, true));

    // The file is deleted while the store still says `Saved`; the connection drops.
    std::fs::remove_file(&path).unwrap();
    let seen = rendered(cx, 5, |cx| {
        h.feed(cx, [ClientEvent::Connection(ConnectionState::Offline)])
    });
    assert_eq!(
        seen,
        face("▶", "Нет сети", 0, false),
        "before any click: the offline text and no click handler"
    );
    assert_eq!(
        h.commands(),
        [],
        "no Download is sent before a click either"
    );
    click(cx, msg!(5, "voice-toggle"));
    assert_eq!(h.commands(), []);
    assert_eq!(voice_view(&h, cx, 5), VoiceView::default());
    assert_eq!(h.fake.created(), 0);
}

// ---- dock badge (NB 6.1) ----

fn badge_row(id: &str, unread: u32, muted: bool) -> ChatSummary {
    let mut row = chat(id, ChatKind::Private, &format!("Чат {id}"), None);
    row.unread = unread;
    row.muted = muted;
    row
}

fn badge_list(rows: Vec<ChatSummary>) -> ClientEvent {
    ClientEvent::ChatsReplaced(rows)
}

fn badge_label(label: &str) -> Option<String> {
    Some(label.into())
}

#[gpui::test]
fn a_chat_list_sets_the_label_of_the_unmuted_total(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    assert_eq!(h.alerts.created(), 1, "one platform for the window");
    assert_eq!(h.alerts.take_calls(), [], "no chats, no call");

    h.feed(
        cx,
        [badge_list(vec![
            badge_row("a", 3, false),
            badge_row("b", 4, false),
            badge_row("m", 120, true),
        ])],
    );
    assert_eq!(
        h.alerts.take_calls(),
        [badge_label("7")],
        "the muted chat is left out"
    );
    assert!(shown(cx, row!("a")), "the list renders");
}

#[gpui::test]
fn a_list_already_in_the_store_sets_the_label_when_the_window_opens(cx: &mut TestAppContext) {
    let (h, _cx) = harness_with(
        cx,
        vec![badge_list(vec![
            badge_row("a", 2, false),
            badge_row("m", 9, true),
        ])],
        |_, _| {},
    );
    assert_eq!(h.alerts.created(), 1);
    assert_eq!(h.alerts.take_calls(), [badge_label("2")]);
}

#[gpui::test]
fn a_push_into_a_chat_that_is_not_open_raises_the_label_by_one(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    h.feed(
        cx,
        [badge_list(vec![
            badge_row("g", 0, false),
            badge_row("p", 2, false),
        ])],
    );
    click(cx, row!("g"));
    h.commands();
    assert_eq!(h.alerts.take_calls(), [badge_label("2")]);

    h.feed(cx, [ClientEvent::ChatUpdated(badge_row("p", 3, false))]);
    assert_eq!(
        h.alerts.take_calls(),
        [badge_label("3")],
        "one call, by one"
    );
}

#[gpui::test]
fn reading_the_open_chat_in_the_active_window_clears_the_label(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    h.feed(
        cx,
        [badge_list(vec![
            badge_row("g", 3, false),
            badge_row("p", 0, false),
        ])],
    );
    assert_eq!(h.alerts.take_calls(), [badge_label("3")]);

    activate(cx);
    click(cx, row!("g"));
    assert_eq!(h.commands(), [Command::OpenChat(chat_g())]);
    h.feed(cx, [chunk("g", 1..=3, true)]);
    assert_eq!(
        h.alerts.take_calls(),
        [],
        "the label waits for the row's counter, not for the read marker"
    );

    // The core answers the marker with the row at 0.
    h.feed(cx, [ClientEvent::ChatUpdated(badge_row("g", 0, false))]);
    assert_eq!(h.alerts.take_calls(), [None]);
    assert_eq!(
        h.commands(),
        [Command::MarkRead {
            chat: chat_g(),
            timestamp: ts(3),
            seq: seq_of(3)
        }],
        "the only command the badge's chat produced is the read marker"
    );
}

#[gpui::test]
fn a_counter_lowered_elsewhere_lowers_the_label(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    h.feed(
        cx,
        [badge_list(vec![
            badge_row("a", 5, false),
            badge_row("b", 1, false),
        ])],
    );
    h.feed(cx, [ClientEvent::ChatUpdated(badge_row("a", 2, false))]);
    h.feed(cx, [ClientEvent::ChatUpdated(badge_row("b", 0, false))]);
    assert_eq!(
        h.alerts.take_calls(),
        [badge_label("6"), badge_label("3"), badge_label("2")]
    );
}

#[gpui::test]
fn a_muted_arrival_does_not_call_and_muting_lowers_the_label(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    h.feed(
        cx,
        [badge_list(vec![
            badge_row("a", 2, false),
            badge_row("m", 0, true),
        ])],
    );
    assert_eq!(h.alerts.take_calls(), [badge_label("2")]);

    h.feed(cx, [ClientEvent::ChatUpdated(badge_row("m", 1, true))]);
    h.feed(cx, [ClientEvent::ChatUpdated(badge_row("m", 2, true))]);
    assert_eq!(h.alerts.take_calls(), [], "no call for a muted chat");
    assert_eq!(
        h.store.read_with(cx, |s, _| s.badge_count()),
        2,
        "the counter of the muted row grew without reaching the badge"
    );

    h.feed(cx, [ClientEvent::ChatUpdated(badge_row("a", 2, true))]);
    assert_eq!(
        h.alerts.take_calls(),
        [None],
        "muting a chat takes its count out"
    );
    h.feed(cx, [ClientEvent::ChatUpdated(badge_row("m", 2, false))]);
    assert_eq!(
        h.alerts.take_calls(),
        [badge_label("2")],
        "unmuting puts it in"
    );
}

#[gpui::test]
fn a_reconnect_reload_sets_the_new_total(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    h.feed(cx, [badge_list(vec![badge_row("a", 2, false)])]);
    assert_eq!(h.alerts.take_calls(), [badge_label("2")]);

    h.feed(
        cx,
        [
            ClientEvent::Connection(ConnectionState::Offline),
            ClientEvent::Connection(ConnectionState::Online),
        ],
    );
    assert_eq!(
        h.alerts.take_calls(),
        [],
        "a connection change alone moves nothing"
    );

    h.feed(
        cx,
        [badge_list(vec![
            badge_row("a", 5, false),
            badge_row("b", 3, false),
        ])],
    );
    assert_eq!(h.alerts.take_calls(), [badge_label("8")]);

    // The same total again is not handed over again.
    h.feed(
        cx,
        [badge_list(vec![
            badge_row("a", 1, false),
            badge_row("b", 7, false),
        ])],
    );
    assert_eq!(h.alerts.take_calls(), []);
}

#[gpui::test]
fn sign_out_and_an_account_switch_clear_the_label(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    h.feed(cx, [badge_list(vec![badge_row("a", 7, false)])]);
    h.feed(cx, [ClientEvent::SignedOut]);
    assert_eq!(h.alerts.take_calls(), [badge_label("7"), None]);

    h.feed(cx, [badge_list(vec![badge_row("a", 4, false)])]);
    h.feed(cx, [ClientEvent::AccountSwitched]);
    assert_eq!(h.alerts.take_calls(), [badge_label("4"), None]);
}

#[gpui::test]
fn closing_the_window_clears_the_label(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    h.feed(cx, [badge_list(vec![badge_row("a", 5, false)])]);
    assert_eq!(h.alerts.take_calls(), [badge_label("5")]);

    let Harness {
        desktop,
        store,
        alerts,
        events,
        ..
    } = h;
    cx.update(|window, _| window.remove_window());
    drop(desktop);
    cx.run_until_parked();
    // The window's entities are released at the next effect cycle; any app update runs it.
    store.update(cx, |_, _| {});
    assert_eq!(alerts.take_calls(), [None], "the badge is cleared once");

    // The store outlives the window and no longer reaches the badge.
    events
        .try_send(badge_list(vec![badge_row("a", 9, false)]))
        .unwrap();
    cx.run_until_parked();
    assert_eq!(store.read_with(cx, |s, _| s.badge_count()), 9);
    assert_eq!(alerts.take_calls(), []);
}

#[gpui::test]
fn a_large_total_reads_999_plus_and_the_cap_is_not_called_again(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    h.feed(
        cx,
        [badge_list(vec![
            badge_row("a", 500, false),
            badge_row("b", 500, false),
            badge_row("c", 500, false),
        ])],
    );
    assert_eq!(h.alerts.take_calls(), [badge_label("999+")]);

    // 1001 is still above the cap: the label is the same and nothing is handed over.
    h.feed(cx, [ClientEvent::ChatUpdated(badge_row("c", 1, false))]);
    assert_eq!(h.alerts.take_calls(), []);

    // 999 reads as the number.
    h.feed(cx, [ClientEvent::ChatUpdated(badge_row("b", 498, false))]);
    assert_eq!(h.alerts.take_calls(), [badge_label("999")]);
}

#[gpui::test]
fn no_badge_change_sends_a_command(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    h.feed(
        cx,
        [badge_list(vec![
            badge_row("a", 2, false),
            badge_row("m", 1, true),
        ])],
    );
    h.feed(cx, [ClientEvent::ChatUpdated(badge_row("a", 3, false))]);
    h.feed(cx, [ClientEvent::ChatUpdated(badge_row("m", 2, true))]);
    h.feed(cx, [ClientEvent::ChatUpdated(badge_row("a", 1, false))]);
    h.feed(
        cx,
        [
            ClientEvent::Connection(ConnectionState::Offline),
            ClientEvent::Connection(ConnectionState::Online),
            badge_list(vec![badge_row("a", 1500, false)]),
        ],
    );
    h.feed(cx, [ClientEvent::SignedOut]);
    h.feed(cx, [badge_list(vec![badge_row("a", 4, false)])]);
    h.feed(cx, [ClientEvent::AccountSwitched]);
    assert_eq!(
        h.alerts.take_calls(),
        [
            badge_label("2"),
            badge_label("3"),
            badge_label("1"),
            badge_label("999+"),
            None,
            badge_label("4"),
            None,
        ],
        "the script moved the badge"
    );
    assert_eq!(h.commands(), [], "and asked the core for nothing");
}

#[gpui::test]
fn without_a_factory_nothing_is_called_and_the_window_renders(cx: &mut TestAppContext) {
    let (h, cx) = build_harness(cx, vec![], |_, _| {}, AlertsSetup::None);
    h.feed(
        cx,
        [badge_list(vec![
            badge_row("g", 7, false),
            badge_row("p", 0, false),
        ])],
    );
    assert!(shown(cx, row!("g")), "the window renders");
    h.feed(cx, [ClientEvent::SignedOut]);
    assert_eq!(h.alerts.created(), 0, "no platform is made");
    assert_eq!(h.alerts.take_calls(), []);

    let Harness {
        desktop,
        store,
        alerts,
        ..
    } = h;
    cx.update(|window, _| window.remove_window());
    drop(desktop);
    cx.run_until_parked();
    store.update(cx, |_, _| {});
    assert_eq!(
        alerts.take_calls(),
        [],
        "closing the window calls nothing either"
    );
}

// ---- notifications (NB 6.2) ----

fn note_row(id: &str, kind: ChatKind, title: &str, unread: u32, muted: bool) -> ChatSummary {
    let mut row = chat(id, kind, title, None);
    row.unread = unread;
    row.muted = muted;
    row
}

/// What the core sends after the row of an arrival.
fn arrival_event(chat: &str, author: Option<&str>, body: &str, i: i64) -> ClientEvent {
    ClientEvent::Incoming {
        chat: ChatId(chat.into()),
        preview: MessagePreview {
            author: author.map(str::to_owned),
            text: body.into(),
            timestamp: ts(i),
        },
    }
}

/// An arrival as the core orders it: the updated row, then `Incoming`.
fn arrive(
    h: &Harness,
    cx: &mut VisualTestContext,
    row: ChatSummary,
    author: Option<&str>,
    body: &str,
    i: i64,
) {
    let chat = row.id.0.clone();
    h.feed(
        cx,
        [
            ClientEvent::ChatUpdated(row),
            arrival_event(&chat, author, body, i),
        ],
    );
}

/// The notifications shown since the last take; takes everything the notifier was asked.
fn notes(h: &Harness) -> Vec<Notification> {
    h.alerts
        .take_notifier_calls()
        .into_iter()
        .filter_map(|call| match call {
            NotifierCall::Show(n) => Some(n),
            _ => None,
        })
        .collect()
}

fn group_g(unread: u32) -> ChatSummary {
    note_row("g", ChatKind::Group, "Команда", unread, false)
}

fn private_p(unread: u32) -> ChatSummary {
    note_row("p", ChatKind::Private, "Аня", unread, false)
}

/// Chats g (group), p (private) and m (muted) with nothing unread, g open, window left as it is,
/// the notifier's log and the commands emptied.
fn notify_rig(cx: &mut TestAppContext) -> (Harness, &mut VisualTestContext) {
    let (h, cx) = harness(cx);
    h.feed(
        cx,
        [badge_list(vec![
            group_g(0),
            private_p(0),
            note_row("m", ChatKind::Private, "Тихий", 0, true),
        ])],
    );
    click(cx, row!("g"));
    h.commands();
    h.alerts.take_notifier_calls();
    h.alerts.take_calls();
    (h, cx)
}

#[gpui::test]
fn the_matrix_of_the_policy_runs_through_the_real_desktop(cx: &mut TestAppContext) {
    let (h, cx) = notify_rig(cx);

    cx.deactivate_window();
    arrive(&h, cx, group_g(1), None, "один", 1);
    assert_eq!(notes(&h).len(), 1, "window in the background, chat open");

    activate(cx);
    arrive(&h, cx, group_g(2), None, "два", 2);
    assert_eq!(notes(&h), [], "window active, chat open");

    arrive(&h, cx, private_p(1), None, "три", 3);
    assert_eq!(notes(&h).len(), 1, "window active, another chat");

    arrive(
        &h,
        cx,
        note_row("m", ChatKind::Private, "Тихий", 1, true),
        None,
        "тихо",
        4,
    );
    assert_eq!(notes(&h), [], "muted");

    arrive(&h, cx, private_p(0), None, "пять", 5);
    assert_eq!(notes(&h), [], "the row says everything is read");
}

#[gpui::test]
fn the_notification_carries_title_body_prefix_and_the_cut(cx: &mut TestAppContext) {
    let (h, cx) = notify_rig(cx);
    cx.deactivate_window();

    arrive(&h, cx, group_g(1), Some("Аня"), "  привет\n\nмир  ", 5);
    arrive(&h, cx, private_p(1), Some("Аня"), "личное", 6);
    let long = "я".repeat(141);
    arrive(&h, cx, private_p(2), None, &long, 7);
    arrive(&h, cx, private_p(3), None, " \n ", 8);
    assert_eq!(
        notes(&h),
        [
            Notification {
                chat: ChatId("g".into()),
                id: "g:5".into(),
                title: "Команда".into(),
                body: "Аня: привет мир".into(),
            },
            Notification {
                chat: ChatId("p".into()),
                id: "p:6".into(),
                title: "Аня".into(),
                body: "личное".into(),
            },
            Notification {
                chat: ChatId("p".into()),
                id: "p:7".into(),
                title: "Аня".into(),
                body: format!("{}…", "я".repeat(140)),
            },
            Notification {
                chat: ChatId("p".into()),
                id: "p:8".into(),
                title: "Аня".into(),
                body: "Новое сообщение".into(),
            },
        ]
    );
}

#[gpui::test]
fn recovery_and_start_up_lists_show_nothing_while_the_badge_moves(cx: &mut TestAppContext) {
    let (h, cx) = notify_rig(cx);
    cx.deactivate_window();
    h.feed(
        cx,
        [
            ClientEvent::Connection(ConnectionState::Offline),
            ClientEvent::Connection(ConnectionState::Online),
            ClientEvent::ChatUpdated(group_g(3)),
            ClientEvent::ChatUpdated(private_p(2)),
            badge_list(vec![group_g(4), private_p(2)]),
        ],
    );
    assert_eq!(notes(&h), [], "no Incoming, no notification");
    assert_eq!(
        h.alerts.take_calls(),
        [badge_label("3"), badge_label("5"), badge_label("6")],
        "while the badge moved"
    );
}

#[gpui::test]
fn a_start_up_list_shows_nothing(cx: &mut TestAppContext) {
    let (h, _cx) = harness_with(
        cx,
        vec![badge_list(vec![group_g(2), private_p(5)])],
        |_, _| {},
    );
    assert_eq!(
        h.alerts.take_notifier_calls(),
        [NotifierCall::RequestPermission],
        "a start-up list shows nothing"
    );
}

#[gpui::test]
fn a_row_update_alone_or_anything_but_an_arrival_shows_nothing(cx: &mut TestAppContext) {
    let (h, cx) = notify_rig(cx);
    cx.deactivate_window();
    let mut edited = text("p", 6);
    edited.edited = true;
    h.feed(
        cx,
        [
            ClientEvent::ChatUpdated(private_p(1)),
            ClientEvent::MessageUpserted(own("g", 5, "мой")),
            ClientEvent::MessageUpserted(edited),
            ClientEvent::MessageDeleted {
                chat: ChatId("p".into()),
                timestamp: ts(6),
            },
            ClientEvent::ReactionsChanged {
                chat: ChatId("p".into()),
                timestamp: ts(6),
                reactions: Default::default(),
            },
            ClientEvent::Typing {
                chat: ChatId("p".into()),
                user: UserId("alice".into()),
                name: Some("Alice".into()),
                until: std::time::Instant::now() + Duration::from_secs(5),
            },
        ],
    );
    assert_eq!(notes(&h), []);
}

#[gpui::test]
fn the_same_arrival_twice_shows_once(cx: &mut TestAppContext) {
    let (h, cx) = notify_rig(cx);
    cx.deactivate_window();
    arrive(&h, cx, private_p(1), None, "раз", 7);
    h.feed(cx, [arrival_event("p", None, "раз", 7)]);
    assert_eq!(notes(&h).len(), 1);
}

#[gpui::test]
fn an_arrival_in_an_unknown_chat_waits_for_its_row_and_not_across_a_connection_event(
    cx: &mut TestAppContext,
) {
    let (h, cx) = notify_rig(cx);
    cx.deactivate_window();

    h.feed(cx, [arrival_event("n", None, "новое", 9)]);
    assert_eq!(notes(&h), [], "no row yet");
    h.feed(
        cx,
        [ClientEvent::ChatUpdated(note_row(
            "n",
            ChatKind::Private,
            "Новый",
            1,
            false,
        ))],
    );
    let shown = notes(&h);
    assert_eq!(
        shown.iter().map(|n| n.id.as_str()).collect::<Vec<_>>(),
        ["n:9"]
    );

    h.feed(
        cx,
        [
            arrival_event("q", None, "потом", 10),
            ClientEvent::Connection(ConnectionState::Offline),
            ClientEvent::ChatUpdated(note_row("q", ChatKind::Private, "Кью", 1, false)),
        ],
    );
    assert_eq!(
        notes(&h),
        [],
        "a connection event drops the waiting arrival"
    );
}

#[gpui::test]
fn a_click_opens_the_chat_and_activates_the_window_with_one_open_command(cx: &mut TestAppContext) {
    let (h, cx) = notify_rig(cx);
    cx.deactivate_window();
    assert!(!cx.update(|window, _| window.is_window_active()));

    h.alerts.click("p");
    cx.run_until_parked();
    assert_eq!(
        h.store.read_with(cx, |s, _| s.selected().cloned()),
        Some(ChatId("p".into()))
    );
    assert!(cx.update(|window, _| window.is_window_active()));
    assert_eq!(h.commands(), [Command::OpenChat(ChatId("p".into()))]);

    h.alerts.click("p");
    cx.run_until_parked();
    assert_eq!(h.commands(), [], "the chat is already open");

    h.alerts.click("gone");
    cx.run_until_parked();
    assert_eq!(
        h.store.read_with(cx, |s, _| s.selected().cloned()),
        Some(ChatId("p".into())),
        "a chat that left the list changes nothing"
    );
    assert_eq!(h.commands(), []);
}

#[gpui::test]
fn reading_withdraws_the_chat_and_sign_out_withdraws_all(cx: &mut TestAppContext) {
    let (h, cx) = notify_rig(cx);
    cx.deactivate_window();
    arrive(&h, cx, group_g(1), None, "раз", 1);
    arrive(&h, cx, private_p(1), None, "два", 2);
    h.alerts.take_notifier_calls();

    h.feed(cx, [ClientEvent::ChatUpdated(group_g(0))]);
    assert_eq!(
        h.alerts.take_notifier_calls(),
        [NotifierCall::Withdraw(ChatId("g".into()))]
    );

    h.feed(cx, [ClientEvent::SignedOut]);
    assert_eq!(h.alerts.take_notifier_calls(), [NotifierCall::WithdrawAll]);
}

#[gpui::test]
fn permission_is_asked_once_and_a_refusal_or_no_notifier_shows_nothing(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    assert_eq!(
        h.alerts.take_notifier_calls(),
        [NotifierCall::RequestPermission],
        "once, at window open"
    );
    h.feed(cx, [badge_list(vec![group_g(0), private_p(0)])]);
    h.alerts.take_calls();
    cx.deactivate_window();

    h.alerts.set_permission(Permission::Denied);
    arrive(&h, cx, private_p(1), None, "отказ", 1);
    h.alerts.set_permission(Permission::Undetermined);
    arrive(&h, cx, private_p(2), None, "ждём", 2);
    assert_eq!(h.alerts.take_notifier_calls(), []);
    assert_eq!(
        h.alerts.take_calls(),
        [badge_label("1"), badge_label("2")],
        "the badge count still moves"
    );

    h.alerts.set_permission(Permission::Granted);
    arrive(&h, cx, private_p(3), None, "можно", 3);
    h.feed(cx, [ClientEvent::SignedOut]);
    let calls = h.alerts.take_notifier_calls();
    assert!(!calls.contains(&NotifierCall::RequestPermission));
    assert_eq!(calls.len(), 2, "one Show, then WithdrawAll");
}

#[gpui::test]
fn without_a_notifier_the_badge_moves_and_nothing_is_shown(cx: &mut TestAppContext) {
    let (h, cx) = build_harness(cx, vec![], |_, _| {}, AlertsSetup::BadgeOnly);
    h.feed(cx, [badge_list(vec![private_p(0)])]);
    cx.deactivate_window();
    arrive(&h, cx, private_p(1), None, "x", 1);
    assert_eq!(h.alerts.take_notifier_calls(), []);
    assert_eq!(h.alerts.take_calls(), [badge_label("1")]);
}

#[gpui::test]
fn showing_withdrawing_and_asking_send_no_command(cx: &mut TestAppContext) {
    let (h, cx) = notify_rig(cx);
    cx.deactivate_window();
    arrive(&h, cx, group_g(1), Some("Аня"), "раз", 1);
    arrive(&h, cx, private_p(1), None, "два", 2);
    h.feed(cx, [ClientEvent::ChatUpdated(group_g(0))]);
    h.feed(cx, [ClientEvent::SignedOut]);
    assert!(!h.alerts.take_notifier_calls().is_empty());
    assert_eq!(h.commands(), []);
}

// ---- text selection (TS 1.8) ----
//
// The test text system advances every glyph 9 px at the 15 px of message text and a line is 21 px, so
// glyph `k` of a text begins `9 * k` px from its left edge and a point at exactly that offset is the
// caret before glyph `k`.

fn plain(i: i64, body: &str) -> Message {
    message("g", i, "alice", false, MessageBody::Text(body.into()))
}

fn voice_note(i: i64) -> Message {
    message(
        "g",
        i,
        "alice",
        false,
        MessageBody::Voice {
            media: media("v", MediaKind::File),
            duration_ms: Some(5_000),
            size: 4_000,
            name: Some("v.ogg".into()),
            waveform: None,
        },
    )
}

/// The window point `glyphs` glyphs from the left edge of the text `selector`, in its line `line`.
fn glyph_at(
    cx: &mut VisualTestContext,
    selector: &'static str,
    glyphs: f32,
    line: usize,
) -> Point<Pixels> {
    let b = bounds(cx, selector).unwrap_or_else(|| panic!("{selector} is not on screen"));
    point(
        b.origin.x + px(9. * glyphs),
        b.origin.y + px(21. * line as f32 + 10.),
    )
}

fn press(cx: &mut VisualTestContext, at: Point<Pixels>, clicks: usize, modifiers: Modifiers) {
    cx.simulate_event(MouseDownEvent {
        position: at,
        modifiers,
        button: MouseButton::Left,
        click_count: clicks,
        first_mouse: false,
    });
}

fn release(cx: &mut VisualTestContext, at: Point<Pixels>) {
    cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
}

fn move_to(cx: &mut VisualTestContext, at: Point<Pixels>) {
    cx.simulate_mouse_move(at, MouseButton::Left, Modifiers::none());
}

/// A press at `from`, a move to `to` and the release there.
fn drag(cx: &mut VisualTestContext, from: Point<Pixels>, to: Point<Pixels>) {
    press(cx, from, 1, Modifiers::none());
    move_to(cx, to);
    release(cx, to);
}

/// Drags inside the first line of one text from glyph `from` to glyph `to`.
fn drag_in(cx: &mut VisualTestContext, selector: &'static str, from: f32, to: f32) {
    let (a, b) = (
        glyph_at(cx, selector, from, 0),
        glyph_at(cx, selector, to, 0),
    );
    drag(cx, a, b);
}

fn picked(h: &Harness, cx: &mut VisualTestContext, i: i64) -> Option<Range<usize>> {
    h.desktop.read_with(cx, |d, cx| d.selected_range(ts(i), cx))
}

fn has_selection(h: &Harness, cx: &mut VisualTestContext) -> bool {
    h.desktop.read_with(cx, |d, cx| d.has_selection(cx))
}

fn dragging(h: &Harness, cx: &mut VisualTestContext) -> bool {
    h.desktop.read_with(cx, |d, cx| d.is_dragging(cx))
}

fn clipboard(cx: &mut VisualTestContext) -> Option<String> {
    cx.read_from_clipboard().and_then(|item| item.text())
}

/// The copy header of message `i` of the fixtures: author ALICE, in the harness's clock.
fn header(i: i64) -> String {
    crate::format::copy_header(Some("ALICE"), ts(i), Clock::fixed(ts(10_000), 0))
}

/// The caret a press at `at` puts into message `i`: the start of the selection from there to the end of
/// the text (a drag to far below it), which a plain press does not show.
fn caret_from(h: &Harness, cx: &mut VisualTestContext, i: i64, at: Point<Pixels>) -> usize {
    press(cx, at, 1, Modifiers::none());
    let below = point(at.x, at.y + px(400.));
    move_to(cx, below);
    release(cx, below);
    picked(h, cx, i)
        .expect("a range to the end of the text")
        .start
}

fn nudge(p: Point<Pixels>, dx: f32) -> Point<Pixels> {
    point(p.x + px(dx), p.y)
}

#[gpui::test]
fn a_drag_inside_one_message_selects_exactly_the_range(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(
        &h,
        cx,
        vec![plain(1, "hello brave world"), plain(2, "second line")],
    );
    h.commands();
    let from = glyph_at(cx, msg!(1, "text"), 2., 0);
    let to = glyph_at(cx, msg!(1, "text"), 9., 0);

    press(cx, from, 1, Modifiers::none());
    assert!(dragging(&h, cx));
    assert_eq!(picked(&h, cx, 1), None, "a press alone selects nothing");
    move_to(cx, to);
    assert_eq!(picked(&h, cx, 1), Some(2..9));
    assert_eq!(picked(&h, cx, 2), None);
    release(cx, to);
    assert!(!dragging(&h, cx));
    assert_eq!(
        picked(&h, cx, 1),
        Some(2..9),
        "the selection outlives the button"
    );

    drag(cx, to, from);
    assert_eq!(
        picked(&h, cx, 1),
        Some(2..9),
        "backwards gives the same range"
    );
    assert!(
        h.commands().is_empty(),
        "selecting sends nothing to the core"
    );
}

#[gpui::test]
fn a_drag_out_of_the_text_goes_to_the_start_above_and_the_end_below(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(
        &h,
        cx,
        vec![plain(1, "hello brave world"), plain(2, "second line")],
    );
    let from = glyph_at(cx, msg!(1, "text"), 6., 0);
    let first = bounds(cx, msg!(1, "text")).expect("the first text is on screen");
    let last = bounds(cx, msg!(2, "text")).expect("the last text is on screen");
    let below = point(px(300.), last.bottom() + px(200.));
    let above = point(px(300.), first.top() - px(30.));
    press(cx, from, 1, Modifiers::none());
    move_to(cx, below);
    assert_eq!(picked(&h, cx, 1), Some(6..17));
    assert_eq!(
        picked(&h, cx, 2),
        Some(0..11),
        "below the last text is its end"
    );
    move_to(cx, above);
    assert_eq!(
        picked(&h, cx, 1),
        Some(0..6),
        "above the first text is its start"
    );
    assert_eq!(picked(&h, cx, 2), None);
    release(cx, above);
}

#[gpui::test]
fn double_click_selects_a_word_and_triple_click_a_paragraph(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(
        &h,
        cx,
        vec![plain(1, "hello brave world"), plain(2, "one\ntwo words")],
    );
    let in_brave = glyph_at(cx, msg!(1, "text"), 8., 0);
    press(cx, in_brave, 2, Modifiers::none());
    release(cx, in_brave);
    assert_eq!(picked(&h, cx, 1), Some(6..11));
    press(cx, in_brave, 3, Modifiers::none());
    release(cx, in_brave);
    assert_eq!(picked(&h, cx, 1), Some(0..17));

    let in_second = glyph_at(cx, msg!(2, "text"), 5., 1);
    press(cx, in_second, 3, Modifiers::none());
    release(cx, in_second);
    assert_eq!(picked(&h, cx, 2), Some(4..13), "the second line only");
    assert_eq!(picked(&h, cx, 1), None);
}

#[gpui::test]
fn double_click_on_the_right_half_of_a_words_last_letter_selects_that_word(
    cx: &mut TestAppContext,
) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![plain(1, "hello world")]);
    // Glyph 4 is the last `o` of `hello` (9 px wide from 36 px): 43 px is its right half, where a single
    // click puts the caret after the word, on the space; the word is still the one under the pointer.
    let right_half = nudge(glyph_at(cx, msg!(1, "text"), 4., 0), 7.);
    press(cx, right_half, 2, Modifiers::none());
    assert_eq!(
        picked(&h, cx, 1),
        Some(0..5),
        "the word, not the space after it"
    );
    // A move to the same point with the button held is a word drag from the same glyph: no change.
    move_to(cx, right_half);
    release(cx, right_half);
    assert_eq!(
        picked(&h, cx, 1),
        Some(0..5),
        "the word, not the space after it"
    );
    assert_eq!(
        caret_from(&h, cx, 1, right_half),
        5,
        "a single click is the nearer stop"
    );
}

#[gpui::test]
fn shift_click_extends_and_a_click_clears(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![plain(1, "hello brave world")]);
    drag_in(cx, msg!(1, "text"), 2., 6.);
    assert_eq!(picked(&h, cx, 1), Some(2..6));

    let far = glyph_at(cx, msg!(1, "text"), 12., 0);
    press(cx, far, 1, Modifiers::shift());
    release(cx, far);
    assert_eq!(
        picked(&h, cx, 1),
        Some(2..12),
        "the anchor stays, the focus moves"
    );

    let click = glyph_at(cx, msg!(1, "text"), 4., 0);
    press(cx, click, 1, Modifiers::none());
    release(cx, click);
    assert!(!has_selection(&h, cx), "a click on the text clears");

    drag_in(cx, msg!(1, "text"), 2., 6.);
    let timeline = bounds(cx, "timeline").expect("the timeline is on screen");
    let empty = point(timeline.right() - px(10.), timeline.top() + px(10.));
    press(cx, empty, 1, Modifiers::none());
    release(cx, empty);
    assert!(
        !has_selection(&h, cx),
        "a click on empty timeline space clears"
    );
}

#[gpui::test]
fn a_drag_across_two_messages_copies_the_text_with_headers(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(
        &h,
        cx,
        vec![plain(1, "hello brave world"), plain(2, "second line")],
    );
    h.commands();
    let from = glyph_at(cx, msg!(1, "text"), 6., 0);
    let to = glyph_at(cx, msg!(2, "text"), 6., 0);
    drag(cx, from, to);
    cx.simulate_keystrokes("secondary-c");
    assert_eq!(
        clipboard(cx),
        Some(format!(
            "{}\nbrave world\n\n{}\nsecond",
            header(1),
            header(2)
        ))
    );
    assert!(has_selection(&h, cx), "copying keeps the selection");
    assert!(h.commands().is_empty(), "nothing goes to the core");
}

#[gpui::test]
fn copy_goes_to_the_composer_unless_the_timeline_has_the_selection(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![plain(1, "hello brave world")]);
    cx.simulate_input("черновик");
    cx.simulate_keystrokes("secondary-a secondary-c");
    assert_eq!(clipboard(cx), Some("черновик".into()));
    assert!(
        !has_selection(&h, cx),
        "Cmd+A in the composer selects its text"
    );

    drag_in(cx, msg!(1, "text"), 2., 9.);
    cx.simulate_keystrokes("secondary-c");
    assert_eq!(
        clipboard(cx),
        Some("llo bra".into()),
        "the selection, not the composer"
    );
    assert_eq!(composer_text(&h, cx), "черновик", "the draft is untouched");
    assert!(writes(&h).is_empty());

    click(cx, "composer-input");
    cx.simulate_keystrokes("secondary-a secondary-c");
    assert_eq!(
        clipboard(cx),
        Some("черновик".into()),
        "back to the composer"
    );
}

#[gpui::test]
fn copy_with_a_click_and_no_selection_writes_nothing(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![plain(1, "hello brave world")]);
    cx.write_to_clipboard(ClipboardItem::new_string("раньше".into()));
    let at = glyph_at(cx, msg!(1, "text"), 3., 0);
    press(cx, at, 1, Modifiers::none());
    release(cx, at);
    cx.simulate_keystrokes("secondary-c");
    assert_eq!(clipboard(cx), Some("раньше".into()));
}

#[gpui::test]
fn select_all_in_the_timeline_takes_every_message_with_text(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(
        &h,
        cx,
        vec![
            plain(1, "hello brave world"),
            voice_note(2),
            plain(3, "tail"),
        ],
    );
    let at = glyph_at(cx, msg!(1, "text"), 3., 0);
    press(cx, at, 1, Modifiers::none());
    release(cx, at);
    cx.simulate_keystrokes("secondary-a");
    assert_eq!(picked(&h, cx, 1), Some(0..17));
    assert_eq!(picked(&h, cx, 3), Some(0..4));
    cx.simulate_keystrokes("secondary-c");
    assert_eq!(
        clipboard(cx),
        Some(format!(
            "{}\nhello brave world\n\n{}\ntail",
            header(1),
            header(3)
        )),
        "the voice message has no text and contributes nothing"
    );
}

#[gpui::test]
fn the_quote_the_author_and_a_voice_card_are_not_selectable(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    let mut quoting = plain(1, "hello brave world");
    quoting.reply_to = Some(ReplyQuote {
        author: Some("BOB".into()),
        text: "quoted words".into(),
        timestamp: Some(ts(0)),
        partial: false,
    });
    open_with(&h, cx, vec![quoting, voice_note(2)]);
    for selector in [msg!(1, "reply"), msg!(1, "author"), msg!(2, "voice")] {
        let at = bounds(cx, selector)
            .unwrap_or_else(|| panic!("{selector} is not on screen"))
            .center();
        press(cx, at, 1, Modifiers::none());
        assert!(!dragging(&h, cx), "{selector} starts no selection");
        release(cx, at);
        assert!(!has_selection(&h, cx), "{selector}");
        // The author's name opens the author's card (UC 5.2); put it away for the next press.
        h.desktop.update(cx, |d, cx| d.close_user_card(cx));
    }
    assert!(
        !shown(cx, msg!(2, "text")),
        "a voice message has no text to select"
    );

    let at = glyph_at(cx, msg!(1, "text"), 3., 0);
    press(cx, at, 1, Modifiers::none());
    release(cx, at);
    cx.simulate_keystrokes("secondary-a secondary-c");
    let copied = clipboard(cx).expect("the text is copied");
    assert!(copied.contains("hello brave world"));
    assert!(!copied.contains("quoted words") && !copied.contains("BOB"));
}

#[gpui::test]
fn escape_clears_the_selection_after_the_menu_and_before_the_panel_and_the_reply(
    cx: &mut TestAppContext,
) {
    let (h, cx) = harness(cx);
    go_online(&h, cx);
    open_with(
        &h,
        cx,
        vec![plain(1, "hello brave world"), plain(2, "second line")],
    );
    choose_reply_to_2(cx);
    click(cx, "chat-header");
    assert!(info_open(&h, cx) && composer_reply(&h, cx).is_some());
    drag_in(cx, msg!(1, "text"), 2., 9.);
    right_click(cx, msg!(1));
    assert!(h.desktop.read_with(cx, |d, _| d.menu_is_open()));
    assert_eq!(
        picked(&h, cx, 1),
        Some(2..9),
        "a right click inside keeps it"
    );

    cx.simulate_keystrokes("escape");
    assert!(!h.desktop.read_with(cx, |d, _| d.menu_is_open()));
    assert!(has_selection(&h, cx), "the menu closes first");
    cx.simulate_keystrokes("escape");
    assert!(!has_selection(&h, cx), "then the selection");
    assert!(info_open(&h, cx) && composer_reply(&h, cx).is_some());
    cx.simulate_keystrokes("escape");
    assert!(
        !info_open(&h, cx) && composer_reply(&h, cx).is_some(),
        "then the panel"
    );
    cx.simulate_keystrokes("escape");
    assert!(composer_reply(&h, cx).is_none(), "the reply last");
}

#[gpui::test]
fn a_chat_switch_clears_the_selection(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![plain(1, "hello brave world")]);
    drag_in(cx, msg!(1, "text"), 2., 9.);
    assert!(has_selection(&h, cx));
    click(cx, row!("p"));
    assert!(!has_selection(&h, cx));
    click(cx, row!("g"));
    assert!(
        !has_selection(&h, cx),
        "it does not come back with the chat"
    );
}

#[gpui::test]
fn deleting_or_editing_an_end_message_drops_the_selection_even_for_the_same_length(
    cx: &mut TestAppContext,
) {
    let (h, cx) = harness(cx);
    open_with(
        &h,
        cx,
        vec![plain(1, "hello brave world"), plain(2, "second line")],
    );
    cx.write_to_clipboard(ClipboardItem::new_string("раньше".into()));

    drag_in(cx, msg!(2, "text"), 0., 6.);
    let edited = |i, body: &str| {
        let mut m = plain(i, body);
        m.edited = true;
        ClientEvent::MessageUpserted(m)
    };
    h.feed(cx, [edited(1, "hello brave there")]);
    assert_eq!(
        picked(&h, cx, 2),
        Some(0..6),
        "an edit of another message keeps it"
    );
    h.feed(cx, [edited(2, "second lines")]);
    assert!(!has_selection(&h, cx), "a longer text is another text");

    drag_in(cx, msg!(2, "text"), 0., 6.);
    h.feed(cx, [edited(2, "SECOND LINES")]);
    assert!(!has_selection(&h, cx), "so is one with the same length");
    cx.simulate_keystrokes("secondary-c");
    assert_eq!(
        clipboard(cx),
        Some("раньше".into()),
        "nothing stale is copied"
    );
    right_click(cx, msg!(2));
    assert_eq!(
        h.desktop.read_with(cx, |d, cx| d.menu_copy_label(cx)),
        Some("Скопировать текст"),
        "nor offered by the menu"
    );
    cx.simulate_keystrokes("escape");

    drag_in(cx, msg!(1, "text"), 2., 9.);
    h.feed(
        cx,
        [ClientEvent::MessageDeleted {
            chat: chat_g(),
            timestamp: ts(1),
        }],
    );
    assert!(
        !has_selection(&h, cx),
        "a deleted message takes its selection"
    );
}

#[gpui::test]
fn a_new_message_and_older_history_keep_the_selection(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(
        &h,
        cx,
        vec![plain(5, "hello brave world"), plain(6, "second line")],
    );
    drag_in(cx, msg!(5, "text"), 2., 9.);
    h.feed(cx, [ClientEvent::MessageUpserted(plain(7, "newest"))]);
    assert_eq!(picked(&h, cx, 5), Some(2..9), "a new incoming message");
    h.feed(
        cx,
        [history(
            "g",
            vec![plain(3, "old one"), plain(4, "old two")],
            true,
        )],
    );
    assert!(shown(cx, msg!(5, "text")));
    assert_eq!(
        picked(&h, cx, 5),
        Some(2..9),
        "older history loaded above it"
    );
}

#[gpui::test]
fn the_caret_follows_the_nearer_edge_of_a_glyph_also_around_a_line_break(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![plain(1, "ab\ncd")]);
    let glyph =
        |cx: &mut VisualTestContext, k: f32, line: usize| glyph_at(cx, msg!(1, "text"), k, line);
    let a = glyph(cx, 0., 0);
    assert_eq!(caret_from(&h, cx, 1, nudge(a, 2.)), 0);
    let b = glyph(cx, 1., 0);
    assert_eq!(
        caret_from(&h, cx, 1, nudge(b, 2.)),
        1,
        "left half of the last glyph of a line"
    );
    assert_eq!(
        caret_from(&h, cx, 1, nudge(b, 6.)),
        2,
        "its right half is the end of the line"
    );
    let c = glyph(cx, 0., 1);
    assert_eq!(
        caret_from(&h, cx, 1, nudge(c, 2.)),
        3,
        "left half of the first glyph after a break"
    );
    assert_eq!(
        caret_from(&h, cx, 1, nudge(c, 6.)),
        4,
        "its right half is past it"
    );
}

#[gpui::test]
fn the_caret_at_a_soft_wrap_belongs_to_the_line_the_pointer_is_on(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    let words = ["wwwwwwwww"; 12].join(" ");
    open_with(&h, cx, vec![plain(1, &words)]);
    let first = glyph_at(cx, msg!(1, "text"), 0., 1);
    let start = caret_from(&h, cx, 1, nudge(first, 2.));
    assert!(
        start > 0 && start.is_multiple_of(10),
        "the second line begins at a word: {start}"
    );
    assert_eq!(
        caret_from(&h, cx, 1, nudge(first, 6.)),
        start + 1,
        "right half of the first glyph of the wrapped line"
    );
    let last = glyph_at(cx, msg!(1, "text"), (start - 1) as f32, 0);
    assert_eq!(
        caret_from(&h, cx, 1, nudge(last, 2.)),
        start - 1,
        "left half of the last glyph of the line above"
    );
    assert_eq!(
        caret_from(&h, cx, 1, nudge(last, 6.)),
        start,
        "its right half is the wrap point, not the glyph after the line break"
    );
}

#[gpui::test]
fn a_drag_past_the_top_edge_scrolls_the_list_and_extends_to_older_messages(
    cx: &mut TestAppContext,
) {
    let (h, cx) = harness(cx);
    open_group(&h, cx);
    h.feed(cx, [chunk("g", 41..=100, false)]);
    h.commands();
    let start = h.list(cx).logical_scroll_top().item_ix;
    let from = glyph_at(cx, msg!(100, "text"), 3., 0);
    press(cx, from, 1, Modifiers::none());
    move_to(cx, point(px(300.), px(0.)));
    for _ in 0..40 {
        cx.executor().advance_clock(Duration::from_millis(16));
        cx.run_until_parked();
    }
    let scrolled = h.list(cx).logical_scroll_top().item_ix;
    assert!(
        scrolled < start,
        "the list scrolled up: {scrolled} < {start}"
    );
    let earliest = (41..=100)
        .find(|&i| picked(&h, cx, i).is_some())
        .expect("the selection reaches an older message");
    assert!(earliest < 100);

    release(cx, point(px(300.), px(0.)));
    let stopped = h.list(cx).logical_scroll_top();
    for _ in 0..10 {
        cx.executor().advance_clock(Duration::from_millis(16));
        cx.run_until_parked();
    }
    let after = h.list(cx).logical_scroll_top();
    assert_eq!(
        (after.item_ix, after.offset_in_item),
        (stopped.item_ix, stopped.offset_in_item),
        "the release stops it"
    );
}

#[gpui::test]
fn the_menu_copies_the_selection_for_a_message_it_touches_and_the_message_otherwise(
    cx: &mut TestAppContext,
) {
    let (h, cx) = harness(cx);
    open_with(
        &h,
        cx,
        vec![plain(1, "hello brave world"), plain(2, "second line")],
    );
    let label = |h: &Harness, cx: &mut VisualTestContext| {
        h.desktop.read_with(cx, |d, cx| d.menu_copy_label(cx))
    };

    // Inside the message: the selection, which stays.
    drag_in(cx, msg!(1, "text"), 2., 9.);
    right_click(cx, msg!(1));
    assert_eq!(label(&h, cx), Some("Скопировать выделенное"));
    click(cx, "menu-copy");
    assert_eq!(clipboard(cx), Some("llo bra".into()));
    assert_eq!(picked(&h, cx, 1), Some(2..9));

    // Across messages: the whole selection, from either of them.
    let from = glyph_at(cx, msg!(1, "text"), 6., 0);
    let to = glyph_at(cx, msg!(2, "text"), 6., 0);
    drag(cx, from, to);
    right_click(cx, msg!(2));
    assert_eq!(label(&h, cx), Some("Скопировать выделенное"));
    click(cx, "menu-copy");
    assert_eq!(
        clipboard(cx),
        Some(format!(
            "{}\nbrave world\n\n{}\nsecond",
            header(1),
            header(2)
        ))
    );
    assert!(has_selection(&h, cx));

    // A message the selection does not reach: the selection goes, the message is copied.
    drag_in(cx, msg!(1, "text"), 2., 9.);
    right_click(cx, msg!(2));
    assert!(!has_selection(&h, cx), "a right click elsewhere clears it");
    assert_eq!(label(&h, cx), Some("Скопировать текст"));
    click(cx, "menu-copy");
    assert_eq!(clipboard(cx), Some("second line".into()));
}

#[gpui::test]
fn editing_a_message_clears_the_selection(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![own("g", 1, "my words here")]);
    drag_in(cx, msg!(1, "text"), 3., 8.);
    right_click(cx, msg!(1));
    assert_eq!(picked(&h, cx, 1), Some(3..8));
    click(cx, "menu-edit");
    assert_eq!(
        h.desktop.read_with(cx, |d, _| d.composer_editing()),
        Some(ts(1))
    );
    assert!(!has_selection(&h, cx));
}

#[gpui::test]
fn a_dialog_over_the_chat_drops_the_selection(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![own("g", 1, "my words here")]);
    drag_in(cx, msg!(1, "text"), 3., 8.);
    right_click(cx, msg!(1));
    click(cx, "menu-delete");
    assert!(h.desktop.read_with(cx, |d, _| d.delete_is_pending()));
    assert!(!has_selection(&h, cx), "the confirmation covers the chat");
}

// ---- message selection (TS 3.7) ----
//
// Message mode is entered by the menu's «Выбрать» or by a click with the primary modifier (built by hand:
// `simulate_click` takes the modifiers, but a press and a release keep the gesture in one place).

fn marked(h: &Harness, cx: &mut VisualTestContext) -> Option<Vec<MessageTs>> {
    h.desktop.read_with(cx, |d, cx| d.marked_messages(cx))
}

fn in_mode(h: &Harness, cx: &mut VisualTestContext) -> bool {
    h.desktop.read_with(cx, |d, cx| d.in_mode(cx))
}

/// What the bar shows: the count and whether «Скопировать» and «Удалить» are enabled.
fn bar(h: &Harness, cx: &mut VisualTestContext) -> Option<(usize, bool, bool)> {
    h.desktop.read_with(cx, |d, cx| {
        d.bar_state(cx).map(|b| (b.count, b.can_copy, b.can_delete))
    })
}

fn click_with(cx: &mut VisualTestContext, selector: &'static str, modifiers: Modifiers) {
    let b = bounds(cx, selector).unwrap_or_else(|| panic!("{selector} is not on screen"));
    press(cx, b.center(), 1, modifiers);
    release(cx, b.center());
}

fn primary_click(cx: &mut VisualTestContext, selector: &'static str) {
    click_with(cx, selector, Modifiers::secondary_key());
}

fn shift_click(cx: &mut VisualTestContext, selector: &'static str) {
    click_with(cx, selector, Modifiers::shift());
}

fn deleted_commands(h: &Harness) -> Vec<MessageTs> {
    h.commands()
        .into_iter()
        .filter_map(|c| match c {
            Command::Delete { timestamp, .. } => Some(timestamp),
            _ => None,
        })
        .collect()
}

#[gpui::test]
fn a_primary_modifier_click_on_a_sent_message_enters_the_mode_with_it(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(
        &h,
        cx,
        vec![
            plain(1, "hello"),
            own("g", 2, "mine"),
            pending("g", 3, "p3", "queued"),
        ],
    );
    click(cx, msg!(1));
    assert!(!in_mode(&h, cx), "a plain click does not enter");
    primary_click(cx, msg!(3));
    assert!(!in_mode(&h, cx), "a pending message cannot be marked");

    primary_click(cx, msg!(1));
    assert_eq!(marked(&h, cx), Some(vec![1]));
    assert!(shown(cx, "selection-bar"));
    assert!(shown(cx, msg!(1, "check")) && shown(cx, msg!(1, "marked")));
    assert!(shown(cx, msg!(2, "check")) && !shown(cx, msg!(2, "marked")));
    assert!(
        !has_selection(&h, cx),
        "no text selection comes with the mode"
    );
    assert!(h.commands().is_empty(), "entering sends nothing");
}

#[gpui::test]
fn the_menu_entry_enters_the_mode_and_a_primary_click_on_text_starts_no_drag(
    cx: &mut TestAppContext,
) {
    let (h, cx) = harness(cx);
    open_with(
        &h,
        cx,
        vec![plain(1, "hello brave world"), plain(2, "second")],
    );
    drag_in(cx, msg!(1, "text"), 2., 9.);
    assert!(has_selection(&h, cx));
    right_click(cx, msg!(2));
    assert!(!has_selection(&h, cx));
    click(cx, "menu-select");
    assert_eq!(marked(&h, cx), Some(vec![2]));
    assert!(!h.desktop.read_with(cx, |d, _| d.menu_is_open()));

    cx.simulate_keystrokes("escape");
    assert!(!in_mode(&h, cx));
    let at = glyph_at(cx, msg!(1, "text"), 3., 0);
    press(cx, at, 1, Modifiers::secondary_key());
    assert!(
        !dragging(&h, cx),
        "the modifier makes the press the bubble's"
    );
    release(cx, at);
    assert_eq!(marked(&h, cx), Some(vec![1]));
}

#[gpui::test]
fn clicks_toggle_marks_and_the_last_one_off_leaves_the_mode(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(
        &h,
        cx,
        vec![
            plain(1, "one"),
            plain(2, "two"),
            voice_note(3),
            plain(4, "four"),
        ],
    );
    primary_click(cx, msg!(1));
    click(cx, msg!(3));
    assert_eq!(marked(&h, cx), Some(vec![1, 3]));
    click(cx, msg!(1));
    assert_eq!(marked(&h, cx), Some(vec![3]));
    assert!(!shown(cx, msg!(2, "marked")));
    click(cx, msg!(3));
    assert!(!in_mode(&h, cx), "the last one off leaves the mode");
    assert!(!has_selection(&h, cx) && !dragging(&h, cx));
    assert!(h.commands().is_empty());
}

#[gpui::test]
fn a_click_on_the_text_marks_and_never_selects_text(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(
        &h,
        cx,
        vec![plain(1, "hello brave world"), plain(2, "second")],
    );
    primary_click(cx, msg!(1));
    let at = glyph_at(cx, msg!(2, "text"), 3., 0);
    press(cx, at, 1, Modifiers::none());
    assert!(!dragging(&h, cx));
    let to = glyph_at(cx, msg!(2, "text"), 5., 0);
    move_to(cx, to);
    release(cx, at);
    assert_eq!(marked(&h, cx), Some(vec![1, 2]));
    assert!(!has_selection(&h, cx));
    // The second press of a double click is one more mark, not a word.
    let on = glyph_at(cx, msg!(1, "text"), 8., 0);
    press(cx, on, 2, Modifiers::none());
    release(cx, on);
    assert!(!has_selection(&h, cx));
    assert_eq!(marked(&h, cx), Some(vec![2]));
}

#[gpui::test]
fn shift_click_marks_the_range_over_the_messages_that_cannot_be_marked(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(
        &h,
        cx,
        vec![
            plain(1, "one"),
            plain(2, "two"),
            pending("g", 3, "p3", "queued"),
            plain(4, "four"),
            plain(5, "five"),
        ],
    );
    primary_click(cx, msg!(1));
    shift_click(cx, msg!(4));
    assert_eq!(marked(&h, cx), Some(vec![1, 2, 4]));
    shift_click(cx, msg!(5));
    assert_eq!(marked(&h, cx), Some(vec![1, 2, 4, 5]));
    click(cx, msg!(3));
    assert_eq!(
        marked(&h, cx),
        Some(vec![1, 2, 4, 5]),
        "a pending message does nothing"
    );
}

#[gpui::test]
fn a_click_on_a_picture_or_a_reaction_chip_marks_and_opens_and_sends_nothing(
    cx: &mut TestAppContext,
) {
    let (h, cx) = harness(cx);
    open_with(
        &h,
        cx,
        vec![
            plain(1, "text"),
            pictures(2),
            reacted(3, &[(LIKE, 3)], None),
        ],
    );
    primary_click(cx, msg!(1));
    h.commands();
    click(cx, CELLS[0]);
    assert_eq!(marked(&h, cx), Some(vec![1, 2]));
    assert_eq!(viewer_at(&h, cx), None, "the picture does not open");
    click(cx, msg!(3, "reaction-100102"));
    assert_eq!(marked(&h, cx), Some(vec![1, 2, 3]));
    assert!(
        h.commands().is_empty(),
        "no reaction, no download, nothing for the core"
    );
    assert_eq!(reactions_in_store(&h, cx, 3).mine, None);
}

#[gpui::test]
fn a_primary_click_on_a_picture_enters_the_mode_and_opens_no_viewer(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![plain(1, "text"), pictures(2)]);
    primary_click(cx, CELLS[1]);
    assert_eq!(marked(&h, cx), Some(vec![2]));
    assert_eq!(viewer_at(&h, cx), None);
}

#[gpui::test]
fn a_right_click_does_nothing_in_the_mode(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![plain(1, "one"), plain(2, "two")]);
    primary_click(cx, msg!(1));
    right_click(cx, msg!(2));
    assert!(!h.desktop.read_with(cx, |d, _| d.menu_is_open()));
    assert_eq!(marked(&h, cx), Some(vec![1]));
}

#[gpui::test]
fn select_all_marks_the_eligible_messages_and_a_chat_switch_leaves(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(
        &h,
        cx,
        vec![
            plain(1, "one"),
            pending("g", 2, "p2", "queued"),
            failed("g", 3, "p3", "refused", "нет"),
            voice_note(4),
            plain(5, "five"),
        ],
    );
    primary_click(cx, msg!(1));
    cx.simulate_keystrokes("secondary-a");
    assert_eq!(marked(&h, cx), Some(vec![1, 4, 5]));
    assert_eq!(bar(&h, cx).map(|b| b.0), Some(3));
    assert!(!has_selection(&h, cx), "no text selected by it");

    click(cx, row!("p"));
    assert!(!in_mode(&h, cx), "a chat switch leaves the mode");
    click(cx, row!("g"));
    assert!(!in_mode(&h, cx), "it does not come back with the chat");
    assert!(
        h.commands()
            .iter()
            .all(|c| !matches!(c, Command::Delete { .. }))
    );
}

#[gpui::test]
fn the_bar_counts_the_marks_and_disables_what_the_set_does_not_allow(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(
        &h,
        cx,
        vec![
            own("g", 1, "mine"),
            plain(2, "theirs"),
            voice_note(3),
            own("g", 4, "also mine"),
        ],
    );
    primary_click(cx, msg!(1));
    assert_eq!(bar(&h, cx), Some((1, true, true)));
    for part in [
        "selection-bar",
        "selection-count",
        "selection-copy",
        "selection-delete",
        "selection-cancel",
    ] {
        assert!(shown(cx, part), "{part} is on screen");
    }
    click(cx, msg!(4));
    assert_eq!(bar(&h, cx), Some((2, true, true)));
    click(cx, msg!(2));
    assert_eq!(
        bar(&h, cx),
        Some((3, true, false)),
        "a foreign message forbids the delete"
    );
    click(cx, "selection-delete");
    assert!(
        !h.desktop.read_with(cx, |d, _| d.delete_is_pending()),
        "the disabled button does nothing"
    );
    click(cx, msg!(3));
    click(cx, msg!(1));
    click(cx, msg!(4));
    click(cx, msg!(2));
    assert_eq!(
        bar(&h, cx),
        Some((1, false, false)),
        "a lone voice message: nothing to copy, not the user's"
    );
    click(cx, "selection-copy");
    assert_eq!(clipboard(cx), None, "the disabled copy writes nothing");
    assert!(in_mode(&h, cx));
}

#[gpui::test]
fn the_copy_button_puts_the_marked_text_on_the_clipboard_and_keeps_the_mode(
    cx: &mut TestAppContext,
) {
    let (h, cx) = harness(cx);
    open_with(
        &h,
        cx,
        vec![
            plain(1, "first words"),
            voice_note(2),
            plain(3, "skipped"),
            plain(4, "last line\nsecond"),
        ],
    );
    primary_click(cx, msg!(4));
    click(cx, msg!(1));
    click(cx, msg!(2));
    click(cx, "selection-copy");
    assert_eq!(
        clipboard(cx),
        Some(format!(
            "{}\nfirst words\n\n{}\nlast line\nsecond",
            header(1),
            header(4)
        )),
        "a header per message in timeline order, the voice message adds nothing"
    );
    assert_eq!(marked(&h, cx), Some(vec![1, 2, 4]), "the mode stays");

    click(cx, msg!(1));
    click(cx, msg!(2));
    click(cx, "selection-copy");
    assert_eq!(
        clipboard(cx),
        Some("last line\nsecond".into()),
        "one is bare"
    );

    cx.simulate_keystrokes("secondary-a");
    cx.simulate_keystrokes("secondary-c");
    assert!(
        clipboard(cx).is_some_and(|text| text.contains(&header(3))),
        "Cmd+C copies the marked messages too"
    );
    assert!(h.commands().is_empty());
}

#[gpui::test]
fn the_composer_and_its_draft_survive_the_mode_and_escape_leaves_it_before_the_panel(
    cx: &mut TestAppContext,
) {
    let (h, cx) = harness(cx);
    go_online(&h, cx);
    open_with(&h, cx, vec![plain(1, "one"), plain(2, "two")]);
    cx.simulate_input("черновик");
    click(cx, "chat-header");
    assert!(info_open(&h, cx));
    primary_click(cx, msg!(1));
    assert!(in_mode(&h, cx));

    cx.simulate_keystrokes("escape");
    assert!(!in_mode(&h, cx), "the mode first");
    assert!(info_open(&h, cx), "then the panel");
    assert_eq!(composer_text(&h, cx), "черновик", "the draft is intact");
    assert!(!has_selection(&h, cx));
    cx.simulate_keystrokes("escape");
    assert!(!info_open(&h, cx));

    primary_click(cx, msg!(2));
    click(cx, "selection-cancel");
    assert!(!in_mode(&h, cx), "the cross leaves the mode");
    assert_eq!(composer_text(&h, cx), "черновик");
}

#[gpui::test]
fn the_menu_offers_select_for_sent_messages_only(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    let mut gone = own("g", 4, "gone");
    gone.body = MessageBody::Deleted;
    open_with(
        &h,
        cx,
        vec![
            plain(1, "sent"),
            pending("g", 2, "p2", "queued"),
            failed("g", 3, "p3", "refused", "нет"),
            gone,
        ],
    );
    // The entries of the menus that open for a pending, a failed and a deleted message: a menu entry is
    // never removed from the debug map once painted, so these come before the sent message's menu.
    for i in [msg!(2), msg!(3), msg!(4)] {
        right_click(cx, i);
        cx.simulate_keystrokes("escape");
    }
    assert!(!shown(cx, "menu-select"));
    primary_click(cx, msg!(2));
    primary_click(cx, msg!(3));
    primary_click(cx, msg!(4));
    assert!(
        !in_mode(&h, cx),
        "the modifier click cannot enter on them either"
    );

    right_click(cx, msg!(1));
    assert!(shown(cx, "menu-select"));
}

#[gpui::test]
fn deleting_three_own_messages_sends_three_deletes_in_order_and_one_refusal_leaves_its_message(
    cx: &mut TestAppContext,
) {
    let (h, cx) = harness(cx);
    open_with(
        &h,
        cx,
        vec![
            own("g", 1, "first"),
            own("g", 2, "second"),
            own("g", 3, "third"),
            plain(4, "theirs"),
        ],
    );
    primary_click(cx, msg!(3));
    shift_click(cx, msg!(1));
    assert_eq!(marked(&h, cx), Some(vec![1, 2, 3]));
    click(cx, "selection-delete");
    assert!(shown(cx, "delete-dialog"));
    assert!(h.commands().is_empty(), "confirmation first");

    // Cancelling keeps the marks.
    click(cx, "cancel-delete");
    assert!(!h.desktop.read_with(cx, |d, _| d.delete_is_pending()));
    assert_eq!(marked(&h, cx), Some(vec![1, 2, 3]));
    assert!(h.commands().is_empty());
    // So does Escape on the dialog.
    click(cx, "selection-delete");
    cx.simulate_keystrokes("escape");
    assert!(!h.desktop.read_with(cx, |d, _| d.delete_is_pending()));
    assert_eq!(marked(&h, cx), Some(vec![1, 2, 3]));

    click(cx, "selection-delete");
    click(cx, "confirm-delete");
    assert_eq!(
        h.commands(),
        [1, 2, 3].map(|i| Command::Delete {
            chat: chat_g(),
            timestamp: ts(i),
        })
    );
    assert!(!in_mode(&h, cx), "confirming closes the mode");
    assert!(!h.desktop.read_with(cx, |d, _| d.delete_is_pending()));

    // The server deletes two and refuses one: that message stays, the reason shows.
    h.feed(
        cx,
        [
            ClientEvent::MessageDeleted {
                chat: chat_g(),
                timestamp: ts(1),
            },
            ClientEvent::ActionFailed {
                chat: chat_g(),
                reason: "слишком поздно".into(),
            },
            ClientEvent::MessageDeleted {
                chat: chat_g(),
                timestamp: ts(3),
            },
        ],
    );
    assert!(shown(cx, msg!(1, "deleted")) && shown(cx, msg!(3, "deleted")));
    assert!(!shown(cx, msg!(2, "deleted")));
    let second = h.store.read_with(cx, |s, _| {
        s.timeline(&chat_g())
            .unwrap()
            .messages
            .iter()
            .find(|m| m.timestamp == ts(2))
            .map(|m| m.body.clone())
    });
    assert_eq!(second, Some(MessageBody::Text("second".into())));
    assert!(shown(cx, "toast"));
}

#[gpui::test]
fn a_single_message_set_asks_the_single_question_and_the_menu_delete_is_unchanged(
    cx: &mut TestAppContext,
) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![own("g", 1, "mine"), own("g", 2, "also")]);
    primary_click(cx, msg!(1));
    click(cx, "selection-delete");
    click(cx, "confirm-delete");
    assert_eq!(deleted_commands(&h), [ts(1)]);
    assert!(!in_mode(&h, cx));

    right_click(cx, msg!(2));
    click(cx, "menu-delete");
    click(cx, "confirm-delete");
    assert_eq!(deleted_commands(&h), [ts(2)]);
}

#[gpui::test]
fn entering_the_mode_changes_neither_the_wrapping_nor_the_height_of_a_row(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    cx.simulate_resize(size(px(850.), px(1400.)));
    let long = "очень длинное сообщение которое переносится на несколько строк ".repeat(5);
    open_with(
        &h,
        cx,
        vec![
            plain(1, "short"),
            plain(2, &long),
            own("g", 3, &long),
            plain(4, "short"),
        ],
    );
    let sizes = |cx: &mut VisualTestContext| {
        [msg!(1), msg!(2), msg!(3), msg!(4)].map(|selector| {
            bounds(cx, selector)
                .unwrap_or_else(|| panic!("{selector} is not on screen"))
                .size
        })
    };
    let before = sizes(cx);
    assert!(
        before[1].height > before[0].height * 2.0,
        "the long messages wrap"
    );

    primary_click(cx, msg!(1));
    assert!(in_mode(&h, cx));
    assert_eq!(sizes(cx), before, "the mode keeps every bubble's size");
}

// ---- quotes (TS 2.7) ----

fn fragment_target(i: i64, text: &str) -> ReplyTarget {
    ReplyTarget {
        timestamp: ts(i),
        author: Some("ALICE".into()),
        text: text.into(),
        partial: true,
    }
}

fn whole_target(i: i64, text: &str) -> ReplyTarget {
    ReplyTarget {
        partial: false,
        ..fragment_target(i, text)
    }
}

/// An own reply to message 1 whose quote block holds `quote`.
fn reply_with(i: i64, quote: &str, partial: bool) -> Message {
    let mut m = own("g", i, "ответ");
    m.reply_to = Some(ReplyQuote {
        author: Some("ALICE".into()),
        text: quote.into(),
        timestamp: Some(ts(1)),
        partial,
    });
    m
}

fn select_paragraph(cx: &mut VisualTestContext, selector: &'static str, glyph: f32, line: usize) {
    let at = glyph_at(cx, selector, glyph, line);
    press(cx, at, 3, Modifiers::none());
    release(cx, at);
}

/// Right click on message `selector`, choose «Цитировать».
fn choose_quote(cx: &mut VisualTestContext, selector: &'static str) {
    right_click(cx, selector);
    click(cx, "menu-quote");
}

fn quote_height(cx: &mut VisualTestContext, selector: &'static str) -> Pixels {
    bounds(cx, selector)
        .unwrap_or_else(|| panic!("{selector} is not on screen"))
        .size
        .height
}

// A debug selector is never forgotten by the window it was drawn in, so a test that asserts that an entry
// or a bar is absent does so in a window of its own where it was never shown.

#[gpui::test]
fn quote_is_offered_before_reply_for_a_selection_inside_one_message(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![plain(1, "hello brave world")]);
    drag_in(cx, msg!(1, "text"), 2., 9.);
    right_click(cx, msg!(1));
    assert!(shown(cx, "menu-quote"));
    assert!(y(cx, "menu-quote") < y(cx, "menu-reply"), "before Reply");
}

#[gpui::test]
fn quote_is_not_offered_without_a_selection(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![plain(1, "hello brave world")]);
    right_click(cx, msg!(1));
    assert!(shown(cx, "menu-reply") && !shown(cx, "menu-quote"));
}

#[gpui::test]
fn quote_is_not_offered_for_a_blank_selection(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![plain(1, "second   line")]);
    drag_in(cx, msg!(1, "text"), 7., 8.);
    assert_eq!(picked(&h, cx, 1), Some(7..8));
    right_click(cx, msg!(1));
    assert!(shown(cx, "menu-reply") && !shown(cx, "menu-quote"));
}

#[gpui::test]
fn quote_is_not_offered_for_a_selection_over_two_messages(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(
        &h,
        cx,
        vec![plain(1, "hello brave world"), plain(2, "second line")],
    );
    let from = glyph_at(cx, msg!(1, "text"), 6., 0);
    let to = glyph_at(cx, msg!(2, "text"), 6., 0);
    drag(cx, from, to);
    right_click(cx, msg!(2));
    assert!(shown(cx, "menu-reply") && !shown(cx, "menu-quote"));
}

#[gpui::test]
fn quote_is_not_offered_for_a_message_that_cannot_be_replied_to(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![failed("g", 1, "p-1", "unsent text", "нет")]);
    drag_in(cx, msg!(1, "text"), 1., 4.);
    right_click(cx, msg!(1));
    assert!(shown(cx, "menu-copy"));
    assert!(!shown(cx, "menu-reply") && !shown(cx, "menu-quote"));
}

#[gpui::test]
fn choosing_quote_sets_the_fragment_target_and_sends_it_uncut(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![plain(1, "hello brave world")]);
    drag_in(cx, msg!(1, "text"), 2., 9.);
    choose_quote(cx, msg!(1));
    assert_eq!(composer_reply(&h, cx), Some(fragment_target(1, "llo bra")));
    assert!(!has_selection(&h, cx), "the selection is cleared");
    assert!(shown(cx, "reply-bar") && shown(cx, "reply-bar-quote"));
    cx.simulate_input("ответ");
    cx.simulate_keystrokes("enter");
    assert_eq!(
        writes(&h),
        [send_command("ответ", Some(fragment_target(1, "llo bra")))],
        "one send, the focus was the composer's"
    );
}

#[gpui::test]
fn reply_is_a_whole_message_reply_with_no_fragment_bar(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![plain(1, "hello brave world")]);
    right_click(cx, msg!(1));
    click(cx, "menu-reply");
    assert_eq!(
        composer_reply(&h, cx),
        Some(whole_target(1, "hello brave world"))
    );
    assert!(shown(cx, "reply-bar") && !shown(cx, "reply-bar-quote"));
    cx.simulate_input("просто");
    cx.simulate_keystrokes("enter");
    assert_eq!(
        writes(&h),
        [send_command(
            "просто",
            Some(whole_target(1, "hello brave world"))
        )]
    );
}

#[gpui::test]
fn a_whole_text_selection_is_a_whole_message_reply_also_above_200_characters(
    cx: &mut TestAppContext,
) {
    let (h, cx) = harness(cx);
    let long = "x".repeat(250);
    open_with(&h, cx, vec![plain(1, "hello brave world"), plain(2, &long)]);
    select_paragraph(cx, msg!(1, "text"), 3., 0);
    choose_quote(cx, msg!(1));
    assert_eq!(
        composer_reply(&h, cx),
        Some(whole_target(1, "hello brave world"))
    );
    assert!(!shown(cx, "reply-bar-quote"));

    select_paragraph(cx, msg!(2, "text"), 3., 0);
    choose_quote(cx, msg!(2));
    assert_eq!(
        composer_reply(&h, cx),
        Some(whole_target(2, &"x".repeat(200))),
        "the display line is cut, nothing of it is sent"
    );
    cx.simulate_input("ответ");
    cx.simulate_keystrokes("enter");
    assert_eq!(
        writes(&h),
        [send_command(
            "ответ",
            Some(whole_target(2, &"x".repeat(200)))
        )]
    );
}

#[gpui::test]
fn a_long_fragment_is_kept_whole_and_the_first_200_characters_of_a_longer_text_are_a_fragment(
    cx: &mut TestAppContext,
) {
    let (h, cx) = harness(cx);
    let first_200 = "a".repeat(200);
    let first_300 = "b".repeat(300);
    open_with(
        &h,
        cx,
        vec![
            plain(1, &format!("{first_200}\nхвост")),
            plain(2, &format!("{first_300}\nхвост")),
        ],
    );
    select_paragraph(cx, msg!(1, "text"), 3., 0);
    choose_quote(cx, msg!(1));
    assert_eq!(composer_reply(&h, cx), Some(fragment_target(1, &first_200)));

    select_paragraph(cx, msg!(2, "text"), 3., 0);
    choose_quote(cx, msg!(2));
    assert_eq!(composer_reply(&h, cx), Some(fragment_target(2, &first_300)));
    cx.simulate_input("ответ");
    cx.simulate_keystrokes("enter");
    assert_eq!(
        writes(&h),
        [send_command("ответ", Some(fragment_target(2, &first_300)))],
        "300 characters go out uncut"
    );
}

#[gpui::test]
fn a_quoted_selection_is_trimmed_and_keeps_its_inner_line_breaks(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(
        &h,
        cx,
        vec![plain(1, "   padded   \nsecond"), plain(2, "one\ntwo words")],
    );
    select_paragraph(cx, msg!(1, "text"), 4., 0);
    choose_quote(cx, msg!(1));
    assert_eq!(composer_reply(&h, cx), Some(fragment_target(1, "padded")));

    let from = glyph_at(cx, msg!(2, "text"), 1., 0);
    let to = glyph_at(cx, msg!(2, "text"), 2., 1);
    drag(cx, from, to);
    choose_quote(cx, msg!(2));
    assert_eq!(composer_reply(&h, cx), Some(fragment_target(2, "ne\ntw")));
}

#[gpui::test]
fn a_quote_bar_with_an_empty_composer_sends_nothing_and_escape_cancels_it(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![plain(1, "hello brave world")]);
    let bare = bounds(cx, "composer").expect("the composer").size.height;
    drag_in(cx, msg!(1, "text"), 2., 9.);
    choose_quote(cx, msg!(1));
    cx.simulate_keystrokes("enter");
    assert_eq!(writes(&h), [], "a send needs own text");
    assert_eq!(composer_reply(&h, cx), Some(fragment_target(1, "llo bra")));
    assert!(shown(cx, "reply-bar-quote"));
    assert!(
        bounds(cx, "composer").expect("the composer").size.height > bare,
        "the quote bar makes the composer taller"
    );

    cx.simulate_keystrokes("escape");
    assert_eq!(composer_reply(&h, cx), None);
    // Debug bounds of an element that is no longer drawn stay in a frame that was painted with it, so
    // the bar's absence shows in the composer, drawn in every frame, being as tall as before.
    assert_eq!(
        bounds(cx, "composer").expect("the composer").size.height,
        bare
    );
    assert_eq!(writes(&h), [], "cancelling sends nothing");
}

#[gpui::test]
fn a_quote_cancels_edit_mode_like_a_reply_does(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(
        &h,
        cx,
        vec![plain(1, "hello brave world"), own("g", 2, "старый")],
    );
    right_click(cx, msg!(2));
    click(cx, "menu-edit");
    assert_eq!(
        h.desktop.read_with(cx, |d, _| d.composer_editing()),
        Some(ts(2))
    );
    drag_in(cx, msg!(1, "text"), 2., 9.);
    choose_quote(cx, msg!(1));
    assert_eq!(h.desktop.read_with(cx, |d, _| d.composer_editing()), None);
    assert_eq!(
        composer_text(&h, cx),
        "",
        "the draft before the edit is back"
    );
    assert_eq!(composer_reply(&h, cx), Some(fragment_target(1, "llo bra")));
}

#[gpui::test]
fn a_draft_keeps_the_fragment_across_a_chat_switch_and_a_restart(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![plain(1, "hello brave world")]);
    drag_in(cx, msg!(1, "text"), 2., 9.);
    choose_quote(cx, msg!(1));
    cx.simulate_input("черновик");
    click(cx, row!("p"));
    let saved = Draft {
        chat: chat_g(),
        text: "черновик".into(),
        reply_to: Some(fragment_target(1, "llo bra")),
    };
    assert!(h.commands().contains(&Command::SaveDraft(saved.clone())));
    assert_eq!(composer_reply(&h, cx), None);
    click(cx, row!("g"));
    assert_eq!(composer_text(&h, cx), "черновик");
    assert_eq!(composer_reply(&h, cx), Some(fragment_target(1, "llo bra")));

    // A restart: the stored draft comes back from the cache with its flag.
    let events = vec![
        ClientEvent::ChatsReplaced(vec![chat("g", ChatKind::Group, "Команда", Some(1))]),
        ClientEvent::Drafts(vec![saved]),
    ];
    let (h, cx) = harness_with(cx, events, |_, _| {});
    click(cx, row!("g"));
    assert_eq!(composer_reply(&h, cx), Some(fragment_target(1, "llo bra")));
    assert!(shown(cx, "reply-bar-quote"));
}

#[gpui::test]
fn a_refused_send_puts_the_fragment_target_back_with_its_flag(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![plain(1, "hello brave world")]);
    h.feed(cx, [refused("ответ", Some(fragment_target(1, "llo bra")))]);
    assert_eq!(composer_text(&h, cx), "ответ");
    assert_eq!(composer_reply(&h, cx), Some(fragment_target(1, "llo bra")));
    assert!(shown(cx, "reply-bar-quote"));
}

#[gpui::test]
fn a_fragment_reply_shows_up_to_three_lines_and_a_whole_reply_one(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    cx.simulate_resize(size(px(850.), px(1400.)));
    let long = "очень длинная цитата целого сообщения ".repeat(12);
    open_with(
        &h,
        cx,
        vec![
            plain(1, "original"),
            reply_with(2, "one\ntwo\nthree\nfour\nfive", true),
            reply_with(3, "one\ntwo\nthree", true),
            reply_with(4, "one", true),
            reply_with(5, &long, false),
            reply_with(6, "\n\n  one  \n", true),
        ],
    );
    let block = |cx: &mut VisualTestContext, i: i64| -> Pixels {
        let selector = match i {
            2 => msg!(2, "reply"),
            3 => msg!(3, "reply"),
            4 => msg!(4, "reply"),
            5 => msg!(5, "reply"),
            _ => msg!(6, "reply"),
        };
        quote_height(cx, selector)
    };
    let (five_lines, three_lines, one_line, whole, padded) = (
        block(cx, 2),
        block(cx, 3),
        block(cx, 4),
        block(cx, 5),
        block(cx, 6),
    );
    assert_eq!(five_lines, three_lines, "cut at three lines");
    assert!(three_lines > one_line, "three lines are taller than one");
    assert_eq!(whole, one_line, "a whole-message reply is one line");
    assert_eq!(
        padded, one_line,
        "padding and blank lines are shown trimmed"
    );
    for selector in [
        msg!(2, "reply-fragment"),
        msg!(3, "reply-fragment"),
        msg!(4, "reply-fragment"),
        msg!(6, "reply-fragment"),
    ] {
        assert!(shown(cx, selector), "{selector}");
    }
    assert!(!shown(cx, msg!(5, "reply-fragment")));
}

// ---- text ellipsis (ELL 1.4) ----

fn block_width(cx: &mut VisualTestContext, selector: &'static str) -> Pixels {
    bounds(cx, selector)
        .unwrap_or_else(|| panic!("{selector} is not on screen"))
        .size
        .width
}

#[gpui::test]
fn a_whole_reply_to_a_multi_line_message_quotes_one_text_row_at_every_size(
    cx: &mut TestAppContext,
) {
    let (h, cx) = harness(cx);
    cx.simulate_resize(size(px(850.), px(1400.)));
    let first = "первая строка длинной цитаты ".repeat(6);
    open_with(
        &h,
        cx,
        vec![
            plain(1, "original"),
            reply_with(2, "short\nmore text", false),
            reply_with(3, "short more text", false),
            reply_with(4, &format!("{first}\nвторая строка"), false),
            reply_with(5, &format!("{first} вторая строка"), false),
        ],
    );
    let heights = |cx: &mut VisualTestContext| {
        [2, 3, 4, 5].map(|i| {
            let selector = match i {
                2 => msg!(2, "reply"),
                3 => msg!(3, "reply"),
                4 => msg!(4, "reply"),
                _ => msg!(5, "reply"),
            };
            quote_height(cx, selector)
        })
    };
    let wide = heights(cx);
    let width_wide = block_width(cx, msg!(5, "reply"));
    cx.simulate_resize(size(px(560.), px(1400.)));
    let narrow = heights(cx);
    assert!(
        block_width(cx, msg!(5, "reply")) < width_wide,
        "the narrowed window shrinks the block"
    );
    for height in wide.into_iter().chain(narrow) {
        assert!(
            (height - wide[1]).abs() <= px(1.),
            "a line break in the quoted message reads as a space, one author row and one text row at \
             every size: {wide:?} / {narrow:?}"
        );
    }
}

#[gpui::test]
fn a_long_quote_and_a_long_author_keep_the_block_to_two_rows_inside_its_width(
    cx: &mut TestAppContext,
) {
    let (h, cx) = harness(cx);
    cx.simulate_resize(size(px(850.), px(1400.)));
    let long = "очень длинная цитата целого сообщения ".repeat(12);
    let mut long_both = reply_with(3, &long, false);
    long_both.reply_to.as_mut().unwrap().author = Some("Очень длинное имя автора ".repeat(8));
    open_with(
        &h,
        cx,
        vec![
            plain(1, "original"),
            reply_with(2, "short", false),
            long_both,
        ],
    );
    for window in [850., 560.] {
        cx.simulate_resize(size(px(window), px(1400.)));
        let (short, long) = (
            quote_height(cx, msg!(2, "reply")),
            quote_height(cx, msg!(3, "reply")),
        );
        assert!(
            (long - short).abs() <= px(1.),
            "at {window}: a short original is one text row and a long one does not wrap: {short:?} / {long:?}"
        );
        let width = block_width(cx, msg!(3, "reply"));
        assert!(
            width <= px(300.5),
            "at {window}: the block is no wider than its max_w: {width:?}"
        );
    }
}

/// What the ellipsis element painted inside one region: (text, kept, box width, painted width) each.
type Inside = Vec<(String, String, f32, f32)>;

/// Resize to `window` and check everything the ellipsis element recorded in that frame: the runs of each
/// entry belong to its kept text, each kept text is a cut of its own, a box of at least `…` holds what is
/// painted and a cut text ends with `…`. Returns the texts painted inside `region` (text, kept, box width,
/// painted width), which must be exactly the `author` and the `quote`, and whether the `quote` was measured
/// at two definite widths, the first narrower, in one frame (the other texts of the window do not count).
fn ellipsis_at(
    cx: &mut VisualTestContext,
    region: &'static str,
    window: f32,
    author: &str,
    quote: &str,
) -> (Inside, bool) {
    let texts = [author, quote];
    use crate::widgets::painted::{self, Entry, frames, is_cut_of};
    painted::clear();
    cx.simulate_resize(size(px(window), px(1400.)));
    let entries = painted::take();
    assert!(
        !entries.is_empty(),
        "the texts are painted through the ellipsis element (window {window})"
    );
    let region = bounds(cx, region).unwrap_or_else(|| panic!("{region} is not on screen"));
    let mut widened = false;
    let mut inside = Vec::new();
    for frame in frames(entries) {
        let mut seen: std::collections::HashMap<String, Vec<f32>> = Default::default();
        inside.clear();
        for entry in &frame {
            assert_eq!(
                entry.runs_len(),
                entry.kept().len(),
                "the runs belong to the kept text: {entry:?}"
            );
            assert!(is_cut_of(entry.kept(), entry.of()), "a cut: {entry:?}");
            match entry {
                Entry::Measured {
                    of, width: Some(w), ..
                } if of == quote => {
                    let earlier = seen.entry(of.clone()).or_default();
                    widened |= earlier.iter().any(|e| *e < f32::from(*w));
                    earlier.push(f32::from(*w));
                }
                Entry::Measured { .. } => {}
                Entry::Painted {
                    of,
                    bounds,
                    clip,
                    kept,
                    width,
                    ..
                } => {
                    // Whatever the line's width, the clip it is painted through is its cell.
                    assert!(
                        clip.left() >= bounds.left() - px(0.5)
                            && clip.right() <= bounds.right() + px(0.5),
                        "the text is clipped by its cell: {entry:?}"
                    );
                    if bounds.size.width >= px(8.) {
                        assert!(
                            *width <= bounds.size.width,
                            "painted inside its box: {entry:?}"
                        );
                        assert!(
                            kept == of || kept.ends_with('…'),
                            "a cut text ends with `…`: {entry:?}"
                        );
                    }
                    if region.contains(&bounds.origin) {
                        inside.push((
                            of.clone(),
                            kept.clone(),
                            f32::from(bounds.size.width),
                            f32::from(*width),
                        ));
                    }
                }
            }
        }
        let mut found: Vec<&str> = inside.iter().map(|(of, ..)| of.as_str()).collect();
        found.sort_unstable();
        let mut want = texts.to_vec();
        want.sort_unstable();
        assert_eq!(
            found, want,
            "the region paints exactly its texts (window {window})"
        );
    }
    (inside, widened)
}

/// The kept text of `of` in each frame of `runs` (one per window): a wider box never keeps less, equal boxes
/// keep the same, and a box of 100 px or more over another keeps strictly more of a text that is cut.
#[track_caller]
fn assert_cut_follows_the_box(runs: &[Inside], of: &str) {
    let cuts: Vec<(f32, &str)> = runs
        .iter()
        .map(|texts| {
            let (_, kept, room, _) = texts.iter().find(|t| t.0 == of).expect("the text");
            (*room, kept.as_str())
        })
        .collect();
    for (room_a, a) in &cuts {
        for (room_b, b) in &cuts {
            if room_a == room_b {
                assert_eq!(a, b, "equal boxes, equal text: {cuts:?}");
            } else if room_a < room_b {
                assert!(
                    a.chars().count() <= b.chars().count(),
                    "a wider box never shows less: {cuts:?}"
                );
                if room_b - room_a >= 100. {
                    assert!(
                        a.chars().count() < b.chars().count(),
                        "the cut follows the box: {cuts:?}"
                    );
                }
            }
        }
    }
}

/// The reply bar over the composer with `author` and `quote`, at each of `windows`: what the ellipsis element
/// painted inside the bar, the bar's size and the close control's offset in the bar and size.
fn reply_bar_run(
    cx: &mut TestAppContext,
    author: &str,
    quote: &str,
    windows: &[f32],
) -> (Vec<Inside>, Vec<[f32; 6]>) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![plain(1, "original")]);
    let target = ReplyTarget {
        author: Some(author.into()),
        ..whole_target(1, quote)
    };
    h.feed(cx, [refused("ответ", Some(target))]);
    assert!(shown(cx, "reply-bar"), "the bar is open");
    let (mut texts, mut geometry) = (Vec::new(), Vec::new());
    for window in windows {
        let (inside, _) = ellipsis_at(cx, "reply-bar", *window, author, quote);
        texts.push(inside);
        let bar = bounds(cx, "reply-bar").expect("the bar");
        let close = bounds(cx, "reply-bar-close").expect("the close control");
        geometry.push([
            f32::from(bar.size.width),
            f32::from(bar.size.height),
            f32::from(close.origin.x - bar.origin.x),
            f32::from(close.origin.y - bar.origin.y),
            f32::from(close.size.width),
            f32::from(close.size.height),
        ]);
    }
    (texts, geometry)
}

#[gpui::test]
fn the_reply_bar_cuts_a_long_multi_byte_quote_on_fresh_runs_at_every_measure(
    cx: &mut TestAppContext,
) {
    let author = "Очень длинное имя автора сообщения "
        .repeat(8)
        .trim_end()
        .to_string();
    let quote = "очень длинная цитата целого сообщения "
        .repeat(12)
        .trim_end()
        .to_string();
    let windows = [1200., 560., 400., 1200.];
    let (texts, geometry) = reply_bar_run(cx, &author, &quote, &windows);
    // The premise. In the bar's own tree (a `flex_1 min_w_0` column in a `flex` bar) the quote is measured
    // once, at the width of its box, in a frame: it is not measured at two definite widths in one frame as
    // the shapes of `widgets` and the whole-reply block are. What the bar gives is the sizes it is cut for,
    // each from the original text: the box takes at least three different widths over the windows.
    let mut rooms: Vec<f32> = texts
        .iter()
        .map(|inside| inside.iter().find(|t| t.0 == quote).expect("the quote").2)
        .collect();
    rooms.sort_by(f32::total_cmp);
    rooms.dedup();
    assert!(
        rooms.len() >= 3,
        "the quote's box takes at least three widths over the windows: {rooms:?}"
    );
    for of in [&author, &quote] {
        assert_cut_follows_the_box(&texts, of);
        for inside in &texts {
            let (_, kept, room, _) = inside.iter().find(|t| t.0 == *of).expect("the text");
            assert!(
                *room < 8. || kept.ends_with('…'),
                "a text longer than any window ends with `…`: {kept:?} in {room} px"
            );
        }
        assert!(
            texts[0]
                .iter()
                .any(|(o, kept, room, _)| o == of && *room >= 8. && kept.ends_with('…')),
            "at 1200 the box holds `…`"
        );
    }
    // The same bar with a short text: the close control sits where it sits with a long one, so the long
    // text did not push it out of the bar or change the bar's size, also at a size where the text box is
    // narrower than `…`.
    let (short_texts, baseline) = reply_bar_run(cx, "ALICE", "short", &windows);
    for inside in &short_texts {
        assert!(
            inside
                .iter()
                .all(|(of, kept, room, _)| of == kept || *room < 40.),
            "a short text is whole in a box that holds it: {inside:?}"
        );
    }
    for ((window, long), short) in windows.iter().zip(&geometry).zip(&baseline) {
        for (a, b) in long.iter().zip(short) {
            assert!(
                (a - b).abs() <= 0.5,
                "at {window}: bar size and close control {long:?} against the short text's {short:?}"
            );
        }
    }
}

#[gpui::test]
fn the_reply_bar_quote_reads_spaces_as_one_and_does_not_start_with_one(cx: &mut TestAppContext) {
    use crate::widgets::painted::{self, Entry};
    // No line break: the element's own fold does not run, so the bar folds the spaces itself (design D3).
    let quote = "   spaced   out    quote  ";
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![plain(1, "original")]);
    h.feed(cx, [refused("ответ", Some(whole_target(1, quote)))]);
    assert!(shown(cx, "reply-bar"), "the bar is open");
    painted::clear();
    cx.simulate_resize(size(px(1200.), px(1400.)));
    let bar = bounds(cx, "reply-bar").expect("the bar");
    let kept: Vec<String> = painted::take()
        .into_iter()
        .filter_map(|e| match e {
            Entry::Painted { kept, bounds, .. } if bar.contains(&bounds.origin) => Some(kept),
            _ => None,
        })
        .collect();
    assert!(
        kept.iter().any(|k| k == "spaced out quote"),
        "the bar's quote line is the text with each run of spaces folded to one and none at the ends: {kept:?}"
    );
}

#[gpui::test]
fn a_whole_reply_cuts_a_long_multi_byte_quote_on_fresh_runs_at_every_measure(
    cx: &mut TestAppContext,
) {
    let (h, cx) = harness(cx);
    cx.simulate_resize(size(px(850.), px(1400.)));
    let author = "Очень длинное имя автора сообщения "
        .repeat(8)
        .trim_end()
        .to_string();
    let quote = "очень длинная цитата целого сообщения "
        .repeat(12)
        .trim_end()
        .to_string();
    let mut long = reply_with(2, &quote, false);
    long.reply_to.as_mut().unwrap().author = Some(author.clone());
    open_with(&h, cx, vec![plain(1, "original"), long]);
    let windows = [850., 560., 400., 850.];
    let texts: Vec<_> = windows
        .iter()
        .map(|window| ellipsis_at(cx, msg!(2, "reply"), *window, &author, &quote))
        .collect();
    assert!(
        texts.iter().any(|(_, widened)| *widened),
        "the quote was measured at two definite widths, the first narrower, in one frame"
    );
    let texts: Vec<_> = texts.into_iter().map(|(inside, _)| inside).collect();
    for of in [&author, &quote] {
        assert_cut_follows_the_box(&texts, of);
        assert!(
            texts
                .iter()
                .flatten()
                .filter(|(o, ..)| o == of)
                .all(|(_, kept, room, _)| *room < 8. || kept.ends_with('…')),
            "a long text ends with `…`: {texts:?}"
        );
    }
    assert!(
        texts.iter().flatten().any(|(_, _, room, _)| *room >= 8.),
        "a box holds `…`"
    );
}

#[gpui::test]
fn re_emitted_marks_long_quotes_and_old_whole_quotes_show_by_their_flag(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    cx.simulate_resize(size(px(850.), px(1400.)));
    let whole_300 = "w".repeat(300);
    let old_cut = "w".repeat(200);
    open_with(
        &h,
        cx,
        vec![
            plain(1, "bold words here"),
            reply_with(2, "**words**", true),
            reply_with(3, &"f".repeat(250), true),
            reply_with(4, &whole_300, false),
            reply_with(5, &old_cut, false),
        ],
    );
    assert!(shown(cx, msg!(2, "reply-fragment")), "marks shown as text");
    assert!(shown(cx, msg!(3, "reply-fragment")), "above 200 characters");
    for selector in [msg!(4, "reply"), msg!(5, "reply")] {
        assert!(shown(cx, selector), "{selector}");
    }
    assert!(
        !shown(cx, msg!(4, "reply-fragment")) && !shown(cx, msg!(5, "reply-fragment")),
        "a quote equal to the original and an old 200-cut quote are one line"
    );
}

#[gpui::test]
fn a_pending_fragment_message_shows_the_fragment(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![plain(1, "original")]);
    let mut pending = reply_with(2, "one\ntwo", true);
    pending.delivery = Delivery::Pending(PayloadId("p-2".into()));
    h.feed(cx, [ClientEvent::MessageUpserted(pending)]);
    assert!(shown(cx, msg!(2, "reply-fragment")));
}

#[gpui::test]
fn editing_a_reply_sends_only_the_new_text_for_a_fragment_and_a_whole_reply(
    cx: &mut TestAppContext,
) {
    let (h, cx) = harness(cx);
    open_with(
        &h,
        cx,
        vec![
            plain(1, "original"),
            reply_with(2, "orig", true),
            reply_with(3, "original", false),
        ],
    );
    for (i, selector) in [(2, msg!(2)), (3, msg!(3))] {
        right_click(cx, selector);
        click(cx, "menu-edit");
        cx.simulate_keystrokes("secondary-a");
        cx.simulate_input("новый");
        cx.simulate_keystrokes("enter");
        assert_eq!(
            h.commands(),
            [Command::Edit {
                chat: chat_g(),
                timestamp: ts(i),
                text: "новый".into()
            }],
            "the core repeats the quote by the flag of the stored reply"
        );
    }
}

#[gpui::test]
fn long_lines_of_a_fragment_keep_their_line_breaks_in_the_block_and_the_bar(
    cx: &mut TestAppContext,
) {
    let (h, cx) = harness(cx);
    cx.simulate_resize(size(px(850.), px(1400.)));
    let line = |c: &str| c.repeat(20);
    let three_long = format!("{}\n{}\n{}", line("a"), line("b"), line("c"));
    let five_long = format!("{three_long}\n{}\n{}", line("d"), line("e"));
    let wrapping = "слово ".repeat(80);
    let words = ["a", "b", "c", "d"].map(|w| w.repeat(20)).join(" ");
    open_with(
        &h,
        cx,
        vec![
            plain(1, "original"),
            reply_with(2, &three_long, true),
            reply_with(3, "a\nb\nc", true),
            reply_with(4, &five_long, true),
            reply_with(5, &wrapping, true),
            reply_with(6, &words, true),
        ],
    );
    let (long, short, cut, wrapped, by_words) = (
        quote_height(cx, msg!(2, "reply-fragment")),
        quote_height(cx, msg!(3, "reply-fragment")),
        quote_height(cx, msg!(4, "reply-fragment")),
        quote_height(cx, msg!(5, "reply-fragment")),
        quote_height(cx, msg!(6, "reply-fragment")),
    );
    assert_eq!(long, short, "three lines that each fit are all shown");
    assert_eq!(cut, short, "more lines are cut at three");
    assert_eq!(wrapped, short, "one long line wraps and is cut at three");
    assert_eq!(
        by_words, short,
        "four rows of whole words are cut at three, as gpui's width budget would not"
    );

    // The bar: two lines of 60 characters are as tall as two short ones.
    let bar_height = |h: &Harness, cx: &mut VisualTestContext, quote: &str| {
        h.feed(cx, [refused("ответ", Some(fragment_target(1, quote)))]);
        let height = quote_height(cx, "reply-bar-quote");
        cx.simulate_keystrokes("escape");
        height
    };
    let two_long = format!("{}\n{}", "a".repeat(60), "b".repeat(60));
    let long_bar = bar_height(&h, cx, &two_long);
    let short_bar = bar_height(&h, cx, "a\nb");
    let cut_bar = bar_height(&h, cx, "a\nb\nc\nd");
    assert_eq!(long_bar, short_bar);
    assert_eq!(cut_bar, short_bar, "more lines are cut at two");
}

/// `clamp_rows` of `text` in `width` px at the test font (15 px, a glyph is 9 px), as the text it shows.
fn clamped(cx: &mut VisualTestContext, text: &str, width: f32, max: usize) -> String {
    cx.update(|window, _| {
        let mut style = window.text_style();
        style.font_size = px(15.).into();
        clamp_rows(window, text, &style, Some(px(width)), max)
            .iter()
            .map(|line| line.text.to_string())
            .collect::<Vec<_>>()
            .join("\n")
    })
}

#[gpui::test]
fn a_fragment_is_cut_by_its_wrapped_rows_and_the_cut_ends_with_an_ellipsis(
    cx: &mut TestAppContext,
) {
    let (_h, cx) = harness(cx);
    // 290 px holds one 20-character word (180 px) a row, and four words need four rows, though together
    // they are narrower than three times the width, the budget of gpui's own clamp.
    let [a, b, c, d] = ["a", "b", "c", "d"].map(|w| w.repeat(20));
    let four = format!("{a} {b} {c} {d}");
    assert_eq!(clamped(cx, &four, 290., 3), format!("{a} {b} {c}…"));
    assert_eq!(
        clamped(cx, &format!("{a} {b} {c}"), 290., 3),
        format!("{a} {b} {c}"),
        "three rows fit: no ellipsis"
    );
    assert_eq!(clamped(cx, &four, 290., 2), format!("{a} {b}…"));
    assert_eq!(clamped(cx, &four, 290., 4), four, "four rows fit");

    // The ellipsis shares the last row: it gives up characters when it does not fit after them.
    let full_row = "c".repeat(32);
    let tight = format!("{a} {b} {full_row} {d}");
    assert_eq!(
        clamped(cx, &tight, 290., 3),
        format!("{a} {b} {}…", "c".repeat(31))
    );

    // Line breaks count as rows; the ellipsis follows the last shown line.
    assert_eq!(clamped(cx, "a\nb\nc\nd", 290., 3), "a\nb\nc…");
    assert_eq!(clamped(cx, "a\n\nb", 290., 3), "a\n\nb");
    assert_eq!(clamped(cx, "a\nb\nc", 290., 2), "a\nb…");
    assert_eq!(
        clamped(cx, "a\n\nb", 290., 2),
        "a\n…",
        "a blank row stays a row"
    );
    assert_eq!(clamped(cx, "a\n\n\nb", 290., 3), "a\n\n…");

    // The ellipsis gives up whole graphemes: a skin-tone modifier and a ZWJ sequence are not split.
    assert_eq!(clamped(cx, "a👍🏽\nx", 27., 1), "a…", "a modifier emoji");
    assert_eq!(
        clamped(cx, "a👨‍👩‍👧\nx", 54., 1),
        "a…",
        "a ZWJ sequence of three people"
    );
    assert_eq!(
        clamped(cx, "a👍🏽 bcdef", 18., 1),
        "a…",
        "a wrap inside the modifier sequence"
    );
}

// ---- user card (UC 6.1) ----

use crate::store::{UserCardSeed, UserCardState, UserCardView};

fn card_seed(guid: &str, name: &str) -> UserCardSeed {
    UserCardSeed {
        user: UserId(guid.into()),
        name: Some(name.into()),
        avatar: None,
    }
}

/// A record with a name and nothing else.
fn card_of(guid: &str, name: &str) -> UserCard {
    UserCard {
        user: UserId(guid.into()),
        name: Some(name.into()),
        avatar: None,
        position: None,
        department: None,
        email: None,
        nickname: None,
        deleted: false,
        me: false,
    }
}

/// A record with every line.
fn full_card(guid: &str, name: &str) -> UserCard {
    UserCard {
        position: Some("<position>".into()),
        department: Some("<department>".into()),
        email: Some("<email>".into()),
        nickname: Some("<nickname>".into()),
        ..card_of(guid, name)
    }
}

fn card_answer(request: u64, card: UserCard) -> ClientEvent {
    ClientEvent::UserCard { request, card }
}

fn card_reads(commands: Vec<Command>, guid: &str, generation: u64) -> u64 {
    let [
        Command::SubscribePresence { user, request },
        Command::LoadCommonChats {
            user: person,
            request: token,
        },
    ] = commands.as_slice()
    else {
        panic!("expected presence then common chats, got {commands:?}");
    };
    assert_eq!(user.0, guid);
    assert_eq!(person, user);
    assert_eq!(*token, generation);
    *request
}

fn the_subscription(commands: Vec<Command>, guid: &str) -> u64 {
    let [Command::SubscribePresence { user, request }] = commands.as_slice() else {
        panic!("expected one presence read, got {commands:?}");
    };
    assert_eq!(user.0, guid);
    *request
}

fn card_failed(guid: &str, request: u64, reason: &str, offline: bool) -> ClientEvent {
    ClientEvent::UserCardFailed {
        user: UserId(guid.into()),
        request,
        reason: reason.into(),
        offline,
    }
}

fn card_view(h: &Harness, cx: &mut VisualTestContext) -> Option<UserCardView> {
    h.store.read_with(cx, |s, _| s.user_card_state().cloned())
}

fn card_state(h: &Harness, cx: &mut VisualTestContext) -> Option<UserCardState> {
    card_view(h, cx).map(|view| view.state)
}

fn card_is_open(h: &Harness, cx: &mut VisualTestContext) -> bool {
    h.desktop.read_with(cx, |d, _| d.user_card_is_open())
}

/// The token of the one `LoadUserCard` for `guid` that `commands` consist of.
fn the_load(commands: Vec<Command>, guid: &str) -> u64 {
    let [Command::LoadUserCard { user, request }] = commands.as_slice() else {
        panic!("expected exactly one LoadUserCard, got {commands:?}");
    };
    assert_eq!(user.0, guid);
    *request
}

/// Opens the card the way the timeline will (not through a member row); returns the token sent.
fn open_card(h: &Harness, cx: &mut VisualTestContext, guid: &str, name: &str) -> u64 {
    h.desktop
        .update(cx, |d, cx| d.open_user_card(card_seed(guid, name), cx));
    cx.run_until_parked();
    the_load(h.commands(), guid)
}

/// The private chat "p" with Анна (partner `anna`) open and loaded; commands drained.
fn open_private_p(h: &Harness, cx: &mut VisualTestContext) {
    h.feed(
        cx,
        [
            ClientEvent::ChatsReplaced(people_chats()),
            ClientEvent::Connection(ConnectionState::Online),
        ],
    );
    click(cx, row!("p"));
    h.feed(cx, [history("p", vec![text("p", 1)], true)]);
    h.commands();
}

#[gpui::test]
fn a_member_rows_name_opens_the_card_with_the_seed_before_the_answer(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_people_panel(&h, cx);
    assert!(!card_is_open(&h, cx));
    click(cx, "member-alice-name");
    cx.run_until_parked();
    the_load(h.commands(), "alice");
    assert!(card_is_open(&h, cx));
    assert!(shown(cx, "user-card"));
    assert!(shown(cx, "user-card-loading"));
    assert!(shown(cx, "user-card-name"), "the seed name is on the card");
    assert!(
        shown(cx, "user-card-avatar-initials"),
        "and the seed avatar, initials for a person without one"
    );
    assert_eq!(
        card_view(&h, cx).map(|view| (view.seed, view.state)),
        Some((card_seed("alice", "Алиса"), UserCardState::Loading))
    );
}

#[gpui::test]
fn a_member_rows_avatar_opens_the_card_too(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_people_panel(&h, cx);
    click(cx, "member-boris-avatar");
    cx.run_until_parked();
    the_load(h.commands(), "boris");
    assert!(card_is_open(&h, cx));
}

#[gpui::test]
fn write_in_a_member_row_starts_the_write_flow_and_opens_no_card(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_people_panel(&h, cx);
    click(cx, "member-alice-write");
    cx.run_until_parked();
    assert!(dialog_open(&h, cx), "one click, the write flow");
    assert!(!card_is_open(&h, cx), "and not the card");
    assert_eq!(
        h.commands(),
        [Command::LoadProfile],
        "no LoadUserCard, nothing created"
    );
}

#[gpui::test]
fn the_current_users_row_opens_a_card_without_write(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_people_panel(&h, cx);
    assert!(!shown(cx, "member-me-write"));
    click(cx, "member-me-name");
    cx.run_until_parked();
    let request = the_load(h.commands(), "me");
    let mut me = full_card("me", "Я");
    me.me = true;
    h.feed(cx, [card_answer(request, me)]);
    assert!(shown(cx, "user-card-position"));
    assert!(shown(cx, "user-card-copy-id"));
    assert!(!shown(cx, "user-card-write"), "no \"Написать\" to oneself");
}

#[gpui::test]
fn the_header_avatar_of_a_private_chat_opens_the_card_and_the_title_the_panel(
    cx: &mut TestAppContext,
) {
    let (h, cx) = harness(cx);
    open_private_p(&h, cx);
    click(cx, "header-avatar");
    cx.run_until_parked();
    the_load(h.commands(), "anna");
    assert!(card_is_open(&h, cx));
    assert!(!info_open(&h, cx), "the avatar does not toggle the panel");
    assert_eq!(
        card_view(&h, cx).map(|view| view.seed),
        Some(card_seed("anna", "Анна")),
        "the seed is the chat's title"
    );

    click(cx, "user-card-close");
    assert!(!card_is_open(&h, cx));
    click(cx, "header-title");
    cx.run_until_parked();
    assert!(info_open(&h, cx), "the title still toggles the panel");
    assert!(!card_is_open(&h, cx), "and opens no card");
    assert_eq!(h.commands(), [Command::LoadMembers(ChatId("p".into()))]);
}

#[gpui::test]
fn the_header_avatar_of_a_private_chat_without_a_partner_opens_no_card(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    h.feed(
        cx,
        [
            ClientEvent::ChatsReplaced(vec![chat("x", ChatKind::Private, "Икс", Some(1))]),
            ClientEvent::Connection(ConnectionState::Online),
        ],
    );
    click(cx, row!("x"));
    h.feed(cx, [history("x", vec![text("x", 1)], true)]);
    h.commands();
    click(cx, "header-avatar");
    cx.run_until_parked();
    assert!(!card_is_open(&h, cx));
    assert!(info_open(&h, cx), "the header toggles the panel as before");
    assert_eq!(h.commands(), [Command::LoadMembers(ChatId("x".into()))]);
}

#[gpui::test]
fn the_header_avatar_of_a_group_opens_no_card(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_people(&h, cx);
    click(cx, "header-avatar");
    cx.run_until_parked();
    assert!(!card_is_open(&h, cx));
    assert!(info_open(&h, cx));
    assert_eq!(h.commands(), [Command::LoadMembers(chat_g())]);
}

#[gpui::test]
fn a_record_shows_exactly_its_lines(cx: &mut TestAppContext) {
    let (h, cx) = online_with_people(cx);
    let request = open_card(&h, cx, "anna", "Анна");
    h.feed(cx, [card_answer(request, full_card("anna", "Анна"))]);
    for selector in [
        "user-card-position",
        "user-card-position-label",
        "user-card-department",
        "user-card-department-label",
        "user-card-email",
        "user-card-email-label",
        "user-card-nickname",
        "user-card-nickname-label",
        "user-card-copy-email",
        "user-card-copy-id",
        "user-card-write",
        "user-card-close",
    ] {
        assert!(shown(cx, selector), "{selector}");
    }
    assert!(!shown(cx, "user-card-deleted"));
    card_reads(h.commands(), "anna", request);
}

#[gpui::test]
fn a_record_with_only_a_name_has_no_label_no_placeholder_no_empty_line(cx: &mut TestAppContext) {
    let (h, cx) = online_with_people(cx);
    let request = open_card(&h, cx, "anna", "Анна");
    h.feed(cx, [card_answer(request, card_of("anna", "Анна"))]);
    assert!(shown(cx, "user-card-name"));
    assert!(shown(cx, "user-card-write"));
    assert!(shown(cx, "user-card-copy-id"));
    for selector in [
        "user-card-position",
        "user-card-position-label",
        "user-card-department",
        "user-card-department-label",
        "user-card-email",
        "user-card-email-label",
        "user-card-nickname",
        "user-card-nickname-label",
        "user-card-copy-email",
        "user-card-deleted",
    ] {
        assert!(!shown(cx, selector), "{selector}");
    }
}

#[gpui::test]
fn a_deleted_record_shows_the_notice_and_neither_lines_nor_write_nor_copy_email(
    cx: &mut TestAppContext,
) {
    let (h, cx) = online_with_people(cx);
    let request = open_card(&h, cx, "anna", "Анна");
    let deleted = UserCard {
        deleted: true,
        ..full_card("anna", "Анна")
    };
    h.feed(cx, [card_answer(request, deleted)]);
    assert!(shown(cx, "user-card-deleted"));
    assert!(shown(cx, "user-card-copy-id"));
    for selector in [
        "user-card-position",
        "user-card-department",
        "user-card-email",
        "user-card-nickname",
        "user-card-copy-email",
        "user-card-write",
    ] {
        assert!(!shown(cx, selector), "{selector}");
    }
}

#[gpui::test]
fn a_failure_shows_the_reason_and_retry_asks_again_with_a_new_token(cx: &mut TestAppContext) {
    let (h, cx) = online_with_people(cx);
    let first = open_card(&h, cx, "anna", "Анна");
    h.feed(cx, [card_failed("anna", first, "<reason>", false)]);
    assert!(shown(cx, "user-card-error"));
    assert!(shown(cx, "user-card-error-reason"));
    assert!(shown(cx, "user-card-retry"));
    assert!(shown(cx, "user-card-name"), "the seed stays on the card");
    assert!(!shown(cx, "user-card-write"), "nobody to write to yet");

    click(cx, "user-card-retry");
    cx.run_until_parked();
    let second = the_load(h.commands(), "anna");
    assert!(second > first);
    assert_eq!(card_state(&h, cx), Some(UserCardState::Loading));
    h.feed(cx, [card_answer(second, full_card("anna", "Анна"))]);
    assert!(shown(cx, "user-card-position"), "the new answer is shown");
    card_reads(h.commands(), "anna", second);
}

#[gpui::test]
fn an_offline_refusal_shows_its_notice_and_sends_nothing_more(cx: &mut TestAppContext) {
    let (h, cx) = online_with_people(cx);
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Offline)]);
    let request = open_card(&h, cx, "anna", "Анна");
    h.feed(cx, [card_failed("anna", request, "<offline>", true)]);
    assert!(shown(cx, "user-card-offline"));
    assert!(shown(cx, "user-card-retry"));
    assert!(shown(cx, "user-card-name"));
    assert!(!shown(cx, "user-card-error"), "not an error");
    assert!(h.commands().is_empty());
}

#[gpui::test]
fn no_record_shows_the_not_found_notice(cx: &mut TestAppContext) {
    let (h, cx) = online_with_people(cx);
    let request = open_card(&h, cx, "anna", "Анна");
    h.feed(
        cx,
        [ClientEvent::UserCardMissing {
            user: UserId("anna".into()),
            request,
        }],
    );
    assert!(shown(cx, "user-card-notfound"));
    assert!(shown(cx, "user-card-name"));
    assert!(!shown(cx, "user-card-write"));
    assert!(!shown(cx, "user-card-position"));
}

#[gpui::test]
fn a_connection_drop_turns_a_shown_card_into_the_offline_notice(cx: &mut TestAppContext) {
    let (h, cx) = online_with_people(cx);
    let request = open_card(&h, cx, "anna", "Анна");
    h.feed(cx, [card_answer(request, full_card("anna", "Анна"))]);
    assert!(shown(cx, "user-card-position"));
    assert!(!shown(cx, "user-card-offline"));
    card_reads(h.commands(), "anna", request);
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Offline)]);
    assert!(shown(cx, "user-card-offline"));
    h.store.read_with(cx, |s, _| {
        let state = s.user_card_state().map(|view| &view.state).unwrap();
        assert_eq!(
            crate::user_card::body(state, s.connection()),
            crate::user_card::Body::Offline
        );
    });
    assert!(h.commands().is_empty(), "going offline sends nothing");
}

#[gpui::test]
fn a_card_that_arrives_while_offline_is_not_shown(cx: &mut TestAppContext) {
    let (h, cx) = online_with_people(cx);
    let request = open_card(&h, cx, "anna", "Анна");
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Offline)]);
    h.feed(cx, [card_answer(request, full_card("anna", "Анна"))]);
    assert!(shown(cx, "user-card-offline"));
    assert!(!shown(cx, "user-card-position"));
    assert!(!shown(cx, "user-card-email"));
    assert!(!shown(cx, "user-card-write"));
    assert!(h.commands().is_empty());
}

/// Online with a card in the state `answer` leaves (none: still loading), then offline, then online:
/// the card asks once more, with a new token.
fn reconnect_asks_again(cx: &mut TestAppContext, answer: Option<fn(u64) -> ClientEvent>) {
    let (h, cx) = online_with_people(cx);
    let first = open_card(&h, cx, "anna", "Анна");
    if let Some(answer) = answer {
        h.feed(cx, [answer(first)]);
        if matches!(card_state(&h, cx), Some(UserCardState::Ready(_))) {
            card_reads(h.commands(), "anna", first);
        }
    }
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Offline)]);
    assert!(h.commands().is_empty());
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Online)]);
    let second = the_load(h.commands(), "anna");
    assert!(second > first, "a new token");
    assert_eq!(card_state(&h, cx), Some(UserCardState::Loading));
}

#[gpui::test]
fn a_ready_card_asks_again_when_the_connection_returns(cx: &mut TestAppContext) {
    reconnect_asks_again(
        cx,
        Some(|request| card_answer(request, full_card("anna", "Анна"))),
    );
}

#[gpui::test]
fn an_offline_failed_card_asks_again_when_the_connection_returns(cx: &mut TestAppContext) {
    reconnect_asks_again(
        cx,
        Some(|request| card_failed("anna", request, "<offline>", true)),
    );
}

#[gpui::test]
fn a_loading_card_asks_again_when_the_connection_returns(cx: &mut TestAppContext) {
    reconnect_asks_again(cx, None);
}

#[gpui::test]
fn a_reopened_card_shows_the_second_answer_even_when_the_first_arrives_after_it(
    cx: &mut TestAppContext,
) {
    let (h, cx) = online_with_people(cx);
    let first = open_card(&h, cx, "anna", "Анна");
    click(cx, "user-card-close");
    assert!(!card_is_open(&h, cx));
    let second = open_card(&h, cx, "anna", "Анна");
    assert!(second > first, "two commands, two tokens");

    let old = UserCard {
        position: Some("<old>".into()),
        ..card_of("anna", "Анна")
    };
    let new = UserCard {
        position: Some("<new>".into()),
        ..card_of("anna", "Анна")
    };
    h.feed(cx, [card_answer(first, old.clone())]);
    assert_eq!(card_state(&h, cx), Some(UserCardState::Loading));
    assert!(
        !shown(cx, "user-card-position"),
        "the first answer is not shown"
    );
    h.feed(cx, [card_answer(second, new.clone())]);
    assert_eq!(card_state(&h, cx), Some(UserCardState::Ready(new.clone())));
    assert!(shown(cx, "user-card-position"));
    h.feed(cx, [card_answer(first, old)]);
    assert_eq!(
        card_state(&h, cx),
        Some(UserCardState::Ready(new)),
        "and the first one arriving last changes nothing"
    );
    card_reads(h.commands(), "anna", second);
}

#[gpui::test]
fn an_answer_for_another_person_or_after_a_retry_is_not_shown(cx: &mut TestAppContext) {
    let (h, cx) = online_with_people(cx);
    // Open A, close, open B: A's answer, even under B's token, is not B's card.
    let first = open_card(&h, cx, "anna", "Анна");
    click(cx, "user-card-close");
    let second = open_card(&h, cx, "boris", "Борис");
    h.feed(cx, [card_answer(first, full_card("anna", "Анна"))]);
    h.feed(cx, [card_answer(second, full_card("anna", "Анна"))]);
    assert_eq!(card_state(&h, cx), Some(UserCardState::Loading));
    assert!(!shown(cx, "user-card-position"));
    h.feed(cx, [card_answer(second, card_of("boris", "Борис"))]);
    assert_eq!(
        card_state(&h, cx),
        Some(UserCardState::Ready(card_of("boris", "Борис")))
    );

    card_reads(h.commands(), "boris", second);
    // A stale token after a retry.
    click(cx, "user-card-close");
    let third = open_card(&h, cx, "anna", "Анна");
    h.feed(cx, [card_failed("anna", third, "<reason>", false)]);
    click(cx, "user-card-retry");
    cx.run_until_parked();
    let fourth = the_load(h.commands(), "anna");
    assert!(fourth > third);
    h.feed(cx, [card_answer(third, full_card("anna", "Анна"))]);
    assert_eq!(card_state(&h, cx), Some(UserCardState::Loading));
    h.feed(cx, [card_answer(fourth, card_of("anna", "Анна"))]);
    assert_eq!(
        card_state(&h, cx),
        Some(UserCardState::Ready(card_of("anna", "Анна")))
    );
}

#[gpui::test]
fn the_copy_buttons_put_the_email_and_the_guid_on_the_clipboard(cx: &mut TestAppContext) {
    let (h, cx) = online_with_people(cx);
    let request = open_card(&h, cx, "anna", "Анна");
    h.feed(cx, [card_answer(request, full_card("anna", "Анна"))]);
    click(cx, "user-card-copy-email");
    assert_eq!(
        cx.read_from_clipboard().and_then(|item| item.text()),
        Some("<email>".to_string())
    );
    click(cx, "user-card-copy-id");
    assert_eq!(
        cx.read_from_clipboard().and_then(|item| item.text()),
        Some("anna".to_string())
    );
    h.store.read_with(cx, |s, _| {
        let state = s.user_card_state().map(|view| &view.state).unwrap();
        let shown = crate::user_card::body(state, s.connection());
        assert!(
            !format!("{shown:?}").contains("anna"),
            "the guid is on no line of the card"
        );
    });
    assert!(card_is_open(&h, cx), "copying keeps the card");
    card_reads(h.commands(), "anna", request);
}

#[gpui::test]
fn write_on_a_person_with_a_private_chat_selects_it_and_closes_the_card(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_people_panel(&h, cx);
    click(cx, "member-anna-name");
    cx.run_until_parked();
    let request = the_load(h.commands(), "anna");
    h.feed(cx, [card_answer(request, card_of("anna", "Анна"))]);
    card_reads(h.commands(), "anna", request);
    click(cx, "user-card-write");
    cx.run_until_parked();
    assert!(!card_is_open(&h, cx));
    assert!(!dialog_open(&h, cx));
    assert_eq!(selected_chat(&h, cx), Some(ChatId("p".into())));
    assert_eq!(
        h.commands(),
        [Command::OpenChat(ChatId("p".into()))],
        "no creation, no dialog"
    );
}

#[gpui::test]
fn write_on_a_person_without_a_chat_opens_the_dialog_with_them_chosen_and_creates_nothing(
    cx: &mut TestAppContext,
) {
    let (h, cx) = harness(cx);
    open_people(&h, cx);
    assert!(!info_open(&h, cx), "the group's panel is closed");
    let request = open_card(&h, cx, "zoya", "Зоя");
    h.feed(cx, [card_answer(request, card_of("zoya", "Зоя Иванова"))]);
    click(cx, "user-card-write");
    cx.run_until_parked();
    assert!(!card_is_open(&h, cx));
    assert!(dialog_open(&h, cx));
    assert_eq!(
        h.desktop.read_with(cx, |d, _| d.new_chat_choice().cloned()),
        Some(person("zoya", "Зоя Иванова")),
        "chosen and named as the loaded card says"
    );
    assert!(shown(cx, "new-chat-participant"));
    assert!(
        !dialog_is_group(&h, cx),
        "«Написать» on a card opens the private chat variant"
    );
    assert_eq!(creations(&h.commands()), 0, "nothing is created");
}

#[gpui::test]
fn write_from_a_card_that_never_loaded_names_the_person_by_the_seed(cx: &mut TestAppContext) {
    let (h, cx) = online_with_people(cx);
    open_card(&h, cx, "zoya", "Зоя");
    h.desktop.update(cx, |d, cx| d.write_to_person(cx));
    cx.run_until_parked();
    assert!(!card_is_open(&h, cx));
    assert_eq!(
        h.desktop.read_with(cx, |d, _| d.new_chat_choice().cloned()),
        Some(person("zoya", "Зоя"))
    );
}

#[gpui::test]
fn escape_and_close_close_the_card(cx: &mut TestAppContext) {
    let (h, cx) = online_with_people(cx);
    open_card(&h, cx, "anna", "Анна");
    cx.simulate_keystrokes("escape");
    assert!(!card_is_open(&h, cx));
    assert_eq!(card_view(&h, cx), None, "the store dropped it too");
    open_card(&h, cx, "anna", "Анна");
    click(cx, "user-card-close");
    assert!(!card_is_open(&h, cx));
    assert_eq!(card_view(&h, cx), None);
    assert!(h.commands().is_empty());
}

#[gpui::test]
fn the_end_of_the_session_closes_the_card(cx: &mut TestAppContext) {
    let (h, cx) = online_with_people(cx);
    open_card(&h, cx, "anna", "Анна");
    h.feed(cx, [ClientEvent::SessionExpired]);
    assert!(!card_is_open(&h, cx));
    assert_eq!(card_view(&h, cx), None);
    assert!(shown(cx, "session-expired"));
}

#[gpui::test]
fn nothing_behind_the_card_reacts_and_nothing_opens_over_it(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_people(&h, cx);
    open_card(&h, cx, "anna", "Анна");
    click(cx, "chat-header");
    assert!(!info_open(&h, cx), "a click on the header reaches nothing");
    click(cx, "menu-button");
    assert_eq!(h.desktop.read_with(cx, |d, _| d.menu), AccountMenu::Closed);
    click(cx, row!("p"));
    assert_eq!(selected_chat(&h, cx), Some(chat_g()));
    h.desktop.update(cx, |d, cx| {
        d.open_profile(cx);
        d.open_new_chat(Mode::Private, None, cx);
        d.toggle_info(cx);
    });
    assert!(!profile_open(&h, cx));
    assert!(!dialog_open(&h, cx));
    assert!(!info_open(&h, cx));
    assert!(card_is_open(&h, cx), "the card stays");
    assert!(h.commands().is_empty(), "nothing was asked");
}

#[gpui::test]
fn the_account_menu_still_opens_the_profile(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_profile(&h, cx);
    assert!(profile_open(&h, cx));
    assert!(shown(cx, "profile-view"));
    assert!(!card_is_open(&h, cx));
}

// ---- user card content rows (UCA 4.1) ----

use crate::info_panel::InfoView;

#[gpui::test]
fn user_card_media_replaces_the_group_panel_with_the_private_chats_files(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_people_panel(&h, cx);
    click(cx, "member-anna-name");
    assert!(!shown(cx, "user-card-row-media"));
    assert!(!shown(cx, "user-card-row-important"));
    let request = the_load(h.commands(), "anna");
    h.feed(cx, [card_answer(request, card_of("anna", "Анна"))]);
    assert!(shown(cx, "user-card-row-media"));
    assert!(!shown(cx, "media-view"));
    assert!(!shown(cx, "important-list"));
    card_reads(h.commands(), "anna", request);

    click(cx, "user-card-row-media");
    assert!(!card_is_open(&h, cx));
    assert_eq!(card_view(&h, cx), None);
    let private = ChatId("p".into());
    assert_eq!(selected_chat(&h, cx), Some(private.clone()));
    assert!(shown(cx, "info-panel"));
    assert!(shown(cx, "media-view"));
    assert_eq!(info_view(&h, cx), InfoView::Media(MediaTab::Files));
    let commands = h.commands();
    assert!(
        matches!(
            commands.as_slice(),
            [Command::OpenChat(open), Command::LoadMembers(members),
             Command::LoadMedia { chat, tab: MediaTab::Files, before: None, .. }]
            if open == &private && members == &private && chat == &private
        ),
        "only reads for the private chat: {commands:?}"
    );
    click(cx, "info-back");
    assert_eq!(info_view(&h, cx), InfoView::Root);
}

#[gpui::test]
fn user_card_important_opens_or_reuses_the_same_chats_panel(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_private_p(&h, cx);
    let private = ChatId("p".into());
    for already_open in [false, true] {
        click(cx, "header-avatar");
        let request = the_load(h.commands(), "anna");
        h.feed(cx, [card_answer(request, card_of("anna", "Анна"))]);
        assert!(y(cx, "user-card-row-media") < y(cx, "user-card-row-important"));
        card_reads(h.commands(), "anna", request);
        click(cx, "user-card-row-important");
        assert!(!card_is_open(&h, cx));
        assert_eq!(card_view(&h, cx), None);
        assert_eq!(selected_chat(&h, cx), Some(private.clone()));
        assert!(info_open(&h, cx));
        assert_eq!(info_view(&h, cx), InfoView::Important);
        assert!(shown(cx, "important-list"));
        let commands = h.commands();
        let mut reads = commands.into_iter();
        if !already_open {
            assert_eq!(reads.next(), Some(Command::LoadMembers(private.clone())));
        }
        assert!(matches!(reads.next(),
            Some(Command::SearchInChat { chat, query, important_only: true, .. })
            if chat == private && query.is_empty()
        ));
        assert_eq!(reads.next(), None, "no writes or redundant chat opens");
        click(cx, "info-back");
    }
}

#[gpui::test]
fn user_card_content_is_absent_without_a_private_chat_for_another_active_person(
    cx: &mut TestAppContext,
) {
    let (h, cx) = online_with_people(cx);
    for card in [
        card_of("zoya", "Зоя"),
        UserCard {
            me: true,
            ..card_of("me", "Я")
        },
        UserCard {
            deleted: true,
            ..card_of("anna", "Анна")
        },
    ] {
        let request = open_card(&h, cx, &card.user.0, card.name.as_deref().unwrap());
        let eligible = !card.me && !card.deleted;
        h.feed(cx, [card_answer(request, card)]);
        assert!(matches!(card_state(&h, cx), Some(UserCardState::Ready(_))));
        assert!(!shown(cx, "user-card-row-media"));
        assert!(!shown(cx, "user-card-row-important"));
        if eligible {
            card_reads(h.commands(), "zoya", request);
        } else {
            assert!(h.commands().is_empty());
        }
        click(cx, "user-card-close");
    }
}

#[gpui::test]
fn common_groups_precede_content_and_do_not_change_its_destination(cx: &mut TestAppContext) {
    let (h, cx) = online_with_people(cx);
    cx.simulate_resize(size(px(1200.), px(1100.)));
    let request = open_card(&h, cx, "anna", "Анна");
    h.feed(cx, [card_answer(request, card_of("anna", "Анна"))]);
    card_reads(h.commands(), "anna", request);
    h.feed(
        cx,
        [ClientEvent::CommonChats {
            user: UserId("anna".into()),
            request,
            items: vec![CommonChat {
                chat: chat_g(),
                title: "Команда".into(),
                avatar: None,
            }],
        }],
    );
    assert!(y(cx, "user-card-common-0") < y(cx, "user-card-row-media"));
    click(cx, "user-card-row-media");
    assert!(!card_is_open(&h, cx));
    assert_eq!(selected_chat(&h, cx), Some(ChatId("p".into())));
    assert_eq!(info_view(&h, cx), InfoView::Media(MediaTab::Files));
}

// ---- user card from the timeline (UC 6.2) ----
//
// The group chat "g" of `open_with`: incoming messages by `alice` (`plain`) or by another author
// (`message`), each author in a group of their own, so every message has its avatar and its name.

/// The one `LoadUserCard` in `commands`, for `guid`; the seed on the open card is the message's.
fn assert_card_of_the_author(h: &Harness, cx: &mut VisualTestContext, guid: &str, name: &str) {
    the_load(h.commands(), guid);
    assert!(card_is_open(h, cx));
    let view = card_view(h, cx).expect("the store holds the card");
    assert_eq!(view.seed.user.0, guid);
    assert_eq!(view.seed.name.as_deref(), Some(name));
    assert!(!in_mode(h, cx), "a plain click does not enter the mode");
    assert!(!has_selection(h, cx));
}

fn assert_nothing_happened(h: &Harness, cx: &mut VisualTestContext) {
    assert!(!card_is_open(h, cx), "no card");
    assert!(!in_mode(h, cx), "no selection mode");
    assert!(!has_selection(h, cx));
    assert!(!menu_is_open(h, cx));
    assert!(h.commands().is_empty(), "nothing was asked");
}

#[gpui::test]
fn the_avatar_and_the_name_of_a_message_open_the_authors_card(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![plain(1, "hello")]);
    assert!(!in_mode(&h, cx), "selection mode is off");

    click(cx, msg!(1, "avatar"));
    assert_card_of_the_author(&h, cx, "alice", "ALICE");
    assert!(shown(cx, "user-card"));
    h.desktop.update(cx, |d, cx| d.close_user_card(cx));
    h.commands();

    click(cx, msg!(1, "author"));
    assert_card_of_the_author(&h, cx, "alice", "ALICE");
    assert!(
        !menu_is_open(&h, cx),
        "a click on the name does not act on the message"
    );
}

#[gpui::test]
fn a_primary_click_on_the_avatar_or_the_name_enters_the_mode_once_and_opens_no_card(
    cx: &mut TestAppContext,
) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![plain(1, "hello")]);

    let entries = || crate::timeline::MODE_ENTRIES.with(|n| n.get());
    let before = entries();
    primary_click(cx, msg!(1, "avatar"));
    assert_eq!(entries() - before, 1, "the avatar asks for the mode once");
    assert_eq!(marked(&h, cx), Some(vec![1]));
    assert!(!card_is_open(&h, cx));
    assert!(h.commands().is_empty());
    assert!(!has_selection(&h, cx));

    cx.simulate_keystrokes("escape");
    assert!(!in_mode(&h, cx));

    // `PickState::enter` ignores a message that is already marked, so a second entry from the bubble
    // changes no state; the count of asks is what shows that the press stops at the name.
    let before = entries();
    primary_click(cx, msg!(1, "author"));
    assert_eq!(
        entries() - before,
        1,
        "the name asks for the mode once: the press does not reach the bubble's entry"
    );
    assert_eq!(marked(&h, cx), Some(vec![1]));
    assert!(!card_is_open(&h, cx));
    assert!(h.commands().is_empty());
}

#[gpui::test]
fn a_primary_click_on_an_author_of_a_message_that_cannot_be_marked_does_nothing(
    cx: &mut TestAppContext,
) {
    let (h, cx) = harness(cx);
    let mut queued = message("g", 1, "alice", false, MessageBody::Text("queued".into()));
    queued.delivery = Delivery::Pending(PayloadId("p1".into()));
    let mut refused = message("g", 2, "bob", false, MessageBody::Text("refused".into()));
    refused.delivery = Delivery::Failed {
        payload: PayloadId("p2".into()),
        reason: "no".into(),
    };
    let gone = message("g", 3, "carol", false, MessageBody::Deleted);
    open_with(&h, cx, vec![queued, refused, gone]);
    for selector in [
        msg!(1, "avatar"),
        msg!(1, "author"),
        msg!(2, "avatar"),
        msg!(2, "author"),
        msg!(3, "avatar"),
        msg!(3, "author"),
    ] {
        primary_click(cx, selector);
        assert_nothing_happened(&h, cx);
    }
}

#[gpui::test]
fn with_the_mode_on_a_click_on_the_avatar_or_the_name_toggles_the_message(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(
        &h,
        cx,
        vec![
            plain(1, "one"),
            message("g", 2, "bob", false, MessageBody::Text("two".into())),
            message("g", 3, "carol", false, MessageBody::Text("three".into())),
        ],
    );
    primary_click(cx, msg!(1));
    assert_eq!(marked(&h, cx), Some(vec![1]));

    click(cx, msg!(2, "avatar"));
    assert_eq!(marked(&h, cx), Some(vec![1, 2]));
    click(cx, msg!(3, "author"));
    assert_eq!(marked(&h, cx), Some(vec![1, 2, 3]));
    click(cx, msg!(3, "avatar"));
    assert_eq!(marked(&h, cx), Some(vec![1, 2]));
    click(cx, msg!(2, "author"));
    assert_eq!(marked(&h, cx), Some(vec![1]));
    assert!(!card_is_open(&h, cx), "no card opened in the mode");
    assert!(h.commands().is_empty());
}

#[gpui::test]
fn an_outgoing_message_and_one_without_an_author_have_no_click_target(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(
        &h,
        cx,
        vec![
            own("g", 1, "mine"),
            message("g", 2, "", false, MessageBody::Text("anonymous".into())),
        ],
    );
    assert!(!shown(cx, msg!(1, "avatar")) && !shown(cx, msg!(1, "author")));
    assert!(shown(cx, msg!(2, "avatar")), "the avatar is drawn");
    click(cx, msg!(2, "avatar"));
    assert_nothing_happened(&h, cx);
    if shown(cx, msg!(2, "author")) {
        click(cx, msg!(2, "author"));
        assert_nothing_happened(&h, cx);
    }
    primary_click(cx, msg!(2, "avatar"));
    assert_nothing_happened(&h, cx);
}

#[gpui::test]
fn a_private_chat_and_a_channel_timeline_have_no_author_target(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_group(&h, cx);
    for id in ["p", "ch"] {
        match id {
            "p" => click(cx, row!("p")),
            _ => click(cx, row!("ch")),
        }
        h.feed(cx, [history(id, vec![text(id, 1)], true)]);
        h.commands();
        assert!(shown(cx, msg!(1)), "the message is drawn in {id}");
        assert!(!shown(cx, msg!(1, "avatar")), "{id} draws no avatar");
        assert!(!shown(cx, msg!(1, "author")), "{id} draws no name");
        click(cx, msg!(1));
        assert_nothing_happened(&h, cx);
    }
}

#[gpui::test]
fn the_right_click_menu_of_the_bubble_is_unchanged(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_with(&h, cx, vec![plain(1, "hello")]);
    right_click(cx, msg!(1));
    assert!(menu_is_open(&h, cx));
    assert!(!card_is_open(&h, cx));
}

// ---- user card layout (UCA 1.1) ----

/// Анна's card with every line, loaded, in a window of `window` px (width, height).
fn loaded_card_in(
    cx: &mut TestAppContext,
    window: (f32, f32),
) -> (Harness, &mut VisualTestContext) {
    let (h, cx) = online_with_people(cx);
    cx.simulate_resize(size(px(window.0), px(window.1)));
    let request = open_card(&h, cx, "anna", "Анна");
    h.feed(cx, [card_answer(request, full_card("anna", "Анна"))]);
    (h, cx)
}

/// One wheel step over the card's body; a negative `dy` scrolls towards its end.
fn wheel_card(cx: &mut VisualTestContext, dy: f32) {
    let body = bounds(cx, "user-card-scroll").expect("the card body is on screen");
    cx.simulate_event(ScrollWheelEvent {
        position: body.center(),
        delta: ScrollDelta::Pixels(point(px(0.), px(dy))),
        ..Default::default()
    });
    cx.run_until_parked();
}

#[gpui::test]
fn the_card_has_a_header_in_every_state_and_its_close_control_closes_it(cx: &mut TestAppContext) {
    let (h, cx) = online_with_people(cx);
    open_card(&h, cx, "anna", "Анна");
    assert!(shown(cx, "user-card-loading"), "still loading");
    assert!(
        shown(cx, "user-card-header"),
        "the header does not wait for the record"
    );
    assert!(shown(cx, "user-card-header-close"));
    assert!(
        y(cx, "user-card-header") < y(cx, "user-card-name"),
        "the header is above the person"
    );
    click(cx, "user-card-header-close");
    assert!(!card_is_open(&h, cx));
    assert_eq!(card_view(&h, cx), None, "the store dropped it too");
    assert!(h.commands().is_empty());

    let request = open_card(&h, cx, "anna", "Анна");
    h.feed(cx, [card_answer(request, full_card("anna", "Анна"))]);
    assert!(shown(cx, "user-card-header"));
    click(cx, "user-card-header-close");
    assert!(!card_is_open(&h, cx));
}

#[gpui::test]
fn a_card_taller_than_the_window_scrolls_its_body_and_keeps_header_and_actions(
    cx: &mut TestAppContext,
) {
    let (h, cx) = loaded_card_in(cx, (850., 300.));
    let panel = bounds(cx, "user-card-panel").expect("the card is on screen");
    assert!(
        f32::from(panel.size.height) <= 300. - 64.,
        "the card leaves 64 px of the window free, it is {:?} tall",
        panel.size.height
    );
    assert!(f32::from(panel.origin.y) >= 0. && f32::from(panel.bottom()) <= 300.);

    let header = y(cx, "user-card-header");
    let close = y(cx, "user-card-close");
    let copy_id = y(cx, "user-card-copy-id");
    let first = y(cx, "user-card-position");
    wheel_card(cx, -60.);
    assert!(
        y(cx, "user-card-position") < first - 1.,
        "the body scrolled"
    );
    assert_eq!(y(cx, "user-card-header"), header, "the header stays");
    assert_eq!(y(cx, "user-card-close"), close, "«Закрыть» stays");
    assert_eq!(
        y(cx, "user-card-copy-id"),
        copy_id,
        "so does «Копировать ID»"
    );

    let scroll = bounds(cx, "user-card-scroll").unwrap();
    // The content rows now follow the details. Scroll each control into view in order.
    for line in [
        "user-card-copy-email",
        "user-card-nickname",
        "user-card-row-media",
        "user-card-row-important",
    ] {
        let delta = scroll.bottom() - bounds(cx, line).unwrap().bottom();
        if delta < px(0.) {
            wheel_card(cx, f32::from(delta));
        }
        let at = bounds(cx, line).unwrap();
        assert!(
            at.top() >= scroll.top() && at.bottom() <= scroll.bottom() + px(1.),
            "{line} is reachable in the body"
        );
    }
    click(cx, "user-card-close");
    assert!(!card_is_open(&h, cx), "«Закрыть» works after scrolling");
}

#[gpui::test]
fn a_card_that_fits_does_not_scroll(cx: &mut TestAppContext) {
    let (h, cx) = loaded_card_in(cx, (1200., 1400.));
    let first = y(cx, "user-card-position");
    let header = y(cx, "user-card-header");
    wheel_card(cx, -80.);
    // The layout rounds line heights to half pixels, so a card that fits may still move by half a pixel.
    assert!(
        (y(cx, "user-card-position") - first).abs() < 1.,
        "nothing to scroll"
    );
    assert_eq!(y(cx, "user-card-header"), header);
    let body = bounds(cx, "user-card-scroll").unwrap();
    let last_row = bounds(cx, "user-card-row-important").unwrap();
    assert!(
        last_row.bottom() <= body.bottom() + px(1.),
        "every line is inside the body with no scrolling"
    );
    assert!(card_is_open(&h, cx));
}

#[test]
fn the_department_line_is_labelled_podrazdelenie_and_the_header_says_polzovatel() {
    use crate::user_card::{Body, HEADER_TITLE};
    let ready = |department: Option<&str>| Body::Ready {
        name: Some("<name>".into()),
        position: Some("<position>".into()),
        department: department.map(Into::into),
        email: Some("<email>".into()),
        nickname: Some("<nickname>".into()),
        deleted: false,
        me: false,
    };
    assert_eq!(HEADER_TITLE, "Пользователь");
    assert_eq!(
        ready(Some("<department>")).lines(),
        [
            ("user-card-position", "Должность", "<position>".to_string()),
            (
                "user-card-department",
                "Подразделение",
                "<department>".to_string()
            ),
            ("user-card-email", "Почта", "<email>".to_string()),
            ("user-card-nickname", "Ник", "<nickname>".to_string()),
        ]
    );
    assert_eq!(
        ready(None)
            .lines()
            .iter()
            .map(|(selector, _, _)| *selector)
            .collect::<Vec<_>>(),
        [
            "user-card-position",
            "user-card-email",
            "user-card-nickname"
        ],
        "no department, no line and no label"
    );
    assert!(Body::Loading.lines().is_empty());
}

/// The value selector and the label selector of every line of the full card.
const CARD_LINES: [(&str, &str); 4] = [
    ("user-card-position", "user-card-position-label"),
    ("user-card-department", "user-card-department-label"),
    ("user-card-email", "user-card-email-label"),
    ("user-card-nickname", "user-card-nickname-label"),
];

/// No label of the card breaks inside a word (a label as tall as its one-line value is on one line) and
/// the values start in one column to the right of the labels.
fn assert_labels_whole_and_values_aligned(cx: &mut VisualTestContext) {
    let mut value_left = Vec::new();
    let mut label_width = Vec::new();
    for (value, label) in CARD_LINES {
        let (value, label) = (bounds(cx, value).unwrap(), bounds(cx, label).unwrap());
        // A row's box is rounded to the pixel grid by its own position, so a label and its value on one row
        // may differ by a rounding half pixel; a label broken in two is a whole line taller.
        assert!(
            (label.size.height - value.size.height).abs() <= px(1.),
            "the label at x {:?} is on one line, as tall as its value: {:?} / {:?}",
            label.origin.x,
            label.size.height,
            value.size.height
        );
        assert!(
            label.right() <= value.left(),
            "the label ends before its value"
        );
        value_left.push(value.left());
        label_width.push(label.size.width);
    }
    assert!(
        value_left.iter().all(|left| *left == value_left[0]),
        "the values start in one column: {value_left:?}"
    );
    assert!(
        label_width.iter().all(|width| *width == label_width[0]),
        "the labels share one column width: {label_width:?}"
    );
}

#[gpui::test]
fn no_label_of_the_card_breaks_in_the_middle_of_a_word(cx: &mut TestAppContext) {
    let (_h, cx) = loaded_card_in(cx, (850., 700.));
    assert_labels_whole_and_values_aligned(cx);
}

#[gpui::test]
fn no_label_breaks_in_a_window_narrower_than_the_card(cx: &mut TestAppContext) {
    let (_h, cx) = loaded_card_in(cx, (330., 700.));
    assert_labels_whole_and_values_aligned(cx);
}

// ---- long values of the user card (UCA 1.1c) ----

const LONG_POSITION: &str = "Старший руководитель направления разработки и сопровождения корпоративных мессенджеров и внутренних систем коммуникации";
const LONG_DEPARTMENT: &str = "Департамент цифровых продуктов и корпоративных сервисов, управление разработки мессенджеров, отдел клиентских приложений";
const LONG_EMAIL: &str =
    "anna.korolevskaya.with.a.very.long.mailbox.name@subdivision.department.example.com";
const LONG_NICKNAME: &str = "a_nickname_that_is_one_long_word_without_any_space_at_all_a_nickname_that_is_one_long_word_without_any_space";

/// A record whose four lines are each longer than the card is wide.
fn long_card(guid: &str, name: &str) -> UserCard {
    UserCard {
        position: Some(LONG_POSITION.into()),
        department: Some(LONG_DEPARTMENT.into()),
        email: Some(LONG_EMAIL.into()),
        nickname: Some(LONG_NICKNAME.into()),
        ..card_of(guid, name)
    }
}

/// The card of `card` in a window of `window` px (width, height).
fn card_of_in(
    cx: &mut TestAppContext,
    window: (f32, f32),
    card: UserCard,
) -> (Harness, &mut VisualTestContext) {
    let (h, cx) = online_with_people(cx);
    cx.simulate_resize(size(px(window.0), px(window.1)));
    let request = open_card(&h, cx, "anna", "Анна");
    h.feed(cx, [card_answer(request, card)]);
    (h, cx)
}

/// What a value of the card painted in the latest frame (`ClampedText`, recorded in test builds): the newest
/// entry whose box lies inside the value's own box. gpui's stock text records nothing, so a value that is
/// not drawn through `ClampedText` has no entry.
fn card_value_painted(
    cx: &mut VisualTestContext,
    selector: &'static str,
) -> Option<crate::timeline::painted::Painted> {
    let value = bounds(cx, selector)?;
    let inside = |b: Bounds<Pixels>| {
        let slack = px(0.5);
        b.origin.x >= value.origin.x - slack
            && b.origin.y >= value.origin.y - slack
            && b.right() <= value.right() + slack
            && b.bottom() <= value.bottom() + slack
    };
    crate::timeline::painted::CLAMPED.with(|all| {
        all.borrow()
            .iter()
            .rev()
            .find(|p| inside(p.bounds))
            .cloned()
    })
}

/// Every value of the card that is longer than its row ends with `…` inside the card, on one row, and keeps
/// the start of what the server wrote.
fn assert_long_values_end_inside_the_card(cx: &mut VisualTestContext) {
    let panel = bounds(cx, "user-card-panel").expect("the card is on screen");
    let full = [LONG_POSITION, LONG_DEPARTMENT, LONG_EMAIL, LONG_NICKNAME];
    for ((value_selector, label_selector), full) in CARD_LINES.into_iter().zip(full) {
        let value = bounds(cx, value_selector).unwrap();
        let label = bounds(cx, label_selector).unwrap();
        let painted = card_value_painted(cx, value_selector).unwrap_or_else(|| {
            panic!(
                "{value_selector} was not painted by a text measured at the width it is painted at: gpui's \
                 own text that does not wrap is sized once, at the first width taffy offers, and gets no `…`"
            )
        });
        assert!(
            painted.text.ends_with('…'),
            "{value_selector}: {}",
            painted.text
        );
        let start: String = full.chars().take(10).collect();
        assert!(
            painted.text.starts_with(&start),
            "{value_selector}: {}",
            painted.text
        );
        assert!(
            !painted.text.contains('\n') && painted.text.chars().count() < full.chars().count(),
            "{value_selector}: one cut row, {}",
            painted.text
        );
        assert!(
            f32::from(painted.width) <= f32::from(value.size.width) + 0.01,
            "{value_selector}: painted {:?} in a value of {:?}",
            painted.width,
            value.size.width
        );
        assert!(
            value.right() <= panel.right() - px(20.) + px(0.5),
            "{value_selector} ends inside the card's padding"
        );
        assert!(
            (label.size.height - value.size.height).abs() <= px(1.),
            "{value_selector} is one row, as tall as its label: {:?} / {:?}",
            label.size.height,
            value.size.height
        );
    }
}

#[gpui::test]
fn long_values_end_with_an_ellipsis_inside_the_card(cx: &mut TestAppContext) {
    let (_h, cx) = card_of_in(cx, (850., 700.), long_card("anna", "Анна"));
    assert_long_values_end_inside_the_card(cx);
}

#[gpui::test]
fn long_values_end_with_an_ellipsis_in_a_window_narrower_than_the_card(cx: &mut TestAppContext) {
    let (_h, cx) = card_of_in(cx, (330., 700.), long_card("anna", "Анна"));
    assert_long_values_end_inside_the_card(cx);
}

#[gpui::test]
fn values_that_fit_are_painted_whole_without_an_ellipsis(cx: &mut TestAppContext) {
    let (_h, cx) = card_of_in(cx, (850., 700.), full_card("anna", "Анна"));
    for ((value, _), expected) in
        CARD_LINES
            .into_iter()
            .zip(["<position>", "<department>", "<email>", "<nickname>"])
    {
        let painted = card_value_painted(cx, value).unwrap_or_else(|| panic!("{value} painted"));
        assert_eq!(painted.text, expected);
    }
}

#[gpui::test]
fn a_value_of_five_thousand_characters_is_one_cut_row(cx: &mut TestAppContext) {
    let huge = "слово ".repeat(834);
    assert!(huge.chars().count() > 5000);
    let (_h, cx) = card_of_in(
        cx,
        (850., 700.),
        UserCard {
            position: Some(huge),
            ..full_card("anna", "Анна")
        },
    );
    let painted = card_value_painted(cx, "user-card-position").expect("the position was painted");
    assert!(painted.text.ends_with('…'), "{}", painted.text);
    assert!(!painted.text.contains('\n'));
    let (value, label) = (
        bounds(cx, "user-card-position").unwrap(),
        bounds(cx, "user-card-position-label").unwrap(),
    );
    assert!(
        (value.size.height - label.size.height).abs() <= px(1.),
        "one row"
    );
}

#[gpui::test]
fn copying_a_long_email_puts_all_of_it_on_the_clipboard(cx: &mut TestAppContext) {
    let (_h, cx) = card_of_in(cx, (850., 700.), long_card("anna", "Анна"));
    assert!(
        card_value_painted(cx, "user-card-email")
            .expect("the email was painted")
            .text
            .ends_with('…'),
        "the card cuts the email"
    );
    click(cx, "user-card-copy-email");
    assert_eq!(
        cx.read_from_clipboard().and_then(|item| item.text()),
        Some(LONG_EMAIL.to_string()),
        "the copy is the whole address, not what is shown"
    );
}

const LONG_NAME: &str =
    "Анна-Мария Корольевская-Васильевская фон дер Шуленбург-Остроумова-Заречная младшая";

/// The name is one row that ends with `…` inside the card when it is longer than the card.
fn assert_long_name_ends_inside_the_card(cx: &mut VisualTestContext) {
    let panel = bounds(cx, "user-card-panel").expect("the card is on screen");
    let name = bounds(cx, "user-card-name").expect("the name is on screen");
    let painted = card_value_painted(cx, "user-card-name").unwrap_or_else(|| {
        panic!(
            "the name was not painted by a text measured at the width it is painted at: gpui's own \
             text that does not wrap is sized once, at the first width taffy offers, and gets no `…`"
        )
    });
    assert!(painted.text.ends_with('…'), "{}", painted.text);
    assert!(painted.text.starts_with("Анна-Мария"), "{}", painted.text);
    assert!(
        !painted.text.contains('\n') && painted.text.chars().count() < LONG_NAME.chars().count(),
        "one cut row: {}",
        painted.text
    );
    assert!(
        f32::from(painted.width) <= f32::from(name.size.width) + 0.01,
        "painted {:?} in a name of {:?}",
        painted.width,
        name.size.width
    );
    assert!(
        name.left() >= panel.left() && name.right() <= panel.right(),
        "the name {name:?} is inside the card {panel:?}"
    );
    assert!(
        name.size.height < px(40.),
        "one row of the 20 px name: {:?}",
        name.size.height
    );
}

#[gpui::test]
fn a_long_name_ends_with_an_ellipsis_inside_the_card(cx: &mut TestAppContext) {
    let (_h, cx) = card_of_in(cx, (850., 700.), full_card("anna", LONG_NAME));
    assert_long_name_ends_inside_the_card(cx);
}

#[gpui::test]
fn a_long_name_ends_with_an_ellipsis_in_a_window_narrower_than_the_card(cx: &mut TestAppContext) {
    let (_h, cx) = card_of_in(cx, (330., 700.), full_card("anna", LONG_NAME));
    assert_long_name_ends_inside_the_card(cx);
}

#[gpui::test]
fn a_name_that_fits_is_painted_whole_without_an_ellipsis(cx: &mut TestAppContext) {
    let (_h, cx) = card_of_in(cx, (850., 700.), full_card("anna", "Анна"));
    assert_eq!(
        card_value_painted(cx, "user-card-name").map(|p| p.text),
        Some("Анна".to_string())
    );
}

// ---- read marker with seq (SEEN 1.1) ----

fn without_seq(mut m: Message) -> Message {
    m.seq = None;
    m
}

fn mark_read_of(i: i64) -> Command {
    Command::MarkRead {
        chat: chat_g(),
        timestamp: ts(i),
        seq: seq_of(i),
    }
}

#[gpui::test]
fn a_newest_visible_message_without_a_seq_is_not_reported_and_nothing_is_stored(
    cx: &mut TestAppContext,
) {
    let (h, cx) = harness(cx);
    open_group(&h, cx);
    activate(cx);
    h.feed(cx, [history("g", vec![without_seq(text("g", 1))], true)]);
    assert!(
        h.commands().is_empty(),
        "a cached copy without a seq is not reported"
    );

    h.feed(cx, [ClientEvent::MessageUpserted(text("g", 1))]);
    assert_eq!(
        h.commands(),
        [mark_read_of(1)],
        "the copy with the seq is reported, with that seq"
    );
    h.feed(cx, [ClientEvent::MessageUpserted(text("g", 1))]);
    assert!(h.commands().is_empty(), "exactly once");
}

#[gpui::test]
fn with_only_an_older_message_having_a_seq_the_older_one_is_reported(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_group(&h, cx);
    h.feed(
        cx,
        [history(
            "g",
            vec![text("g", 1), text("g", 2), without_seq(text("g", 3))],
            true,
        )],
    );
    activate(cx);
    assert_eq!(h.commands(), [mark_read_of(2)]);

    h.feed(cx, [ClientEvent::MessageUpserted(text("g", 3))]);
    assert_eq!(h.commands(), [mark_read_of(3)], "the newer report follows");
}

#[gpui::test]
fn a_refreshed_copy_arriving_after_the_window_lost_focus_is_reported_when_it_is_focused_again(
    cx: &mut TestAppContext,
) {
    let (h, cx) = harness(cx);
    open_group(&h, cx);
    activate(cx);
    h.feed(cx, [history("g", vec![without_seq(text("g", 1))], true)]);
    assert!(h.commands().is_empty());

    cx.deactivate_window();
    h.feed(cx, [ClientEvent::MessageUpserted(text("g", 1))]);
    assert!(h.commands().is_empty(), "the window is in the background");

    activate(cx);
    assert_eq!(h.commands(), [mark_read_of(1)]);
}

#[gpui::test]
fn a_refreshed_copy_arriving_behind_the_log_is_reported_when_it_closes(cx: &mut TestAppContext) {
    with_log_shortcut(cx);
    let (h, cx) = harness(cx);
    open_group(&h, cx);
    activate(cx);
    h.feed(cx, [history("g", vec![without_seq(text("g", 1))], true)]);
    assert!(h.commands().is_empty());

    cx.simulate_keystrokes("secondary-shift-l");
    h.feed(cx, [ClientEvent::MessageUpserted(text("g", 1))]);
    assert!(h.commands().is_empty(), "the log covers the chat");

    click(cx, "log-close");
    assert_eq!(h.commands(), [mark_read_of(1)]);
}

#[gpui::test]
fn a_refreshed_copy_of_a_message_scrolled_out_of_view_is_reported_when_it_is_visible(
    cx: &mut TestAppContext,
) {
    let (h, cx) = harness(cx);
    open_group(&h, cx);
    h.feed(
        cx,
        [history(
            "g",
            (1..=80).map(|i| without_seq(text("g", i))).collect(),
            true,
        )],
    );
    scroll(cx, 800.);
    activate(cx);
    assert!(h.commands().is_empty(), "nothing visible has a seq");

    h.feed(cx, [ClientEvent::MessageUpserted(text("g", 80))]);
    assert!(
        h.commands().is_empty(),
        "the refreshed message is out of view"
    );

    scroll(cx, -1_000_000.);
    cx.run_until_parked();
    assert_eq!(h.commands(), [mark_read_of(80)]);
}

#[gpui::test]
fn a_refreshed_copy_of_another_chat_than_the_open_one_is_not_reported(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_group(&h, cx);
    activate(cx);
    h.feed(cx, [history("g", vec![without_seq(text("g", 1))], true)]);
    assert!(h.commands().is_empty());

    click(cx, row!("p"));
    h.feed(cx, [history("p", vec![without_seq(text("p", 1))], true)]);
    h.commands();
    h.feed(cx, [ClientEvent::MessageUpserted(text("g", 1))]);
    assert!(
        h.commands().is_empty(),
        "the chat is not open any more, nothing is reported for it"
    );
}

// ---- close the viewer on its free space (VC 1.1) ----
//
// Every (re)open here is at index 0, so the position label is `viewer-pos-1-4`: `debug_bounds` keeps the
// selector of an earlier index after a reopen. Points are computed from the bounds of the overlay and
// of its controls, never hard-coded.

/// Online, chat "g" with a text message and four pictures, the viewer open at the first picture.
fn viewer_chat(cx: &mut TestAppContext) -> (Harness, &mut VisualTestContext) {
    let (h, cx) = harness(cx);
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Online)]);
    open_with(&h, cx, vec![text("g", 1), four_pictures()]);
    open_viewer(&h, cx, ts(2), 0);
    (h, cx)
}

/// A point on the dim space left of the picture band, in the middle of its height.
fn dim_space(cx: &mut VisualTestContext) -> Point<Pixels> {
    let overlay = bounds(cx, "viewer").expect("the viewer is on screen");
    point(overlay.left() + px(8.), overlay.center().y)
}

/// Every place of the overlay that is neither the picture nor a control (design D1).
fn free_places(cx: &mut VisualTestContext) -> Vec<(&'static str, Point<Pixels>)> {
    let overlay = bounds(cx, "viewer").expect("the viewer is on screen");
    let picture = bounds(cx, "viewer-image").unwrap();
    let prev = bounds(cx, "viewer-prev").unwrap();
    let close = bounds(cx, "viewer-close").unwrap();
    let label = bounds(cx, "viewer-pos-1-4").unwrap();
    vec![
        ("the dim space left of the picture band", dim_space(cx)),
        (
            "the dim space right of the picture band",
            point(overlay.right() - px(8.), overlay.center().y),
        ),
        (
            "the gap between the previous control and the picture",
            point((prev.right() + picture.left()) / 2., picture.center().y),
        ),
        (
            "the arrows' column above the previous control",
            point(prev.center().x, prev.top() - px(10.)),
        ),
        (
            "the band above the picture",
            point(picture.center().x, picture.top() - px(8.)),
        ),
        (
            "the band below the picture",
            point(picture.center().x, picture.bottom() + px(8.)),
        ),
        (
            "the empty part of the top bar",
            point(label.center().x, label.center().y),
        ),
        (
            "the padding of the top bar",
            point(overlay.left() + px(4.), label.center().y),
        ),
        (
            "the gap between the position label and the close control",
            point(close.left() - px(6.), close.center().y),
        ),
        (
            "the position label",
            point(label.left() + px(4.), label.center().y),
        ),
        (
            "the empty part of the bottom bar, left",
            point(overlay.left() + px(40.), overlay.bottom() - px(32.)),
        ),
        (
            "the empty part of the bottom bar, right",
            point(overlay.right() - px(40.), overlay.bottom() - px(32.)),
        ),
    ]
}

fn assert_closed(h: &Harness, cx: &mut VisualTestContext, what: &str) {
    cx.run_until_parked();
    assert_eq!(viewer_at(h, cx), None, "{what}: the viewer closed");
    assert!(!blocked(h, cx), "{what}: nothing blocks the chat");
}

#[gpui::test]
fn a_click_on_the_free_space_closes_the_viewer(cx: &mut TestAppContext) {
    let (h, cx) = viewer_chat(cx);
    for (what, at) in free_places(cx) {
        open_viewer(&h, cx, ts(2), 0);
        assert_eq!(viewer_at(&h, cx), Some((ts(2), 0)), "{what}: reopened");
        cx.simulate_click(at, Modifiers::none());
        assert_closed(&h, cx, what);
    }

    // The status text of a running download is free space too.
    open_viewer(&h, cx, ts(2), 0);
    click(cx, "viewer-download");
    h.commands();
    assert!(shown(cx, "viewer-status"));
    let status = bounds(cx, "viewer-status").unwrap().center();
    cx.simulate_click(status, Modifiers::none());
    assert_closed(&h, cx, "the status text of a running download");
}

#[gpui::test]
fn a_click_on_the_picture_or_a_control_keeps_the_viewer_open(cx: &mut TestAppContext) {
    let (h, cx) = viewer_chat(cx);
    let still_open = |cx: &mut VisualTestContext, what: &str, index: usize| {
        cx.run_until_parked();
        assert_eq!(
            viewer_at(&h, cx),
            Some((ts(2), index)),
            "{what}: the viewer stays open"
        );
    };

    click(cx, "viewer-image");
    still_open(cx, "the picture", 0);
    click(cx, "viewer-prev");
    still_open(cx, "the dimmed previous control", 0);
    click(cx, "viewer-next");
    still_open(cx, "the next control", 1);
    click(cx, "viewer-prev");
    still_open(cx, "the previous control", 0);

    h.commands();
    click(cx, "viewer-download");
    still_open(cx, "the download action", 0);
    assert_eq!(
        h.commands(),
        [Command::Download {
            media: original("v/1"),
            name: Some("v/1.jpg".into())
        }],
        "one download"
    );

    let dir = tempfile::tempdir().unwrap();
    let path = saved_file(&dir, "v1.jpg");
    saved(&h, cx, &original("v/1"), &path);
    assert!(shown(cx, "viewer-reveal"));
    click(cx, "viewer-reveal");
    still_open(cx, "the reveal action", 0);
    assert!(h.commands().is_empty(), "revealing is local");

    click(cx, "viewer-close");
    assert_closed(&h, cx, "the close control");
}

#[gpui::test]
fn a_click_on_the_inert_download_keeps_the_viewer_open(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Offline)]);
    open_with(&h, cx, vec![four_pictures()]);
    open_viewer(&h, cx, ts(2), 0);
    click(cx, "viewer-download");
    cx.run_until_parked();
    assert_eq!(viewer_at(&h, cx), Some((ts(2), 0)));
    assert!(h.commands().is_empty(), "offline: nothing is sent");
}

#[gpui::test]
fn only_a_press_and_a_release_on_the_free_space_close_the_viewer(cx: &mut TestAppContext) {
    let (h, cx) = viewer_chat(cx);
    h.commands();
    let overlay = bounds(cx, "viewer").unwrap();
    let free = dim_space(cx);
    let other_free = point(overlay.right() - px(8.), overlay.center().y);
    let picture = bounds(cx, "viewer-image").unwrap().center();
    let next = bounds(cx, "viewer-next").unwrap().center();
    let download = bounds(cx, "viewer-download").unwrap().center();
    let gestures = [
        ("the picture to the free space", picture, free),
        ("the download action to the free space", download, free),
        ("the free space to the picture", free, picture),
        ("the free space to a control", free, next),
    ];
    for (what, from, to) in gestures {
        press(cx, from, 1, Modifiers::none());
        release(cx, to);
        cx.run_until_parked();
        assert_eq!(
            viewer_at(&h, cx),
            Some((ts(2), 0)),
            "pressed on {what}: the viewer stays open, on the same picture"
        );
    }
    assert!(h.commands().is_empty(), "no download started");

    press(cx, free, 1, Modifiers::none());
    release(cx, other_free);
    assert_closed(&h, cx, "two different free points");
}

#[gpui::test]
fn the_opening_click_and_a_click_series_do_not_close_the_viewer(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Online)]);
    let single = MessageBody::Image {
        media: media("s/1", MediaKind::Thumbnail),
        width: 600,
        height: 1200,
        caption: None,
        name: None,
    };
    open_with(
        &h,
        cx,
        vec![message("g", 1, "alice", false, single), pictures(4)],
    );

    click(cx, CELLS[2]);
    assert_eq!(viewer_at(&h, cx), Some((ts(2), 2)));
    cx.run_until_parked();
    assert_eq!(
        viewer_at(&h, cx),
        Some((ts(2), 2)),
        "the click on a cell opens the viewer and does not close it"
    );
    cx.simulate_keystrokes("escape");
    assert_eq!(viewer_at(&h, cx), None);

    click(cx, msg!(1, "image"));
    cx.run_until_parked();
    assert_eq!(
        viewer_at(&h, cx),
        Some((ts(1), 0)),
        "the click on the single image opens the viewer and does not close it"
    );

    // The second click of a series, on the free space: ignored. The next ordinary click closes.
    let free = dim_space(cx);
    press(cx, free, 2, Modifiers::none());
    cx.simulate_event(gpui::MouseUpEvent {
        position: free,
        modifiers: Modifiers::none(),
        button: MouseButton::Left,
        click_count: 2,
    });
    cx.run_until_parked();
    assert_eq!(
        viewer_at(&h, cx),
        Some((ts(1), 0)),
        "a click with click_count 2 leaves the viewer open"
    );
    cx.simulate_click(free, Modifiers::none());
    assert_closed(&h, cx, "the next ordinary click");
}

#[gpui::test]
fn a_right_click_on_the_free_space_leaves_the_viewer_open(cx: &mut TestAppContext) {
    let (h, cx) = viewer_chat(cx);
    let free = dim_space(cx);
    cx.simulate_mouse_down(free, MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(free, MouseButton::Right, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(viewer_at(&h, cx), Some((ts(2), 0)));
}

#[gpui::test]
fn the_closing_click_does_not_reach_the_chat_and_the_composer_takes_the_focus(
    cx: &mut TestAppContext,
) {
    let (h, cx) = harness(cx);
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Online)]);
    // Small pictures, so the box leaves most of the chat uncovered by anything but the dim space.
    let items = ["v/1", "v/2", "v/3", "v/4"]
        .map(|id| GalleryItem {
            width: 100,
            height: 100,
            ..picture(id)
        })
        .to_vec();
    let small = MessageBody::Gallery {
        items,
        caption: None,
    };
    open_with(
        &h,
        cx,
        vec![text("g", 1), message("g", 2, "alice", false, small)],
    );
    open_viewer(&h, cx, ts(2), 0);
    // A free point right over the text message beneath the overlay: a corner of its bubble that lies
    // neither on the picture nor on a control.
    let message = bounds(cx, msg!(1)).expect("the text message is under the viewer");
    let covered: Vec<_> = ["viewer-image", "viewer-prev", "viewer-next", "viewer-close"]
        .into_iter()
        .map(|selector| bounds(cx, selector).unwrap())
        .collect();
    let at = [
        point(message.left() + px(4.), message.top() + px(4.)),
        point(message.right() - px(4.), message.top() + px(4.)),
        point(message.left() + px(4.), message.bottom() - px(4.)),
        point(message.right() - px(4.), message.bottom() - px(4.)),
    ]
    .into_iter()
    .find(|at| covered.iter().all(|b| !b.contains(at)))
    .expect("a point of the message is free space");
    h.commands();

    cx.simulate_click(at, Modifiers::none());
    assert_closed(&h, cx, "the click over the message");
    assert!(
        h.commands().is_empty(),
        "no command: nothing sent, nothing read"
    );
    assert!(!in_mode(&h, cx), "no message mode started");
    assert_eq!(marked(&h, cx), None);
    cx.simulate_input("!");
    assert_eq!(composer_text(&h, cx), "!", "the composer has the focus");
}

#[gpui::test]
fn voice_messages_and_videos_open_no_viewer(cx: &mut TestAppContext) {
    let (h, cx) = voice_chat(
        cx,
        vec![
            voice_message(1, "vo", None),
            video_message(2, "vf", "clip.mp4", Some(42_000)),
        ],
    );
    open_viewer(&h, cx, ts(1), 0);
    assert_eq!(viewer_at(&h, cx), None, "a voice message has no viewer");
    open_viewer(&h, cx, ts(2), 0);
    assert_eq!(viewer_at(&h, cx), None, "a video has no viewer");

    click(cx, msg!(1, "voice"));
    cx.run_until_parked();
    assert_eq!(viewer_at(&h, cx), None, "a click on the voice bubble");
    click(cx, msg!(2, "video-play"));
    cx.run_until_parked();
    assert_eq!(viewer_at(&h, cx), None, "a click on the video card");
}

// ---- chat info layout (CIP 1.1) ----

/// `open_info`, then the member list of the panel's first view.
fn open_info_list(h: &Harness, cx: &mut VisualTestContext) {
    open_info(h, cx);
    click(cx, "info-row-members");
    assert!(h.commands().is_empty(), "choosing the row sends nothing");
}

#[gpui::test]
fn a_groups_panel_opens_on_its_first_view_and_not_on_the_list(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_info(&h, cx);
    h.feed(cx, [alice_list("Алиса")]);
    assert!(shown(cx, "info-panel"));
    assert!(shown(cx, "info-avatar"), "the header shows the avatar");
    let avatar = bounds(cx, "info-avatar").expect("the avatar is painted");
    let panel = bounds(cx, "info-panel").expect("the panel is painted");
    assert_eq!(
        (f32::from(avatar.size.width), f32::from(avatar.size.height)),
        (56., 56.),
        "design D1: a 56 px avatar"
    );
    assert!(
        avatar.top() >= panel.top() && avatar.left() >= panel.left(),
        "the avatar lies inside the panel, the header grew to hold it"
    );
    assert!(shown(cx, "info-title"));
    assert!(shown(cx, "info-row-members"));
    assert!(shown(cx, "info-row-members-count"), "the list has loaded");
    assert!(!shown(cx, "info-members"), "the list is not drawn at once");
    assert!(!shown(cx, "member-a"));
    assert!(
        !shown(cx, "info-back"),
        "the first view has nothing to go back to"
    );
    assert!(shown(cx, "info-close"));
}

#[gpui::test]
fn the_header_avatar_shows_the_initials_of_a_chat_without_an_image(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_info(&h, cx);
    assert!(shown(cx, "info-avatar-initials"));
    assert!(!shown(cx, "info-avatar-image"));
}

/// The view the panel is on. A selector only proves that something was painted: gpui keeps the debug
/// bounds of an element that is no longer painted, so a view that went away is read from the state.
fn info_view(h: &Harness, cx: &mut VisualTestContext) -> crate::info_panel::InfoView {
    h.desktop.read_with(cx, |d, _| d.info_view())
}

#[gpui::test]
fn the_row_is_shown_without_a_number_while_the_list_is_loading_or_failed(cx: &mut TestAppContext) {
    use crate::info_panel::InfoView;
    let (h, cx) = harness(cx);
    open_info(&h, cx);
    assert!(shown(cx, "info-row-members"), "loading");
    assert!(!shown(cx, "info-row-members-count"));

    h.feed(cx, [members_failed("g", "сервер ответил ошибкой", false)]);
    assert!(shown(cx, "info-row-members"), "failed");
    assert!(!shown(cx, "info-row-members-count"));
    assert!(!shown(cx, "info-error"), "the first view is not the list");

    click(cx, "info-row-members");
    assert_eq!(info_view(&h, cx), InfoView::Members);
    assert!(shown(cx, "info-error"), "the row leads to the error");
    assert!(shown(cx, "info-back"));
}

#[gpui::test]
fn the_row_is_shown_without_a_number_when_the_list_is_unavailable_offline(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_info(&h, cx);
    h.feed(cx, [members_failed("g", "Нет соединения", true)]);
    assert!(shown(cx, "info-row-members"));
    assert!(!shown(cx, "info-row-members-count"));
    assert!(!shown(cx, "info-offline"), "the first view is not the list");
    click(cx, "info-row-members");
    assert!(
        shown(cx, "info-offline"),
        "the row leads to the offline notice"
    );
}

#[gpui::test]
fn a_loaded_list_that_arrives_while_offline_has_no_number(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_info(&h, cx);
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Offline)]);
    h.feed(cx, [alice_list("Алиса")]);
    assert!(shown(cx, "info-row-members"));
    assert!(
        !shown(cx, "info-row-members-count"),
        "the list is shown as unavailable, so it has no number"
    );
    click(cx, "info-row-members");
    assert!(shown(cx, "info-offline"));
    assert!(!shown(cx, "member-a"));
}

#[gpui::test]
fn the_row_opens_the_list_and_back_returns_with_the_list_state_unchanged(cx: &mut TestAppContext) {
    use crate::info_panel::InfoView;
    let (h, cx) = harness(cx);
    open_info(&h, cx);
    h.feed(cx, [alice_list("Алиса")]);
    assert_eq!(info_view(&h, cx), InfoView::Root);
    let before = members_now(&h, cx);

    click(cx, "info-row-members");
    assert_eq!(info_view(&h, cx), InfoView::Members);
    assert!(shown(cx, "info-members"));
    assert!(shown(cx, "member-a"));
    assert!(shown(cx, "info-back"));
    assert!(shown(cx, "info-count"));
    assert!(shown(cx, "info-avatar"), "the header stays");
    assert!(shown(cx, "info-title"));
    assert!(shown(cx, "info-close"));

    click(cx, "info-back");
    assert_eq!(info_view(&h, cx), InfoView::Root);
    assert!(info_open(&h, cx), "back does not close the panel");
    assert_eq!(members_now(&h, cx), before, "the list state is kept");
    assert!(
        h.commands().is_empty(),
        "no request on the way there and back"
    );

    click(cx, "info-row-members");
    assert_eq!(
        info_view(&h, cx),
        InfoView::Members,
        "the row is on the first view again"
    );
    click(cx, "info-close");
    assert!(
        !info_open(&h, cx),
        "the close control closes the whole panel"
    );
}

#[gpui::test]
fn the_list_view_shows_the_states_of_the_list_under_the_back_control(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_info_list(&h, cx);
    assert!(shown(cx, "info-back"));
    assert!(shown(cx, "info-loading"));
    h.feed(cx, [members_failed("g", "сервер ответил ошибкой", false)]);
    assert!(shown(cx, "info-error"));
    click(cx, "info-retry");
    assert_eq!(h.commands(), [Command::LoadMembers(chat_g())]);
    assert_eq!(
        members_now(&h, cx),
        Some(crate::store::MembersState::Loading)
    );
    assert_eq!(
        info_view(&h, cx),
        crate::info_panel::InfoView::Members,
        "the retry stays in the list view"
    );
}

#[gpui::test]
fn closing_reopening_and_changing_the_chat_return_to_the_first_view(cx: &mut TestAppContext) {
    use crate::info_panel::InfoView;
    let (h, cx) = harness(cx);
    open_info(&h, cx);
    h.feed(cx, [alice_list("Алиса")]);

    click(cx, "info-row-members");
    assert_eq!(info_view(&h, cx), InfoView::Members);
    click(cx, "info-close");
    assert_eq!(info_view(&h, cx), InfoView::Root, "the close control");
    click(cx, "chat-header");
    h.commands();
    assert_eq!(info_view(&h, cx), InfoView::Root, "reopened");

    click(cx, "info-row-members");
    click(cx, "chat-header");
    assert!(!info_open(&h, cx));
    assert_eq!(info_view(&h, cx), InfoView::Root, "the header toggle");
    click(cx, "chat-header");
    h.commands();
    assert_eq!(info_view(&h, cx), InfoView::Root);

    click(cx, "info-row-members");
    cx.simulate_keystrokes("escape");
    assert!(!info_open(&h, cx), "Escape closes the whole panel");
    assert_eq!(info_view(&h, cx), InfoView::Root, "Escape");

    click(cx, "chat-header");
    h.commands();
    click(cx, "info-row-members");
    assert_eq!(info_view(&h, cx), InfoView::Members);
    click(cx, row!("p"));
    assert!(!info_open(&h, cx));
    assert_eq!(info_view(&h, cx), InfoView::Root, "another chat");
    click(cx, row!("g"));
    click(cx, "chat-header");
    h.commands();
    assert_eq!(info_view(&h, cx), InfoView::Root, "back to the first chat");
}

#[gpui::test]
fn a_private_chat_has_no_first_view_and_shows_its_partner(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    go_online(&h, cx);
    open_group(&h, cx);
    click(cx, row!("p"));
    h.feed(cx, [chunk("p", 1..=2, true)]);
    h.commands();
    click(cx, "chat-header");
    assert_eq!(
        h.commands(),
        [Command::LoadMembers(ChatId("p".into()))],
        "the core answers from the chat row; nothing else is asked"
    );
    h.feed(
        cx,
        [members_of(
            "p",
            vec![member("anna", "Анна", MemberRole::Member, false)],
            false,
        )],
    );
    assert!(shown(cx, "info-avatar"));
    assert!(shown(cx, "info-title"));
    assert!(shown(cx, "member-anna"), "the partner row");
    assert!(!shown(cx, "info-row-members"));
    assert!(!shown(cx, "info-back"));
}

#[gpui::test]
fn a_channel_reaches_the_refusal_of_its_list_through_the_row(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_group(&h, cx);
    click(cx, row!("ch"));
    h.feed(cx, [chunk("ch", 1..=2, true)]);
    h.commands();
    click(cx, "chat-header");
    h.commands();
    h.feed(
        cx,
        [members_failed(
            "ch",
            "список участников недоступен для этой учётной записи",
            false,
        )],
    );
    assert!(shown(cx, "info-row-members"));
    assert!(!shown(cx, "info-row-members-count"));
    assert!(!shown(cx, "info-error"), "the first view is not the list");
    click(cx, "info-row-members");
    assert!(shown(cx, "info-error-reason"));
    assert!(!shown(cx, "info-empty"), "a refusal is not an empty list");
}

fn layout_members(count: usize, partial: bool) -> crate::store::MembersState {
    crate::store::MembersState::Ready(ChatMembers {
        chat: chat_g(),
        users: (0..count)
            .map(|i| {
                member(
                    &format!("u{i}"),
                    &format!("Участник {i}"),
                    MemberRole::Member,
                    false,
                )
            })
            .collect(),
        partial,
    })
}

#[test]
fn the_count_beside_the_row_is_the_loaded_number_and_a_plus_for_a_bounded_list() {
    use crate::info_panel::members_count_text;
    use crate::store::MembersState;
    let online = ConnectionState::Online;
    assert_eq!(
        members_count_text(Some(&layout_members(3, false)), online),
        Some("3".to_string())
    );
    assert_eq!(
        members_count_text(Some(&layout_members(50, true)), online),
        Some("50+".to_string()),
        "a bounded list is never the number alone"
    );
    assert_eq!(
        members_count_text(None, online),
        None,
        "no request made yet"
    );
    assert_eq!(
        members_count_text(Some(&MembersState::Loading), online),
        None
    );
    let failed = MembersState::Failed {
        reason: "r".into(),
        offline: false,
    };
    assert_eq!(members_count_text(Some(&failed), online), None);
    let offline_failure = MembersState::Failed {
        reason: "r".into(),
        offline: true,
    };
    assert_eq!(members_count_text(Some(&offline_failure), online), None);
    for connection in [ConnectionState::Offline, ConnectionState::Connecting] {
        assert_eq!(
            members_count_text(Some(&layout_members(3, false)), connection),
            None,
            "a list shown as unavailable has no number either ({connection:?})"
        );
    }
}

#[test]
fn the_first_view_has_the_members_row_for_groups_and_channels_and_none_for_a_private_chat() {
    use crate::info_panel::{RootRow, root_rows};
    let ready = layout_members(2, false);
    for kind in [ChatKind::Group, ChatKind::Channel] {
        for (state, connection, count) in [
            (Some(&ready), ConnectionState::Online, Some("2".into())),
            (None, ConnectionState::Offline, None),
        ] {
            let members = RootRow::Members { count };
            let search = RootRow::Search {
                channel: kind == ChatKind::Channel,
            };
            let rows = root_rows(kind, state, connection);
            if kind == ChatKind::Group {
                assert_eq!(rows, [members, search, RootRow::Media, RootRow::Important]);
            } else {
                assert_eq!(rows, [members, search, RootRow::Media]);
            }
        }
    }
    assert_eq!(
        root_rows(ChatKind::Private, Some(&ready), ConnectionState::Online),
        [
            RootRow::Search { channel: false },
            RootRow::Media,
            RootRow::Important
        ]
    );
}

mod chat_changes;
mod chat_search;
mod media_lists;
mod meeting_bar;
