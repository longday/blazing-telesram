//! `ClientEvent::Incoming` (design D4): which live messages are arrivals, and the recovery hold
//! that follows a reconnect until its chat-list reload has been applied. The cache is a real
//! (temporary) one; the backend is the fake of the parent module, whose `chat_list` can be held
//! at a gate so that pushes can be sent while a reload is out.

use super::*;
use tokio::sync::Notify;

/// A cached chat whose last message is `last`, with `unread` unread messages.
fn row(chat_id: &str, last: MessageTs, unread: u32) -> ChatSummary {
    let mut summary = chat(chat_id, Some(last), None);
    summary.unread = unread;
    summary
}

fn online_with(chats: Vec<ChatSummary>) -> Harness {
    let h = start(move |s, _| s.chats = chats, 50);
    h.online();
    settle(&h);
    h
}

/// Everything the engine emitted up to now: a marker event is pushed behind whatever is queued
/// and read back, which also proves that earlier pushes were handled.
fn settle(h: &Harness) -> Vec<ClientEvent> {
    h.fake.push(LiveEvent::Typing {
        chat: id("barrier"),
        user: UserId("barrier".into()),
        name: None,
        timeout: Duration::from_secs(60),
    });
    let mut seen = h.until(
        "the barrier",
        |e| matches!(e, ClientEvent::Typing { user, .. } if user.0 == "barrier"),
    );
    seen.pop();
    seen
}

/// The events that matter here, one short word each, in order.
fn tags(events: &[ClientEvent]) -> Vec<String> {
    events
        .iter()
        .filter_map(|event| match event {
            ClientEvent::MessageUpserted(m) => Some(format!("upserted {}", m.timestamp)),
            ClientEvent::ChatUpdated(c) => Some(format!("chat {} unread {}", c.id.0, c.unread)),
            ClientEvent::ChatsReplaced(_) => Some("list".to_owned()),
            ClientEvent::Incoming { chat, preview } => {
                Some(format!("incoming {} {}", chat.0, preview.timestamp))
            }
            _ => None,
        })
        .collect()
}

fn arrivals(events: &[ClientEvent]) -> usize {
    events
        .iter()
        .filter(|e| matches!(e, ClientEvent::Incoming { .. }))
        .count()
}

fn push(h: &Harness, message: Message) {
    h.fake.push(LiveEvent::MessageUpserted(message));
}

/// Queues a gate for the next `chat_list` call.
fn gate(h: &Harness) -> Arc<Notify> {
    let gate = Arc::new(Notify::new());
    h.fake.state().chat_list_gates.push_back(gate.clone());
    gate
}

/// A reconnect; returns once its reload is out (the `nth` gated `chat_list` call).
fn reconnect(h: &Harness, nth: usize) {
    h.fake.push(LiveEvent::Reconnected);
    h.wait_for("the reload to start", |s| s.chat_list_waiting == nth);
}

fn applied(h: &Harness) {
    h.next("the reloaded list", |e| {
        matches!(e, ClientEvent::ChatsReplaced(_))
    });
}

// -- the predicate ----------------------------------------------------------------------------

#[test]
fn the_predicate_is_a_table_over_the_message_the_cache_the_row_and_the_hold() {
    let fresh = msg("a", 6, "x");
    let edited = Message {
        edited: true,
        ..msg("a", 6, "x")
    };
    let own = Message {
        outgoing: true,
        ..msg("a", 6, "x")
    };
    let deleted = Message {
        body: MessageBody::Deleted,
        ..msg("a", 6, "x")
    };
    // (message, in the cache, the row's last message, hold, expected)
    let cases = [
        (&fresh, false, Some(5), false, true),
        (&fresh, false, None, false, true),
        (&fresh, false, Some(6), false, true),
        (&fresh, false, Some(7), false, false),
        (&fresh, true, Some(5), false, false),
        (&fresh, false, Some(5), true, false),
        (&edited, false, Some(5), false, false),
        (&own, false, Some(5), false, false),
        (&deleted, false, Some(5), false, false),
    ];
    for (message, cached, last, hold, expected) in cases {
        assert_eq!(
            is_arrival(message, cached, last, hold),
            expected,
            "{message:?} cached={cached} last={last:?} hold={hold}"
        );
    }
}

// -- arrivals ---------------------------------------------------------------------------------

#[test]
fn a_message_of_someone_else_in_a_cached_chat_emits_incoming_once_after_the_row() {
    // The initial connection sets no hold, so this is also "`handle_connected` has none".
    let h = online_with(vec![row("a", 5, 0)]);
    let message = Message {
        author_name: Some("Аня".into()),
        ..msg("a", 6, "привет")
    };
    push(&h, message);
    let events = settle(&h);
    assert_eq!(
        tags(&events),
        ["upserted 6", "chat a unread 1", "incoming a 6"]
    );
    assert!(events.contains(&ClientEvent::Incoming {
        chat: id("a"),
        preview: MessagePreview {
            author: Some("Аня".into()),
            text: "привет".into(),
            timestamp: 6,
        },
    }));
}

