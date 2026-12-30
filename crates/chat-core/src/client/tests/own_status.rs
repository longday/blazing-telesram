use super::*;
use crate::fixtures::{own_status, saved_status};
use std::num::NonZeroU32;

fn next_status(h: &Harness) -> ClientEvent {
    h.next("own status", |e| {
        matches!(
            e,
            ClientEvent::OwnStatus { .. }
                | ClientEvent::StatusSent(_)
                | ClientEvent::StatusFailed { .. }
        )
    })
}

fn away() -> StatusChange {
    StatusChange::builtin(Availability::Away, NonZeroU32::new(1800))
}

fn next_saved(h: &Harness) -> Vec<SavedStatus> {
    let ClientEvent::SavedStatuses(saved) = h.next("saved statuses", |e| {
        matches!(e, ClientEvent::SavedStatuses(_))
    }) else {
        unreachable!()
    };
    saved
}

#[test]
fn saved_statuses_read_independently_once_per_connection_and_apply_as_one_write() {
    let gate = Arc::new(tokio::sync::Notify::new());
    let h = start(
        |s, _| {
            s.saved_gate = Some(gate.clone());
            s.saved_result = Some(Err(BackendError::Network("down".into())));
        },
        50,
    );
    h.online();
    assert!(matches!(
        next_status(&h),
        ClientEvent::OwnStatus {
            status: Some(_),
            ..
        }
    ));
    // An own-status refresh must neither restart nor invalidate the pending bucket read.
    h.client.send(Command::LoadOwnStatus);
    next_status(&h);
    gate.notify_one();
    assert!(next_saved(&h).is_empty());
    h.quiet();
    assert_eq!(h.fake.state().saved_reads, 1);

    h.fake.push(LiveEvent::Disconnected);
    h.fake.state().saved_result = Some(Ok(vec![saved_status()]));
    h.fake.state().status_result = Some(Err(BackendError::Network("down".into())));
    h.fake.push(LiveEvent::Reconnected);
    h.online();
    let saved = next_saved(&h);
    assert_eq!(saved, [saved_status()]);
    let entry = saved.into_iter().next().unwrap();
    let change = StatusChange {
        availability: entry.availability,
        notifications: entry.notifications,
        custom: Some(entry.custom),
        duration: NonZeroU32::new(3600),
    };
    h.client.send(Command::SetStatus(change.clone()));
    h.next("ack", |e| matches!(e, ClientEvent::StatusSent(_)));
    let s = h.fake.state();
    assert_eq!(s.saved_reads, 2);
    assert_eq!(s.status_writes, [change]);
}

#[test]
fn saved_statuses_do_not_write_to_the_offline_cache() {
    let mut h = Bare::new();
    h.engine.cache = Cache::open(h.dir.path(), &account()).unwrap();
    let path = crate::paths::cache_path(h.dir.path(), &account());
    let observer = rusqlite::Connection::open(path).unwrap();
    let version = || {
        observer
            .query_row("PRAGMA data_version", [], |row| row.get::<_, i64>(0))
            .unwrap()
    };
    let before = version();
    h.engine.handle(Input::SavedStatuses {
        token: h.engine.online_generation,
        result: Ok(vec![saved_status()]),
    });
    assert_eq!(
        h.drain(),
        [ClientEvent::SavedStatuses(vec![saved_status()])]
    );
    assert_eq!(version(), before);
}

#[test]
fn saved_statuses_ignore_disconnected_and_superseded_reads() {
    let mut h = Bare::new();
    let _guard = h.rt.enter();
    h.engine.become_online(false);
    let token = h.engine.online_generation;
    h.engine.handle_live(LiveEvent::Disconnected);
    h.drain();
    h.engine.handle(Input::SavedStatuses {
        token,
        result: Ok(vec![saved_status()]),
    });
    assert!(h.drain().is_empty());
    h.engine.handle_live(LiveEvent::Reconnected);
    h.drain();
    h.engine.handle(Input::SavedStatuses {
        token: h.engine.online_generation,
        result: Ok(vec![saved_status()]),
    });
    h.engine.handle(Input::SavedStatuses {
        token,
        result: Ok(Vec::new()),
    });
    assert_eq!(
        h.drain(),
        [ClientEvent::SavedStatuses(vec![saved_status()])]
    );
}

