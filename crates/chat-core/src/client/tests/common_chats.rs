use super::*;
use crate::fixtures::common_chat;

#[test]
fn common_chats_preserve_order_and_card_token_without_caching_or_reporting_read_errors() {
    let rows = vec![common_chat("z", "Zoo"), common_chat("a", "Art")];
    let h = start(
        |s, _| {
            s.common_chats_results = [
                Ok(rows.clone()),
                Err(rejected("private", true)),
                Err(BackendError::Network("down".into())),
            ]
            .into();
        },
        50,
    );
    h.online_with_statuses();
    let observer =
        rusqlite::Connection::open(crate::paths::cache_path(h.dir.path(), &account())).unwrap();
    let version = || {
        observer
            .query_row("PRAGMA data_version", [], |row| row.get::<_, i64>(0))
            .unwrap()
    };
    let before = version();
    let user = UserId("person".into());
    for (request, items) in [(17, rows), (19, vec![]), (22, vec![])] {
        h.client.send(Command::LoadCommonChats {
            user: user.clone(),
            request,
        });
        assert_eq!(
            h.next("common chats", |_| true),
            ClientEvent::CommonChats {
                user: user.clone(),
                request,
                items,
            }
        );
    }
    assert_eq!(h.fake.state().common_chats_calls, vec![user; 3]);
    assert_eq!(version(), before);
    assert!(h.fake.calls().is_empty());
}

#[test]
fn common_chats_ignore_replies_from_before_reconnect_and_do_not_query_offline() {
    let mut h = Bare::new();
    let _guard = h.rt.enter();
    let (inputs, rx) = async_channel::unbounded();
    h.engine.inputs = inputs;
    h.engine.backend.state().common_chats_results = [
        Ok(vec![common_chat("old", "Old")]),
        Err(BackendError::SessionExpired),
    ]
    .into();
    let user = UserId("person".into());
    let load = |request| Command::LoadCommonChats {
        user: user.clone(),
        request,
    };
    h.engine.handle_command(load(1));
    h.engine.handle_command(load(2));
    let reply = || {
        h.rt.block_on(tokio::time::timeout(Duration::from_secs(1), rx.recv()))
            .unwrap()
            .unwrap()
    };
    let first = reply();
    let second = reply();
    h.engine.handle_live(LiveEvent::Disconnected);
    h.drain();
    h.engine.handle_command(load(3));
    assert_eq!(
        h.drain(),
        [ClientEvent::CommonChats {
            user: user.clone(),
            request: 3,
            items: vec![],
        }]
    );
    h.engine.handle_live(LiveEvent::Reconnected);
    h.drain();
    h.engine.handle(first);
    h.engine.handle(second);
    assert!(h.drain().is_empty());
    assert_eq!(h.engine.backend.state().common_chats_calls, vec![user; 2]);
}

#[test]
fn common_chats_skip_self_and_expire_the_current_session() {
    let h = start(
        |s, _| {
            s.common_chats_results
                .push_back(Err(BackendError::SessionExpired))
        },
        50,
    );
    h.online_with_statuses();
    h.client.send(Command::LoadCommonChats {
        user: account(),
        request: 11,
    });
    assert_eq!(
        h.next("own groups", |_| true),
        ClientEvent::CommonChats {
            user: account(),
            request: 11,
            items: vec![],
        }
    );
    assert!(h.fake.state().common_chats_calls.is_empty());
    let user = UserId("other".into());
    h.client.send(Command::LoadCommonChats {
        user: user.clone(),
        request: 12,
    });
    assert_eq!(h.next("expiry", |_| true), ClientEvent::SessionExpired);
    assert_eq!(h.fake.state().common_chats_calls, [user]);
}
