//! The bar of a running meeting (`add-join-meeting-link`).

use super::*;
use bt_chat_core::model::MeetingLink;

const ADDRESS: &str = "https://telemost.360.yandex.ru/j/4711";

fn group(id: &str, meeting: bool) -> ChatSummary {
    let mut group = chat(id, ChatKind::Group, "Команда", Some(1));
    group.meeting = meeting.then(|| MeetingLink::parse(ADDRESS).unwrap());
    group
}

/// `debug_bounds` keeps what was painted once, so the bar is there when the timeline starts below it.
fn bar_shown(cx: &mut VisualTestContext) -> bool {
    let timeline = bounds(cx, "timeline").unwrap().top();
    bounds(cx, "active-call-bar").is_some_and(|bar| bar.top() < timeline)
}

#[gpui::test]
fn the_bar_follows_the_entry_of_the_open_chat_and_the_connection(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Online)]);
    let rows = |g, x| ClientEvent::ChatsReplaced(vec![group("g", g), group("x", x)]);
    h.feed(cx, [rows(false, true)]);
    click(cx, row!("g"));
    h.feed(cx, [chunk("g", 1..=3, true)]);
    assert!(!bar_shown(cx), "another chat's meeting");
    h.feed(cx, [ClientEvent::ChatUpdated(group("g", true))]);
    assert!(bar_shown(cx));
    for state in [ConnectionState::Connecting, ConnectionState::Offline] {
        h.feed(cx, [ClientEvent::Connection(state)]);
        assert!(!bar_shown(cx), "{state:?}");
    }
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Online)]);
    assert!(bar_shown(cx));
    h.feed(cx, [ClientEvent::ChatUpdated(group("g", false))]);
    assert!(!bar_shown(cx));
}

#[gpui::test]
fn joining_opens_the_address_and_sends_nothing(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Online)]);
    h.feed(cx, [ClientEvent::ChatsReplaced(vec![group("g", true)])]);
    click(cx, row!("g"));
    h.feed(cx, [chunk("g", 1..=3, true)]);
    h.commands();
    assert_eq!(cx.opened_url(), None);
    click(cx, "active-call-join");
    assert_eq!(cx.opened_url().as_deref(), Some(ADDRESS));
    assert!(h.commands().is_empty() && bar_shown(cx));
}

#[gpui::test]
fn the_bar_stands_above_the_pin_and_keeps_its_button_in_the_smallest_window(
    cx: &mut TestAppContext,
) {
    let (h, cx) = harness(cx);
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Online)]);
    let mut group = group("g", true);
    group.pinned_message = Some(bt_chat_core::model::PinnedMessage {
        timestamp: 1,
        preview: None,
    });
    h.feed(cx, [ClientEvent::ChatsReplaced(vec![group])]);
    click(cx, row!("g"));
    h.feed(cx, [chunk("g", 1..=3, true)]);
    cx.simulate_resize(gpui::size(px(850.), px(560.)));
    cx.run_until_parked();
    let bar = bounds(cx, "active-call-bar").unwrap();
    let join = bounds(cx, "active-call-join").unwrap();
    let pin = bounds(cx, "pinned-message").unwrap();
    assert!(bar.bottom() <= pin.top());
    assert!(join.right() <= bar.right() && join.left() > bar.left());
}
