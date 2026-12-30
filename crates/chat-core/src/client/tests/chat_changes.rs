//! Changes of a chat from its info panel (`restructure-chat-info-panel` D6, D7).

use super::*;
use tokio::sync::Notify;

const MUTE: ChatChange = ChatChange::Muted(true);

/// Online with the chat "a", and `gates` waiting for the list reads that follow.
fn changing(gates: usize) -> (Harness, Vec<Arc<Notify>>) {
    let h = start(|s, _| s.chats = vec![chat("a", Some(10), None)], 50);
    h.online();
    let gates: Vec<_> = (0..gates).map(|_| Arc::new(Notify::new())).collect();
    h.fake.state().chat_list_gates = gates.iter().cloned().collect();
    (h, gates)
}

fn change(h: &Harness) {
    let (chat, change) = (id("a"), MUTE);
    h.client.send(Command::ChangeChat { chat, change });
}

/// The outcome, and the mute of the chat in each update announced before it.
fn answered(h: &Harness) -> (ChangeOutcome, Vec<bool>) {
    let seen = h.until("the answer", |e| {
        matches!(e, ClientEvent::ChatChanged { .. })
    });
    let mut shown = Vec::new();
    for event in seen {
        match event {
            ClientEvent::ChatUpdated(row) => shown.push(row.muted),
            ClientEvent::ChatsReplaced(_) => panic!("the other rows are not touched"),
            ClientEvent::ChatChanged { outcome, .. } => return (outcome, shown),
            _ => {}
        }
    }
    unreachable!()
}

#[test]
fn a_list_that_lags_behind_an_accepted_change_is_read_once_more() {
    let (h, gates) = changing(1);
    change(&h);
    h.wait_for("the first list", |s| s.chat_list_waiting == 1);
    h.fake.state().chats[0].muted = true;
    gates[0].notify_one();
    assert_eq!(answered(&h), (ChangeOutcome::Accepted, vec![true]));
    assert_eq!(h.fake.state().change_calls, [(id("a"), MUTE)]);
}

/// The other rows may have moved on with the pushes since the list was read.
#[test]
fn the_list_behind_a_change_touches_only_that_chat() {
    let h = start(
        |s, _| s.chats = vec![chat("a", Some(10), None), chat("b", Some(9), None)],
        50,
    );
    h.online();
    let mut server = h.fake.state();
    server.chats[0].muted = true;
    server.chats[1].unread = 5;
    drop(server);
    change(&h);
    assert_eq!(answered(&h), (ChangeOutcome::Accepted, vec![true]));
    assert_eq!(h.cache().chat(&id("b")).unwrap().unwrap().unread, 0);
    assert!(h.cache().chat(&id("a")).unwrap().unwrap().muted);
}

#[test]
fn a_chat_the_list_no_longer_has_goes_with_the_list() {
    let h = start(
        |s, _| s.chats = vec![chat("a", Some(10), None), chat("b", Some(9), None)],
        50,
    );
    h.online();
    let mut server = h.fake.state();
    server.chats.remove(0);
    server.chats[0].unread = 5;
    drop(server);
    change(&h);
    let left = h.next("the list", |e| matches!(e, ClientEvent::ChatsReplaced(_)));
    assert_eq!(
        left,
        ClientEvent::ChatsReplaced(vec![chat("b", Some(9), None)])
    );
    assert_eq!(answered(&h).0, ChangeOutcome::Accepted);
}

/// The list of a reconnect may be read before the change and arrive after it.
#[test]
fn a_reload_older_than_the_change_does_not_undo_it() {
    let (h, _) = changing(0);
    let reload = Arc::new(Notify::new());
    h.fake.push(LiveEvent::Disconnected);
    h.fake.state().chat_list_gates = [reload.clone()].into();
    h.fake.push(LiveEvent::Reconnected);
    h.wait_for("the reload", |s| s.chat_list_waiting == 1);
    h.fake.state().chats[0].muted = true;
    change(&h);
    h.next("the answer", |e| {
        matches!(e, ClientEvent::ChatChanged { .. })
    });
    h.next("the newer reload", |e| {
        matches!(e, ClientEvent::ChatsReplaced(_))
    });
    reload.notify_one();
    h.quiet();
    assert!(h.cache().chat(&id("a")).unwrap().unwrap().muted);
}

