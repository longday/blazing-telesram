use super::*;
use crate::fixtures::message_hit;

fn request(query: &str, important_only: bool) -> Command {
    Command::SearchInChat {
        id: SearchId(42),
        chat: id("room"),
        query: query.into(),
        important_only,
    }
}

fn answer(h: &Harness) -> ClientEvent {
    h.next("in-chat search", |event| {
        matches!(
            event,
            ClientEvent::InChatSearchResults { .. } | ClientEvent::InChatSearchFailed { .. }
        )
    })
}

#[test]
fn plain_search_keeps_server_order_and_the_page_bound_before_filtering() {
    // The adapter can return the same 99 hits for a short page and a full page
    // from which the parser removed one foreign item.
    for full in [false, true] {
        let hits: Vec<_> = (1..=99).map(|ts| message_hit("room", ts, "ab")).collect();
        let page = InChatHits {
            hits: hits.clone(),
            full,
        };
        let h = start(|s, _| s.in_chat_result = Some(Ok(page)), 50);
        h.online();
        h.client.send(request("ab", false));
        assert_eq!(
            answer(&h),
            ClientEvent::InChatSearchResults {
                id: SearchId(42),
                chat: id("room"),
                hits,
                full,
            }
        );
        assert_eq!(
            h.fake.state().in_chat_calls,
            [(id("room"), "ab".into(), 100, false)]
        );
        assert!(h.fake.state().calls.is_empty());
        assert!(h.cache().chats_with_messages().unwrap().is_empty());
    }
}

#[test]
fn important_list_sends_an_empty_query_and_orders_newest_first_stably() {
    let old = message_hit("room", 1, "old");
    let first = message_hit("room", 3, "first");
    let second = message_hit("room", 3, "second");
    let middle = message_hit("room", 2, "middle");
    let page = InChatHits {
        hits: vec![old.clone(), first.clone(), middle.clone(), second.clone()],
        full: false,
    };
    let h = start(|s, _| s.in_chat_result = Some(Ok(page)), 50);
    h.online();
    h.client.send(request("", true));
    assert_eq!(
        answer(&h),
        ClientEvent::InChatSearchResults {
            id: SearchId(42),
            chat: id("room"),
            hits: vec![first, second, middle, old],
            full: false,
        }
    );
    assert_eq!(
        h.fake.state().in_chat_calls,
        [(id("room"), String::new(), 100, true)]
    );
}

#[test]
fn a_failed_request_is_not_an_empty_page_or_an_offline_refusal() {
    let h = start(
        |s, _| s.in_chat_result = Some(Err(BackendError::Network("reset".into()))),
        50,
    );
    h.online();
    h.client.send(request("ab", false));
    assert_eq!(
        answer(&h),
        ClientEvent::InChatSearchFailed {
            id: SearchId(42),
            chat: id("room"),
            reason: SearchFailure::Failed,
        }
    );
    assert_eq!(h.fake.state().in_chat_calls.len(), 1);
}

#[test]
fn offline_refuses_without_a_request() {
    let h = start(
        |s, _| {
            s.bootstrap_errors =
                std::iter::repeat_n(BackendError::Network("down".into()), 1000).collect()
        },
        50,
    );
    h.next("offline", |e| {
        *e == ClientEvent::Connection(ConnectionState::Offline)
    });
    h.client.send(request("ab", false));
    assert_eq!(
        answer(&h),
        ClientEvent::InChatSearchFailed {
            id: SearchId(42),
            chat: id("room"),
            reason: SearchFailure::Offline,
        }
    );
    assert!(h.fake.state().in_chat_calls.is_empty());
}

#[test]
fn cancelling_a_global_search_does_not_drop_a_pending_in_chat_reply() {
    let gate = Arc::new(tokio::sync::Notify::new());
    let h = start(
        |s, _| {
            s.in_chat_gate = Some(gate.clone());
            s.in_chat_result = Some(Ok(InChatHits {
                hits: vec![message_hit("room", 7, "ab")],
                full: false,
            }));
        },
        50,
    );
    h.online();
    h.client.send(request("ab", false));
    h.wait_for("pending in-chat request", |s| s.in_chat_calls.len() == 1);
    h.search(43, "other");
    h.client.send(Command::CancelSearch);
    h.wait_for("global request", |s| s.search_calls.len() == 1);
    gate.notify_one();
    assert_eq!(
        answer(&h),
        ClientEvent::InChatSearchResults {
            id: SearchId(42),
            chat: id("room"),
            hits: vec![message_hit("room", 7, "ab")],
            full: false,
        }
    );
}

#[test]
fn session_expiry_ends_the_session() {
    let h = start(
        |s, _| s.in_chat_result = Some(Err(BackendError::SessionExpired)),
        50,
    );
    h.online();
    h.client.send(request("ab", false));
    h.next("expired", |e| *e == ClientEvent::SessionExpired);
    assert!(!h.dir.path().join("session.json").exists());
}