#[test]
fn only_the_current_saved_statuses_read_can_expire_the_session() {
    let mut h = Bare::new();
    let _guard = h.rt.enter();
    let expired = |token| Input::SavedStatuses {
        token,
        result: Err(BackendError::SessionExpired),
    };
    h.engine.become_online(false);
    let previous = h.engine.online_generation;
    h.engine.handle_live(LiveEvent::Disconnected);
    h.engine.handle_live(LiveEvent::Reconnected);
    h.drain();
    h.engine.handle(expired(previous));
    assert!(h.drain().is_empty());
    h.engine.handle(expired(h.engine.online_generation));
    assert_eq!(h.drain(), [ClientEvent::SessionExpired]);
}

#[test]
fn reads_once_per_connection_and_forwards_each_push_once_without_writing() {
    let h = start(|_, _| {}, 50);
    h.online();
    assert_eq!(
        next_status(&h),
        ClientEvent::OwnStatus {
            status: Some(own_status(Availability::Default, 10)),
            server_time_micros: Some(20),
        }
    );
    assert_eq!(h.fake.state().status_reads, 1);
    h.fake.push(LiveEvent::Disconnected);
    let busy = own_status(Availability::Busy, 30);
    h.fake.state().status_result = Some(Ok(OwnStatusRead {
        status: busy.clone(),
        server_time_micros: Some(40),
    }));
    h.fake.push(LiveEvent::Reconnected);
    h.online();
    assert_eq!(
        next_status(&h),
        ClientEvent::OwnStatus {
            status: Some(busy),
            server_time_micros: Some(40),
        }
    );
    for at in [50, 50, 60] {
        h.fake
            .push(LiveEvent::OwnStatus(own_status(Availability::Away, at)));
    }
    for at in [50, 60] {
        assert_eq!(
            next_status(&h),
            ClientEvent::OwnStatus {
                status: Some(own_status(Availability::Away, at)),
                server_time_micros: None,
            }
        );
    }
    let s = h.fake.state();
    assert_eq!(s.status_reads, 2);
    assert!(s.status_writes.is_empty());
}

#[test]
fn failed_read_reports_unknown_without_retrying() {
    let h = start(
        |s, _| s.status_result = Some(Err(BackendError::Network("down".into()))),
        50,
    );
    h.online();
    assert_eq!(
        next_status(&h),
        ClientEvent::OwnStatus {
            status: None,
            server_time_micros: None,
        }
    );
    h.quiet();
    assert_eq!(h.fake.state().status_reads, 1);
}

#[test]
fn offline_refuses_without_sending() {
    let h = start(|_, _| {}, 50);
    h.online();
    next_status(&h);
    h.fake.push(LiveEvent::Disconnected);
    h.next("disconnected", |e| {
        *e == ClientEvent::Connection(ConnectionState::Connecting)
    });
    h.client.send(Command::SetStatus(away()));
    assert_eq!(
        next_status(&h),
        ClientEvent::StatusFailed {
            reason: OFFLINE_REASON.into(),
            offline: true,
        }
    );
    assert!(h.fake.state().status_writes.is_empty());
}

#[test]
fn only_the_first_choice_is_sent_until_acknowledged_at_the_server_time() {
    let gate = Arc::new(tokio::sync::Notify::new());
    let h = start(|s, _| s.status_gate = Some(gate.clone()), 50);
    h.online();
    next_status(&h);
    h.client.send(Command::SetStatus(away()));
    h.wait_for("write started", |s| !s.status_writes.is_empty());
    h.client.send(Command::SetStatus(StatusChange::builtin(
        Availability::Busy,
        None,
    )));
    // A command behind the second choice has run, while the first is still blocked.
    h.client.send(Command::LoadProfile);
    h.next("profile", |e| matches!(e, ClientEvent::Profile(_)));
    let sent = OwnStatus {
        change: away(),
        set_at: Some(SERVER_TS),
    };
    h.fake.push(LiveEvent::OwnStatus(sent.clone()));
    assert_eq!(
        next_status(&h),
        ClientEvent::OwnStatus {
            status: Some(sent.clone()),
            server_time_micros: None,
        }
    );
    gate.notify_one();
    assert_eq!(next_status(&h), ClientEvent::StatusSent(sent));
    let s = h.fake.state();
    assert_eq!(s.status_writes, [away()]);
    assert_eq!(s.status_reads, 1);
}

