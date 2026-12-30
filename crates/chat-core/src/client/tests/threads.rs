//! Threads in the engine (design D1-D4 of `add-threads-read`): a thread id is never a chat, a live
//! reply reaches the thread paths only and moves the row's numbers only when it is new, the list
//! is merged into the cache and pruned by a complete answer alone. The cache is a real
//! (temporary) one; the backend is the fake of the parent module.

mod follow;
mod writes;

use super::*;
use crate::fixtures::{THREAD_PARENT, thread, thread_id};
use tokio::sync::Notify;

// -- helpers ------------------------------------------------------------------------------------

fn th(n: i64) -> ThreadId {
    ThreadId(thread_id(n))
}

/// The thread's id in the place of a chat id, as the history path and the cache use it.
fn key(n: i64) -> ChatId {
    id(&thread_id(n))
}

fn reply(n: i64, ts: MessageTs, text: &str) -> Message {
    msg(&thread_id(n), ts, text)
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
fn tags(events: &[ClientEvent]) -> Vec<&'static str> {
    events
        .iter()
        .filter_map(|event| match event {
            ClientEvent::ThreadMessage { .. } => Some("message"),
            ClientEvent::ThreadUpdated(_) => Some("updated"),
            ClientEvent::Threads(_) => Some("list"),
            ClientEvent::ThreadsFailed => Some("failed"),
            ClientEvent::MessageUpserted(_) => Some("chat message"),
            ClientEvent::ChatUpdated(_) => Some("chat row"),
            ClientEvent::Incoming { .. } => Some("incoming"),
            ClientEvent::ReactionsChanged { .. } => Some("reactions"),
            ClientEvent::ThreadBriefChanged { .. } => Some("brief"),
            ClientEvent::MessageDeleted { .. } => Some("deleted"),
            _ => None,
        })
        .collect()
}

fn updates(events: &[ClientEvent]) -> Vec<ThreadSummary> {
    events
        .iter()
        .filter_map(|event| match event {
            ClientEvent::ThreadUpdated(row) => Some(row.clone()),
            _ => None,
        })
        .collect()
}

/// `(replies, unread, last_ts)` of a row.
fn numbers(row: &ThreadSummary) -> (u32, u32, MessageTs) {
    (row.replies, row.unread, row.last_ts)
}

fn row(h: &Harness, n: i64) -> ThreadSummary {
    h.cache().thread(&th(n)).unwrap().unwrap()
}

fn push(h: &Harness, message: Message) {
    h.fake.push(LiveEvent::MessageUpserted(message));
}

/// Queues the answer of the next `threads` call.
fn answer(h: &Harness, rows: Vec<ThreadSummary>, complete: bool) {
    h.fake
        .state()
        .threads_results
        .push_back(Ok(ThreadList { rows, complete }));
}

/// The rows of the next `Threads` event, as their thread numbers' ids.
fn list(h: &Harness) -> Vec<ThreadSummary> {
    match h.next("a thread list", |e| matches!(e, ClientEvent::Threads(_))) {
        ClientEvent::Threads(rows) => rows,
        _ => unreachable!(),
    }
}

fn ids(rows: &[ThreadSummary]) -> Vec<String> {
    rows.iter().map(|row| row.id.0.clone()).collect()
}

fn thread_ids(numbers: &[i64]) -> Vec<String> {
    numbers.iter().map(|&n| thread_id(n)).collect()
}

/// Puts rows and the replies (by thread number and timestamps) into the cache, before the engine
/// starts.
fn seed(dir: &Path, rows: &[ThreadSummary], replies: &[(i64, Vec<MessageTs>)]) {
    let mut cache = Cache::open(dir, &account()).unwrap();
    cache
        .replace_chats(&[chat(THREAD_PARENT, Some(5), None)])
        .unwrap();
    for row in rows {
        cache.upsert_thread(row).unwrap();
    }
    for (n, stamps) in replies {
        let messages: Vec<Message> = stamps.iter().map(|&ts| reply(*n, ts, "cached")).collect();
        cache
            .replace_range(&key(*n), None, None, &messages, Some(true))
            .unwrap();
    }
}

/// An online client whose cache holds `rows` and their `replies`.
fn started(rows: Vec<ThreadSummary>, replies: Vec<(i64, Vec<MessageTs>)>) -> Harness {
    let h = start(
        move |s, dir| {
            seed(dir, &rows, &replies);
            s.chats = vec![chat(THREAD_PARENT, Some(5), None)];
        },
        50,
    );
    h.online();
    settle(&h);
    h
}

/// A client that cannot connect, with `rows` cached.
fn started_offline(rows: Vec<ThreadSummary>) -> Harness {
    let h = start(
        move |s, dir| {
            seed(dir, &rows, &[]);
            s.bootstrap_errors =
                std::iter::repeat_n(BackendError::Network("down".into()), 1000).collect();
        },
        50,
    );
    h.next("offline", |e| {
        *e == ClientEvent::Connection(ConnectionState::Offline)
    });
    h
}

fn load(h: &Harness) {
    h.client.send(Command::LoadThreads);
}

// -- thread ids never become chats (D1, D4) -------------------------------------------------------

#[test]
fn a_chat_list_answer_with_a_thread_shaped_id_yields_no_chat_row() {
    let h = start(
        |s, _| {
            s.chats = vec![
                chat(THREAD_PARENT, Some(5), None),
                chat(&thread_id(1), Some(9), None),
            ]
        },
        50,
    );
    let rows = match h.next("the list", |e| matches!(e, ClientEvent::ChatsReplaced(_))) {
        ClientEvent::ChatsReplaced(rows) => rows,
        _ => unreachable!(),
    };
    assert_eq!(
        rows.iter().map(|r| r.id.0.as_str()).collect::<Vec<_>>(),
        [THREAD_PARENT]
    );
    h.online();
    let cached: Vec<_> = h
        .cache()
        .chats()
        .unwrap()
        .into_iter()
        .map(|r| r.id.0)
        .collect();
    assert_eq!(cached, [THREAD_PARENT]);
}

#[test]
fn a_reloaded_chat_list_and_a_chat_changed_push_with_a_thread_shaped_id_yield_no_chat_row() {
    let h = started(vec![], vec![]);
    h.fake.state().chats = vec![
        chat(THREAD_PARENT, Some(5), None),
        chat(&thread_id(1), Some(9), None),
    ];
    h.fake.push(LiveEvent::Reconnected);
    let rows = match h.next("the reloaded list", |e| {
        matches!(e, ClientEvent::ChatsReplaced(_))
    }) {
        ClientEvent::ChatsReplaced(rows) => rows,
        _ => unreachable!(),
    };
    assert_eq!(
        rows.iter().map(|r| r.id.0.as_str()).collect::<Vec<_>>(),
        [THREAD_PARENT]
    );
    h.fake
        .push(LiveEvent::ChatChanged(chat(&thread_id(2), Some(9), None)));
    let seen = settle(&h);
    assert!(!tags(&seen).contains(&"chat row"), "{seen:?}");
    let cached: Vec<_> = h
        .cache()
        .chats()
        .unwrap()
        .into_iter()
        .map(|r| r.id.0)
        .collect();
    assert_eq!(cached, [THREAD_PARENT]);
}

