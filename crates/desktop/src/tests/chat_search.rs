use super::*;
use crate::info_panel::InfoView;

fn open_search(h: &Harness, cx: &mut VisualTestContext) {
    open_info(h, cx);
    assert!(y(cx, "info-row-search") > y(cx, "info-row-members"));
    click(cx, "info-row-search");
    assert_eq!(info_view(h, cx), InfoView::Search);
    assert!(shown(cx, "chat-search"));
    assert!(shown(cx, "chat-search-field"));
    assert!(shown(cx, "info-back"));
    assert!(h.commands().is_empty());
}

fn request(id: u64, query: &str) -> Command {
    Command::SearchInChat {
        id: SearchId(id),
        chat: chat_g(),
        query: query.into(),
        important_only: false,
    }
}

fn reply(id: u64, count: i64) -> ClientEvent {
    let hit = search_hits().messages.remove(0);
    ClientEvent::InChatSearchResults {
        id: SearchId(id),
        chat: chat_g(),
        hits: (1..=count)
            .map(|n| MessageHit {
                timestamp: ts(n),
                ..hit.clone()
            })
            .collect(),
        full: count == 100,
    }
}

fn assert_reset(h: &Harness, cx: &mut VisualTestContext) {
    assert_eq!(info_view(h, cx), InfoView::Root);
    h.desktop.read_with(cx, |d, cx| {
        assert!(d.chat_search.read(cx).content.is_empty());
        assert!(d.store.read(cx).in_chat_search_state().is_none());
    });
}

#[gpui::test]
fn private_and_channel_search_target_the_open_chat(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    go_online(&h, cx);
    open_group(&h, cx);
    for (id, chat) in [(1, "p"), (2, "ch")] {
        click(cx, if chat == "p" { row!("p") } else { row!("ch") });
        h.feed(cx, [chunk(chat, 1..=2, true)]);
        assert_reset(&h, cx);
        click(cx, "chat-header");
        h.commands();
        if chat == "p" {
            h.feed(
                cx,
                [members_of(
                    chat,
                    vec![member("anna", "Анна", MemberRole::Member, false)],
                    false,
                )],
            );
            assert!(y(cx, "info-row-search") > y(cx, "member-anna"));
        }
        click(cx, "info-row-search");
        assert_eq!(info_view(&h, cx), InfoView::Search);
        cx.simulate_input("аб");
        pass(cx, SEARCH_DEBOUNCE);
        assert_eq!(
            h.commands(),
            [Command::SearchInChat {
                id: SearchId(id),
                chat: ChatId(chat.into()),
                query: "аб".into(),
                important_only: false,
            }]
        );
    }
}

#[gpui::test]
fn idle_then_only_the_last_trimmed_text_is_sent(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_search(&h, cx);
    for input in ["  ", "я "] {
        cx.simulate_input(input);
        pass(cx, SEARCH_DEBOUNCE);
        assert!(h.commands().is_empty());
        assert!(!shown(cx, "chat-search-empty"));
        assert!(!shown(cx, "chat-search-loading"));
    }
    cx.simulate_input("б");
    pass(cx, SEARCH_DEBOUNCE / 2);
    cx.simulate_input("в  ");
    pass(cx, SEARCH_DEBOUNCE - Duration::from_millis(1));
    assert!(h.commands().is_empty());
    pass(cx, Duration::from_millis(1));
    assert_eq!(h.commands(), [request(1, "я бв")]);
    assert!(shown(cx, "chat-search-loading"));
    h.feed(cx, [reply(1, 0)]);
    assert!(shown(cx, "chat-search-empty"));
    assert!(!shown(cx, "chat-search-more"));
}

#[gpui::test]
fn a_late_reply_during_the_pause_never_replaces_the_previous_hits(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_search(&h, cx);
    cx.simulate_input("ab");
    pass(cx, SEARCH_DEBOUNCE);
    assert_eq!(h.commands(), [request(1, "ab")]);
    h.feed(cx, [reply(1, 1)]);
    assert!(shown(cx, "chat-search-hit"));
    assert!(!shown(cx, "chat-search-more"));
    click(cx, "chat-search-hit");
    assert_eq!(info_view(&h, cx), InfoView::Search);
    assert!(h.commands().is_empty());
    click(cx, "chat-search-field");
    // Replace in one edit. Typing "cd" one character at a time goes through "c",
    // which correctly cancels the search and drops the old hits.
    cx.write_to_clipboard(ClipboardItem::new_string("cd".into()));
    cx.simulate_keystrokes("secondary-a ctrl-v");
    pass(cx, SEARCH_DEBOUNCE);
    assert_eq!(h.commands(), [request(2, "cd")]);
    h.store.read_with(cx, |s, _| {
        assert_eq!(s.in_chat_search_state().unwrap().hits.len(), 1);
    });
    cx.simulate_input(" ");
    pass(cx, SEARCH_DEBOUNCE);
    assert!(h.commands().is_empty(), "the trimmed text is unchanged");
    h.store.read_with(cx, |s, _| {
        assert_eq!(s.in_chat_search_state().unwrap().id, SearchId(2));
    });
    cx.simulate_input("ef");
    h.feed(cx, [reply(2, 10)]);
    h.store.read_with(cx, |s, _| {
        let state = s.in_chat_search_state().unwrap();
        assert_eq!(state.id, SearchId(0));
        assert!(state.query.is_empty());
        assert_eq!(state.hits.len(), 1);
    });
    pass(cx, SEARCH_DEBOUNCE);
    assert_eq!(h.commands(), [request(3, "cd ef")]);
    h.store.read_with(cx, |s, _| {
        assert_eq!(s.in_chat_search_state().unwrap().hits.len(), 1);
    });
    h.feed(cx, [reply(3, 100)]);
    assert!(shown(cx, "chat-search-more"));
    h.store.read_with(cx, |s, _| {
        assert_eq!(s.in_chat_search_state().unwrap().hits.len(), 100);
    });
}