#[test]
fn rejection_reports_the_reason_without_resending_or_reading() {
    let h = start(
        |s, _| s.status_error = Some(WriteError::Failed(rejected("refused", false))),
        50,
    );
    h.online();
    next_status(&h);
    h.client.send(Command::SetStatus(away()));
    assert_eq!(
        next_status(&h),
        ClientEvent::StatusFailed {
            reason: "refused".into(),
            offline: false,
        }
    );
    h.quiet();
    let s = h.fake.state();
    assert_eq!(s.status_writes, [away()]);
    assert_eq!(s.status_reads, 1);
}

#[test]
fn uncertain_write_reports_failure_then_reads_once_without_resending() {
    let h = start(
        |s, _| s.status_error = Some(WriteError::Unknown("no reply".into())),
        50,
    );
    h.online();
    next_status(&h);
    let current = own_status(Availability::Busy, 80);
    h.fake.state().status_result = Some(Ok(OwnStatusRead {
        status: current.clone(),
        server_time_micros: Some(90),
    }));
    h.client.send(Command::SetStatus(away()));
    assert_eq!(
        next_status(&h),
        ClientEvent::StatusFailed {
            reason: "no reply".into(),
            offline: false,
        }
    );
    assert_eq!(
        next_status(&h),
        ClientEvent::OwnStatus {
            status: Some(current),
            server_time_micros: Some(90),
        }
    );
    h.quiet();
    let s = h.fake.state();
    assert_eq!(s.status_writes, [away()]);
    assert_eq!(s.status_reads, 2);
}

#[test]
fn a_late_snapshot_or_failure_cannot_undo_a_newer_push() {
    let mut h = Bare::new();
    let _guard = h.rt.enter();
    h.engine.handle_command(Command::LoadOwnStatus);
    let token = h.engine.status_read;
    let current = own_status(Availability::Away, 50);
    h.engine.handle_live(LiveEvent::OwnStatus(current.clone()));
    assert_eq!(
        h.drain(),
        [ClientEvent::OwnStatus {
            status: Some(current.clone()),
            server_time_micros: None,
        }]
    );
    h.engine.handle_own_status(
        token,
        None,
        Ok(OwnStatusRead {
            status: own_status(Availability::Default, 20),
            server_time_micros: Some(30),
        }),
    );
    h.engine
        .handle_own_status(token, None, Err(BackendError::Network("down".into())));
    assert_eq!(
        h.drain(),
        [ClientEvent::OwnStatus {
            status: Some(current),
            server_time_micros: Some(30),
        }]
    );
}

#[test]
fn a_fresh_read_can_report_a_reset_without_a_timestamp() {
    let mut h = Bare::new();
    h.engine
        .handle_live(LiveEvent::OwnStatus(own_status(Availability::Busy, 50)));
    let reset = OwnStatus {
        change: StatusChange::builtin(Availability::Default, None),
        set_at: None,
    };
    h.engine.handle_own_status(
        h.engine.status_read,
        Some(50),
        Ok(OwnStatusRead {
            status: reset.clone(),
            server_time_micros: Some(70),
        }),
    );
    assert_eq!(
        h.drain().last(),
        Some(&ClientEvent::OwnStatus {
            status: Some(reset),
            server_time_micros: Some(70),
        })
    );
}

#[test]
fn an_old_connections_answers_do_not_replace_the_new_connections_status() {
    let mut h = Bare::new();
    let _guard = h.rt.enter();
    h.engine.handle_command(Command::LoadOwnStatus);
    let token = h.engine.status_read;
    h.engine.handle_command(Command::SetStatus(away()));
    h.engine.handle_live(LiveEvent::Disconnected);
    h.engine.handle_live(LiveEvent::Reconnected);
    assert!(matches!(
        h.drain().as_slice(),
        [
            ClientEvent::StatusFailed { reason, offline: false },
            ClientEvent::Connection(ConnectionState::Connecting),
            ClientEvent::Connection(ConnectionState::Online),
        ] if reason.contains("неизвестен")
    ));
    h.engine.handle_command(Command::SetStatus(away()));
    h.engine.handle_own_status(
        token,
        None,
        Ok(OwnStatusRead {
            status: own_status(Availability::Busy, 100),
            server_time_micros: Some(120),
        }),
    );
    h.engine
        .handle_status_set(token, Ok(own_status(Availability::Busy, 110)));
    assert!(h.drain().is_empty());
    let current = own_status(Availability::Away, 130);
    h.engine
        .handle_status_set(h.engine.status_read, Ok(current.clone()));
    assert_eq!(h.drain(), [ClientEvent::StatusSent(current)]);
}