#[test]
fn a_refused_or_lost_change_reads_the_list_once_and_is_not_repeated() {
    for (error, outcome) in [
        (
            WriteError::Failed(BackendError::Rejected {
                reason: "no".into(),
                permanent: true,
            }),
            ChangeOutcome::Refused("no".into()),
        ),
        (
            WriteError::Unknown("timeout".into()),
            ChangeOutcome::Unknown,
        ),
    ] {
        let (h, gates) = changing(2);
        h.fake.state().change_results.push_back(Err(error));
        change(&h);
        h.wait_for("the list", |s| s.chat_list_waiting == 1);
        gates[0].notify_one();
        assert_eq!(answered(&h), (outcome, vec![false]));
        h.quiet();
        assert_eq!(h.fake.state().change_calls.len(), 1);
        assert_eq!(h.fake.state().chat_list_gates.len(), 1, "one list read");
    }
}

#[test]
fn changed_texts_come_from_the_list_and_a_left_chat_that_is_still_listed_stays() {
    let (h, _) = changing(0);
    h.fake.state().chats[0].title = "New".into();
    h.fake.state().chats[0].description = Some("About".into());
    let (title, description) = (Some("New".into()), Some("About".into()));
    for change in [ChatChange::Info { title, description }, ChatChange::Leave] {
        h.client.send(Command::ChangeChat {
            chat: id("a"),
            change,
        });
        assert_eq!(answered(&h), (ChangeOutcome::Accepted, vec![false]));
        let row = h.cache().chat(&id("a")).unwrap().unwrap();
        assert_eq!(row.title, "New");
        assert_eq!(row.description.as_deref(), Some("About"));
    }
}

#[test]
fn a_row_cached_before_the_rights_existed_allows_nothing() {
    let mut old = serde_json::to_value(chat("a", Some(10), None)).unwrap();
    for field in ["rights", "description"] {
        old.as_object_mut().unwrap().remove(field).unwrap();
    }
    let row: ChatSummary = serde_json::from_value(old).unwrap();
    assert_eq!((row.rights, row.description), Default::default());
}

#[test]
fn a_second_change_while_one_runs_is_dropped() {
    let (h, gates) = changing(1);
    change(&h);
    h.wait_for("the list", |s| s.chat_list_waiting == 1);
    change(&h);
    h.quiet();
    assert_eq!(h.fake.state().change_calls.len(), 1);
    gates[0].notify_one();
    assert_eq!(answered(&h).0, ChangeOutcome::Accepted);
}

#[test]
fn offline_a_change_is_refused_and_not_sent_later() {
    let (h, _) = changing(0);
    h.fake.push(LiveEvent::Disconnected);
    h.next(
        "offline",
        |e| matches!(e, ClientEvent::Connection(c) if *c != ConnectionState::Online),
    );
    change(&h);
    assert_eq!(
        answered(&h).0,
        ChangeOutcome::Refused(OFFLINE_REASON.into())
    );
    h.fake.push(LiveEvent::Reconnected);
    h.online();
    h.quiet();
    assert!(h.fake.state().change_calls.is_empty());
}

#[test]
fn a_left_chat_is_not_watched_any_more() {
    let (h, _) = changing(0);
    h.client.send(Command::OpenChat(id("a")));
    h.wait_for("the chat is watched", |s| {
        s.watch_calls.last() == Some(&Some(id("a")))
    });
    for (result, watched) in [
        (
            Err(BackendError::Rejected {
                reason: "no".into(),
                permanent: true,
            }),
            Some(id("a")),
        ),
        (Ok(()), None),
    ] {
        let result = result.map_err(WriteError::Failed);
        h.fake.state().change_results.push_back(result);
        h.client.send(Command::ChangeChat {
            chat: id("a"),
            change: ChatChange::Leave,
        });
        answered(&h);
        assert_eq!(h.fake.state().watch_calls.last(), Some(&watched));
    }
}