#[test]
fn a_live_reply_of_a_thread_is_a_thread_message_and_no_chat_event() {
    let h = started(vec![], vec![]);
    let rows_before = h.cache().chats().unwrap();

    push(&h, reply(1, 1_700_000_000_000_100, "reply"));

    let seen = settle(&h);
    assert_eq!(tags(&seen), ["message"], "{seen:?}");
    assert!(matches!(
        &seen[..],
        [ClientEvent::ThreadMessage { thread, message }]
            if *thread == th(1) && message.timestamp == 1_700_000_000_000_100
    ));
    assert_eq!(h.cache().chats().unwrap(), rows_before);
    // The reply is stored under the thread's own id.
    let stored = |chat: &ChatId| h.cache().message(chat, 1_700_000_000_000_100).unwrap();
    assert!(stored(&key(1)).is_some());
    assert!(stored(&id(THREAD_PARENT)).is_none());
}

// -- arrival accounting (D4) ----------------------------------------------------------------------

#[test]
fn a_new_reply_of_another_author_raises_replies_and_unread_and_moves_the_row() {
    let h = started(vec![thread(1, 100, 3, 2)], vec![]);

    push(&h, reply(1, 200, "one"));
    let seen = settle(&h);
    assert_eq!(tags(&seen), ["message", "updated"], "{seen:?}");
    assert_eq!(numbers(&updates(&seen)[0]), (4, 3, 200));
    assert_eq!(numbers(&row(&h, 1)), (4, 3, 200));

    // By its own sequence number when it has one.
    let mut numbered = reply(1, 300, "two");
    numbered.seq = Some(9);
    push(&h, numbered);
    let seen = settle(&h);
    assert_eq!(numbers(&updates(&seen)[0]), (9, 8, 300));
    assert_eq!(numbers(&row(&h, 1)), (9, 8, 300));
}

#[test]
fn the_accounts_own_new_reply_raises_replies_but_not_unread() {
    let h = started(vec![thread(1, 100, 3, 2)], vec![]);
    let mut own = reply(1, 200, "mine");
    own.outgoing = true;
    own.author = account();

    push(&h, own);

    let seen = settle(&h);
    assert_eq!(tags(&seen), ["message", "updated"], "{seen:?}");
    assert_eq!(numbers(&updates(&seen)[0]), (4, 2, 200));
    assert_eq!(numbers(&row(&h, 1)), (4, 2, 200));
}

/// A row with an explicit seen position: `replies` 3, seen up to 1, so 2 unread.
fn seen_to_one() -> ThreadSummary {
    let mut row = thread(1, 100, 3, 2);
    row.last_seen_seq = 1;
    row
}

#[test]
fn unread_is_recomputed_from_the_seen_position_after_the_accounts_own_reply() {
    let h = started(vec![seen_to_one()], vec![]);
    let mut own = reply(1, 200, "mine");
    own.outgoing = true;
    own.author = account();
    push(&h, own);
    assert_eq!(numbers(&updates(&settle(&h))[0]), (4, 2, 200));

    // Another author's reply: replies 5, and everything past the seen position (1) is unread;
    // adding one to the old unread would say 3.
    push(&h, reply(1, 300, "theirs"));

    assert_eq!(numbers(&updates(&settle(&h))[0]), (5, 4, 300));
    assert_eq!(numbers(&row(&h, 1)), (5, 4, 300));
}

#[test]
fn a_reply_whose_sequence_number_is_not_above_replies_leaves_replies_and_unread_alone() {
    let h = started(vec![seen_to_one()], vec![]);

    // Equal, then lower: replies is max(replies, seq), so it stays 3; the reply is new, so the
    // last reply time rises and the row is announced.
    let mut equal = reply(1, 200, "equal");
    equal.seq = Some(3);
    push(&h, equal);
    assert_eq!(numbers(&updates(&settle(&h))[0]), (3, 2, 200));
    let mut lower = reply(1, 300, "lower");
    lower.seq = Some(2);
    push(&h, lower);
    assert_eq!(numbers(&updates(&settle(&h))[0]), (3, 2, 300));

    // Above it: replies follows the sequence number, unread counts past the seen position.
    let mut above = reply(1, 400, "above");
    above.seq = Some(7);
    push(&h, above);
    assert_eq!(numbers(&updates(&settle(&h))[0]), (7, 6, 400));
}

#[test]
fn the_same_reply_twice_and_the_echo_of_a_cached_reply_change_no_count() {
    // Reply 150 is cached (a loaded page) though the row's last reply is older: the push of a
    // reply the cache already holds is no arrival, whatever the row says.
    let h = started(vec![thread(1, 100, 3, 2)], vec![(1, vec![150])]);
    push(&h, reply(1, 150, "cached"));
    let seen = settle(&h);
    assert_eq!(tags(&seen), ["message"], "{seen:?}");
    assert_eq!(numbers(&row(&h, 1)), (3, 2, 100));
    push(&h, reply(1, 200, "one"));
    assert_eq!(tags(&settle(&h)), ["message", "updated"]);

    push(&h, reply(1, 200, "one"));
    let seen = settle(&h);
    assert_eq!(tags(&seen), ["message"], "{seen:?}");
    assert_eq!(numbers(&row(&h, 1)), (4, 3, 200));

    let mut own = reply(1, 300, "mine");
    own.outgoing = true;
    own.author = account();
    push(&h, own.clone());
    assert_eq!(tags(&settle(&h)), ["message", "updated"]);
    h.fake.push(LiveEvent::Echo {
        payload: PayloadId("echo".into()),
        message: own,
    });
    let seen = settle(&h);
    assert_eq!(tags(&seen), ["message"], "{seen:?}");
    assert_eq!(numbers(&row(&h, 1)), (5, 3, 300));
}

#[test]
fn a_reply_that_arrives_while_the_reconnect_reload_is_pending_is_stored_but_not_counted() {
    let h = started(vec![thread(1, 100, 3, 2)], vec![]);
    let gate = Arc::new(Notify::new());
    h.fake.state().chat_list_gates.push_back(gate.clone());
    h.fake.push(LiveEvent::Reconnected);
    h.wait_for("the reload", |s| s.chat_list_waiting == 1);

    push(&h, reply(1, 200, "during the gap"));

    let seen = settle(&h);
    assert_eq!(tags(&seen), ["message"], "{seen:?}");
    gate.notify_one();
    h.next("the reloaded list", |e| {
        matches!(e, ClientEvent::ChatsReplaced(_))
    });
    assert_eq!(numbers(&row(&h, 1)), (3, 2, 100));
    assert!(h.cache().message(&key(1), 200).unwrap().is_some());
}

