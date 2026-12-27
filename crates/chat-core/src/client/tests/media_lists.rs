use super::*;
use crate::fixtures::media_file;

fn load(tab: MediaTab, before: Option<MessageTs>, request: u64) -> Command {
    Command::LoadMedia {
        chat: id("room"),
        tab,
        before,
        request,
    }
}

fn answer(h: &Harness) -> ClientEvent {
    h.next("media page", |event| {
        matches!(
            event,
            ClientEvent::MediaLoaded { .. } | ClientEvent::MediaFailed { .. }
        )
    })
}

#[test]
fn overlapping_reads_of_the_same_tab_each_get_their_own_answer() {
    let gate = Arc::new(tokio::sync::Notify::new());
    let page = MediaChunk {
        items: vec![media_file(90, "paper.pdf")],
        more: true,
        next: Some(89),
    };
    let h = start(
        |s, _| {
            s.media_result = Some(Ok(page.clone()));
            s.media_gate = Some(gate.clone());
        },
        50,
    );
    h.online();
    h.client.send(load(MediaTab::Files, Some(99), 17));
    h.wait_for("first page in flight", |s| s.media_list_calls.len() == 1);
    let newest = MediaChunk {
        items: vec![media_file(100, "video.mp4")],
        more: false,
        next: Some(99),
    };
    h.fake.state().media_result = Some(Ok(newest.clone()));
    h.client.send(load(MediaTab::Files, None, 18));
    assert_eq!(
        answer(&h),
        ClientEvent::MediaLoaded {
            chat: id("room"),
            tab: MediaTab::Files,
            request: 18,
            page: newest,
        }
    );
    gate.notify_one();
    assert_eq!(
        answer(&h),
        ClientEvent::MediaLoaded {
            chat: id("room"),
            tab: MediaTab::Files,
            request: 17,
            page,
        }
    );
    assert_eq!(
        h.fake.state().media_list_calls,
        [
            (id("room"), MediaTab::Files, Some(99), 40),
            (id("room"), MediaTab::Files, None, 40),
        ]
    );
    assert!(h.cache().chats_with_messages().unwrap().is_empty());
}

#[test]
fn a_links_503_fails_without_retrying_or_claiming_offline() {
    let h = start(
        |s, _| s.media_result = Some(Err(BackendError::Network("503".into()))),
        50,
    );
    h.online();
    h.client.send(load(MediaTab::Links, None, 31));
    assert_eq!(
        answer(&h),
        ClientEvent::MediaFailed {
            chat: id("room"),
            tab: MediaTab::Links,
            request: 31,
            reason: MediaFailure::Failed,
        }
    );
    assert_eq!(
        h.fake.state().media_list_calls,
        [(id("room"), MediaTab::Links, None, 40)]
    );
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
    h.client.send(load(MediaTab::Links, Some(77), 32));
    assert_eq!(
        answer(&h),
        ClientEvent::MediaFailed {
            chat: id("room"),
            tab: MediaTab::Links,
            request: 32,
            reason: MediaFailure::Offline,
        }
    );
    assert!(h.fake.state().media_list_calls.is_empty());
}

#[test]
fn session_expiry_ends_the_session() {
    let h = start(
        |s, _| s.media_result = Some(Err(BackendError::SessionExpired)),
        50,
    );
    h.online();
    h.client.send(load(MediaTab::Files, None, 33));
    h.next("expired", |e| *e == ClientEvent::SessionExpired);
    assert!(!h.dir.path().join("session.json").exists());
}
