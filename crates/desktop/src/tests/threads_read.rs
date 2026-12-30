//! The thread list and the thread view (THREADS 3.4, add-threads-write).

use super::*;

fn tid(n: i64) -> ThreadId {
    ThreadId(format!("100/0/p_{}", 1_700_000_000_000_000 + n))
}

/// The id a thread's messages and pages go under.
fn thread_chat(n: i64) -> ChatId {
    ChatId(tid(n).0)
}

/// A thread row of the chat "g": the parent message has timestamp `900 + n`, so that its selector never
/// meets a reply's.
fn thread_row(n: i64, last_ts: i64, unread: u32, muted: bool) -> ThreadSummary {
    ThreadSummary {
        id: tid(n),
        parent_chat: chat_g(),
        parent_chat_title: format!("Команда {n}"),
        parent: Some(message(
            "g",
            900 + n,
            "bob",
            false,
            MessageBody::Text(format!("исходное {n}")),
        )),
        replies: unread + 1,
        unread,
        last_ts,
        last_seen_seq: 1,
        muted,
    }
}

fn parentless(mut row: ThreadSummary) -> ThreadSummary {
    row.parent = None;
    row
}

fn reply_in(n: i64, i: i64) -> Message {
    text(&tid(n).0, i)
}

fn thread_events(rows: Vec<ThreadSummary>) -> Vec<ClientEvent> {
    vec![
        ClientEvent::ChatsReplaced(vec![
            chat("g", ChatKind::Group, "Команда", Some(1)),
            chat("p", ChatKind::Private, "Анна", Some(1)),
        ]),
        ClientEvent::Threads(rows),
    ]
}

fn threads_harness(
    cx: &mut TestAppContext,
    rows: Vec<ThreadSummary>,
) -> (Harness, &mut VisualTestContext) {
    harness_with(cx, thread_events(rows), |_, _| {})
}

/// The thread list opened through the sidebar entry; the commands of the opening are dropped.
fn open_thread_list(h: &Harness, cx: &mut VisualTestContext) {
    click(cx, "sidebar-threads");
    h.commands();
}

/// Thread `n` opened in a session with no chat selected, `messages` loaded as its newest page; the
/// commands of the opening are dropped.
fn open_thread_view(
    h: &Harness,
    cx: &mut VisualTestContext,
    n: i64,
    messages: Vec<Message>,
    reached_start: bool,
) {
    h.store.update(cx, |s, cx| s.select_thread(tid(n), cx));
    h.feed(cx, [history(&tid(n).0, messages, reached_start)]);
    h.commands();
}

const MENU_ENTRIES: [&str; 9] = [
    "menu-reactions",
    "menu-reactors",
    "menu-quote",
    "menu-reply",
    "menu-discuss",
    "menu-copy",
    "menu-select",
    "menu-edit",
    "menu-delete",
];

fn shown_menu_entries(cx: &mut VisualTestContext) -> Vec<&'static str> {
    MENU_ENTRIES
        .into_iter()
        .filter(|selector| shown(cx, selector))
        .collect()
}

#[test]
fn replies_are_counted_with_the_russian_plural() {
    use crate::format::replies_label;
    for (n, label) in [
        (0, "0 ответов"),
        (1, "1 ответ"),
        (2, "2 ответа"),
        (4, "4 ответа"),
        (5, "5 ответов"),
        (11, "11 ответов"),
        (12, "12 ответов"),
        (14, "14 ответов"),
        (21, "21 ответ"),
        (22, "22 ответа"),
        (25, "25 ответов"),
        (101, "101 ответ"),
        (111, "111 ответов"),
        (112, "112 ответов"),
    ] {
        assert_eq!(replies_label(n), label);
    }
}

#[test]
fn the_list_body_follows_the_state_and_the_query() {
    use crate::store::ThreadsState;
    use crate::threads::{ListBody, list_body};
    let mut state = ThreadsState::default();
    assert_eq!(
        list_body(&state, 0, ""),
        ListBody::Loading,
        "nothing is known yet"
    );
    state.error = true;
    assert_eq!(list_body(&state, 0, ""), ListBody::Failed);

    state.error = false;
    state.loaded = true;
    assert_eq!(
        list_body(&state, 0, ""),
        ListBody::Empty,
        "no thread at all, whatever the filter"
    );

    state.rows = vec![thread_row(1, 10, 0, false), thread_row(2, 20, 0, false)];
    assert_eq!(list_body(&state, 2, ""), ListBody::Rows);
    assert_eq!(
        list_body(&state, 0, ""),
        ListBody::UnreadEmpty,
        "threads exist and none passes: only the unread filter can do that"
    );
    assert_eq!(
        list_body(&state, 0, "нет такого"),
        ListBody::NoMatch,
        "a query that matches nothing is not «no unread threads»"
    );
    state.error = true;
    assert_eq!(
        list_body(&state, 2, ""),
        ListBody::Rows,
        "a failed refresh keeps the rows"
    );
}

#[test]
fn a_row_shows_the_chat_the_time_the_parent_and_the_reply_count() {
    use crate::format::chat_time;
    use crate::threads::row_text;
    let clock = Clock::fixed(ts(10_000), 0);
    let mut row = thread_row(1, 40, 2, false);
    row.parent_chat_title = "Команда".into();
    row.parent.as_mut().unwrap().author_name = Some("Борис".into());
    row.parent.as_mut().unwrap().body = MessageBody::Text("первая\nвторая   строка".into());
    row.replies = 3;
    let shown = row_text(&row, clock);
    assert_eq!(shown.chat, "Команда");
    assert_eq!(shown.time, chat_time(ts(40), clock));
    assert_eq!(shown.author.as_deref(), Some("Борис"));
    assert_eq!(shown.text, "первая вторая строка", "one line");
    assert_eq!(shown.replies, "3 ответа");

    let gone = row_text(&parentless(row), clock);
    assert_eq!(gone.author, None);
    assert_eq!(gone.text, "Сообщение недоступно");
}

#[test]
fn the_view_header_names_the_parent_chat_and_counts_the_replies() {
    use crate::threads::header_title;
    assert_eq!(
        header_title(Some(("Команда", 2))),
        "Тред · Команда · 2 ответа"
    );
    assert_eq!(header_title(None), "Тред", "nothing tells them yet");
}

#[gpui::test]
fn the_threads_entry_sits_between_the_search_row_and_the_filter_pills(cx: &mut TestAppContext) {
    let (_h, cx) = threads_harness(cx, vec![]);
    assert!(shown(cx, "sidebar-threads"));
    assert!(y(cx, "search") < y(cx, "sidebar-threads"));
    assert!(y(cx, "sidebar-threads") < y(cx, "filter-all"));
}

#[gpui::test]
fn the_entry_badge_is_shown_for_unmuted_unread_threads(cx: &mut TestAppContext) {
    let (_h, cx) = threads_harness(
        cx,
        vec![
            thread_row(1, 30, 2, false),
            thread_row(2, 20, 0, false),
            thread_row(3, 10, 4, true),
        ],
    );
    assert!(shown(cx, "sidebar-threads-badge"));
}

#[gpui::test]
fn the_entry_has_no_badge_when_only_muted_or_read_threads_are_unread(cx: &mut TestAppContext) {
    let (_h, cx) = threads_harness(
        cx,
        vec![thread_row(1, 30, 0, false), thread_row(2, 10, 4, true)],
    );
    assert!(shown(cx, "sidebar-threads"));
    assert!(!shown(cx, "sidebar-threads-badge"));
}

#[gpui::test]
fn the_entry_opens_the_list_and_asks_for_it(cx: &mut TestAppContext) {
    let (h, cx) = threads_harness(
        cx,
        vec![thread_row(1, 20, 0, false), thread_row(2, 30, 0, false)],
    );
    assert!(!shown(cx, "threads-list"));
    assert!(h.commands().is_empty());

    click(cx, "sidebar-threads");
    assert_eq!(h.commands(), [Command::LoadThreads]);
    assert!(shown(cx, "threads-list"));
    assert!(shown(cx, "thread-row-0") && shown(cx, "thread-row-1"));
    assert!(
        y(cx, "thread-row-0") < y(cx, "thread-row-1"),
        "the newest reply first"
    );
    assert!(shown(cx, "threads-back") && shown(cx, "threads-filter-unread"));
}

#[gpui::test]
fn the_list_takes_the_place_of_the_filter_pills_and_the_chat_list_and_back_restores_them(
    cx: &mut TestAppContext,
) {
    let (_h, cx) = harness_with(
        cx,
        thread_events(vec![thread_row(1, 20, 0, false)]),
        |d, cx| d.open_threads(cx),
    );
    assert!(shown(cx, "threads-list") && shown(cx, "threads-back"));
    assert!(!shown(cx, "filter-all"), "the pills are not painted");
    assert!(!shown(cx, "chat-list"), "nor the chat list");
    assert!(
        shown(cx, "search"),
        "the search row stays, it filters the threads"
    );

    click(cx, "threads-back");
    assert!(shown(cx, "filter-all"));
    assert!(shown(cx, "chat-list"));
}