#[test]
fn an_edit_and_a_flag_only_change_of_a_reply_change_no_count() {
    let h = started(vec![thread(1, 100, 3, 2)], vec![]);
    push(&h, reply(1, 200, "one"));
    assert_eq!(tags(&settle(&h)), ["message", "updated"]);

    let mut edited = reply(1, 200, "one, edited");
    edited.edited = true;
    push(&h, edited);
    let mut flagged = reply(1, 200, "one, edited");
    flagged.edited = true;
    flagged.important = true;
    push(&h, flagged);
    // An edit of a reply the cache never held is no new reply either.
    let mut late_edit = reply(1, 250, "unseen");
    late_edit.edited = true;
    push(&h, late_edit);

    let seen = settle(&h);
    assert_eq!(tags(&seen), ["message", "message", "message"], "{seen:?}");
    assert_eq!(numbers(&row(&h, 1)), (4, 3, 200));
    let stored = h.cache().message(&key(1), 200).unwrap().unwrap();
    assert_eq!(stored.body, MessageBody::Text("one, edited".into()));
}

#[test]
fn loading_or_reopening_a_thread_changes_no_number_of_its_row() {
    let h = started(vec![thread(1, 100, 3, 2)], vec![(1, vec![150])]);
    h.fake.set_history(
        &thread_id(1),
        vec![
            reply(1, 150, "cached"),
            reply(1, 300, "new to the cache"),
            reply(1, 400, "newer"),
        ],
    );

    // The first open, a reopen (the page overlaps what is cached) and an older page.
    h.client.send(Command::OpenThread(th(1)));
    h.wait_for("the first page", |s| s.history_calls.len() == 1);
    h.client.send(Command::OpenThread(th(1)));
    h.wait_for("the second page", |s| s.history_calls.len() == 2);
    h.client.send(Command::LoadOlder {
        chat: key(1),
        before: 150,
    });
    h.wait_for("the older page", |s| s.history_calls.len() == 3);
    h.quiet();

    let seen = h.drain();
    assert!(updates(&seen).is_empty(), "{seen:?}");
    assert!(!tags(&seen).contains(&"list"), "{seen:?}");
    assert_eq!(numbers(&row(&h, 1)), (3, 2, 100));
    let stamps: Vec<_> = h
        .cache()
        .history(&key(1), None, 50)
        .unwrap()
        .messages
        .iter()
        .map(|m| m.timestamp)
        .collect();
    assert_eq!(stamps, [150, 300, 400]);
}

#[test]
fn an_uncached_reply_older_than_the_rows_last_reply_is_stored_and_changes_no_count() {
    let h = started(vec![thread(1, 500, 3, 2)], vec![]);

    push(&h, reply(1, 300, "late"));

    let seen = settle(&h);
    assert_eq!(tags(&seen), ["message"], "{seen:?}");
    assert_eq!(numbers(&row(&h, 1)), (3, 2, 500));
    assert!(h.cache().message(&key(1), 300).unwrap().is_some());
}

#[test]
fn a_replay_of_live_changes_recorded_during_a_history_request_does_not_count_again() {
    let h = started(vec![thread(1, 100, 3, 2)], vec![]);
    let gate = Arc::new(Notify::new());
    h.fake.state().history_gate = Some(gate.clone());
    h.fake.set_history(
        &thread_id(1),
        vec![reply(1, 50, "old"), reply(1, 90, "older")],
    );
    h.client.send(Command::OpenThread(th(1)));
    h.wait_for("the page request", |s| s.history_calls.len() == 1);

    push(&h, reply(1, 200, "live"));
    let mut seen = settle(&h);
    gate.notify_one();
    seen.extend(h.until("the page", |e| matches!(e, ClientEvent::History(_))));
    seen.extend(settle(&h));

    assert_eq!(updates(&seen).len(), 1, "{seen:?}");
    assert_eq!(numbers(&row(&h, 1)), (4, 3, 200));
    // The page and the live reply are both stored.
    let stamps: Vec<_> = h
        .cache()
        .history(&key(1), None, 50)
        .unwrap()
        .messages
        .iter()
        .map(|m| m.timestamp)
        .collect();
    assert_eq!(stamps, [50, 90, 200]);
}

#[test]
fn the_next_list_refresh_replaces_all_three_numbers_whatever_the_local_ones_were() {
    let h = started(vec![thread(1, 100, 3, 2)], vec![]);
    push(&h, reply(1, 200, "one"));
    assert_eq!(numbers(&updates(&settle(&h))[0]), (4, 3, 200));
    answer(&h, vec![thread(1, 150, 10, 0)], true);

    load(&h);

    assert_eq!(numbers(&list(&h)[0]), (4, 3, 200));
    assert_eq!(numbers(&list(&h)[0]), (10, 0, 150));
    assert_eq!(numbers(&row(&h, 1)), (10, 0, 150));
}

// -- an unknown thread (D4) -----------------------------------------------------------------------

#[test]
fn a_reply_of_an_unknown_thread_reads_the_list_once_and_a_thread_it_did_not_return_is_not_asked_again()
 {
    let h = started(vec![], vec![]);

    push(&h, reply(5, 200, "a"));
    h.wait_for("a list read", |s| s.threads_calls == 1);
    let seen = h.until("the answer", |e| matches!(e, ClientEvent::Threads(_)));
    // No row of its own: the list is what the server answered.
    assert!(updates(&seen).is_empty(), "{seen:?}");

    // The list did not hold it: more replies in it read nothing; another unknown thread does.
    push(&h, reply(5, 300, "b"));
    settle(&h);
    h.quiet();
    assert_eq!(h.fake.state().threads_calls, 1);
    push(&h, reply(6, 300, "c"));
    h.wait_for("a read for another thread", |s| s.threads_calls == 2);

    // A reconnect forgets what the list did not return.
    h.fake.push(LiveEvent::Reconnected);
    settle(&h);
    push(&h, reply(5, 400, "d"));
    h.wait_for("a read after the reconnect", |s| s.threads_calls == 3);
}

#[test]
fn a_thread_the_refresh_returned_gets_a_row_that_later_replies_move() {
    let h = started(vec![], vec![]);
    answer(&h, vec![thread(5, 200, 1, 1)], true);

    push(&h, reply(5, 200, "first"));
    assert_eq!(ids(&list(&h)), thread_ids(&[5]));
    push(&h, reply(5, 300, "second"));

    let seen = settle(&h);
    assert_eq!(numbers(&updates(&seen)[0]), (2, 2, 300));
    assert_eq!(h.fake.state().threads_calls, 1);
}

#[test]
fn one_list_read_is_out_at_a_time_and_a_thread_it_may_not_hold_gets_one_behind_it() {
    let h = started(vec![], vec![]);
    let gate = Arc::new(Notify::new());
    h.fake.state().threads_gates.push_back(gate.clone());

    push(&h, reply(5, 200, "a"));
    h.wait_for("the first read", |s| s.threads_waiting == 1);
    // The same thread again: the read that is out answers for it.
    push(&h, reply(5, 300, "b"));
    // Another thread: the read that is out may predate its reply.
    push(&h, reply(6, 300, "c"));
    settle(&h);
    h.quiet();
    assert_eq!(h.fake.state().threads_calls, 1);

    gate.notify_one();
    h.wait_for("the read behind it", |s| s.threads_calls == 2);
    h.quiet();
    assert_eq!(h.fake.state().threads_calls, 2);
}

