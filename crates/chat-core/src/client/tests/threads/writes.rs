//! Writes with a thread id in the chat's place (design D1, D2, D4 of `add-threads-write`): an own
//! reply is counted once whichever way it leaves the outbox, and every write names the thread.

use super::*;

fn send_reply(h: &Harness, text: &str) {
    h.send_text(&thread_id(1), text);
}

fn own(ts: MessageTs, text: &str) -> Message {
    own_copy(&thread_id(1), ts, text)
}

/// Scripts the answer of the next `send_text` call.
fn accept(h: &Harness, answer: Option<MessageTs>) {
    h.fake.state().send_results.push_back(Ok(answer));
}

/// Holds every `send_text` answer until the returned gate is notified.
fn hold_sends(h: &Harness) -> Arc<Notify> {
    let gate = Arc::new(Notify::new());
    h.fake.state().send_gate = Some(gate.clone());
    gate
}

/// An online client with thread 1 (three replies, two unread) and its parent message cached.
fn started_with_thread() -> Harness {
    let h = started(vec![thread(1, 100, 3, 2)], vec![]);
    push(&h, parent(brief(3, 100)));
    settle(&h);
    h
}

/// What the row and the parent message of thread 1 count.
fn counts(h: &Harness) -> ((u32, u32, MessageTs), Option<ThreadBrief>) {
    (numbers(&row(h, 1)), cached_parent(h).thread)
}

fn is_deleted_reply(event: &ClientEvent) -> bool {
    matches!(event, ClientEvent::ThreadMessage { message, .. } if message.body == MessageBody::Deleted)
}

fn is_row(event: &ClientEvent) -> bool {
    matches!(event, ClientEvent::ThreadUpdated(_))
}

// -- counted once (D2) ---------------------------------------------------------------------------

#[test]
fn a_reply_is_pending_then_sent_and_counted_once_when_its_echo_follows_the_confirmation() {
    let h = started_with_thread();
    let rows_before = h.cache().chats().unwrap();
    accept(&h, Some(200));

    send_reply(&h, "mine");
    let pending = h.upserted("the pending reply");
    assert_eq!((&pending.chat, pending.outgoing), (&key(1), true));
    let payload = payload_of(&pending);
    h.next("the settlement", is_settled(&thread_id(1), &payload));
    h.fake.push(LiveEvent::Echo {
        payload,
        message: own(200, "mine"),
    });

    let seen = settle(&h);
    assert_eq!(
        tags(&seen),
        ["message", "brief", "updated", "message"],
        "{seen:?}"
    );
    assert_eq!(counts(&h), ((4, 2, 200), brief(4, 200)));
    assert!(matches!(
        &h.fake.calls()[..],
        [Call::Send { chat, text, .. }] if *chat == key(1) && text == "mine"
    ));
    // Nothing of the parent chat moved.
    assert_eq!(h.cache().chats().unwrap(), rows_before);
    let in_chat = h.cache().message(&id(THREAD_PARENT), 200).unwrap();
    assert_eq!(in_chat, None);
}

#[test]
fn a_reply_is_counted_once_when_its_echo_comes_before_the_confirmation() {
    let h = started_with_thread();
    let gate = hold_sends(&h);
    accept(&h, Some(200));
    send_reply(&h, "mine");
    let payload = payload_of(&h.upserted("the pending reply"));
    h.wait_for("the send", |s| s.calls.len() == 1);

    let mut echo = own(200, "mine");
    echo.seq = Some(4);
    h.fake.push(LiveEvent::Echo {
        payload,
        message: echo,
    });
    settle(&h);
    gate.notify_one();
    h.quiet();

    assert_eq!(counts(&h), ((4, 2, 200), brief(4, 200)));
}

/// The way a delivered reply leaves the outbox.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Settled {
    Confirmation,
    Echo,
    History,
}