#[gpui::test]
fn an_unread_thread_has_a_mark_and_a_muted_one_keeps_it(cx: &mut TestAppContext) {
    let (h, cx) = threads_harness(
        cx,
        vec![
            thread_row(1, 30, 2, false),
            thread_row(2, 20, 0, false),
            thread_row(3, 10, 3, true),
        ],
    );
    open_thread_list(&h, cx);
    assert!(shown(cx, "thread-row-0-unread"));
    assert!(!shown(cx, "thread-row-1-unread"), "a read thread has none");
    assert!(shown(cx, "thread-row-2-unread"), "muted, still marked");
}

#[gpui::test]
fn the_unread_filter_toggles_and_keeps_muted_unread_threads(cx: &mut TestAppContext) {
    let (h, cx) = threads_harness(
        cx,
        vec![thread_row(1, 30, 0, false), thread_row(2, 20, 1, true)],
    );
    open_thread_list(&h, cx);
    assert!(
        !shown(cx, "thread-row-0-unread"),
        "the read thread is first"
    );

    click(cx, "threads-filter-unread");
    assert!(
        shown(cx, "thread-row-0-unread"),
        "the unread muted one moved up"
    );

    click(cx, "threads-filter-unread");
    assert!(
        shown(cx, "thread-row-1-unread"),
        "the filter is off: the read thread is first again"
    );
    assert!(h.commands().is_empty(), "filtering asks nothing");
}

#[gpui::test]
fn an_empty_list_says_there_are_no_threads(cx: &mut TestAppContext) {
    let (h, cx) = threads_harness(cx, vec![]);
    open_thread_list(&h, cx);
    assert!(shown(cx, "threads-empty"));
    assert!(!shown(cx, "thread-row-0"));
}

#[gpui::test]
fn an_unread_filter_without_unread_threads_says_so(cx: &mut TestAppContext) {
    let (h, cx) = threads_harness(cx, vec![thread_row(1, 30, 0, false)]);
    open_thread_list(&h, cx);
    assert!(!shown(cx, "threads-unread-empty"));
    click(cx, "threads-filter-unread");
    assert!(shown(cx, "threads-unread-empty"));
    assert!(!shown(cx, "threads-empty"));
}

#[gpui::test]
fn a_list_that_is_not_loaded_shows_the_loading_state(cx: &mut TestAppContext) {
    let (h, cx) = harness_with(
        cx,
        vec![ClientEvent::ChatsReplaced(vec![chat(
            "g",
            ChatKind::Group,
            "Команда",
            Some(1),
        )])],
        |_, _| {},
    );
    open_thread_list(&h, cx);
    assert!(shown(cx, "threads-loading"));
    assert!(!shown(cx, "threads-empty") && !shown(cx, "threads-error"));
}

#[gpui::test]
fn a_failed_list_shows_the_error_and_the_retry_asks_again(cx: &mut TestAppContext) {
    let (h, cx) = harness_with(
        cx,
        vec![ClientEvent::ChatsReplaced(vec![chat(
            "g",
            ChatKind::Group,
            "Команда",
            Some(1),
        )])],
        |_, _| {},
    );
    open_thread_list(&h, cx);
    h.feed(cx, [ClientEvent::ThreadsFailed]);
    assert!(shown(cx, "threads-error"));
    assert!(!shown(cx, "threads-loading"));

    click(cx, "threads-retry");
    assert_eq!(h.commands(), [Command::LoadThreads]);
    assert!(shown(cx, "threads-loading"), "the retry is on its way");

    h.feed(
        cx,
        [ClientEvent::Threads(vec![thread_row(1, 20, 0, false)])],
    );
    assert!(shown(cx, "thread-row-0"));
}

#[gpui::test]
fn a_row_opens_its_thread_and_the_close_control_leaves_it(cx: &mut TestAppContext) {
    let (h, cx) = threads_harness(cx, vec![thread_row(1, 20, 0, false)]);
    open_group(&h, cx);
    open_thread_list(&h, cx);

    click(cx, "thread-row-0");
    assert_eq!(h.commands(), [Command::OpenThread(tid(1))]);
    h.feed(cx, [history(&tid(1).0, vec![reply_in(1, 1)], true)]);
    assert!(shown(cx, "thread-view"));
    assert!(shown(cx, "thread-header-title"));
    assert!(shown(cx, msg!(1)));

    click(cx, "thread-close");
    assert_eq!(
        h.commands(),
        [Command::OpenChat(chat_g())],
        "the chat that was open comes back"
    );
    h.store
        .read_with(cx, |s, _| assert!(s.selected_thread().is_none()));
}

#[gpui::test]
fn a_thread_shows_its_parent_above_the_replies_and_a_composer_that_asks_for_a_reply(
    cx: &mut TestAppContext,
) {
    let (h, cx) = threads_harness(cx, vec![thread_row(1, 20, 0, false)]);
    open_thread_view(&h, cx, 1, vec![reply_in(1, 1), reply_in(1, 2)], true);

    assert!(shown(cx, "thread-view"));
    assert!(shown(cx, "thread-close"));
    assert!(shown(cx, "thread-parent"));
    assert!(!shown(cx, "thread-parent-missing"));
    assert!(y(cx, "thread-header-title") < y(cx, "thread-parent"));
    assert!(y(cx, "thread-parent") < y(cx, msg!(1)));
    assert!(y(cx, msg!(1)) < y(cx, msg!(2)));
    assert!(shown(cx, "composer-send"));
    assert!(y(cx, msg!(2)) < y(cx, "composer"));
    assert_eq!(placeholder(&h, cx), "Ответ...");

    h.store.update(cx, |s, cx| s.select(chat_g(), cx));
    cx.run_until_parked();
    assert_eq!(placeholder(&h, cx), "Написать сообщение…");
}

fn placeholder(h: &Harness, cx: &mut VisualTestContext) -> String {
    h.desktop
        .read_with(cx, |d, cx| d.composer_input().read(cx).placeholder().into())
}

#[gpui::test]
fn a_thread_whose_parent_is_unknown_shows_a_placeholder_in_its_place(cx: &mut TestAppContext) {
    let (h, cx) = threads_harness(cx, vec![parentless(thread_row(1, 20, 0, false))]);
    open_thread_view(&h, cx, 1, vec![reply_in(1, 1)], true);
    assert!(shown(cx, "thread-parent-missing"));
    assert!(!shown(cx, "thread-parent"));
    assert!(shown(cx, msg!(1)), "the replies are shown all the same");
}

#[gpui::test]
fn the_menu_of_a_reply_offers_all_but_message_mode(cx: &mut TestAppContext) {
    let (h, cx) = threads_harness(cx, vec![thread_row(1, 20, 0, false)]);
    let mut liked = reply_in(1, 1);
    liked.reactions = reactions_of(&[(LIKE, 2)], None);
    open_thread_view(&h, cx, 1, vec![liked], true);

    right_click(cx, msg!(1));
    assert!(shown(cx, "message-menu"));
    assert_eq!(
        shown_menu_entries(cx),
        ["menu-reactions", "menu-reactors", "menu-reply", "menu-copy"]
    );
}

#[gpui::test]
fn the_menu_of_an_own_reply_adds_edit_and_delete(cx: &mut TestAppContext) {
    let (h, cx) = threads_harness(cx, vec![thread_row(1, 20, 0, false)]);
    open_thread_view(&h, cx, 1, vec![own(&tid(1).0, 1, "мой ответ")], true);

    right_click(cx, msg!(1));
    assert!(shown(cx, "message-menu"));
    assert_eq!(
        shown_menu_entries(cx),
        [
            "menu-reactions",
            "menu-reply",
            "menu-copy",
            "menu-edit",
            "menu-delete"
        ]
    );
}

#[gpui::test]
fn a_click_on_a_reaction_of_a_reply_toggles_it_in_the_thread(cx: &mut TestAppContext) {
    let (h, cx) = threads_harness(cx, vec![thread_row(1, 20, 0, false)]);
    let mut liked = reply_in(1, 1);
    liked.reactions = reactions_of(&[(LIKE, 2)], Some(LIKE));
    open_thread_view(&h, cx, 1, vec![liked], true);

    click(cx, msg!(1, "reaction-100102"));
    assert_eq!(h.commands(), [toggle_in_thread(1, LIKE)]);
}

fn toggle_in_thread(i: i64, code: i64) -> Command {
    Command::ToggleReaction {
        chat: thread_chat(1),
        timestamp: ts(i),
        code: ReactionCode(code),
    }
}

#[gpui::test]
fn a_primary_click_on_a_thread_message_does_not_enter_message_mode(cx: &mut TestAppContext) {
    let (h, cx) = threads_harness(cx, vec![thread_row(1, 20, 0, false)]);
    open_thread_view(&h, cx, 1, vec![reply_in(1, 1)], true);

    let b = bounds(cx, msg!(1)).unwrap();
    cx.simulate_click(b.center(), Modifiers::secondary_key());
    assert!(!shown(cx, "selection-bar"));
    assert!(!shown(cx, msg!(1, "check")));
    assert!(h.commands().is_empty());
}

