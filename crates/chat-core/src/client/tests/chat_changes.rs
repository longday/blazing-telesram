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

/// The outcome, and whether each list announced before it shows the chat as muted.
fn answered(h: &Harness) -> (ChangeOutcome, Vec<bool>) {
    let seen = h.until("the answer", |e| {
        matches!(e, ClientEvent::ChatChanged { .. })
    });
    let mut lists = Vec::new();
    for event in seen {
        match event {
            ClientEvent::ChatsReplaced(chats) => lists.push(chats[0].muted),
            ClientEvent::ChatChanged { outcome, .. } => return (outcome, lists),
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