/// Sends a reply offline and delivers it after the reconnect (`way`), while a thread list and a page
/// of the parent chat, both taken before the delivery and counting `stale`, are still on their way.
/// Returns what is counted when all have answered.
fn counted_across_a_reconnect(
    way: Settled,
    stale: (u32, MessageTs),
) -> ((u32, u32, MessageTs), Option<ThreadBrief>) {
    let (replies, last_ts) = stale;
    let h = started_with_thread();
    h.fake
        .set_history(&thread_id(1), vec![reply(1, 100, "old")]);
    answer(&h, vec![thread(1, 100, 3, 2)], true);
    load(&h);
    h.client.send(Command::OpenThread(th(1)));
    h.wait_for("the first reads", |s| {
        s.threads_calls == 1 && s.history_calls.len() == 1
    });
    h.quiet();
    h.fake.push(LiveEvent::Disconnected);
    settle(&h);
    send_reply(&h, "mine");
    let payload = payload_of(&h.upserted("the pending reply"));

    h.fake
        .set_history(THREAD_PARENT, vec![parent(brief(replies, last_ts))]);
    answer(&h, vec![thread(1, last_ts, replies, 2)], true);
    accept(&h, Some(200));
    let sent = hold_sends(&h);
    let (listed, page) = (Arc::new(Notify::new()), Arc::new(Notify::new()));
    {
        let mut s = h.fake.state();
        s.threads_gates.push_back(listed.clone());
        s.history_gate = Some(page.clone());
        if way == Settled::History {
            s.history.get_mut(&key(1)).unwrap().push(own(200, "mine"));
            s.history_payloads
                .insert(key(1), vec![(payload.clone(), 200)]);
        }
    }
    h.fake.push(LiveEvent::Reconnected);
    h.wait_for("the list read and the send", |s| {
        s.threads_waiting == 1 && s.calls.len() == 1
    });

    // The thread's own page is read first, the parent chat's after it.
    page.notify_one();
    h.wait_for("the parent chat's page", |s| {
        s.history_calls.iter().any(|c| c.0 == id(THREAD_PARENT))
    });
    match way {
        Settled::Confirmation => sent.notify_one(),
        Settled::Echo => h.fake.push(LiveEvent::Echo {
            payload: payload.clone(),
            message: own(200, "mine"),
        }),
        Settled::History => {}
    }
    h.next("the settlement", is_settled(&thread_id(1), &payload));
    settle(&h);
    sent.notify_one();
    listed.notify_one();
    page.notify_one();
    h.quiet();
    assert_eq!(h.cache().outbox().unwrap(), []);
    counts(&h)
}

#[test]
fn a_reply_delivered_during_the_reconnect_is_counted_once_over_answers_taken_before_it() {
    for way in [Settled::Confirmation, Settled::Echo, Settled::History] {
        // The answers know what the client knows, or two more replies of others.
        for (stale, replies) in [((3, 100), 4), ((5, 180), 6)] {
            assert_eq!(
                counted_across_a_reconnect(way, stale),
                ((replies, 2, 200), brief(replies, 200)),
                "{way:?} over {stale:?}"
            );
        }
    }
}

#[test]
fn a_reply_the_fresh_list_already_counts_gives_the_parent_the_same_count() {
    let h = started_with_thread();
    let gate = hold_sends(&h);
    accept(&h, Some(200));
    send_reply(&h, "mine");
    h.wait_for("the send", |s| s.calls.len() == 1);
    answer(&h, vec![thread(1, 200, 4, 2)], true);
    load(&h);
    list(&h);
    list(&h);

    gate.notify_one();
    h.quiet();

    assert_eq!(counts(&h), ((4, 2, 200), brief(4, 200)));
}

#[test]
fn a_reply_accepted_without_a_time_is_counted_when_its_page_arrives() {
    let h = started_with_thread();
    let gate = hold_sends(&h);
    accept(&h, None);
    send_reply(&h, "mine");
    let payload = payload_of(&h.upserted("the pending reply"));
    h.fake.set_history(&thread_id(1), vec![own(200, "mine")]);
    h.fake
        .state()
        .history_payloads
        .insert(key(1), vec![(payload, 200)]);

    gate.notify_one();
    h.history("the thread's page");
    settle(&h);

    assert_eq!(counts(&h), ((4, 2, 200), brief(4, 200)));
}