#[gpui::test]
fn older_replies_are_requested_under_the_thread_id(cx: &mut TestAppContext) {
    let (h, cx) = threads_harness(cx, vec![thread_row(1, 200, 0, false)]);
    let id = tid(1).0;
    let page: Vec<Message> = (41..=100).map(|i| text(&id, i)).collect();
    open_thread_view(&h, cx, 1, page, false);
    assert!(h.commands().is_empty(), "the top is off screen");

    scroll_to_top(&h, cx);
    assert_eq!(
        h.commands(),
        [Command::LoadOlder {
            chat: thread_chat(1),
            before: ts(41)
        }]
    );
    assert!(loading_older(&h, cx, &id));
    assert!(shown(cx, "timeline-loading"));

    h.feed(
        cx,
        [history(
            &id,
            (21..=40).map(|i| text(&id, i)).collect(),
            true,
        )],
    );
    assert!(!loading_older(&h, cx, &id));
}

#[gpui::test]
fn the_newest_seen_reply_is_reported_for_the_thread_while_the_window_is_active(
    cx: &mut TestAppContext,
) {
    let (h, cx) = threads_harness(cx, vec![thread_row(1, 20, 3, false)]);
    open_thread_view(&h, cx, 1, vec![reply_in(1, 1), reply_in(1, 2)], true);
    cx.run_until_parked();
    assert!(h.commands().is_empty(), "the window is not active");

    // The parent (901) is newer by its timestamp and is not what is reported.
    activate(cx);
    assert_eq!(h.commands(), [mark_reply(2)]);
    h.feed(cx, [live_reply(reply_in(1, 3))]);
    assert_eq!(h.commands(), [mark_reply(3)]);

    cx.deactivate_window();
    h.feed(cx, [live_reply(reply_in(1, 4))]);
    assert!(shown(cx, msg!(4)), "the live reply is shown");
    assert!(h.commands().is_empty(), "and not reported");
}

fn mark_reply(i: i64) -> Command {
    Command::MarkRead {
        chat: thread_chat(1),
        timestamp: ts(i),
        seq: seq_of(i),
    }
}

#[gpui::test]
fn a_reply_below_the_view_is_not_reported_until_it_is_scrolled_to(cx: &mut TestAppContext) {
    let (h, cx) = threads_harness(cx, vec![thread_row(1, 80, 80, true)]);
    let page = (1..=80).map(|i| reply_in(1, i)).collect();
    open_thread_view(&h, cx, 1, page, true);
    scroll(cx, 800.);
    activate(cx);
    let marks = h.commands();
    let [
        Command::MarkRead {
            chat, timestamp, ..
        },
    ] = marks.as_slice()
    else {
        panic!("one marker expected: {marks:?}")
    };
    assert_eq!(*chat, thread_chat(1));
    assert!((1..80).contains(timestamp), "{timestamp}");

    scroll(cx, -1_000_000.);
    cx.run_until_parked();
    assert_eq!(h.commands(), [mark_reply(80)]);
}

#[gpui::test]
fn the_number_of_the_entry_follows_what_is_read_in_threads_that_are_not_muted(
    cx: &mut TestAppContext,
) {
    let rows = vec![thread_row(1, 20, 5, false), thread_row(2, 30, 4, true)];
    let (h, cx) = threads_harness(cx, rows);
    let total =
        |cx: &mut VisualTestContext| h.store.read_with(cx, |s, _| s.threads().unread_total());
    assert_eq!(total(cx), 5);
    let read = |n, unread, muted| {
        let row = thread_row(n, 20, 5, muted);
        ClientEvent::ThreadUpdated(ThreadSummary { unread, ..row })
    };
    h.feed(cx, [read(2, 0, true)]);
    assert_eq!(total(cx), 5);
    h.feed(cx, [read(1, 3, false)]);
    assert_eq!(total(cx), 3);
    h.feed(cx, [read(1, 0, false)]);
    assert_eq!(total(cx), 0);
}

#[gpui::test]
fn a_thread_opened_again_is_reported_again(cx: &mut TestAppContext) {
    // Its first report may have been refused; the core drops the ones it already took.
    let (h, cx) = threads_harness(cx, vec![thread_row(1, 20, 1, false)]);
    open_thread_view(&h, cx, 1, vec![reply_in(1, 1)], true);
    activate(cx);
    assert_eq!(h.commands(), [mark_reply(1)]);
    h.store.update(cx, |s, cx| s.close_thread(cx));
    cx.run_until_parked();
    h.commands();
    h.store.update(cx, |s, cx| s.select_thread(tid(1), cx));
    h.feed(cx, [history(&tid(1).0, vec![reply_in(1, 1)], true)]);
    assert!(h.commands().contains(&mark_reply(1)));
}

#[gpui::test]
fn the_list_and_an_open_thread_are_shown_from_the_store_while_offline(cx: &mut TestAppContext) {
    let mut events = thread_events(vec![thread_row(1, 20, 1, false)]);
    events.push(ClientEvent::Connection(ConnectionState::Offline));
    let (h, cx) = harness_with(cx, events, |_, _| {});
    click(cx, "sidebar-threads");
    assert_eq!(h.commands(), [Command::LoadThreads]);
    assert!(shown(cx, "thread-row-0"));
    assert!(!shown(cx, "threads-error") && !shown(cx, "threads-empty"));

    click(cx, "thread-row-0");
    h.feed(cx, [history(&tid(1).0, vec![reply_in(1, 1)], true)]);
    assert_eq!(h.commands(), [Command::OpenThread(tid(1))]);
    assert!(shown(cx, "thread-view") && shown(cx, msg!(1)));
}

#[gpui::test]
fn a_reply_to_a_thread_changes_neither_the_open_chat_nor_the_chat_list(cx: &mut TestAppContext) {
    let (h, cx) = threads_harness(cx, vec![thread_row(1, 20, 0, false)]);
    open_with(&h, cx, vec![text("g", 1), text("g", 2)]);
    let before = h.store.read_with(cx, |s, _| s.badge_count());

    h.feed(
        cx,
        [
            ClientEvent::ThreadUpdated(thread_row(1, 50, 1, false)),
            ClientEvent::ThreadMessage {
                thread: tid(1),
                message: reply_in(1, 5),
            },
        ],
    );
    assert_eq!(stamps(&h, cx), [1, 2], "the chat's timeline is the same");
    assert_eq!(h.store.read_with(cx, |s, _| s.badge_count()), before);
    assert!(!shown(cx, msg!(5)), "the open chat does not show the reply");
    assert!(h.commands().is_empty());
}

#[gpui::test]
fn message_mode_and_writes_to_the_parent_are_refused_in_a_thread(cx: &mut TestAppContext) {
    let mut row = thread_row(1, 20, 0, false);
    let parent = row.parent.as_mut().unwrap();
    parent.outgoing = true;
    parent.reactions = reactions_of(&[(LIKE, 2)], None);
    let (h, cx) = threads_harness(cx, vec![row]);
    open_thread_view(&h, cx, 1, vec![reply_in(1, 1)], true);

    right_click(cx, msg!(901));
    assert_eq!(shown_menu_entries(cx), ["menu-reactors", "menu-copy"]);
    cx.simulate_keystrokes("escape");
    click(cx, msg!(901, "reaction-100102"));
    cx.update(|window, app| {
        h.desktop.update(app, |d, cx| {
            d.toggle_reaction(thread_chat(1), ts(901), ReactionCode(LIKE), cx);
            d.start_reply(ts(901), window, cx);
            d.start_edit(ts(901), cx);
            d.enter_mode(thread_chat(1), ts(1), window, cx);
        })
    });
    cx.run_until_parked();

    assert!(h.commands().is_empty(), "no command reached the core");
    assert_eq!(composer_reply(&h, cx), None);
    assert_eq!(h.desktop.read_with(cx, |d, _| d.composer_editing()), None);
    assert!(!h.desktop.read_with(cx, |d, cx| d.in_mode(cx)));
}

/// The two drafts of a chat and of its thread: each composer shows its own, and Enter sends it there.
#[gpui::test]
fn a_chat_and_its_thread_keep_their_own_drafts(cx: &mut TestAppContext) {
    let (h, cx) = threads_harness(cx, vec![thread_row(1, 20, 0, false)]);
    open_group(&h, cx);
    cx.simulate_input("для чата");
    open_thread_list(&h, cx);
    click(cx, "thread-row-0");
    h.feed(cx, [history(&tid(1).0, vec![reply_in(1, 1)], true)]);
    assert_eq!(composer_text(&h, cx), "", "the chat's text stays there");
    h.commands();

    cx.simulate_input("для треда");
    assert!(h.commands().is_empty(), "typing in a thread sends nothing");
    click(cx, "thread-close");
    let saved = |chat, text: &str| {
        Command::SaveDraft(Draft {
            chat,
            text: text.into(),
            reply_to: None,
        })
    };
    let commands = h.commands();
    assert!(
        commands.contains(&saved(thread_chat(1), "для треда")),
        "{commands:?}"
    );
    assert_eq!(composer_text(&h, cx), "для чата");
    h.store.read_with(cx, |s, _| {
        let of_chat = s.draft(&chat_g()).map(|d| d.text.as_str());
        assert_eq!(of_chat, Some("для чата"), "what the chat list shows");
    });

    click(cx, "thread-row-0");
    assert_eq!(composer_text(&h, cx), "для треда");
    h.commands();
    cx.simulate_keystrokes("enter");
    assert_eq!(
        h.commands(),
        [Command::Send {
            chat: thread_chat(1),
            text: "для треда".into(),
            reply_to: None,
        }]
    );
}