// -- LoadThreads (Contracts, D3) ---------------------------------------------------------------------

#[test]
fn load_threads_emits_the_cached_rows_then_the_merged_full_list() {
    let h = started(vec![thread(1, 10, 1, 0), thread(2, 30, 1, 0)], vec![]);
    answer(&h, vec![thread(2, 40, 5, 0), thread(3, 20, 1, 1)], false);

    load(&h);

    assert_eq!(ids(&list(&h)), thread_ids(&[2, 1]));
    let merged = list(&h);
    assert_eq!(ids(&merged), thread_ids(&[2, 3, 1]));
    assert_eq!(numbers(&merged[0]), (5, 0, 40));
}

#[test]
fn a_failed_list_read_keeps_the_cache_and_emits_no_empty_list() {
    let h = started(vec![thread(1, 10, 1, 0)], vec![(1, vec![5])]);
    h.fake
        .state()
        .threads_results
        .push_back(Err(BackendError::Network("down".into())));

    load(&h);

    assert_eq!(ids(&list(&h)), thread_ids(&[1]));
    h.wait_for("the read", |s| s.threads_calls == 1);
    h.quiet();
    let seen = h.drain();
    assert!(tags(&seen).is_empty(), "{seen:?}");
    assert_eq!(ids(&h.cache().threads().unwrap()), thread_ids(&[1]));
    assert_eq!(
        h.cache().history(&key(1), None, 50).unwrap().messages.len(),
        1
    );
}

#[test]
fn a_failed_first_load_emits_threads_failed() {
    let h = started(vec![], vec![]);
    h.fake
        .state()
        .threads_results
        .push_back(Err(BackendError::Network("down".into())));

    load(&h);

    let mut seen = h.until("the failure", |e| *e == ClientEvent::ThreadsFailed);
    h.quiet();
    seen.extend(h.drain());
    assert!(!tags(&seen).contains(&"list"), "{seen:?}");
}

#[test]
fn offline_the_list_comes_from_the_cache_and_nothing_is_requested() {
    let h = started_offline(vec![thread(1, 10, 1, 0)]);
    load(&h);
    assert_eq!(ids(&list(&h)), thread_ids(&[1]));
    assert_eq!(h.fake.state().threads_calls, 0);

    let empty = started_offline(vec![]);
    load(&empty);
    empty.next("nothing to show", |e| *e == ClientEvent::ThreadsFailed);
    assert_eq!(empty.fake.state().threads_calls, 0);
}

// -- Reconnected (D4) --------------------------------------------------------------------------------

#[test]
fn a_reconnect_reads_the_list_again_and_reloads_the_newest_page_of_the_open_thread() {
    let h = started(vec![thread(1, 10, 1, 0)], vec![]);
    h.fake.set_history(&thread_id(1), vec![reply(1, 5, "one")]);
    load(&h);
    h.wait_for("the list read", |s| s.threads_calls == 1);
    h.client.send(Command::OpenThread(th(1)));
    h.wait_for("the page", |s| s.history_calls.len() == 1);

    h.fake.push(LiveEvent::Reconnected);

    h.wait_for("the list read after the reconnect", |s| {
        s.threads_calls == 2
    });
    h.wait_for("the page after the reconnect", |s| {
        s.history_calls.iter().filter(|c| c.0 == key(1)).count() == 2
    });
    // A full read of the newest page.
    assert_eq!(
        h.fake.state().history_calls.last(),
        Some(&(key(1), None, 50))
    );
}

// -- opening a thread (D1) ----------------------------------------------------------------------------

#[test]
fn opening_a_thread_pages_it_under_its_id_and_touches_neither_the_parent_chat_nor_a_read_marker() {
    let h = started(vec![thread(1, 600, 3, 2)], vec![]);
    h.cache()
        .replace_range(
            &id(THREAD_PARENT),
            None,
            None,
            &[msg(THREAD_PARENT, 9, "parent chat")],
            Some(false),
        )
        .unwrap();
    let chat_before = h.cache().history(&id(THREAD_PARENT), None, 50).unwrap();
    h.fake.set_history(
        &thread_id(1),
        (1..=60).map(|ts| reply(1, ts * 10, "reply")).collect(),
    );

    h.client.send(Command::OpenThread(th(1)));
    assert_eq!(h.history("the empty cache").messages, vec![]);
    let newest = h.history("the newest page");
    assert_eq!(newest.chat, key(1));
    assert_eq!(newest.messages.len(), 50);
    assert!(!newest.reached_start);
    h.client.send(Command::LoadOlder {
        chat: key(1),
        before: newest.messages[0].timestamp,
    });
    let older = h.history("the older page");
    assert_eq!(older.chat, key(1));
    assert!(older.reached_start);
    // A reply that arrives while it is open.
    push(&h, reply(1, 700, "live"));
    settle(&h);

    assert_eq!(
        h.fake.state().history_calls,
        [(key(1), None, 50), (key(1), Some(110), 50)]
    );
    assert_eq!(
        h.cache().history(&id(THREAD_PARENT), None, 50).unwrap(),
        chat_before
    );
    assert!(h.cache().history(&key(1), None, 100).unwrap().reached_start);
    assert!(
        h.fake.calls().is_empty(),
        "a write was sent: {:?}",
        h.fake.calls()
    );
}

// -- a deleted reply (D4) --------------------------------------------------------------------------------

#[test]
fn a_deleted_reply_applies_to_the_stored_message_and_the_rows_counts_wait_for_the_next_refresh() {
    let h = started(vec![thread(1, 200, 3, 1)], vec![(1, vec![150, 200])]);

    h.fake.push(LiveEvent::MessageDeleted {
        chat: key(1),
        timestamp: 200,
    });

    let seen = settle(&h);
    assert_eq!(tags(&seen), ["message"], "{seen:?}");
    assert!(matches!(
        &seen[..],
        [ClientEvent::ThreadMessage { thread, message }]
            if *thread == th(1) && message.body == MessageBody::Deleted
    ));
    assert_eq!(
        h.cache().message(&key(1), 200).unwrap().unwrap().body,
        MessageBody::Deleted
    );
    assert_eq!(numbers(&row(&h, 1)), (3, 1, 200));

    answer(&h, vec![thread(1, 150, 2, 1)], true);
    load(&h);
    list(&h);
    assert_eq!(numbers(&list(&h)[0]), (2, 1, 150));
}