#[test]
fn a_reply_deleted_before_the_list_answers_is_not_added_to_it() {
    let h = started_with_thread();
    let gate = Arc::new(Notify::new());
    answer(&h, vec![thread(1, 100, 3, 2)], true);
    h.fake.state().threads_gates.push_back(gate.clone());
    load(&h);
    h.wait_for("the list read", |s| s.threads_waiting == 1);
    accept(&h, Some(200));
    send_reply(&h, "mine");
    h.next("the count", is_row);

    h.client.send(Command::Delete {
        chat: key(1),
        timestamp: 200,
    });
    h.next("the deleted reply", is_deleted_reply);
    gate.notify_one();
    h.quiet();

    assert_eq!(numbers(&row(&h, 1)), (3, 2, 100));
}

/// Loads the list while its answer, which counts three replies up to 100, is held until the returned
/// gate is notified.
fn hold_old_list(h: &Harness) -> Arc<Notify> {
    let gate = Arc::new(Notify::new());
    answer(h, vec![thread(1, 100, 3, 2)], true);
    h.fake.state().threads_gates.push_back(gate.clone());
    load(h);
    h.wait_for("the list read", |s| s.threads_waiting == 1);
    list(h);
    gate
}

fn echo_of_another_client(message: Message) -> LiveEvent {
    LiveEvent::Echo {
        payload: PayloadId("sent elsewhere".into()),
        message,
    }
}

#[test]
fn a_reply_sent_from_another_client_during_the_reconnect_is_counted_over_an_older_list() {
    for echoed in [true, false] {
        let h = started_with_thread();
        answer(&h, vec![thread(1, 100, 3, 2)], true);
        load(&h);
        list(&h);
        list(&h);
        let gate = Arc::new(Notify::new());
        answer(&h, vec![thread(1, 100, 3, 2)], true);
        h.fake
            .set_history(THREAD_PARENT, vec![parent(brief(3, 100))]);
        {
            let mut s = h.fake.state();
            s.threads_gates.push_back(gate.clone());
            s.chat_list_gates.push_back(gate.clone());
        }
        h.fake.push(LiveEvent::Reconnected);
        h.wait_for("both lists", |s| {
            s.threads_waiting == 1 && s.chat_list_waiting == 1
        });
        let copy = own(200, "from the phone");
        h.fake.push(if echoed {
            echo_of_another_client(copy.clone())
        } else {
            LiveEvent::MessageUpserted(copy.clone())
        });
        settle(&h);
        gate.notify_waiters();
        list(&h);
        h.fake.push(echo_of_another_client(copy));
        h.quiet();
        assert_eq!(counts(&h), ((4, 2, 200), brief(4, 200)), "echoed: {echoed}");
    }
}

#[test]
fn an_older_list_does_not_lower_a_count_known_from_a_sequence_number() {
    let h = started_with_thread();
    let gate = hold_old_list(&h);
    let mut copy = own(200, "mine");
    copy.seq = Some(6);
    h.fake.push(echo_of_another_client(copy));
    settle(&h);
    assert_eq!(counts(&h), ((6, 2, 200), brief(6, 200)));
    gate.notify_one();
    list(&h);
    assert_eq!(counts(&h), ((6, 2, 200), brief(6, 200)));
}

#[test]
fn an_older_list_does_not_lower_what_live_replies_of_others_raised() {
    let h = started_with_thread();
    let gate = hold_old_list(&h);
    push(&h, own(200, "mine"));
    push(&h, reply(1, 300, "theirs"));
    settle(&h);
    // One reply was read before, so the four after it, the own one too, are past that position.
    assert_eq!(counts(&h), ((5, 4, 300), brief(5, 300)));
    gate.notify_one();
    list(&h);
    assert_eq!(counts(&h), ((5, 4, 300), brief(5, 300)));
}