#[gpui::test]
fn a_reply_is_shown_as_pending_and_then_once_as_sent(cx: &mut TestAppContext) {
    let (h, cx) = threads_harness(cx, vec![thread_row(1, 20, 0, false)]);
    open_with(&h, cx, vec![text("g", 1)]);
    open_thread_view(&h, cx, 1, vec![reply_in(1, 1)], true);
    let shown_replies = |h: &Harness, cx: &mut VisualTestContext| {
        h.store.read_with(cx, |s, _| {
            let messages = &s.timeline(&thread_chat(1)).unwrap().messages;
            messages.iter().map(|m| m.timestamp).collect::<Vec<_>>()
        })
    };

    let mine = pending(&tid(1).0, 9, "p1", "мой ответ");
    h.feed(cx, [ClientEvent::MessageUpserted(mine)]);
    assert!(shown(cx, msg!(9)));
    assert_eq!(shown_replies(&h, cx), [ts(1), ts(9)]);

    h.feed(
        cx,
        [
            ClientEvent::PendingSettled {
                chat: thread_chat(1),
                payload: PayloadId("p1".into()),
            },
            live_reply(own(&tid(1).0, 7, "мой ответ")),
            live_reply(own(&tid(1).0, 7, "мой ответ")),
        ],
    );
    assert_eq!(shown_replies(&h, cx), [ts(1), ts(7)]);
    assert_eq!(stamps(&h, cx), [1], "the chat gains no message");
}

#[gpui::test]
fn a_reply_can_be_quoted_edited_and_deleted_from_its_menu(cx: &mut TestAppContext) {
    let (h, cx) = threads_harness(cx, vec![thread_row(1, 20, 0, false)]);
    let replies = vec![reply_in(1, 1), own(&tid(1).0, 2, "старый")];
    open_thread_view(&h, cx, 1, replies, true);

    right_click(cx, msg!(1));
    click(cx, "menu-reply");
    cx.simulate_input("ответ");
    cx.simulate_keystrokes("enter");
    let commands = h.commands();
    let [
        Command::Send {
            chat,
            text,
            reply_to: Some(target),
        },
    ] = commands.as_slice()
    else {
        panic!("one reply expected: {commands:?}")
    };
    assert_eq!((chat, text.as_str()), (&thread_chat(1), "ответ"));
    assert_eq!(target.timestamp, ts(1));

    right_click(cx, msg!(2));
    click(cx, "menu-edit");
    cx.simulate_keystrokes("secondary-a");
    cx.simulate_input("новый");
    cx.simulate_keystrokes("enter");
    right_click(cx, msg!(2));
    click(cx, "menu-delete");
    click(cx, "confirm-delete");
    assert_eq!(
        h.commands(),
        [
            Command::Edit {
                chat: thread_chat(1),
                timestamp: ts(2),
                text: "новый".into(),
            },
            Command::Delete {
                chat: thread_chat(1),
                timestamp: ts(2),
            }
        ]
    );
}

#[gpui::test]
fn a_reaction_is_chosen_for_a_reply_from_its_menu(cx: &mut TestAppContext) {
    let (h, cx) = threads_harness(cx, vec![thread_row(1, 20, 0, false)]);
    open_thread_view(&h, cx, 1, vec![reply_in(1, 1)], true);
    right_click(cx, msg!(1));
    click(cx, "menu-reaction-100101");
    assert_eq!(h.commands(), [toggle_in_thread(1, 100101)]);
}

#[gpui::test]
fn a_reply_that_could_not_be_stored_comes_back_to_the_threads_composer(cx: &mut TestAppContext) {
    let (h, cx) = threads_harness(cx, vec![thread_row(1, 20, 0, false)]);
    open_thread_view(&h, cx, 1, vec![reply_in(1, 1)], true);
    h.feed(
        cx,
        [ClientEvent::SendRefused {
            draft: Draft {
                chat: thread_chat(1),
                text: "мой ответ".into(),
                reply_to: None,
            },
            reason: "диск переполнен".into(),
        }],
    );
    assert_eq!(composer_text(&h, cx), "мой ответ");
}

// ---- review findings ----

/// A thread row of the chat "g" whose parent is a gallery of the pictures `ids`.
fn with_pictures(mut row: ThreadSummary, ids: &[&str]) -> ThreadSummary {
    let items = ids.iter().copied().map(picture).collect();
    if let Some(parent) = row.parent.as_mut() {
        parent.body = MessageBody::Gallery {
            items,
            caption: None,
        };
    }
    row
}

#[gpui::test]
fn a_message_in_the_chat_an_open_thread_hides_is_announced(cx: &mut TestAppContext) {
    let (h, cx) = notify_rig(cx);
    h.feed(
        cx,
        [ClientEvent::Threads(vec![thread_row(1, 20, 0, false)])],
    );
    click(cx, "sidebar-threads");
    click(cx, "thread-row-0");
    h.feed(cx, [history(&tid(1).0, vec![reply_in(1, 1)], true)]);
    activate(cx);
    h.commands();
    h.alerts.take_notifier_calls();

    arrive(&h, cx, group_g(1), None, "один", 1);
    assert_eq!(
        notes(&h).len(),
        1,
        "the chat is selected in the store but the thread is what is on screen"
    );

    click(cx, "thread-close");
    arrive(&h, cx, group_g(2), None, "два", 2);
    assert_eq!(notes(&h), [], "back in the chat it is on screen again");
}

#[gpui::test]
fn the_parent_of_a_thread_has_a_menu_with_its_reactors_and_copy(cx: &mut TestAppContext) {
    let mut row = thread_row(1, 20, 0, false);
    row.parent.as_mut().unwrap().reactions = reactions_of(&[(LIKE, 2)], None);
    let (h, cx) = threads_harness(cx, vec![row]);
    open_thread_view(&h, cx, 1, vec![reply_in(1, 1)], true);

    right_click(cx, msg!(901));
    assert!(shown(cx, "message-menu"));
    assert_eq!(shown_menu_entries(cx), ["menu-reactors", "menu-copy"]);

    click(cx, "menu-reactors");
    let commands = h.commands();
    let [
        Command::LoadReactors {
            chat, timestamp, ..
        },
    ] = commands.as_slice()
    else {
        panic!("one reactors request expected: {commands:?}")
    };
    assert_eq!(
        (chat, *timestamp),
        (&chat_g(), ts(901)),
        "the parent's reactors are asked of the chat it was written in"
    );
}

#[gpui::test]
fn the_pictures_of_a_threads_parent_open_in_the_viewer(cx: &mut TestAppContext) {
    let row = with_pictures(thread_row(1, 20, 0, false), &["v/1", "v/2"]);
    let (h, cx) = threads_harness(cx, vec![row]);
    open_thread_view(&h, cx, 1, vec![reply_in(1, 1)], true);

    h.desktop
        .update(cx, |d, cx| d.open_viewer(thread_chat(1), ts(901), 1, cx));
    cx.run_until_parked();
    assert_eq!(viewer_at(&h, cx), Some((ts(901), 1)));
    assert!(shown(cx, "viewer-pos-2-2"));
}

#[gpui::test]
fn opening_a_thread_requests_the_thumbnails_of_its_parent(cx: &mut TestAppContext) {
    let row = with_pictures(thread_row(1, 20, 0, false), &["p/1", "p/2"]);
    let (h, cx) = threads_harness(cx, vec![row]);
    h.commands();

    h.store.update(cx, |s, cx| s.select_thread(tid(1), cx));
    assert_eq!(
        h.commands(),
        [
            Command::OpenThread(tid(1)),
            Command::FetchMedia(media("p/1", MediaKind::Thumbnail)),
            Command::FetchMedia(media("p/2", MediaKind::Thumbnail)),
        ],
        "the parent is no part of the replies' history, so it is asked for here"
    );
}

#[gpui::test]
fn a_parent_that_arrives_in_the_list_after_its_thread_was_opened_is_requested_too(
    cx: &mut TestAppContext,
) {
    let row = with_pictures(thread_row(1, 20, 0, false), &["p/1"]);
    let (h, cx) = threads_harness(cx, vec![parentless(row.clone())]);
    h.commands();
    h.store.update(cx, |s, cx| s.select_thread(tid(1), cx));
    assert_eq!(h.commands(), [Command::OpenThread(tid(1))]);

    h.feed(cx, [ClientEvent::ThreadUpdated(row.clone())]);
    assert_eq!(
        h.commands(),
        [Command::FetchMedia(media("p/1", MediaKind::Thumbnail))]
    );

    h.feed(cx, [ClientEvent::Threads(vec![row])]);
    assert!(h.commands().is_empty(), "each picture is asked for once");
}

#[gpui::test]
fn no_server_search_is_sent_while_the_thread_list_is_shown(cx: &mut TestAppContext) {
    let (h, cx) = online_with_chats(cx);
    h.feed(
        cx,
        [ClientEvent::Threads(vec![thread_row(1, 20, 0, false)])],
    );
    click(cx, "sidebar-threads");
    h.commands();

    type_search(cx, "ab");
    pass(cx, SEARCH_DEBOUNCE * 3);
    assert!(h.commands().is_empty(), "the pause ends and sends nothing");

    h.feed(
        cx,
        [
            ClientEvent::Connection(ConnectionState::Offline),
            ClientEvent::Connection(ConnectionState::Online),
        ],
    );
    pass(cx, SEARCH_DEBOUNCE * 3);
    assert!(h.commands().is_empty(), "a reconnect retries nothing");

    click(cx, "threads-back");
    assert_eq!(
        h.commands(),
        [search_command(1, "ab")],
        "the chat list is back and its search goes out"
    );
}

