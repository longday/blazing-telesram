//! Following a thread (design D7 of `add-threads-write`).

use super::*;

fn follow(h: &Harness, n: i64, follow: bool) {
    let thread = th(n);
    h.client.send(Command::FollowThread { thread, follow });
}

fn answered(h: &Harness) -> (ThreadId, bool, bool) {
    match h.next("the answer", |e| {
        matches!(e, ClientEvent::ThreadFollowed { .. })
    }) {
        ClientEvent::ThreadFollowed {
            thread,
            follow,
            accepted,
        } => (thread, follow, accepted),
        _ => unreachable!(),
    }
}

/// The threads the next list read says are followed.
fn followed(h: &Harness) -> Vec<String> {
    match h.next("the followed threads", |e| {
        matches!(e, ClientEvent::ThreadsFollowed(_))
    }) {
        ClientEvent::ThreadsFollowed(threads) => {
            let mut ids: Vec<String> = threads.into_iter().map(|id| id.0).collect();
            ids.sort();
            ids
        }
        _ => unreachable!(),
    }
}

fn gate_list(h: &Harness) -> Arc<Notify> {
    let gate = Arc::new(Notify::new());
    h.fake.state().threads_gates.push_back(gate.clone());
    gate
}

/// The account has more threads than an answer that counts as complete, so no answer removes a row.
#[test]
fn an_unfollowed_thread_leaves_the_list_though_no_answer_is_complete() {
    let h = started(vec![thread(1, 10, 1, 0), thread(2, 30, 1, 0)], vec![]);
    answer(&h, vec![thread(2, 30, 1, 0)], false);
    follow(&h, 1, false);
    assert_eq!(ids(&list(&h)), thread_ids(&[2]));
    assert_eq!(answered(&h), (th(1), false, true));
    assert_eq!(followed(&h), thread_ids(&[2]));
    assert_eq!(ids(&list(&h)), thread_ids(&[2]));
    assert_eq!(h.fake.state().follow_calls, [(th(1), false)]);
}

#[test]
fn an_unfollowed_thread_keeps_its_replies() {
    let h = started(vec![thread(1, 10, 1, 0)], vec![(1, vec![5])]);
    follow(&h, 1, false);
    assert_eq!(answered(&h), (th(1), false, true));
    let page = h.cache().history(&key(1), None, 50).unwrap();
    assert_eq!(page.messages.len(), 1);
    assert!(h.cache().thread(&th(1)).unwrap().is_none());
}

/// The answer of the account before a switch comes while the next one waits for its own.
#[test]
fn an_answer_to_an_older_request_is_dropped() {
    let mut bare = Bare::new();
    bare.engine.follow_inflight.insert(th(1), 2);
    bare.drain();
    bare.engine.handle(Input::ThreadFollowed {
        token: 1,
        thread: th(1),
        follow: false,
        result: Err(BackendError::SessionExpired),
    });
    assert_eq!(bare.drain(), []);
    assert_eq!(bare.engine.follow_inflight.get(&th(1)), Some(&2));
}

#[test]
fn a_followed_thread_comes_with_the_list_read_after_it() {
    let h = started(vec![], vec![]);
    answer(&h, vec![thread(3, 20, 1, 0)], false);
    follow(&h, 3, true);
    assert_eq!(answered(&h), (th(3), true, true));
    assert_eq!(followed(&h), thread_ids(&[3]));
    assert_eq!(ids(&list(&h)), thread_ids(&[3]));
}

/// A list asked for before the change still holds, or still lacks, the thread.
#[test]
fn a_list_older_than_the_change_does_not_undo_it() {
    for joined in [false, true] {
        let old = if joined {
            vec![]
        } else {
            vec![thread(1, 10, 1, 0)]
        };
        let new = if joined {
            vec![thread(1, 10, 1, 0)]
        } else {
            vec![]
        };
        let now = ids(&new);
        let h = started(old.clone(), vec![]);
        let gate = gate_list(&h);
        answer(&h, old, false);
        answer(&h, new, false);
        load(&h);
        h.wait_for("the old read", |s| s.threads_waiting == 1);

        follow(&h, 1, joined);
        assert_eq!(answered(&h), (th(1), joined, true));
        gate.notify_one();

        assert_eq!(followed(&h), now, "the old answer, joined: {joined}");
        // The row of a joined thread comes with the new answer.
        assert!(list(&h).is_empty());
        assert_eq!(followed(&h), now, "the new answer, joined: {joined}");
        assert_eq!(ids(&list(&h)), now);
        assert_eq!(ids(&h.cache().threads().unwrap()), now);
    }
}