#[test]
fn the_sequence_number_an_echo_brings_after_the_confirmation_corrects_the_count() {
    for list_out in [false, true] {
        let h = started_with_thread();
        let gate = list_out.then(|| hold_old_list(&h));
        accept(&h, Some(200));
        send_reply(&h, "mine");
        let payload = payload_of(&h.upserted("the pending reply"));
        h.next("the count", is_row);
        let mut echo = own(200, "mine");
        echo.seq = Some(6);
        h.fake.push(LiveEvent::Echo {
            payload,
            message: echo,
        });
        settle(&h);
        if let Some(gate) = gate {
            gate.notify_one();
            list(&h);
        }
        assert_eq!(counts(&h), ((6, 2, 200), brief(6, 200)), "{list_out}");
    }
}

// -- pending, refused, retried (D1, D4) ------------------------------------------------------------

#[test]
fn a_pending_reply_sorts_after_the_last_reply_of_the_list() {
    // The newest reply is known from the list only and is ahead of the local clock.
    let ahead: MessageTs = 9_000_000_000_000_000;
    let h = started_offline(vec![thread(1, ahead, 3, 0)]);
    send_reply(&h, "mine");
    assert_eq!(h.upserted("the pending reply").timestamp, ahead + 1);
}

#[test]
fn an_offline_reply_survives_a_restart_and_is_delivered_once() {
    let h = started_offline(vec![thread(1, 100, 3, 0)]);
    send_reply(&h, "mine");
    let payload = payload_of(&h.upserted("the pending reply"));
    let Harness {
        dir,
        client,
        events,
        fake: _,
    } = h;
    drop((client, events));
    std::thread::sleep(Duration::from_millis(50));

    let gate = Arc::new(Notify::new());
    let held = gate.clone();
    let h = start_in(
        dir,
        move |s, _| {
            s.chats = vec![chat(THREAD_PARENT, Some(5), None)];
            s.send_gate = Some(held);
            s.send_results.push_back(Ok(Some(200)));
        },
        50,
    );
    h.wait_for("the resend", |s| s.calls.len() == 1);
    h.client.send(Command::OpenThread(th(1)));
    let page = h.history("the thread");
    assert_eq!(page.messages[0].delivery, Delivery::Pending(payload));
    gate.notify_one();
    h.next("the count", is_row);
    h.quiet();

    assert_eq!(numbers(&row(&h, 1)), (4, 0, 200));
    assert_eq!(h.fake.calls().len(), 1);
}

#[test]
fn a_refused_reply_stays_failed_counts_nothing_and_goes_out_again_only_on_retry() {
    let h = started_with_thread();
    h.fake
        .state()
        .send_results
        .push_back(Err(rejected("no rights", true)));
    send_reply(&h, "mine");
    let payload = payload_of(&h.upserted("the pending reply"));
    let failed = h.upserted("the failed reply");
    assert!(
        matches!(&failed.delivery, Delivery::Failed { reason, .. } if reason == "no rights"),
        "{failed:?}"
    );
    h.quiet();
    assert_eq!(h.fake.calls().len(), 1);
    assert_eq!(counts(&h), ((3, 2, 100), brief(3, 100)));

    accept(&h, Some(200));
    h.client.send(Command::Retry(payload));
    h.next("the count", is_row);
    assert_eq!(counts(&h), ((4, 2, 200), brief(4, 200)));
}

// -- read position (D5) ----------------------------------------------------------------------------

/// Reports reply `seq` of thread 1 as read; reply `seq` has timestamp `seq * 10`.
fn mark(h: &Harness, seq: i64) {
    h.client.send(Command::MarkRead {
        chat: key(1),
        timestamp: seq * 10,
        seq,
    });
}

/// Thread 1 with ten replies, none of them read.
fn ten_unread() -> ThreadSummary {
    thread(1, 100, 10, 10)
}

/// The unread number of the next `ThreadUpdated`.
fn shown_unread(h: &Harness) -> u32 {
    match h.next("the row", is_row) {
        ClientEvent::ThreadUpdated(row) => row.unread,
        _ => unreachable!(),
    }
}