#[gpui::test]
fn the_badge_shows_the_unread_threads_the_new_account_publishes_after_a_switch(
    cx: &mut TestAppContext,
) {
    // Account A has no unread thread to show; the switch drops its rows, and B's cached list
    // (published by the engine after the switch) is what the badge counts.
    let (h, cx) = threads_harness(cx, vec![thread_row(1, 20, 0, false)]);
    assert!(!shown(cx, "sidebar-threads-badge"));

    h.feed(cx, [ClientEvent::AccountSwitched]);
    assert_eq!(h.store.read_with(cx, |s, _| s.threads().rows.len()), 0);

    h.feed(
        cx,
        [ClientEvent::Threads(vec![thread_row(2, 30, 1, false)])],
    );
    assert!(shown(cx, "sidebar-threads-badge"));
}

// ---- THREADS 3.7a: findings of the live check ----

/// What the core sends for a thread that was never loaded when the connection is not up: an empty page
/// that does not reach the start.
fn nothing_cached(n: i64) -> ClientEvent {
    history(&tid(n).0, Vec::new(), false)
}

#[gpui::test]
fn a_thread_never_loaded_and_opened_offline_says_its_replies_are_unavailable(
    cx: &mut TestAppContext,
) {
    let mut events = thread_events(vec![thread_row(1, 20, 1, false)]);
    events.push(ClientEvent::Connection(ConnectionState::Offline));
    let (h, cx) = harness_with(cx, events, |_, _| {});
    open_thread_list(&h, cx);

    click(cx, "thread-row-0");
    h.feed(cx, [nothing_cached(1)]);
    assert!(shown(cx, "thread-view"));
    assert!(
        shown(cx, "thread-unavailable"),
        "the header counts replies, the cache holds none"
    );
    assert!(!shown(cx, "timeline-empty"), "no claim that there are none");

    // The connection comes back and the server's page replaces the notice.
    h.feed(
        cx,
        [
            ClientEvent::Connection(ConnectionState::Online),
            history(&tid(1).0, vec![reply_in(1, 1)], true),
        ],
    );
    assert!(shown(cx, msg!(1)));
}

#[gpui::test]
fn a_never_loaded_thread_is_unavailable_offline_whatever_its_row_counts(cx: &mut TestAppContext) {
    // The cached list may be older than the thread: a row that counts no reply proves nothing.
    let mut row = thread_row(1, 20, 0, false);
    row.replies = 0;
    let mut events = thread_events(vec![row]);
    events.push(ClientEvent::Connection(ConnectionState::Offline));
    let (h, cx) = harness_with(cx, events, |_, _| {});
    open_thread_list(&h, cx);

    click(cx, "thread-row-0");
    h.feed(cx, [nothing_cached(1)]);
    assert!(shown(cx, "thread-unavailable"));
    assert!(!shown(cx, "timeline-empty"));
}

#[gpui::test]
fn a_thread_known_to_have_no_replies_says_so_offline(cx: &mut TestAppContext) {
    // Loaded earlier, the server's page was empty: the cache knows the start of the thread.
    let mut events = thread_events(vec![thread_row(1, 20, 1, false)]);
    events.push(ClientEvent::Connection(ConnectionState::Offline));
    let (h, cx) = harness_with(cx, events, |_, _| {});
    open_thread_list(&h, cx);

    click(cx, "thread-row-0");
    h.feed(cx, [history(&tid(1).0, Vec::new(), true)]);
    assert!(shown(cx, "timeline-empty"));
    assert!(!shown(cx, "thread-unavailable"));
}

#[gpui::test]
fn the_back_arrow_of_the_list_closes_the_open_thread_and_the_chat_comes_back(
    cx: &mut TestAppContext,
) {
    let (h, cx) = threads_harness(cx, vec![thread_row(1, 20, 0, false)]);
    open_group(&h, cx);
    open_thread_list(&h, cx);
    click(cx, "thread-row-0");
    h.feed(cx, [history(&tid(1).0, vec![reply_in(1, 1)], true)]);
    assert!(shown(cx, "thread-view"));
    h.commands();

    click(cx, "threads-back");
    assert_eq!(h.commands(), [Command::OpenChat(chat_g())]);
    h.store
        .read_with(cx, |s, _| assert!(s.selected_thread().is_none()));
    h.desktop.read_with(cx, |d, _| {
        assert!(!d.thread_open(), "the pane left the thread")
    });
}

#[gpui::test]
fn the_back_arrow_closes_a_thread_opened_with_no_chat_selected(cx: &mut TestAppContext) {
    let (h, cx) = threads_harness(cx, vec![thread_row(1, 20, 0, false)]);
    open_thread_list(&h, cx);
    click(cx, "thread-row-0");
    h.feed(cx, [history(&tid(1).0, vec![reply_in(1, 1)], true)]);
    h.commands();

    click(cx, "threads-back");
    assert_eq!(
        h.commands(),
        [Command::CloseThread],
        "no chat to come back to"
    );
    h.store
        .read_with(cx, |s, _| assert!(s.selected_thread().is_none()));
    h.desktop.read_with(cx, |d, _| assert!(!d.thread_open()));
}

/// The reactors list of reply 1 of thread 1, read at reaction version 1 with one person.
fn open_reply_reactors(h: &Harness, cx: &mut VisualTestContext) -> Message {
    let mut reply = reply_in(1, 1);
    reply.reactions = reactions_of(&[(LIKE, 1)], None);
    open_thread_view(h, cx, 1, vec![reply.clone()], true);
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Online)]);
    h.commands();
    h.store
        .update(cx, |s, cx| s.open_reactors(thread_chat(1), ts(1), cx));
    assert_eq!(h.commands(), [reply_reactors(1)]);
    h.feed(
        cx,
        [ClientEvent::Reactors(ReactorsPage {
            chat: thread_chat(1),
            timestamp: ts(1),
            request: 1,
            reactors: vec![who("u1", Some("Анна"), LIKE, None, false)],
            skipped: 0,
            raw: 1,
            oldest: Some(5),
        })],
    );
    assert_eq!(reactor_rows(h, cx), ["u1"]);
    reply
}

fn reply_reactors(request: u64) -> Command {
    Command::LoadReactors {
        chat: thread_chat(1),
        timestamp: ts(1),
        before: None,
        request,
    }
}

fn live_reply(message: Message) -> ClientEvent {
    ClientEvent::ThreadMessage {
        thread: tid(1),
        message,
    }
}

#[gpui::test]
fn a_reaction_change_of_a_reply_rereads_its_open_reactors_list(cx: &mut TestAppContext) {
    let (h, cx) = threads_harness(cx, vec![thread_row(1, 20, 0, false)]);
    let mut reply = open_reply_reactors(&h, cx);

    reply.edited = true;
    h.feed(cx, [live_reply(reply.clone())]);
    pass(cx, REACTORS_REFRESH_DELAY * 2);
    assert!(h.commands().is_empty(), "an edit changes no reaction");

    reply.reactions = Reactions {
        version: Some(2),
        ..reactions_of(&[(LIKE, 2)], None)
    };
    h.feed(cx, [live_reply(reply)]);
    pass(cx, REACTORS_REFRESH_DELAY);
    assert_eq!(h.commands(), [reply_reactors(2)]);
}

#[gpui::test]
fn a_deleted_reply_turns_its_open_reactors_list_into_message_gone(cx: &mut TestAppContext) {
    let (h, cx) = threads_harness(cx, vec![thread_row(1, 20, 0, false)]);
    let mut reply = open_reply_reactors(&h, cx);
    reply.body = MessageBody::Deleted;
    h.feed(cx, [live_reply(reply)]);
    assert_eq!(
        reactors_state(&h, cx),
        Some(ReactorsState::Failed {
            reason: MESSAGE_GONE.into(),
            offline: false
        })
    );
    pass(cx, REACTORS_REFRESH_DELAY * 2);
    assert!(h.commands().is_empty());
}

// ---- 4.2 the reply count under a message ----

/// A timestamp a thread id can hold (16 digits).
const PARENT_TS: i64 = 1_700_000_000_000_002;

/// Message `i` of the chat "g" with a thread of `replies`.
fn threaded(i: i64, replies: u32) -> Message {
    let mut m = text("g", i);
    m.thread = Some(ThreadBrief {
        replies,
        last_ts: ts(i + 1),
    });
    m
}

fn chip(i: i64) -> &'static str {
    Box::leak(format!("reply-count-{}", ts(i)).into_boxed_str())
}

/// The thread of message `i` of the chat "g".
fn thread_of(i: i64) -> ThreadId {
    thread_id_of(&chat_g(), ts(i)).unwrap()
}

/// The chat "g" open with message 1 without a thread and message `PARENT_TS` with four replies.
fn open_threaded_chat(cx: &mut TestAppContext) -> (Harness, &mut VisualTestContext) {
    let (h, cx) = threads_harness(cx, vec![]);
    open_group(&h, cx);
    h.feed(
        cx,
        [history(
            "g",
            vec![text("g", 1), threaded(PARENT_TS, 4)],
            true,
        )],
    );
    h.commands();
    (h, cx)
}