#[test]
fn a_reaction_update_of_a_reply_is_a_thread_message() {
    let h = started(vec![thread(1, 200, 3, 1)], vec![(1, vec![150])]);

    h.fake.push(LiveEvent::ReactionsChanged {
        chat: key(1),
        timestamp: 150,
        update: ReactionsUpdate {
            counts: vec![ReactionCount {
                code: ReactionCode(100109),
                count: 2,
            }],
            version: Some(1),
            mine: None,
        },
    });

    let seen = settle(&h);
    assert_eq!(tags(&seen), ["message"], "{seen:?}");
    let ClientEvent::ThreadMessage { message, .. } = &seen[0] else {
        unreachable!()
    };
    assert_eq!(message.reactions.counts.len(), 1);
    assert_eq!(numbers(&row(&h, 1)), (3, 1, 200));
}

// -- the cache across restarts and answers (D2) ----------------------------------------------------------------

#[test]
fn a_threads_replies_survive_a_chat_list_refresh_and_show_offline_after_a_restart() {
    let h = start(
        |s, dir| {
            seed(dir, &[thread(1, 200, 2, 0)], &[(1, vec![150, 200])]);
            s.chats = vec![chat(THREAD_PARENT, Some(5), None)];
        },
        50,
    );
    // The connection ran `replace_chats` over the cache.
    h.online();
    settle(&h);
    let Harness {
        dir,
        client,
        events,
        fake: _,
    } = h;
    drop((client, events));
    std::thread::sleep(Duration::from_millis(50));

    let reopened = start_in(
        dir,
        |s, _| {
            s.bootstrap_errors =
                std::iter::repeat_n(BackendError::Network("down".into()), 1000).collect();
        },
        50,
    );
    reopened.next("offline", |e| {
        *e == ClientEvent::Connection(ConnectionState::Offline)
    });
    reopened.client.send(Command::OpenThread(th(1)));

    let chunk = reopened.history("the cached thread");
    assert_eq!(chunk.chat, key(1));
    assert_eq!(stamps(&chunk), [150, 200]);
    assert!(chunk.reached_start);
}

#[test]
fn a_complete_list_removes_the_threads_it_no_longer_holds_except_the_open_one() {
    let h = started(
        vec![
            thread(1, 30, 1, 0),
            thread(2, 20, 1, 0),
            thread(3, 10, 1, 0),
        ],
        vec![(1, vec![5]), (2, vec![5]), (3, vec![5])],
    );
    h.fake
        .set_history(&thread_id(2), vec![reply(2, 5, "cached")]);
    h.client.send(Command::OpenThread(th(2)));
    h.history("the cached page");
    h.history("the fetched page");
    answer(&h, vec![thread(1, 35, 9, 0)], true);

    load(&h);

    assert_eq!(ids(&list(&h)), thread_ids(&[1, 2, 3]));
    assert_eq!(ids(&list(&h)), thread_ids(&[1, 2]));
    assert_eq!(ids(&h.cache().threads().unwrap()), thread_ids(&[1, 2]));
    let kept = |n: i64| {
        !h.cache()
            .history(&key(n), None, 50)
            .unwrap()
            .messages
            .is_empty()
    };
    assert_eq!((kept(1), kept(2), kept(3)), (true, true, false));
}

#[test]
fn a_complete_list_removes_a_thread_that_is_not_open_with_its_replies_and_range() {
    let h = started(
        vec![thread(1, 30, 1, 0), thread(2, 20, 1, 0)],
        vec![(1, vec![5]), (2, vec![5])],
    );
    answer(&h, vec![thread(1, 35, 9, 0)], true);

    load(&h);

    list(&h);
    assert_eq!(ids(&list(&h)), thread_ids(&[1]));
    let page = h.cache().history(&key(2), None, 50).unwrap();
    assert!(page.messages.is_empty() && !page.reached_start);
}

#[test]
fn an_incomplete_list_keeps_every_cached_thread_in_the_emitted_list_and_in_the_cache() {
    let h = started(
        vec![
            thread(1, 30, 1, 0),
            thread(2, 20, 1, 0),
            thread(3, 10, 1, 0),
        ],
        vec![(1, vec![5]), (2, vec![5]), (3, vec![5])],
    );
    // An entry was skipped: the answer holds thread 2 and no other cached one.
    answer(&h, vec![thread(2, 25, 9, 1)], false);

    load(&h);

    list(&h);
    let merged = list(&h);
    assert_eq!(ids(&merged), thread_ids(&[1, 2, 3]));
    assert_eq!(numbers(&merged[1]), (9, 1, 25));
    assert_eq!(ids(&h.cache().threads().unwrap()), thread_ids(&[1, 2, 3]));
    for n in 1..=3 {
        assert_eq!(
            h.cache().history(&key(n), None, 50).unwrap().messages.len(),
            1
        );
    }
}

#[test]
fn a_list_of_300_rows_scripted_incomplete_adds_to_the_cached_threads_in_last_reply_order() {
    let h = started(
        vec![
            thread(1, 5000, 1, 0),
            thread(2, 1500, 1, 0),
            thread(3, 10, 1, 0),
        ],
        vec![(2, vec![5])],
    );
    let rows: Vec<ThreadSummary> = (0..300).map(|i| thread(1000 + i, 2000 - i, 1, 0)).collect();
    answer(&h, rows, false);

    load(&h);

    list(&h);
    let merged = list(&h);
    assert_eq!(merged.len(), 303);
    assert!(
        merged
            .windows(2)
            .all(|pair| pair[0].last_ts >= pair[1].last_ts)
    );
    assert_eq!(
        (
            merged[0].id.0.clone(),
            merged[1].last_ts,
            merged[301].id.0.clone()
        ),
        (thread_id(1), 2000, thread_id(2))
    );
    assert_eq!(merged[302].id.0, thread_id(3));
    assert_eq!(
        h.cache().history(&key(2), None, 50).unwrap().messages.len(),
        1
    );
}

#[test]
fn a_merge_keeps_the_cached_parent_when_the_row_has_none_and_replaces_it_when_it_has_one() {
    let mut cached = thread(1, 10, 1, 0);
    cached.parent = Some(msg(THREAD_PARENT, 1_700_000_000_000_001, "old parent"));
    let h = started(vec![cached], vec![]);
    let parent_text = |row: &ThreadSummary| match row.parent.as_ref().map(|p| &p.body) {
        Some(MessageBody::Text(text)) => text.clone(),
        other => format!("{other:?}"),
    };

    answer(&h, vec![thread(1, 20, 2, 0)], true);
    load(&h);
    list(&h);
    let merged = list(&h);
    assert_eq!(parent_text(&merged[0]), "old parent");
    assert_eq!(numbers(&merged[0]), (2, 0, 20));

    let mut fresh = thread(1, 30, 3, 0);
    fresh.parent = Some(msg(THREAD_PARENT, 1_700_000_000_000_001, "new parent"));
    answer(&h, vec![fresh], true);
    load(&h);
    list(&h);
    assert_eq!(parent_text(&list(&h)[0]), "new parent");
    assert_eq!(parent_text(&row(&h, 1)), "new parent");
}