#[test]
fn reading_a_part_of_a_thread_leaves_the_rest_unread_and_the_parent_chat_as_it_was() {
    let h = started(vec![ten_unread()], vec![]);
    let chats = h.cache().chats().unwrap();
    mark(&h, 7);
    assert_eq!(shown_unread(&h), 3);
    mark(&h, 7);
    mark(&h, 5);
    mark(&h, 10);
    assert_eq!(shown_unread(&h), 0);
    h.quiet();
    assert_eq!(
        h.fake.calls(),
        [Call::Seen(key(1), 70, 7), Call::Seen(key(1), 100, 10)],
        "each position is reported once, for the thread"
    );
    assert_eq!(h.cache().chats().unwrap(), chats);
}

#[test]
fn a_list_older_than_the_report_leaves_the_thread_read_and_a_newer_reply_is_unread() {
    let h = started(vec![ten_unread()], vec![]);
    mark(&h, 10);
    assert_eq!(shown_unread(&h), 0);

    answer(&h, vec![ten_unread()], true);
    load(&h);
    assert_eq!(list(&h)[0].unread, 0, "the cached rows");
    assert_eq!(list(&h)[0].unread, 0, "the older answer");

    let mut next = reply(1, 110, "new");
    next.seq = Some(11);
    push(&h, next);
    assert_eq!(shown_unread(&h), 1);
}

#[test]
fn once_the_server_knows_the_position_its_numbers_are_shown() {
    let h = started(vec![ten_unread()], vec![]);
    mark(&h, 7);
    assert_eq!(shown_unread(&h), 3);
    answer(&h, vec![thread(1, 100, 10, 3)], true);
    load(&h);
    list(&h);
    assert_eq!(list(&h)[0].unread, 3);
    // Marked unread elsewhere since.
    answer(&h, vec![thread(1, 100, 10, 5)], true);
    load(&h);
    list(&h);
    assert_eq!(list(&h)[0].unread, 5);
}

#[test]
fn a_failed_report_makes_the_thread_unread_again_and_can_be_repeated() {
    let h = started(vec![ten_unread()], vec![]);
    h.fake
        .state()
        .write_results
        .push_back(Err(rejected("no", true)));
    mark(&h, 10);
    assert_eq!(shown_unread(&h), 0);
    assert_eq!(shown_unread(&h), 10);
    mark(&h, 10);
    assert_eq!(shown_unread(&h), 0);
    h.quiet();
    assert_eq!(h.fake.calls().len(), 2);
}

#[test]
fn a_failed_report_falls_back_to_the_position_the_server_took_before_it() {
    let h = started(vec![ten_unread()], vec![]);
    mark(&h, 7);
    assert_eq!(shown_unread(&h), 3);
    h.quiet();
    h.fake
        .state()
        .write_results
        .push_back(Err(rejected("no", true)));
    mark(&h, 10);
    assert_eq!((shown_unread(&h), shown_unread(&h)), (0, 3));
    mark(&h, 7);
    mark(&h, 10);
    assert_eq!(shown_unread(&h), 0);
    h.quiet();
    assert_eq!(
        h.fake.calls(),
        [
            Call::Seen(key(1), 70, 7),
            Call::Seen(key(1), 100, 10),
            Call::Seen(key(1), 100, 10)
        ]
    );
}

#[test]
fn a_thread_read_offline_is_reported_once_after_the_connection_returns() {
    let h = started_offline(vec![ten_unread()]);
    mark(&h, 7);
    mark(&h, 10);
    assert_eq!((shown_unread(&h), shown_unread(&h)), (3, 0));
    h.quiet();
    assert!(h.fake.calls().is_empty());

    h.fake.state().bootstrap_errors.clear();
    h.wait_for("the report", |s| !s.calls.is_empty());
    h.quiet();
    assert_eq!(h.fake.calls(), [Call::Seen(key(1), 100, 10)]);
}