#[test]
fn the_count_under_a_message_is_its_threads_reply_count() {
    use crate::timeline::reply_count;
    assert_eq!(
        reply_count(&threaded(PARENT_TS, 4)),
        Some((thread_of(PARENT_TS), "4 ответа".to_string()))
    );
    assert_eq!(reply_count(&threaded(PARENT_TS, 0)), None);
    assert_eq!(reply_count(&text("g", 1)), None);
}

#[gpui::test]
fn a_message_with_a_thread_shows_its_reply_count_and_one_without_shows_none(
    cx: &mut TestAppContext,
) {
    let (_h, cx) = open_threaded_chat(cx);
    assert!(shown(cx, chip(PARENT_TS)));
    assert!(!shown(cx, chip(1)));
}

#[gpui::test]
fn the_reply_count_opens_the_thread_with_the_message_as_its_parent(cx: &mut TestAppContext) {
    let (h, cx) = open_threaded_chat(cx);
    click(cx, chip(PARENT_TS));
    assert_eq!(
        h.commands(),
        [Command::OpenThread(thread_of(PARENT_TS))],
        "one read and no write"
    );
    let id = thread_of(PARENT_TS).0;
    h.feed(cx, [history(&id, vec![text(&id, 5)], true)]);

    // The list holds no row of the thread: the message that was clicked stands in.
    assert!(shown(cx, "thread-view") && shown(cx, "composer"));
    assert!(shown(cx, "thread-parent") && !shown(cx, "thread-parent-missing"));
    assert!(shown(cx, msg!(5)));
    right_click(cx, msg!(1_700_000_000_000_002));
    assert_eq!(shown_menu_entries(cx), ["menu-copy"]);

    click(cx, "menu-copy");
    click(cx, "thread-close");
    assert_eq!(h.commands(), [Command::OpenChat(chat_g())]);
}

/// The chat is never painted here: `debug_bounds` entries are never removed.
#[gpui::test]
fn the_parent_in_its_own_thread_has_no_reply_count(cx: &mut TestAppContext) {
    let mut row = thread_row(1, 20, 0, false);
    row.parent = Some(threaded(PARENT_TS, 4));
    let (h, cx) = threads_harness(cx, vec![row]);
    open_thread_view(&h, cx, 1, vec![reply_in(1, 1)], true);
    assert!(shown(cx, "thread-parent") && shown(cx, msg!(1_700_000_000_000_002)));
    assert!(!shown(cx, chip(PARENT_TS)), "the thread is open already");
}

#[gpui::test]
fn an_unlisted_thread_that_the_server_says_is_empty_shows_the_no_replies_notice(
    cx: &mut TestAppContext,
) {
    let (h, cx) = open_threaded_chat(cx);
    click(cx, chip(PARENT_TS));
    h.feed(cx, [history(&thread_of(PARENT_TS).0, vec![], true)]);
    assert!(shown(cx, "thread-view") && shown(cx, "timeline-empty"));
    assert!(shown(cx, "thread-parent"));
}

// ---- «Обсудить» (add-threads-write D8, D9) ----

/// The chat "g" with `message` alone.
fn open_chat_with(cx: &mut TestAppContext, message: Message) -> (Harness, &mut VisualTestContext) {
    let (h, cx) = threads_harness(cx, vec![]);
    open_with(&h, cx, vec![message]);
    (h, cx)
}

#[gpui::test]
fn discuss_opens_an_empty_thread_and_sends_nothing(cx: &mut TestAppContext) {
    let (h, cx) = open_chat_with(cx, text("g", PARENT_TS));
    right_click(cx, msg!(1_700_000_000_000_002));
    assert_eq!(
        shown_menu_entries(cx),
        [
            "menu-reactions",
            "menu-reply",
            "menu-discuss",
            "menu-copy",
            "menu-select"
        ]
    );
    click(cx, "menu-discuss");
    assert_eq!(h.commands(), [Command::OpenThread(thread_of(PARENT_TS))]);
    assert!(shown(cx, "thread-start"), "before any answer of the server");
    assert!(shown(cx, "thread-parent") && shown(cx, "composer"));

    // The empty cache the core sends on opening is a page to show the first reply on.
    let id = thread_of(PARENT_TS).0;
    h.feed(
        cx,
        [
            history(&id, vec![], false),
            ClientEvent::Connection(ConnectionState::Offline),
        ],
    );
    assert!(!shown(cx, "thread-unavailable"));
    cx.simulate_input("первый");
    cx.simulate_keystrokes("enter");
    assert_eq!(
        h.commands(),
        [Command::Send {
            chat: ChatId(id.clone()),
            text: "первый".into(),
            reply_to: None,
        }]
    );
    h.feed(
        cx,
        [ClientEvent::MessageUpserted(pending(
            &id,
            9,
            "p1",
            "первый",
        ))],
    );
    assert!(shown(cx, msg!(9)), "before the server's page");
    let first = failed(&id, 9, "p1", "первый", "нет прав");
    h.feed(cx, [ClientEvent::MessageUpserted(first)]);
    assert!(shown(cx, msg!(9)) && shown(cx, msg!(9, "retry")));

    h.commands();
    click(cx, "thread-close");
    assert_eq!(h.commands(), [Command::OpenChat(chat_g())]);
    assert!(!shown(cx, chip(PARENT_TS)), "no reply is counted");
}

#[gpui::test]
fn the_menu_of_an_own_chat_message_offers_discuss_after_reply(cx: &mut TestAppContext) {
    let (_h, cx) = open_chat_with(cx, own("g", PARENT_TS, "моё"));
    right_click(cx, msg!(1_700_000_000_000_002));
    let mut shown = shown_menu_entries(cx);
    shown.sort_by(|a, b| y(cx, a).total_cmp(&y(cx, b)));
    assert_eq!(
        shown,
        [
            "menu-reactions",
            "menu-reply",
            "menu-discuss",
            "menu-copy",
            "menu-select",
            "menu-edit",
            "menu-delete"
        ]
    );
}

#[gpui::test]
fn a_thread_whose_replies_cannot_be_read_says_so_and_can_be_retried(cx: &mut TestAppContext) {
    let (h, cx) = threads_harness(cx, vec![thread_row(1, 20, 3, false)]);
    open_thread_view(&h, cx, 1, vec![], false);
    h.commands();
    let page = |loaded| ClientEvent::ThreadPage {
        thread: tid(1),
        loaded,
    };
    let failure = || page(false);
    h.feed(cx, [failure()]);
    assert!(shown(cx, "thread-load-error"));
    click(cx, "thread-load-retry");
    assert_eq!(h.commands(), [Command::OpenThread(tid(1))]);

    // Cached and pending replies stay in view next to the failure.
    let id = tid(1).0;
    h.feed(cx, [history(&id, vec![reply_in(1, 1)], false), failure()]);
    h.feed(
        cx,
        [ClientEvent::MessageUpserted(pending(&id, 9, "p1", "жду"))],
    );
    assert!(shown(cx, msg!(1)) && shown(cx, msg!(9)));
    h.commands();
    click(cx, "thread-load-retry");
    assert_eq!(h.commands(), [Command::OpenThread(tid(1))]);

    // Neither a cached page nor an older one of the server ends the failure, the newest one does.
    let older = ClientEvent::History(HistoryChunk {
        chat: thread_chat(1),
        messages: vec![reply_in(1, 1)],
        reached_start: true,
        replaces: Some((None, Some(ts(1)))),
        payloads: vec![],
    });
    h.feed(cx, [failure(), history(&id, vec![], false), older]);
    click(cx, "thread-load-retry");
    assert_eq!(h.commands(), [Command::OpenThread(tid(1))]);
    h.feed(cx, [failure()]);
    h.feed(cx, [history(&id, vec![reply_in(1, 1)], true), page(true)]);
    click(cx, "thread-load-retry");
    assert!(h.commands().is_empty());
}

#[gpui::test]
fn a_thread_nobody_answered_shows_its_start_until_the_first_reply(cx: &mut TestAppContext) {
    let (h, cx) = open_chat_with(cx, text("g", PARENT_TS));
    right_click(cx, msg!(1_700_000_000_000_002));
    click(cx, "menu-discuss");
    let thread = thread_of(PARENT_TS);
    h.feed(cx, [history(&thread.0, vec![], false)]);
    assert!(shown(cx, "thread-start") && !shown(cx, "thread-load-error"));
    h.feed(
        cx,
        [
            ClientEvent::ThreadMessage {
                thread: thread.clone(),
                message: text(&thread.0, 9),
            },
            ClientEvent::ThreadBriefChanged {
                chat: chat_g(),
                timestamp: PARENT_TS,
                thread: ThreadBrief {
                    replies: 1,
                    last_ts: ts(9),
                },
            },
        ],
    );
    assert!(shown(cx, msg!(9)) && !shown(cx, "thread-load-error"));
}

#[gpui::test]
fn a_thread_without_known_replies_whose_page_failed_offers_the_retry(cx: &mut TestAppContext) {
    let (h, cx) = open_chat_with(cx, text("g", PARENT_TS));
    right_click(cx, msg!(1_700_000_000_000_002));
    click(cx, "menu-discuss");
    let thread = thread_of(PARENT_TS);
    let failure = ClientEvent::ThreadPage {
        thread: thread.clone(),
        loaded: false,
    };
    h.feed(cx, [history(&thread.0, vec![], false), failure]);
    assert!(shown(cx, "thread-load-error"));
    h.commands();
    click(cx, "thread-load-retry");
    assert_eq!(h.commands(), [Command::OpenThread(thread)]);
}