/// Seeds `rows` with the cache's `threads` table made to refuse writes (`refuse`) or to be gone
/// (`!refuse`), then starts online.
fn started_with_a_broken_thread_table(rows: Vec<ThreadSummary>, refuse: bool) -> Harness {
    let h = start(
        move |s, dir| {
            seed(dir, &rows, &[]);
            s.chats = vec![chat(THREAD_PARENT, Some(5), None)];
            let sql = if refuse {
                "CREATE TRIGGER refuse BEFORE INSERT ON threads BEGIN SELECT RAISE(ABORT, 'disk full'); END;"
            } else {
                "DROP TABLE threads"
            };
            rusqlite::Connection::open(crate::paths::cache_path(dir, &account()))
                .unwrap()
                .execute_batch(sql)
                .unwrap();
        },
        50,
    );
    h.online();
    settle(&h);
    h
}

#[test]
fn when_the_merge_cannot_be_stored_the_emitted_list_is_the_cache_with_the_answer_laid_over_it() {
    let mut with_parent = thread(1, 30, 1, 0);
    with_parent.parent = Some(msg(THREAD_PARENT, 1_700_000_000_000_001, "parent"));
    let h = started_with_a_broken_thread_table(
        vec![with_parent, thread(2, 20, 1, 0), thread(3, 10, 1, 0)],
        true,
    );
    let has_parent = |rows: &[ThreadSummary], n: i64| {
        rows.iter()
            .find(|r| r.id == th(n))
            .is_some_and(|r| r.parent.is_some())
    };

    // An incomplete answer holds thread 2 alone: the list still holds all three, thread 2 as
    // the server said it, thread 1 with the parent the cache knew.
    answer(&h, vec![thread(2, 50, 9, 1)], false);
    load(&h);
    list(&h);
    let shown = list(&h);
    assert_eq!(ids(&shown), thread_ids(&[2, 1, 3]));
    assert_eq!(numbers(&shown[0]), (9, 1, 50));
    assert!(has_parent(&shown, 1));

    // A complete answer without thread 1 is the whole list; a row of it keeps its cached parent.
    answer(&h, vec![thread(1, 60, 4, 0)], true);
    load(&h);
    list(&h);
    let shown = list(&h);
    assert_eq!(ids(&shown), thread_ids(&[1]));
    assert!(has_parent(&shown, 1));

    // Nothing was written.
    assert_eq!(ids(&h.cache().threads().unwrap()), thread_ids(&[1, 2, 3]));
    assert_eq!(numbers(&row(&h, 2)), (1, 0, 20));
}

#[test]
fn when_the_merge_and_the_cache_read_both_fail_an_incomplete_answer_is_no_list_but_threads_failed()
{
    let h = started_with_a_broken_thread_table(vec![thread(1, 30, 1, 0)], false);
    answer(&h, vec![thread(2, 50, 9, 1)], false);

    load(&h);

    // The caller leaves its loading state, and is shown no shortened list.
    let mut seen = h.until("the failure", |e| *e == ClientEvent::ThreadsFailed);
    h.wait_for("the read", |s| s.threads_calls == 1);
    h.quiet();
    seen.extend(h.drain());
    assert!(!tags(&seen).contains(&"list"), "{seen:?}");

    // A complete answer is the whole list, whatever the cache does.
    answer(&h, vec![thread(2, 50, 9, 1)], true);
    load(&h);
    assert_eq!(ids(&list(&h)), thread_ids(&[2]));
}

// -- the reactors of a thread's parent -----------------------------------------------------------

/// The parent message of thread `n`: a message of the parent chat that only the thread's row holds.
fn parent_of(n: i64) -> Message {
    msg(THREAD_PARENT, 1_700_000_000_000_000 + n, "parent")
}

fn with_parent(n: i64) -> ThreadSummary {
    let mut row = thread(n, 30, 1, 0);
    row.parent = Some(parent_of(n));
    row
}

fn ask_reactors(h: &Harness, timestamp: MessageTs, request: u64) {
    h.client.send(Command::LoadReactors {
        chat: id(THREAD_PARENT),
        timestamp,
        before: None,
        request,
    });
}

#[test]
fn the_reactors_of_a_thread_parent_are_read_though_the_parent_is_in_no_history() {
    let h = started(vec![with_parent(1)], vec![]);
    let ts = parent_of(1).timestamp;
    assert!(h.cache().message(&id(THREAD_PARENT), ts).unwrap().is_none());

    ask_reactors(&h, ts, 4);
    match h.next("the page", |e| matches!(e, ClientEvent::Reactors(_))) {
        ClientEvent::Reactors(page) => assert_eq!(page.request, 4),
        _ => unreachable!(),
    }
    assert_eq!(
        h.fake.state().reactors_calls,
        [(id(THREAD_PARENT), ts, None, REACTORS_PAGE)],
        "one read of the parent's own chat"
    );
    assert!(
        h.cache().message(&id(THREAD_PARENT), ts).unwrap().is_none(),
        "the parent was not put into the chat's history"
    );

    // A message that is no thread's parent and not cached is still refused, with nothing sent.
    ask_reactors(&h, ts + 1, 5);
    let failed = h.next("the refusal", |e| {
        matches!(e, ClientEvent::ReactorsFailed { .. })
    });
    assert_eq!(
        failed,
        ClientEvent::ReactorsFailed {
            chat: id(THREAD_PARENT),
            timestamp: ts + 1,
            request: 5,
            reason: REACTORS_REFUSED_REASON.into(),
            offline: false,
        }
    );
    assert_eq!(h.fake.state().reactors_calls.len(), 1);
}

#[test]
fn a_deleted_thread_parent_has_no_reactors_list() {
    let mut row = with_parent(1);
    row.parent.as_mut().unwrap().body = MessageBody::Deleted;
    let ts = parent_of(1).timestamp;
    let h = started(vec![row], vec![]);

    ask_reactors(&h, ts, 6);
    let failed = h.next("the refusal", |e| {
        matches!(e, ClientEvent::ReactorsFailed { .. })
    });
    assert!(matches!(
        failed,
        ClientEvent::ReactorsFailed { ref reason, offline: false, .. } if reason == REACTORS_REFUSED_REASON
    ));
    assert!(h.fake.state().reactors_calls.is_empty());
}

#[test]
fn offline_the_parent_of_a_cached_thread_is_listable_and_answers_that_it_is_offline() {
    let h = started_offline(vec![with_parent(1)]);
    ask_reactors(&h, parent_of(1).timestamp, 7);
    let failed = h.next("the failure", |e| {
        matches!(e, ClientEvent::ReactorsFailed { .. })
    });
    assert!(matches!(
        failed,
        ClientEvent::ReactorsFailed { ref reason, offline: true, request: 7, .. } if reason == OFFLINE_REASON
    ));
}

#[test]
fn the_start_up_request_is_answered_from_the_cache_with_no_cached_chat_and_no_connection() {
    let h = start(
        |s, dir| {
            let cache = Cache::open(dir, &account()).unwrap();
            cache.upsert_thread(&thread(1, 30, 2, 2)).unwrap();
            s.bootstrap_errors =
                std::iter::repeat_n(BackendError::Network("down".into()), 1000).collect();
        },
        50,
    );
    let seen = h.until("offline", |e| {
        *e == ClientEvent::Connection(ConnectionState::Offline)
    });
    assert!(
        !seen
            .iter()
            .any(|e| matches!(e, ClientEvent::ChatsReplaced(_))),
        "no chat list comes at start: {seen:?}"
    );

    h.client.send(Command::LoadThreads);
    assert_eq!(ids(&list(&h)), thread_ids(&[1]));
}