#[test]
fn the_same_push_again_is_not_an_arrival() {
    let h = online_with(vec![row("a", 5, 0)]);
    push(&h, msg("a", 6, "x"));
    assert_eq!(arrivals(&settle(&h)), 1);
    push(&h, msg("a", 6, "x"));
    assert_eq!(arrivals(&settle(&h)), 0, "the message is in the cache now");
}

#[test]
fn an_edit_is_not_an_arrival() {
    let h = online_with(vec![row("a", 5, 0)]);
    push(&h, msg("a", 6, "x"));
    settle(&h);
    // An edit of a message the cache holds, and an edit push of one it does not.
    push(
        &h,
        Message {
            edited: true,
            ..msg("a", 6, "y")
        },
    );
    push(
        &h,
        Message {
            edited: true,
            ..msg("a", 7, "z")
        },
    );
    assert_eq!(arrivals(&settle(&h)), 0);
}

#[test]
fn an_edit_of_the_newest_message_of_a_chat_row_that_is_cached_without_its_messages_is_not_an_arrival()
 {
    // The row is cached (last message 5, unread 3), no message of the chat is: an equal
    // timestamp, `edited`, `unread > 0`.
    let h = online_with(vec![row("a", 5, 3)]);
    push(
        &h,
        Message {
            edited: true,
            ..msg("a", 5, "edited")
        },
    );
    let events = settle(&h);
    assert_eq!(arrivals(&events), 0);
    assert!(tags(&events).contains(&"upserted 5".to_owned()));
}

#[test]
fn a_flag_only_change_is_not_an_arrival() {
    let h = online_with(vec![row("a", 5, 0)]);
    push(&h, msg("a", 6, "x"));
    settle(&h);
    // A pin or importance mark repeats the whole message, stamped as edited.
    push(
        &h,
        Message {
            edited: true,
            important: true,
            ..msg("a", 6, "x")
        },
    );
    assert_eq!(arrivals(&settle(&h)), 0);
}

#[test]
fn an_own_echo_is_not_an_arrival() {
    let h = online_with(vec![row("a", 5, 0)]);
    push(
        &h,
        Message {
            outgoing: true,
            ..msg("a", 6, "mine")
        },
    );
    h.fake.push(LiveEvent::Echo {
        payload: PayloadId("p".into()),
        message: Message {
            outgoing: true,
            ..msg("a", 7, "mine too")
        },
    });
    let events = settle(&h);
    assert_eq!(arrivals(&events), 0);
    assert!(tags(&events).contains(&"upserted 7".to_owned()));
}

#[test]
fn a_deletion_and_an_older_message_are_not_arrivals() {
    let h = online_with(vec![row("a", 5, 0)]);
    push(
        &h,
        Message {
            body: MessageBody::Deleted,
            ..msg("a", 6, "")
        },
    );
    push(&h, msg("a", 4, "old"));
    assert_eq!(arrivals(&settle(&h)), 0);
}

#[test]
fn a_message_of_a_chat_the_list_lacks_is_an_arrival() {
    let h = online_with(vec![row("a", 5, 0)]);
    push(&h, msg("new", 1, "first"));
    assert_eq!(tags(&settle(&h)), ["upserted 1", "incoming new 1"]);
}

#[test]
fn a_counter_that_fell_meanwhile_does_not_hide_the_arrival() {
    // Five unread; another client reads four; then a new message arrives: the counter is 1, then
    // 2, never above 5, yet the message is an arrival.
    let h = online_with(vec![row("a", 5, 5)]);
    h.fake.push(LiveEvent::ChatChanged(row("a", 5, 1)));
    push(&h, msg("a", 6, "new"));
    assert_eq!(
        tags(&settle(&h)),
        [
            "chat a unread 1",
            "upserted 6",
            "chat a unread 2",
            "incoming a 6"
        ]
    );
}

#[test]
fn a_list_read_that_already_holds_the_message_does_not_hide_the_arrival() {
    // The list read lands first: its row already has the message as the last one, so the preview
    // update does not count it again, yet the message is an arrival (equal timestamps pass).
    let h = online_with(vec![row("a", 5, 0)]);
    h.fake.push(LiveEvent::ChatChanged(row("a", 6, 1)));
    push(&h, msg("a", 6, "new"));
    assert_eq!(
        tags(&settle(&h)),
        [
            "chat a unread 1",
            "upserted 6",
            "chat a unread 1",
            "incoming a 6"
        ]
    );
}

// -- the recovery hold ------------------------------------------------------------------------

#[test]
fn after_a_reconnect_nothing_is_an_arrival_until_the_reload_has_answered() {
    let h = online_with(vec![row("a", 5, 0)]);
    let reload = gate(&h);
    reconnect(&h, 1);
    // A seen marker, a state refresh and a message of the offline period.
    h.fake.push(LiveEvent::ChatChanged(row("a", 5, 0)));
    h.fake.push(LiveEvent::ChatChanged(row("a", 5, 0)));
    push(&h, msg("a", 6, "backlog"));
    assert_eq!(
        tags(&settle(&h)),
        [
            "chat a unread 0",
            "chat a unread 0",
            "upserted 6",
            "chat a unread 1"
        ],
        "everything but the arrival is still announced"
    );

    reload.notify_one();
    applied(&h);
    push(&h, msg("a", 7, "live"));
    assert_eq!(
        tags(&settle(&h)),
        ["upserted 7", "chat a unread 1", "incoming a 7"]
    );
}