#[gpui::test]
fn a_confirmed_reply_stays_in_view_before_one_that_is_still_pending(cx: &mut TestAppContext) {
    let (h, cx) = threads_harness(cx, vec![thread_row(1, 20, 3, false)]);
    open_thread_view(&h, cx, 1, vec![], false);
    let id = tid(1).0;
    h.feed(
        cx,
        [
            ClientEvent::MessageUpserted(pending(&id, 8, "p1", "раз")),
            ClientEvent::MessageUpserted(pending(&id, 9, "p2", "два")),
            ClientEvent::PendingSettled {
                chat: thread_chat(1),
                payload: PayloadId("p1".into()),
            },
            ClientEvent::ThreadMessage {
                thread: tid(1),
                message: own(&id, 5, "раз"),
            },
        ],
    );
    assert!(shown(cx, msg!(5)) && shown(cx, msg!(9)));
}

#[gpui::test]
fn discuss_on_a_message_with_replies_opens_its_thread(cx: &mut TestAppContext) {
    let (h, cx) = open_threaded_chat(cx);
    right_click(cx, msg!(1_700_000_000_000_002));
    click(cx, "menu-discuss");
    assert_eq!(h.commands(), [Command::OpenThread(thread_of(PARENT_TS))]);
    assert!(!shown(cx, "thread-start"));
}

#[gpui::test]
fn discuss_is_not_offered_where_no_thread_can_be_started(cx: &mut TestAppContext) {
    let deleted = message("g", PARENT_TS, "me", true, MessageBody::Deleted);
    for m in [
        text("g", 1),
        pending("g", PARENT_TS, "p1", "жду"),
        failed("g", PARENT_TS, "p2", "не вышло", "нет прав"),
        deleted,
    ] {
        let selector = if m.timestamp == ts(1) {
            msg!(1)
        } else {
            msg!(1_700_000_000_000_002)
        };
        let what = format!("{:?}", m.delivery);
        let (_h, cx) = open_chat_with(cx, m);
        right_click(cx, selector);
        assert!(!shown(cx, "menu-discuss"), "{what}");
    }

    let mut row = thread_row(1, 20, 0, false);
    row.parent = Some(threaded(PARENT_TS, 1));
    let (h, cx) = threads_harness(cx, vec![row]);
    let reply = text(&tid(1).0, PARENT_TS + 5);
    open_thread_view(&h, cx, 1, vec![reply], true);
    for selector in [msg!(1_700_000_000_000_007), msg!(1_700_000_000_000_002)] {
        right_click(cx, selector);
        assert!(shown(cx, "menu-copy"));
        assert!(!shown(cx, "menu-discuss"), "{selector}");
        cx.simulate_keystrokes("escape");
    }
}

fn delete_parent() -> ClientEvent {
    ClientEvent::MessageDeleted {
        chat: chat_g(),
        timestamp: ts(PARENT_TS),
    }
}

#[gpui::test]
fn deleting_the_parent_of_an_open_unlisted_thread_keeps_its_title_and_its_place(
    cx: &mut TestAppContext,
) {
    let (h, cx) = open_threaded_chat(cx);
    click(cx, chip(PARENT_TS));
    h.feed(cx, [history(&thread_of(PARENT_TS).0, vec![], true)]);
    let title = |h: &Harness, cx: &mut VisualTestContext| {
        h.store.read_with(cx, |s, _| {
            s.thread_title().map(|(chat, n)| (chat.to_owned(), n))
        })
    };
    assert_eq!(title(&h, cx), Some(("Команда".into(), 4)));

    h.feed(cx, [delete_parent()]);
    assert_eq!(title(&h, cx), Some(("Команда".into(), 4)));
    h.store.read_with(cx, |s, _| {
        let (chat, parent) = s.thread_parent().unwrap();
        assert_eq!((chat, &parent.body), (chat_g(), &MessageBody::Deleted));
    });
    assert!(
        !shown(cx, "thread-parent-missing"),
        "the chat's placeholder stands"
    );
}

#[gpui::test]
fn deleting_the_parent_of_an_open_unlisted_thread_turns_its_reactors_list_into_message_gone(
    cx: &mut TestAppContext,
) {
    let (h, cx) = threads_harness(cx, vec![]);
    open_group(&h, cx);
    let mut liked = threaded(PARENT_TS, 4);
    liked.reactions = reactions_of(&[(LIKE, 2)], None);
    h.feed(cx, [history("g", vec![liked], true)]);
    click(cx, chip(PARENT_TS));
    h.feed(cx, [history(&thread_of(PARENT_TS).0, vec![], true)]);
    right_click(cx, msg!(1_700_000_000_000_002));
    click(cx, "menu-reactors");
    assert!(reactors_state(&h, cx).is_some());

    h.feed(cx, [delete_parent()]);
    assert_eq!(
        reactors_state(&h, cx),
        Some(ReactorsState::Failed {
            reason: MESSAGE_GONE.into(),
            offline: false
        })
    );
}

#[gpui::test]
fn the_voice_of_a_threads_parent_plays_on_under_a_reply_and_stops_with_its_deletion(
    cx: &mut TestAppContext,
) {
    let (h, cx) = threads_harness(cx, vec![]);
    h.fake.open_returns(Ok(FOURTEEN));
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Online)]);
    open_group(&h, cx);
    let mut parent = voice_message(PARENT_TS, "vf", Some("v.ogg"));
    parent.thread = threaded(PARENT_TS, 4).thread;
    h.feed(cx, [history("g", vec![parent], true)]);
    let dir = tempfile::tempdir().unwrap();
    playback_arrives(&h, cx, &dir, "vf");
    click(cx, chip(PARENT_TS));
    let id = thread_of(PARENT_TS);
    h.feed(cx, [history(&id.0, vec![text(&id.0, 5)], true)]);
    let phase = |h: &Harness, cx: &mut VisualTestContext| {
        let key = crate::player::VoiceKey {
            chat: ChatId(thread_of(PARENT_TS).0),
            timestamp: ts(PARENT_TS),
        };
        h.desktop
            .read_with(cx, |d, cx| d.player.read(cx).voice(&key).phase)
    };
    click(cx, msg!(1_700_000_000_000_002, "voice-toggle"));
    assert_eq!(phase(&h, cx), VoicePhase::Playing);

    h.feed(
        cx,
        [ClientEvent::ThreadMessage {
            thread: id.clone(),
            message: text(&id.0, 6),
        }],
    );
    assert_eq!(
        phase(&h, cx),
        VoicePhase::Playing,
        "a reply changes nothing"
    );

    h.feed(cx, [delete_parent()]);
    assert_eq!(phase(&h, cx), VoicePhase::Idle);
}

#[gpui::test]
fn a_history_answer_without_the_parent_leaves_its_open_unlisted_thread_as_it_was(
    cx: &mut TestAppContext,
) {
    let (h, cx) = threads_harness(cx, vec![]);
    h.fake.open_returns(Ok(FOURTEEN));
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Online)]);
    open_group(&h, cx);
    let mut parent = voice_message(PARENT_TS, "vf", Some("v.ogg"));
    parent.thread = threaded(PARENT_TS, 4).thread;
    parent.reactions = reactions_of(&[(LIKE, 2)], None);
    h.feed(cx, [history("g", vec![parent.clone()], true)]);
    let dir = tempfile::tempdir().unwrap();
    playback_arrives(&h, cx, &dir, "vf");
    click(cx, chip(PARENT_TS));
    h.feed(cx, [history(&thread_of(PARENT_TS).0, vec![], true)]);
    click(cx, msg!(1_700_000_000_000_002, "voice-toggle"));

    let state = |h: &Harness, cx: &mut VisualTestContext| {
        let key = crate::player::VoiceKey {
            chat: ChatId(thread_of(PARENT_TS).0),
            timestamp: ts(PARENT_TS),
        };
        let phase = h
            .desktop
            .read_with(cx, |d, cx| d.player.read(cx).voice(&key).phase);
        let title = h.store.read_with(cx, |s, _| {
            s.thread_title().map(|(chat, n)| (chat.to_owned(), n))
        });
        (phase, title)
    };
    let ClientEvent::History(mut chunk) = history("g", vec![text("g", PARENT_TS + 50)], false)
    else {
        unreachable!()
    };
    chunk.replaces = Some((None, None));
    h.feed(cx, [ClientEvent::History(chunk)]);
    assert!(h.store.read_with(cx, |s, _| {
        s.timeline(&chat_g()).unwrap().messages.len() == 1 && s.thread_parent().is_some()
    }));
    assert_eq!(
        state(&h, cx),
        (VoicePhase::Playing, Some(("Команда".into(), 4)))
    );

    // An edit push repeats neither the thread state nor the reactions.
    let edited = Message {
        edited: true,
        thread: None,
        reactions: Reactions::default(),
        ..parent.clone()
    };
    h.feed(cx, [ClientEvent::MessageUpserted(edited)]);
    h.store.read_with(cx, |s, _| {
        let (_, shown) = s.thread_parent().unwrap();
        assert!(shown.edited);
        assert_eq!(shown.reactions, parent.reactions);
    });
    assert_eq!(
        state(&h, cx),
        (VoicePhase::Playing, Some(("Команда".into(), 4)))
    );

    // The edit put the message back into the core's cache: later changes arrive again.
    h.feed(
        cx,
        [ClientEvent::ThreadBriefChanged {
            chat: chat_g(),
            timestamp: ts(PARENT_TS),
            thread: ThreadBrief {
                replies: 5,
                last_ts: ts(PARENT_TS + 9),
            },
        }],
    );
    assert_eq!(
        state(&h, cx),
        (VoicePhase::Playing, Some(("Команда".into(), 5)))
    );
    h.feed(cx, [delete_parent()]);
    assert_eq!(
        state(&h, cx),
        (VoicePhase::Idle, Some(("Команда".into(), 5)))
    );
}