#[gpui::test]
fn only_the_current_chat_and_request_can_complete_the_search(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_search(&h, cx);
    cx.simulate_input("ab");
    pass(cx, SEARCH_DEBOUNCE);
    cx.simulate_input("c");
    pass(cx, SEARCH_DEBOUNCE);
    assert_eq!(h.commands(), [request(1, "ab"), request(2, "abc")]);
    h.feed(
        cx,
        [
            reply(1, 1),
            ClientEvent::InChatSearchFailed {
                id: SearchId(2),
                chat: ChatId("p".into()),
                reason: SearchFailure::Failed,
            },
        ],
    );
    assert!(!shown(cx, "chat-search-error"));
    assert!(!shown(cx, "chat-search-hit"));
    h.feed(cx, [reply(2, 1)]);
    assert!(shown(cx, "chat-search-hit"));
}

#[gpui::test]
fn editing_below_the_minimum_drops_the_request_and_its_late_answer(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_search(&h, cx);
    cx.simulate_input("ab");
    pass(cx, SEARCH_DEBOUNCE);
    assert_eq!(h.commands(), [request(1, "ab")]);
    cx.simulate_keystrokes("backspace");
    h.feed(cx, [reply(1, 1)]);
    pass(cx, SEARCH_DEBOUNCE);
    assert!(h.commands().is_empty());
    assert!(!shown(cx, "chat-search-hit"));
    assert!(!shown(cx, "chat-search-empty"));
    h.store
        .read_with(cx, |s, _| assert!(s.in_chat_search_state().is_none()));
}

#[gpui::test]
fn a_failure_keeps_the_field_and_retry_sends_once(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_search(&h, cx);
    cx.simulate_input(" ab ");
    pass(cx, SEARCH_DEBOUNCE);
    assert_eq!(h.commands(), [request(1, "ab")]);
    h.feed(
        cx,
        [ClientEvent::InChatSearchFailed {
            id: SearchId(1),
            chat: chat_g(),
            reason: SearchFailure::Failed,
        }],
    );
    assert!(shown(cx, "chat-search-error"));
    h.desktop.read_with(cx, |d, cx| {
        assert_eq!(d.chat_search.read(cx).content.as_ref(), " ab ");
    });
    click(cx, "chat-search-retry");
    pass(cx, SEARCH_DEBOUNCE * 2);
    assert_eq!(h.commands(), [request(2, "ab")]);
    h.feed(cx, [reply(2, 1)]);
    assert!(shown(cx, "chat-search-hit"));
}

#[gpui::test]
fn reconnect_resumes_an_offline_query_once_but_not_a_ready_one(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_info(&h, cx);
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Offline)]);
    click(cx, "info-row-search");
    assert!(shown(cx, "chat-search-offline"));
    cx.simulate_input("ab");
    pass(cx, SEARCH_DEBOUNCE);
    assert!(h.commands().is_empty());
    go_online(&h, cx);
    pass(cx, SEARCH_DEBOUNCE);
    let commands = h.commands();
    let [Command::SearchInChat { id, .. }] = commands.as_slice() else {
        panic!("expected one in-chat request, got {commands:?}");
    };
    assert_eq!(commands, [request(id.0, "ab")]);
    h.feed(cx, [reply(id.0, 1)]);
    assert!(shown(cx, "chat-search-hit"));
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Offline)]);
    go_online(&h, cx);
    pass(cx, SEARCH_DEBOUNCE);
    assert!(h.commands().is_empty());
}

#[gpui::test]
fn leaving_the_focused_search_returns_typing_to_the_composer(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_search(&h, cx);
    cx.simulate_input("ab");
    click(cx, "info-back");
    cx.simulate_input("x");
    assert_eq!(composer_text(&h, cx), "x");

    click(cx, "info-row-search");
    cx.simulate_input("cd");
    cx.simulate_keystrokes("escape");
    assert!(!info_open(&h, cx));
    cx.simulate_input("y");
    assert_eq!(composer_text(&h, cx), "xy");

    for exit in ["info-close", "chat-header"] {
        click(cx, "chat-header");
        click(cx, "info-row-search");
        cx.simulate_input("ef");
        click(cx, exit);
        assert!(!info_open(&h, cx));
        cx.simulate_input("z");
        assert_eq!(composer_text(&h, cx), "xyz");
        cx.simulate_keystrokes("backspace");
    }
}

#[gpui::test]
fn back_close_and_switch_drop_results_field_and_pending_timer(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_search(&h, cx);
    for (id, exit) in [(1, "info-back"), (2, "info-close"), (3, row!("p"))] {
        cx.simulate_input("ab");
        pass(cx, SEARCH_DEBOUNCE);
        assert_eq!(h.commands(), [request(id, "ab")]);
        h.feed(cx, [reply(id, 1)]);
        cx.simulate_input("cd");
        click(cx, exit);
        assert_reset(&h, cx);
        if exit == "info-close" {
            click(cx, "chat-header");
        }
        if info_open(&h, cx) {
            click(cx, "info-row-search");
        }
        h.commands();
        pass(cx, SEARCH_DEBOUNCE);
        assert!(h.commands().is_empty(), "the old timer was cancelled");
    }
}