#[test]
fn custom_status_debug_omits_text_and_emoji() {
    let mut change = away();
    change.custom = Some(CustomStatus {
        text: "SENTINEL_TEXT".into(),
        emoji: "SENTINEL_ICON".into(),
    });
    let description = format!("{:?}", Command::SetStatus(change));
    assert!(!description.contains("SENTINEL"));
}

fn edit() -> SavedStatusEdit {
    SavedStatusEdit {
        before: Vec::new(),
        after: vec![saved_status()],
    }
}

/// The events of one edit's answer: the list, when it was read, and then the outcome.
fn edited(h: &Harness) -> (Option<Vec<SavedStatus>>, ChangeOutcome) {
    let mut list = None;
    loop {
        match h.next("edit answer", |e| {
            matches!(
                e,
                ClientEvent::SavedStatuses(_) | ClientEvent::SavedStatusesEdited(_)
            )
        }) {
            ClientEvent::SavedStatuses(saved) => list = Some(saved),
            ClientEvent::SavedStatusesEdited(outcome) => return (list, outcome),
            _ => unreachable!(),
        }
    }
}

#[test]
fn a_saved_edit_is_sent_once_read_back_once_and_never_touches_the_status() {
    let down = || Err(BackendError::Network("down".into()));
    let changed = || Err(WriteError::Failed(rejected("changed", true)));
    let unknown = || Err(WriteError::Unknown("no reply".into()));
    let refused = || ChangeOutcome::Refused("changed".into());
    let fresh = || vec![saved_status(), saved_status()];
    for (result, read, list, outcome) in [
        (
            Ok(()),
            Ok(vec![saved_status()]),
            Some(vec![saved_status()]),
            ChangeOutcome::Accepted,
        ),
        (
            Ok(()),
            down(),
            Some(vec![saved_status()]),
            ChangeOutcome::Accepted,
        ),
        (changed(), Ok(fresh()), Some(fresh()), refused()),
        (
            unknown(),
            Ok(vec![saved_status()]),
            Some(vec![saved_status()]),
            ChangeOutcome::Accepted,
        ),
        (
            unknown(),
            Ok(Vec::new()),
            Some(Vec::new()),
            ChangeOutcome::Unknown,
        ),
        (unknown(), down(), None, ChangeOutcome::Unknown),
    ] {
        let h = start(|_, _| {}, 50);
        h.online();
        next_saved(&h);
        {
            let mut s = h.fake.state();
            s.saved_edit_result = Some(result);
            s.saved_result = Some(read);
        }
        h.client.send(Command::EditSavedStatuses(edit()));
        assert_eq!(edited(&h), (list, outcome));
        h.quiet();
        let s = h.fake.state();
        assert_eq!(
            (s.saved_edits.as_slice(), s.saved_reads),
            ([edit()].as_slice(), 2)
        );
        assert!(s.status_writes.is_empty());
    }
}

#[test]
fn a_saved_edit_is_refused_offline_and_a_second_one_waits_for_the_first() {
    let gate = Arc::new(tokio::sync::Notify::new());
    let h = start(|s, _| s.saved_edit_gate = Some(gate.clone()), 50);
    h.online();
    next_saved(&h);
    h.client.send(Command::EditSavedStatuses(edit()));
    h.wait_for("edit started", |s| !s.saved_edits.is_empty());
    h.client.send(Command::EditSavedStatuses(edit()));
    // The running edit is answered once by the lost connection, and its late answer is dropped.
    h.fake.push(LiveEvent::Disconnected);
    assert_eq!(edited(&h), (None, ChangeOutcome::Unknown));
    h.next("disconnected", |e| {
        *e == ClientEvent::Connection(ConnectionState::Connecting)
    });
    gate.notify_one();
    h.client.send(Command::EditSavedStatuses(edit()));
    assert_eq!(
        edited(&h),
        (None, ChangeOutcome::Refused(OFFLINE_REASON.into()))
    );
    h.quiet();
    assert_eq!(h.fake.state().saved_edits.len(), 1);
}