/// The chat's own copy must say what the core's cache says: a click on a reaction is decided there.
#[gpui::test]
fn a_parent_kept_for_a_thread_says_nothing_once_the_thread_is_left(cx: &mut TestAppContext) {
    type Leave = fn(&mut ChatStore, &mut Context<ChatStore>);
    let ways: [Leave; 2] = [|s, cx| s.close_thread(cx), |s, cx| s.select(chat_g(), cx)];
    let (h, cx) = threads_harness(cx, vec![]);
    open_group(&h, cx);
    let bare = threaded(PARENT_TS, 4);
    let mut liked = bare.clone();
    liked.reactions = reactions_of(&[(LIKE, 1)], Some(LIKE));
    let page = |messages| {
        let ClientEvent::History(mut chunk) = history("g", messages, false) else {
            unreachable!()
        };
        chunk.replaces = Some((None, None));
        ClientEvent::History(chunk)
    };
    for leave in ways {
        h.feed(cx, [page(vec![liked.clone()])]);
        h.store
            .update(cx, |s, cx| s.select_thread(thread_of(PARENT_TS), cx));
        h.feed(cx, [page(vec![text("g", PARENT_TS + 50)])]);
        h.store.update(cx, leave);

        h.feed(cx, [page(vec![bare.clone()])]);
        let edited = Message {
            edited: true,
            ..bare.clone()
        };
        h.feed(cx, [ClientEvent::MessageUpserted(edited.clone())]);
        h.store.read_with(cx, |s, _| {
            assert_eq!(s.timeline(&chat_g()).unwrap().messages, [edited]);
        });
    }
}

#[gpui::test]
fn a_raised_count_changes_the_message_and_leaves_its_authors_typing(cx: &mut TestAppContext) {
    let (h, cx) = open_threaded_chat(cx);
    let author = threaded(PARENT_TS, 4).author;
    let typing = typing_event(cx, "g", &author.0, Some("Алиса"), 5);
    h.feed(cx, [typing]);
    h.feed(
        cx,
        [ClientEvent::ThreadBriefChanged {
            chat: chat_g(),
            timestamp: ts(PARENT_TS),
            thread: ThreadBrief {
                replies: 5,
                last_ts: ts(PARENT_TS + 9),
            },
        }],
    );
    h.store.read_with(cx, |s, _| {
        let messages = &s.timeline(&chat_g()).unwrap().messages;
        assert_eq!(messages[1].thread.unwrap().replies, 5);
    });
    assert_eq!(typing_text(&h, cx, "g"), Some("Алиса печатает…".into()));
}

#[gpui::test]
fn a_primary_modifier_click_on_the_reply_count_selects_the_message_and_opens_nothing(
    cx: &mut TestAppContext,
) {
    let (h, cx) = open_threaded_chat(cx);
    let b = bounds(cx, chip(PARENT_TS)).unwrap();
    cx.simulate_click(b.center(), Modifiers::secondary_key());
    assert!(shown(cx, "selection-bar"));
    assert!(h.commands().is_empty());

    // In message mode the row takes the click: the mark goes off, no thread opens.
    let b = bounds(cx, chip(PARENT_TS)).unwrap();
    cx.simulate_click(b.center(), Modifiers::none());
    assert!(!shown(cx, "thread-view"));
    assert!(h.commands().is_empty());
}

// ---- following a thread (add-threads-write D7) ----

/// The row of the thread of message 1 of the chat "g", whose parent is not on a loaded page.
fn followed_row() -> ThreadSummary {
    ThreadSummary {
        id: thread_of(PARENT_TS),
        parent: Some(text("g", PARENT_TS)),
        replies: 4,
        ..thread_row(1, 20, 0, false)
    }
}

/// The thread of `PARENT_TS` opened, with the server's list saying whether it is followed.
fn followed_view(
    cx: &mut TestAppContext,
    followed: Option<bool>,
) -> (Harness, &mut VisualTestContext) {
    let rows = Vec::from_iter((followed != Some(false)).then(followed_row));
    let (h, cx) = threads_harness(cx, rows);
    let thread = thread_of(PARENT_TS);
    if let Some(followed) = followed {
        let list = followed.then(|| thread.clone());
        h.feed(
            cx,
            [ClientEvent::ThreadsFollowed(list.into_iter().collect())],
        );
    }
    h.store
        .update(cx, |s, cx| s.select_thread(thread.clone(), cx));
    h.feed(cx, [history(&thread.0, vec![text(&thread.0, 9)], true)]);
    h.commands();
    (h, cx)
}

fn follow_command(follow: bool) -> Command {
    let thread = thread_of(PARENT_TS);
    Command::FollowThread { thread, follow }
}

fn follow_answer(follow: bool, accepted: bool) -> ClientEvent {
    ClientEvent::ThreadFollowed {
        thread: thread_of(PARENT_TS),
        follow,
        accepted,
    }
}

#[gpui::test]
fn no_follow_control_before_the_servers_list_is_read(cx: &mut TestAppContext) {
    let (_h, cx) = followed_view(cx, None);
    assert!(shown(cx, "thread-close"));
    assert!(!shown(cx, "thread-follow") && !shown(cx, "thread-unfollow"));
}

#[gpui::test]
fn unfollowing_keeps_the_thread_open_with_its_parent_and_count(cx: &mut TestAppContext) {
    let (h, cx) = followed_view(cx, Some(true));
    click(cx, "thread-unfollow");
    assert_eq!(h.commands(), [follow_command(false)]);
    let follows =
        |h: &Harness, cx: &mut VisualTestContext| h.store.read_with(cx, |s, _| s.thread_followed());
    assert_eq!(follows(&h, cx), Some(true), "until the answer");
    click(cx, "thread-unfollow");
    assert!(h.commands().is_empty(), "one request at a time");

    h.feed(
        cx,
        [ClientEvent::Threads(vec![]), follow_answer(false, true)],
    );
    assert_eq!(toast(&h, cx).as_deref(), Some("Вы отписались от треда"));
    assert_eq!(follows(&h, cx), Some(false));
    assert!(shown(cx, "thread-follow"));
    assert!(shown(cx, msg!(9)) && !shown(cx, "thread-parent-missing"));
    let title = h.store.read_with(cx, |s, _| {
        s.thread_title().map(|(chat, n)| (chat.to_owned(), n))
    });
    assert_eq!(title, Some(("Команда 1".into(), 4)));

    click(cx, "thread-follow");
    assert_eq!(h.commands(), [follow_command(true)]);
    h.feed(cx, [follow_answer(true, true)]);
    assert_eq!(toast(&h, cx).as_deref(), Some("Вы подписались на тред"));
    assert_eq!(follows(&h, cx), Some(true));
}

#[gpui::test]
fn an_unfollowed_thread_without_a_known_parent_keeps_its_title(cx: &mut TestAppContext) {
    let (h, cx) = followed_view(cx, Some(true));
    h.feed(cx, [ClientEvent::Threads(vec![parentless(followed_row())])]);
    h.feed(
        cx,
        [ClientEvent::Threads(vec![]), follow_answer(false, true)],
    );
    let title = h.store.read_with(cx, |s, _| {
        s.thread_title().map(|(chat, n)| (chat.to_owned(), n))
    });
    assert_eq!(title, Some(("Команда 1".into(), 4)));
}

#[gpui::test]
fn a_refused_follow_change_is_told_and_can_be_tried_again(cx: &mut TestAppContext) {
    for followed in [true, false] {
        let mut cx = cx.clone();
        let (h, cx) = followed_view(&mut cx, Some(followed));
        let (control, notice) = if followed {
            ("thread-unfollow", "Не удалось отписаться от треда")
        } else {
            ("thread-follow", "Не удалось подписаться на тред")
        };
        click(cx, control);
        assert_eq!(h.commands(), [follow_command(!followed)]);
        h.feed(cx, [follow_answer(!followed, false)]);
        assert_eq!(toast(&h, cx).as_deref(), Some(notice));
        click(cx, control);
        assert_eq!(h.commands(), [follow_command(!followed)]);
    }
}

#[gpui::test]
fn a_thread_nobody_answered_in_has_no_follow_control(cx: &mut TestAppContext) {
    let (h, cx) = open_chat_with(cx, text("g", PARENT_TS));
    h.feed(cx, [ClientEvent::ThreadsFollowed(Default::default())]);
    right_click(cx, msg!(1_700_000_000_000_002));
    click(cx, "menu-discuss");
    assert!(shown(cx, "thread-header") && !shown(cx, "thread-follow"));
}
