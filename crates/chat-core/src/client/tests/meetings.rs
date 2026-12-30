//! The running meeting of a chat lives in the engine only and is on every summary it sends out.

use super::*;

fn link() -> MeetingLink {
    MeetingLink::parse("https://telemost.yandex.ru/j/4711").unwrap()
}

fn row(chat_id: &str, meeting: Option<MeetingLink>) -> ChatSummary {
    ChatSummary {
        meeting,
        ..chat(chat_id, Some(1), None)
    }
}

/// The meeting on the next update of the row `a`.
fn updated(h: &Harness) -> Option<MeetingLink> {
    match h.next(
        "row update",
        |e| matches!(e, ClientEvent::ChatUpdated(c) if c.id.0 == "a"),
    ) {
        ClientEvent::ChatUpdated(row) => row.meeting,
        _ => unreachable!(),
    }
}

#[test]
fn a_meeting_outlives_the_updates_of_its_row_and_ends_with_the_entry_that_drops_it() {
    let h = start(
        |s, _| s.chats = vec![row("a", Some(link())), row("b", None)],
        50,
    );
    h.next("the list with the meeting", |e| {
        matches!(e, ClientEvent::ChatsReplaced(chats)
            if chats.iter().filter_map(|c| c.meeting.as_ref()).eq([&link()]))
    });
    h.online();
    // A message updates the row from the cache, which does not know the meeting.
    h.fake.push(LiveEvent::MessageUpserted(msg("a", 2, "x")));
    assert_eq!(updated(&h), Some(link()));
    h.fake.push(LiveEvent::ChatChanged(row("a", None)));
    assert_eq!(updated(&h), None);
    h.fake.push(LiveEvent::MessageUpserted(msg("a", 3, "y")));
    assert_eq!(updated(&h), None);
    h.fake.push(LiveEvent::ChatChanged(row("a", Some(link()))));
    assert_eq!(updated(&h), Some(link()));
}

#[test]
fn a_meeting_is_not_written_to_the_cache() {
    let mut cache = Cache::open_in_memory().unwrap();
    cache.replace_chats(&[row("a", Some(link()))]).unwrap();
    assert_eq!(cache.chats().unwrap(), [row("a", None)]);
}

#[test]
fn a_list_read_before_the_meeting_ended_does_not_bring_it_back() {
    let h = start(
        |s, _| s.chats = vec![row("a", Some(link())), row("b", None)],
        50,
    );
    h.online();
    let gate = Arc::new(tokio::sync::Notify::new());
    h.fake.push(LiveEvent::Disconnected);
    h.fake.state().chat_list_gates = [gate.clone()].into();
    h.fake.push(LiveEvent::Reconnected);
    h.wait_for("the reload", |s| s.chat_list_waiting == 1);
    h.fake.push(LiveEvent::ChatChanged(row("a", None)));
    h.fake.push(LiveEvent::ChatChanged(row("b", Some(link()))));
    h.next(
        "the push of b",
        |e| matches!(e, ClientEvent::ChatUpdated(c) if c.id.0 == "b"),
    );
    gate.notify_one();
    let ClientEvent::ChatsReplaced(rows) =
        h.next("the list", |e| matches!(e, ClientEvent::ChatsReplaced(_)))
    else {
        unreachable!()
    };
    let running: Vec<_> = (rows.iter().filter(|c| c.meeting.is_some()))
        .map(|c| c.id.0.as_str())
        .collect();
    assert_eq!(running, ["b"]);
}

#[test]
fn a_change_of_a_chat_takes_its_meeting_from_the_list_and_leaves_the_others() {
    let h = start(
        |s, _| s.chats = vec![row("a", Some(link())), row("b", Some(link()))],
        50,
    );
    h.online();
    let mut server = h.fake.state();
    server.chats[0].muted = true;
    server.chats[0].meeting = None;
    drop(server);
    let mute = |muted| Command::ChangeChat {
        chat: id("a"),
        change: ChatChange::Muted(muted),
    };
    h.client.send(mute(true));
    assert_eq!(updated(&h), None);
    h.next("the answer", |e| {
        matches!(e, ClientEvent::ChatChanged { .. })
    });

    // "a" is gone from the server's list: the rows left are the cache's.
    h.fake.state().chats.remove(0);
    h.client.send(mute(false));
    let left = h.next("the list", |e| matches!(e, ClientEvent::ChatsReplaced(_)));
    assert_eq!(
        left,
        ClientEvent::ChatsReplaced(vec![row("b", Some(link()))])
    );
}

#[test]
fn a_list_asked_for_as_another_account_is_dropped() {
    let mut bare = Bare::new();
    bare.engine.reload_token = 1;
    let read = bare.engine.meetings.read();
    bare.engine.switch_account(UserId("other".into()));
    bare.engine
        .handle_reload(1, read, Ok(vec![row("a", Some(link()))]));
    assert!(bare.engine.cache.chats().unwrap().is_empty());
    let mut rows = [row("a", None)];
    bare.engine.meetings.mark(&mut rows);
    assert_eq!(rows[0].meeting, None);
}

#[test]
fn a_started_call_is_followed_by_list_reads_until_one_names_the_meeting() {
    let h = start(|s, _| s.chats = vec![row("a", None)], 50);
    h.online();
    let mut server = h.fake.state();
    server.chats = vec![row("a", Some(link()))];
    server.chat_list_errors = [BackendError::Network("first read".into())].into();
    drop(server);
    h.fake.push(LiveEvent::ChatChanged(row("a", None)));
    h.fake.push(LiveEvent::MessageUpserted(Message {
        body: MessageBody::Call(CallEntry::Group(GroupCall::Started)),
        ..msg("a", 2, "")
    }));
    h.next(
        "the meeting",
        |e| matches!(e, ClientEvent::ChatUpdated(c) if c.meeting == Some(link())),
    );
}

#[test]
fn an_expired_session_found_while_a_meeting_is_looked_for_is_reported() {
    let h = start(|s, _| s.chats = vec![row("a", None)], 50);
    h.online();
    h.fake.state().chat_list_errors = [BackendError::SessionExpired].into();
    h.fake.push(LiveEvent::MessageUpserted(Message {
        body: MessageBody::Call(CallEntry::Group(GroupCall::Started)),
        ..msg("a", 2, "")
    }));
    h.next("the expiry", |e| matches!(e, ClientEvent::SessionExpired));
}