#[test]
fn a_restart_before_the_report_shows_the_thread_unread_as_the_server_has_it() {
    let h = started_offline(vec![ten_unread()]);
    mark(&h, 10);
    assert_eq!(shown_unread(&h), 0);
    let Harness {
        dir,
        client,
        events,
        fake: _,
    } = h;
    drop((client, events));
    std::thread::sleep(Duration::from_millis(50));

    let h = start_in(
        dir,
        |s, _| {
            s.chats = vec![chat(THREAD_PARENT, Some(5), None)];
            s.threads_results.push_back(Ok(ThreadList {
                rows: vec![ten_unread()],
                complete: true,
            }));
        },
        50,
    );
    h.online();
    load(&h);
    assert_eq!(list(&h)[0].unread, 10);
    assert_eq!(list(&h)[0].unread, 10);
}

#[test]
fn an_own_reply_after_the_read_position_is_not_unread() {
    // Two of ten replies are unread; reply 9 is read, before or after the user's own reply 11.
    for reply_first in [false, true] {
        let h = started(vec![thread(1, 100, 10, 2)], vec![]);
        accept(&h, Some(200));
        if reply_first {
            send_reply(&h, "mine");
            assert_eq!(shown_unread(&h), 2);
            mark(&h, 9);
            assert_eq!(shown_unread(&h), 1);
        } else {
            mark(&h, 9);
            assert_eq!(shown_unread(&h), 1);
            send_reply(&h, "mine");
            assert_eq!(shown_unread(&h), 1);
        }
    }
}

// -- the first reply (D8) --------------------------------------------------------------------------

/// Thread 1 opened from its parent, a message nobody has answered; the server has no such thread.
fn started_in_a_missing_thread() -> Harness {
    let h = started(vec![], vec![]);
    push(&h, parent(None));
    settle(&h);
    h.fake.state().history_missing.insert(key(1));
    h.client.send(Command::OpenThread(th(1)));
    let page = h.history("an empty page");
    assert_eq!((page.chat, page.messages), (key(1), vec![]));
    h
}

#[test]
fn opening_a_thread_that_does_not_exist_writes_nothing() {
    let h = started_in_a_missing_thread();
    h.client.send(Command::CloseThread);
    h.quiet();
    assert!(h.fake.calls().is_empty());
    assert_eq!(cached_parent(&h).thread, None);
}

#[test]
fn a_page_that_cannot_be_read_is_told_and_opening_again_reads_it_again() {
    let h = started(vec![thread(1, 100, 1, 0)], vec![(1, vec![100])]);
    h.fake.state().history_missing.insert(key(1));
    h.client.send(Command::OpenThread(th(1)));
    assert_eq!(h.history("the cached page").messages.len(), 1);
    h.next(
        "the failure",
        |e| matches!(e, ClientEvent::ThreadHistoryFailed(thread) if *thread == th(1)),
    );

    h.fake.state().history_missing.clear();
    h.fake.set_history(
        &thread_id(1),
        vec![reply(1, 100, "one"), reply(1, 110, "two")],
    );
    h.client.send(Command::OpenThread(th(1)));
    h.history("the cached page");
    assert_eq!(h.history("the server's page").messages.len(), 2);
}

#[test]
fn a_thread_has_a_page_to_show_the_first_reply_on_before_the_server_answers() {
    let h = started(vec![], vec![]);
    let gate = Arc::new(Notify::new());
    h.fake.state().history_gate = Some(gate.clone());
    h.client.send(Command::OpenThread(th(1)));
    let page = h.history("a page while the read is held");
    assert_eq!((page.chat, page.messages), (key(1), vec![]));
    accept(&h, Some(200));
    send_reply(&h, "first");
    assert_eq!(h.upserted("the pending reply").chat, key(1));
    gate.notify_one();
}

#[test]
fn the_first_reply_gives_the_parent_its_count_and_asks_for_the_list() {
    let h = started_in_a_missing_thread();
    accept(&h, Some(200));
    answer(&h, vec![thread(1, 200, 1, 0)], true);
    send_reply(&h, "first");
    let listed = list(&h);
    assert_eq!((ids(&listed), listed[0].replies), (thread_ids(&[1]), 1));
    h.quiet();
    assert_eq!(cached_parent(&h).thread, brief(1, 200));
    assert_eq!(h.fake.calls().len(), 1);
}