// -- an account switch -----------------------------------------------------------------------------

fn cached_for_other_account(bare: &Bare) -> UserId {
    let other = UserId("other".into());
    let cache = Cache::open(bare.dir.path(), &other).unwrap();
    cache.upsert_thread(&thread(1, 30, 2, 2)).unwrap();
    other
}

#[test]
fn a_switch_publishes_the_new_accounts_cached_threads_and_a_failing_refresh_adds_nothing() {
    let mut bare = Bare::new();
    let other = cached_for_other_account(&bare);
    bare.engine.threads_requested = true;
    bare.drain();

    bare.engine.switch_account(other);
    let seen = bare.drain();
    let switched = seen
        .iter()
        .position(|e| *e == ClientEvent::AccountSwitched)
        .expect("the switch is announced");
    let rows = seen[switched..]
        .iter()
        .find_map(|e| match e {
            ClientEvent::Threads(rows) => Some(rows.clone()),
            _ => None,
        })
        .expect("the cached list follows the switch");
    assert_eq!(ids(&rows), thread_ids(&[1]));

    // The read that follows on connecting fails: the rows stay shown, nothing else is said.
    bare.engine.threads_read = Some(ThreadsRead {
        mark: 0,
        seq: 1,
        covers: HashSet::new(),
    });
    bare.engine
        .handle_threads(1, Err(BackendError::Network("down".into())));
    assert_eq!(tags(&bare.drain()), Vec::<&str>::new());
}

#[test]
fn a_switch_publishes_no_thread_list_when_none_was_asked_for() {
    let mut bare = Bare::new();
    let other = cached_for_other_account(&bare);
    bare.drain();

    bare.engine.switch_account(other);
    assert_eq!(tags(&bare.drain()), Vec::<&str>::new());
}

// -- a thread id outside the thread paths ---------------------------------------------------------

#[test]
fn a_thread_shaped_chat_row_of_the_cache_is_not_shown_at_start_up() {
    let h = start(
        |s, dir| {
            Cache::open(dir, &account())
                .unwrap()
                .replace_chats(&[
                    chat(THREAD_PARENT, Some(5), None),
                    chat(&thread_id(1), Some(9), None),
                ])
                .unwrap();
            s.bootstrap_errors =
                std::iter::repeat_n(BackendError::Network("down".into()), 1000).collect();
        },
        50,
    );
    let rows = match h.next("the cached list", |e| {
        matches!(e, ClientEvent::ChatsReplaced(_))
    }) {
        ClientEvent::ChatsReplaced(rows) => rows,
        _ => unreachable!(),
    };
    assert_eq!(
        rows.iter().map(|r| r.id.0.as_str()).collect::<Vec<_>>(),
        [THREAD_PARENT]
    );
}

#[test]
fn search_results_offer_no_thread_as_a_chat_nor_as_the_chat_of_a_message() {
    let found = |chat: ChatId| ChatHit {
        id: chat,
        kind: ChatKind::Group,
        title: "Team".into(),
        avatar: None,
    };
    let said = |chat: ChatId| MessageHit {
        chat,
        chat_title: "Team".into(),
        timestamp: 5,
        author_name: None,
        text: "Team".into(),
    };
    let h = start(
        |s, _| {
            s.search_result = Some(Ok(SearchHits {
                chats: vec![found(key(1)), found(id(THREAD_PARENT))],
                messages: vec![said(id(THREAD_PARENT)), said(key(2))],
                ..SearchHits::default()
            }))
        },
        50,
    );
    h.online();
    h.search(1, "te");
    let event = h.next("results", |e| {
        matches!(e, ClientEvent::SearchResults { .. })
    });
    assert_eq!(
        event,
        ClientEvent::SearchResults {
            id: SearchId(1),
            hits: SearchHits {
                chats: vec![found(id(THREAD_PARENT))],
                messages: vec![said(id(THREAD_PARENT))],
                ..SearchHits::default()
            }
        }
    );
}

#[test]
fn a_closed_thread_is_not_watched_not_reloaded_and_not_kept_by_a_complete_list() {
    let h = started(vec![thread(1, 10, 1, 0)], vec![]);
    h.client.send(Command::OpenThread(th(1)));
    h.wait_for("the page", |s| s.history_calls.len() == 1);
    h.client.send(Command::CloseThread);
    h.wait_for("nothing watched", |s| {
        s.watch_calls.ends_with(&[Some(key(1)), None])
    });

    h.fake.push(LiveEvent::Reconnected);
    answer(&h, vec![], true);
    load(&h);
    h.wait_for("the list read", |s| s.threads_calls >= 1);
    h.quiet();
    assert_eq!(h.cache().thread(&th(1)).unwrap(), None);
    let state = h.fake.state();
    assert_eq!(state.watch_calls.last(), Some(&None));
    assert!(
        !state.history_calls[1..].iter().any(|c| c.0 == key(1)),
        "{:?}",
        state.history_calls
    );
}

#[test]
fn closing_a_thread_leaves_an_open_chat_open() {
    let h = started(vec![], vec![]);
    h.client.send(Command::OpenChat(id(THREAD_PARENT)));
    h.wait_for("the page", |s| s.history_calls.len() == 1);
    h.client.send(Command::CloseThread);
    h.quiet();
    assert_eq!(
        h.fake.state().watch_calls.last(),
        Some(&Some(id(THREAD_PARENT)))
    );
}

#[test]
fn a_failed_history_read_logs_neither_a_threads_id_nor_its_error_text() {
    let error = BackendError::Network(format!("GET history of {}", thread_id(1)));
    assert_eq!(
        history_failure(&key(1), &error),
        ("a thread", error_kind(&error).to_string())
    );
    assert_eq!(
        history_failure(&id(THREAD_PARENT), &error),
        (THREAD_PARENT, error.to_string())
    );
}

// -- the count on the parent message (D7) ----------------------------------------------------------

/// The timestamp of the parent message of thread 1.
const PARENT_TS: MessageTs = 1_700_000_000_000_001;

fn brief(replies: u32, last_ts: MessageTs) -> Option<ThreadBrief> {
    Some(ThreadBrief { replies, last_ts })
}

/// The parent message of thread 1 in its chat.
fn parent(thread: Option<ThreadBrief>) -> Message {
    Message {
        thread,
        ..msg(THREAD_PARENT, PARENT_TS, "parent")
    }
}

fn cached_parent(h: &Harness) -> Message {
    h.cache()
        .message(&id(THREAD_PARENT), PARENT_TS)
        .unwrap()
        .unwrap()
}