#[test]
fn events_arrive_in_the_order_reconnect_marker_push_list_push() {
    let h = online_with(vec![row("a", 5, 0)]);
    let reload = gate(&h);
    reconnect(&h, 1);
    h.fake.push(LiveEvent::ChatChanged(row("a", 5, 0)));
    push(&h, msg("a", 6, "held"));
    let mut order = tags(&settle(&h));
    reload.notify_one();
    order.extend(tags(
        &h.until("the list", |e| matches!(e, ClientEvent::ChatsReplaced(_))),
    ));
    push(&h, msg("a", 7, "live"));
    order.extend(tags(&settle(&h)));
    assert_eq!(
        order,
        [
            "chat a unread 0",
            "upserted 6",
            "chat a unread 1",
            "list",
            "upserted 7",
            "chat a unread 1",
            "incoming a 7",
        ]
    );
}

#[test]
fn a_failed_reload_ends_the_hold() {
    let h = online_with(vec![row("a", 5, 0)]);
    let reload = gate(&h);
    h.fake
        .state()
        .chat_list_errors
        .push_back(BackendError::Network("down".into()));
    reconnect(&h, 1);
    push(&h, msg("a", 6, "held"));
    assert_eq!(arrivals(&settle(&h)), 0);

    reload.notify_one();
    h.quiet();
    push(&h, msg("a", 7, "live"));
    assert_eq!(arrivals(&settle(&h)), 1);
}

#[test]
fn of_two_overlapping_reloads_only_the_latest_answer_ends_the_hold() {
    // Reconnected A, Reconnected B, the answer of A comes late: the hold stays on until B's.
    let h = online_with(vec![row("a", 5, 0)]);
    let (a, b) = (gate(&h), gate(&h));
    reconnect(&h, 1);
    reconnect(&h, 2);

    a.notify_one();
    applied(&h);
    push(&h, msg("a", 6, "still held"));
    assert_eq!(arrivals(&settle(&h)), 0);

    b.notify_one();
    applied(&h);
    push(&h, msg("a", 7, "live"));
    assert_eq!(arrivals(&settle(&h)), 1);
}

#[test]
fn of_two_overlapping_reloads_the_latest_ends_the_hold_even_when_it_answers_first() {
    let h = online_with(vec![row("a", 5, 0)]);
    let (a, b) = (gate(&h), gate(&h));
    reconnect(&h, 1);
    reconnect(&h, 2);

    b.notify_one();
    applied(&h);
    push(&h, msg("a", 6, "live"));
    assert_eq!(arrivals(&settle(&h)), 1);

    // The earlier reload's answer ends nothing and starts nothing.
    a.notify_one();
    applied(&h);
    push(&h, msg("a", 7, "live"));
    assert_eq!(arrivals(&settle(&h)), 1);
}

#[test]
fn losing_the_connection_clears_the_hold() {
    let h = online_with(vec![row("a", 5, 0)]);
    let _reload = gate(&h);
    reconnect(&h, 1);
    h.fake
        .push(LiveEvent::Failed(BackendError::Network("down".into())));
    h.online();
    // The fresh connection loaded the list itself: no hold, and the reload that never answers
    // holds nothing.
    push(&h, msg("a", 6, "live"));
    assert_eq!(arrivals(&settle(&h)), 1);
}

#[test]
fn an_answer_in_flight_from_before_a_loss_does_not_end_a_later_hold() {
    let h = online_with(vec![row("a", 5, 0)]);
    let old = gate(&h);
    reconnect(&h, 1);
    h.fake
        .push(LiveEvent::Failed(BackendError::Network("down".into())));
    h.online();
    // Queued only now: the fresh connection's own list read must not take it.
    let later = gate(&h);
    reconnect(&h, 2);

    old.notify_one();
    applied(&h);
    push(&h, msg("a", 6, "still held"));
    assert_eq!(arrivals(&settle(&h)), 0, "the old answer is not B's");

    later.notify_one();
    applied(&h);
    push(&h, msg("a", 7, "live"));
    assert_eq!(arrivals(&settle(&h)), 1);
}

#[test]
fn switching_the_account_after_a_hold_leaves_no_hold() {
    let h = online_with(vec![row("a", 5, 0)]);
    let _reload = gate(&h);
    reconnect(&h, 1);
    h.fake.state().account = "43".into();
    h.fake
        .push(LiveEvent::Failed(BackendError::Network("down".into())));
    h.next("the account switch", |e| *e == ClientEvent::AccountSwitched);
    h.online();
    push(&h, msg("a", 6, "live"));
    assert_eq!(arrivals(&settle(&h)), 1);
}