#[test]
fn a_refused_first_reply_leaves_the_parent_without_a_count() {
    let h = started_in_a_missing_thread();
    h.fake
        .state()
        .send_results
        .push_back(Err(rejected("threads are off", true)));
    send_reply(&h, "first");
    h.upserted("the pending reply");
    let failed = h.upserted("the failed reply");
    assert!(
        matches!(&failed.delivery, Delivery::Failed { reason, .. } if reason == "threads are off")
    );
    h.quiet();
    assert_eq!(cached_parent(&h).thread, None);
    assert_eq!(h.fake.calls().len(), 1);
}

// -- edits, deletions and reactions (D1) -------------------------------------------------------------

/// An online client with the user's own reply 150 of thread 1 cached.
fn started_with_own_reply() -> Harness {
    let h = started_with_thread();
    h.cache().upsert_message(&own(150, "mine")).unwrap();
    h
}

#[test]
fn an_edit_a_reaction_and_a_deletion_go_to_the_thread_and_move_no_count() {
    let h = started_with_own_reply();
    let code = ReactionCode(100109);
    h.client.send(Command::Edit {
        chat: key(1),
        timestamp: 150,
        text: "mine, edited".into(),
    });
    h.next("the edited reply", |e| {
        matches!(e, ClientEvent::ThreadMessage { message, .. }
            if message.edited && message.body == MessageBody::Text("mine, edited".into()))
    });
    h.client.send(Command::ToggleReaction {
        chat: key(1),
        timestamp: 150,
        code,
    });
    h.next("the chip", |e| {
        matches!(e, ClientEvent::ReactionsChanged { chat, reactions, .. }
            if *chat == key(1) && reactions.mine == Some(code))
    });
    h.client.send(Command::Delete {
        chat: key(1),
        timestamp: 150,
    });
    h.next("the deleted reply", is_deleted_reply);

    // The reaction and the deletion are independent requests, so their order is not fixed.
    let calls = h.fake.calls();
    assert_eq!(calls.len(), 3, "{calls:?}");
    for call in [
        Call::Edit(key(1), 150, "mine, edited".into(), None, false),
        Call::React(key(1), 150, Some(code)),
        Call::Delete(key(1), 150),
    ] {
        assert!(calls.contains(&call), "{calls:?}");
    }
    assert_eq!(counts(&h), ((3, 2, 100), brief(3, 100)));
    assert_eq!(cached_parent(&h).body, MessageBody::Text("parent".into()));
}

#[test]
fn a_refused_action_names_the_thread_and_leaves_the_reply_as_it_was() {
    let h = started_with_own_reply();
    let before = h.cache().message(&key(1), 150).unwrap();
    let commands = [
        Command::Edit {
            chat: key(1),
            timestamp: 150,
            text: "x".into(),
        },
        Command::Delete {
            chat: key(1),
            timestamp: 150,
        },
        Command::ToggleReaction {
            chat: key(1),
            timestamp: 150,
            code: ReactionCode(100109),
        },
    ];
    for command in commands {
        let is_reaction = matches!(command, Command::ToggleReaction { .. });
        h.fake
            .state()
            .write_results
            .push_back(Err(rejected("no", false)));
        h.client.send(command);
        let seen = h.until("the refusal", |e| {
            matches!(e, ClientEvent::ActionFailed { chat, reason } if *chat == key(1) && reason == "no")
        });
        // The chip is shown at once and taken back.
        let chips: Vec<_> = seen
            .iter()
            .filter_map(|e| match e {
                ClientEvent::ReactionsChanged {
                    chat,
                    timestamp,
                    reactions,
                } => Some((chat.clone(), *timestamp, reactions.mine)),
                _ => None,
            })
            .collect();
        if is_reaction {
            let code = Some(ReactionCode(100109));
            assert_eq!(chips, [(key(1), 150, code), (key(1), 150, None)]);
        } else {
            assert_eq!(chips, []);
        }
        assert_eq!(h.cache().message(&key(1), 150).unwrap(), before);
    }
}