/// An online client whose cache holds the parent message of thread 1 with `thread`.
fn started_with_parent(thread: Option<ThreadBrief>) -> Harness {
    let h = started(vec![], vec![]);
    push(&h, parent(thread));
    settle(&h);
    assert_eq!(cached_parent(&h).thread, thread);
    h
}

/// The thread states of the parent the engine announced for live replies.
fn briefs(events: &[ClientEvent]) -> Vec<Option<ThreadBrief>> {
    events
        .iter()
        .filter_map(|event| match event {
            ClientEvent::ThreadBriefChanged {
                chat,
                timestamp: PARENT_TS,
                thread,
            } if *chat == id(THREAD_PARENT) => Some(Some(*thread)),
            _ => None,
        })
        .collect()
}

/// The parent copies the engine announced.
fn parents(events: &[ClientEvent]) -> Vec<Message> {
    events
        .iter()
        .filter_map(|event| match event {
            ClientEvent::MessageUpserted(m) if m.timestamp == PARENT_TS => Some(m.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_live_reply_raises_the_cached_parent_and_leaves_the_chat_row_alone() {
    let h = started_with_parent(brief(3, 100));
    let rows_before = h.cache().chats().unwrap();

    push(&h, reply(1, 200, "one"));

    // No row of the list holds the thread: the parent moves all the same. The list is read for it,
    // whenever the answer comes.
    let seen = settle(&h);
    let mut shown = tags(&seen);
    shown.retain(|tag| *tag != "list");
    assert_eq!(shown, ["message", "brief"], "{seen:?}");
    assert_eq!(briefs(&seen), [brief(4, 200)]);
    assert_eq!(cached_parent(&h), parent(brief(4, 200)));
    assert_eq!(h.cache().chats().unwrap(), rows_before);

    // By its own sequence number when it has one, never down.
    for (ts, seq, expected) in [(300, 9, brief(9, 300)), (400, 2, brief(9, 400))] {
        let mut numbered = reply(1, ts, "numbered");
        numbered.seq = Some(seq);
        push(&h, numbered);
        assert_eq!(briefs(&settle(&h)), [expected]);
        assert_eq!(cached_parent(&h).thread, expected);
    }
}

#[test]
fn the_first_live_reply_gives_the_parent_its_thread() {
    let h = started_with_parent(None);
    push(&h, reply(1, 200, "one"));
    assert_eq!(briefs(&settle(&h)), [brief(1, 200)]);
    assert_eq!(cached_parent(&h).thread, brief(1, 200));
}

#[test]
fn a_repeat_an_edit_a_deletion_and_a_late_reply_do_not_raise_the_parent() {
    let h = started_with_parent(brief(3, 150));
    push(&h, reply(1, 200, "one"));
    assert_eq!(briefs(&settle(&h)).len(), 1);

    push(&h, reply(1, 200, "one"));
    let mut edited = reply(1, 250, "unseen");
    edited.edited = true;
    push(&h, edited);
    let mut deleted = reply(1, 260, "");
    deleted.body = MessageBody::Deleted;
    push(&h, deleted);
    push(&h, reply(1, 120, "late"));

    let seen = settle(&h);
    assert!(briefs(&seen).is_empty(), "{seen:?}");
    assert_eq!(cached_parent(&h).thread, brief(4, 200));
}

#[test]
fn the_parent_counts_from_the_threads_row_when_the_row_knows_more() {
    let h = started(vec![thread(1, 300, 5, 0)], vec![]);
    push(&h, parent(brief(3, 100)));
    settle(&h);

    // Older than the row's last reply: counted by the list already.
    push(&h, reply(1, 200, "late"));
    assert!(briefs(&settle(&h)).is_empty());
    assert_eq!(cached_parent(&h).thread, brief(3, 100));

    push(&h, reply(1, 400, "new"));
    assert_eq!(briefs(&settle(&h)), [brief(6, 400)]);
    assert_eq!(h.cache().thread(&th(1)).unwrap().unwrap().replies, 6);
}

#[test]
fn during_the_reconnect_reload_only_a_numbered_reply_raises_the_parent() {
    let h = started_with_parent(brief(3, 100));
    // The reconnect reads the chat's history again.
    h.fake
        .set_history(THREAD_PARENT, vec![parent(brief(3, 100))]);
    let gate = Arc::new(Notify::new());
    h.fake.state().chat_list_gates.push_back(gate.clone());
    h.fake.push(LiveEvent::Reconnected);
    h.wait_for("the reload", |s| s.chat_list_waiting == 1);

    push(&h, reply(1, 200, "unnumbered"));
    settle(&h);
    assert_eq!(cached_parent(&h).thread, brief(3, 100));
    let mut numbered = reply(1, 300, "numbered");
    numbered.seq = Some(5);
    push(&h, numbered);
    settle(&h);
    assert_eq!(cached_parent(&h).thread, brief(5, 300));
    gate.notify_one();
}

#[test]
fn an_edit_push_without_a_thread_state_keeps_the_count() {
    let h = started_with_parent(brief(3, 100));
    let mut edited = parent(None);
    edited.body = MessageBody::Text("parent, edited".into());
    edited.edited = true;

    push(&h, edited);

    let shown = parents(&settle(&h));
    assert_eq!(shown.len(), 1);
    for copy in [&shown[0], &cached_parent(&h)] {
        assert_eq!(copy.body, MessageBody::Text("parent, edited".into()));
        assert_eq!(copy.thread, brief(3, 100));
    }
}

#[test]
fn a_history_page_raises_the_count_and_never_lowers_it() {
    let h = started_with_parent(brief(3, 100));
    for (i, (server, expected)) in [
        (None, brief(3, 100)),
        (brief(2, 90), brief(3, 100)),
        (brief(5, 400), brief(5, 400)),
    ]
    .into_iter()
    .enumerate()
    {
        h.fake.set_history(THREAD_PARENT, vec![parent(server)]);
        h.client.send(Command::OpenChat(id(THREAD_PARENT)));
        h.wait_for("the page", |s| {
            s.history_calls
                .iter()
                .filter(|c| c.0 == id(THREAD_PARENT))
                .count()
                > i
        });
        h.quiet();
        assert_eq!(cached_parent(&h).thread, expected, "{server:?}");
    }
}

#[test]
fn an_edit_during_a_history_request_keeps_the_count_the_page_brought() {
    let h = started(vec![], vec![]);
    let gate = Arc::new(Notify::new());
    h.fake.state().history_gate = Some(gate.clone());
    h.fake
        .set_history(THREAD_PARENT, vec![parent(brief(3, 100))]);
    h.client.send(Command::OpenChat(id(THREAD_PARENT)));
    h.wait_for("the page", |s| !s.history_calls.is_empty());
    // The cache holds nothing, so only the replay can bring the edit and the count together.
    let mut edited = parent(None);
    edited.edited = true;
    push(&h, edited.clone());
    settle(&h);
    gate.notify_one();

    let chunk = h.history("the raced page");

    assert!(chunk.messages[0].edited);
    assert_eq!(chunk.messages[0].thread, brief(3, 100));
    assert_eq!(cached_parent(&h).thread, brief(3, 100));
}