/// The server answers with the old list for a moment after it took a change.
#[test]
fn a_list_read_before_the_change_settled_does_not_undo_it() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let _entered = runtime.enter();
    let mut bare = Bare::new();
    let change = FollowChange {
        follow: false,
        token: 2,
        settled: None,
    };
    bare.engine.follow_changes.insert(th(1), change);
    let mut believed = |settled: Option<u64>, seq: u64| {
        if let Some(token) = settled {
            bare.engine.handle(Input::FollowSettled(token));
        }
        bare.engine.threads_seq = seq;
        bare.engine.threads_read = Some(ThreadsRead {
            mark: 0,
            seq,
            covers: HashSet::new(),
        });
        bare.drain();
        let list = ThreadList {
            rows: vec![thread(1, 10, 1, 0)],
            complete: false,
        };
        bare.engine.handle_threads(seq, Ok(list));
        let followed = bare.drain().into_iter().find_map(|e| match e {
            ClientEvent::ThreadsFollowed(threads) => Some(threads),
            _ => None,
        });
        followed.expect("the answer is told").contains(&th(1))
    };
    assert!(!believed(None, 1), "read right after the change");
    assert!(!believed(Some(1), 2), "another change settled");
    assert!(believed(Some(2), 3), "read after it settled");
}

/// What a later answer says holds: the thread may have been followed again elsewhere.
#[test]
fn a_list_newer_than_the_change_is_believed() {
    let h = started(vec![thread(1, 10, 1, 0)], vec![]);
    answer(&h, vec![thread(1, 10, 1, 0)], false);
    follow(&h, 1, false);
    assert_eq!(answered(&h), (th(1), false, true));
    assert_eq!(followed(&h), thread_ids(&[1]));
    assert_eq!(ids(&list(&h)), thread_ids(&[1]));
}

#[test]
fn a_failed_change_changes_nothing_and_the_list_is_read_again() {
    for error in [
        BackendError::Network("timeout".into()),
        BackendError::Rejected {
            reason: "no".into(),
            permanent: true,
        },
    ] {
        let h = started(vec![thread(1, 10, 1, 0)], vec![]);
        answer(&h, vec![thread(1, 10, 1, 0)], false);
        h.fake.state().follow_results.push_back(Err(error));
        follow(&h, 1, false);
        assert_eq!(answered(&h), (th(1), false, false));
        assert_eq!(followed(&h), thread_ids(&[1]));
        assert_eq!(h.fake.state().follow_calls.len(), 1, "never repeated");
        assert_eq!(ids(&h.cache().threads().unwrap()), thread_ids(&[1]));
    }
}

#[test]
fn offline_a_change_is_refused_and_not_sent_later() {
    let h = started_offline(vec![thread(1, 10, 1, 0)]);
    follow(&h, 1, false);
    assert_eq!(answered(&h), (th(1), false, false));
    assert!(h.fake.state().follow_calls.is_empty());
    assert_eq!(ids(&h.cache().threads().unwrap()), thread_ids(&[1]));
}

#[test]
fn a_second_request_while_one_runs_is_dropped() {
    let h = started(vec![thread(1, 10, 1, 0)], vec![]);
    let gate = Arc::new(Notify::new());
    h.fake.state().follow_gate = Some(gate.clone());
    follow(&h, 1, false);
    h.wait_for("the request", |s| s.follow_calls.len() == 1);
    follow(&h, 1, false);
    follow(&h, 1, true);
    settle(&h);
    assert_eq!(h.fake.state().follow_calls.len(), 1);
    gate.notify_one();
    assert_eq!(answered(&h), (th(1), false, true));
}

/// The first answer of the user in a thread the list lacked may subscribe the account.
#[test]
fn an_own_reply_reads_the_list_again_for_a_thread_it_lacked() {
    let h = started(vec![], vec![]);
    push(&h, reply(1, 5, "one"));
    h.wait_for("the first read", |s| s.threads_calls == 1);
    h.next("the empty list", |e| matches!(e, ClientEvent::Threads(_)));
    push(&h, reply(1, 6, "two"));
    settle(&h);
    assert_eq!(h.fake.state().threads_calls, 1, "not asked for again");
    let own = |ts| {
        let mut own = reply(1, ts, "mine");
        own.outgoing = true;
        own
    };
    push(&h, own(7));
    h.wait_for("the second read", |s| s.threads_calls == 2);
    h.next("the empty list", |e| matches!(e, ClientEvent::Threads(_)));
    push(&h, own(8));
    settle(&h);
    assert_eq!(h.fake.state().threads_calls, 2, "once a connection");
}

/// The answer to a read made before the own reply does not know of the subscription.
#[test]
fn an_own_reply_during_a_list_read_has_it_read_again() {
    let h = started(vec![], vec![]);
    let gate = gate_list(&h);
    push(&h, reply(1, 5, "one"));
    h.wait_for("the first read", |s| s.threads_waiting == 1);
    let mut own = reply(1, 6, "mine");
    own.outgoing = true;
    push(&h, own);
    settle(&h);
    gate.notify_one();
    h.wait_for("the second read", |s| s.threads_calls == 2);
}
