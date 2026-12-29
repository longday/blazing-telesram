use super::*;
use crate::fixtures::heartbeat;

#[test]
fn presence_reads_echo_each_token_but_pushes_have_none_and_neither_is_cached() {
    let h = start(
        |s, _| {
            s.presence_results = [
                Ok(Presence::LastSeen(15)),
                Err(rejected("private", true)),
                Err(BackendError::Network("down".into())),
                Ok(heartbeat(200)),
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
    for (request, presence) in [
        (7, Presence::LastSeen(15)),
        (9, Presence::Unknown),
        (10, Presence::Unknown),
        (13, heartbeat(200)),
    ] {
        h.client.send(Command::SubscribePresence {
            user: user.clone(),
            request,
        });
        assert_eq!(
            h.next("presence reply", |_| true),
            ClientEvent::PersonPresence {
                user: user.clone(),
                request: Some(request),
                presence,
            }
        );
    }
    assert_eq!(h.fake.state().presence_calls, vec![user; 4]);
    h.fake.push(LiveEvent::PersonPresence {
        user: UserId("another".into()),
        presence: heartbeat(300),
    });
    assert_eq!(
        h.next("presence push", |_| true),
        ClientEvent::PersonPresence {
            user: UserId("another".into()),
            request: None,
            presence: heartbeat(300),
        }
    );
    assert_eq!(version(), before);
    assert!(h.fake.calls().is_empty());
}

#[test]
fn presence_during_disconnect_is_unknown_without_traffic_and_old_replies_are_forgotten() {
    let mut h = Bare::new();
    let _guard = h.rt.enter();
    let (inputs, rx) = async_channel::unbounded();
    h.engine.inputs = inputs;
    h.engine.backend.state().presence_results =
        [Ok(heartbeat(80)), Err(BackendError::SessionExpired)].into();
    let user = UserId("person".into());
    let subscribe = |request| Command::SubscribePresence {
        user: user.clone(),
        request,
    };
    h.engine.handle_command(subscribe(1));
    h.engine.handle_command(subscribe(2));
    let reply = || {
        h.rt.block_on(tokio::time::timeout(Duration::from_secs(1), rx.recv()))
            .unwrap()
            .unwrap()
    };
    let first = reply();
    let second = reply();
    h.engine.handle_live(LiveEvent::Disconnected);
    h.drain();
    h.engine.handle_live(LiveEvent::PersonPresence {
        user: user.clone(),
        presence: heartbeat(90),
    });
    h.engine.handle_command(subscribe(3));
    assert_eq!(
        h.drain(),
        [ClientEvent::PersonPresence {
            user: user.clone(),
            request: Some(3),
            presence: Presence::Unknown,
        }]
    );
    h.engine.handle_live(LiveEvent::Reconnected);
    h.drain();
    h.engine.handle(first);
    h.engine.handle(second);
    assert!(h.drain().is_empty());
    assert_eq!(h.engine.backend.state().presence_calls, vec![user; 2]);
}

#[test]
fn presence_does_not_query_self_and_current_session_expiry_ends_the_session() {
    let h = start(
        |s, _| {
            s.presence_results
                .push_back(Err(BackendError::SessionExpired))
        },
        50,
    );
    h.online_with_statuses();
    h.client.send(Command::SubscribePresence {
        user: account(),
        request: 11,
    });
    assert_eq!(
        h.next("own presence", |_| true),
        ClientEvent::PersonPresence {
            user: account(),
            request: Some(11),
            presence: Presence::Unknown,
        }
    );
    let user = UserId("other".into());
    h.client.send(Command::SubscribePresence {
        user: user.clone(),
        request: 12,
    });
    assert_eq!(h.next("expiry", |_| true), ClientEvent::SessionExpired);
    assert_eq!(h.fake.state().presence_calls, [user]);
}
