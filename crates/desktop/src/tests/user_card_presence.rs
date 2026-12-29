//! Card-scoped presence (UCA 2.3).
use super::*;

const NOW: i64 = 1_700_000_000_000_000;
const ONLINE: Presence = Presence::Online {
    last_seen: NOW,
    until: NOW + 60_000_000,
};

fn sample(user: &str, request: Option<u64>, presence: Presence) -> ClientEvent {
    ClientEvent::PersonPresence {
        user: UserId(user.into()),
        request,
        presence,
    }
}

fn ready(h: &Harness, cx: &mut VisualTestContext) -> u64 {
    let request = open_card(h, cx, "anna", "Анна");
    h.feed(cx, [card_answer(request, card_of("anna", "Анна"))]);
    card_reads(h.commands(), "anna", request)
}

// GPUI keeps old debug bounds even after the element disappears.
fn assert_hidden(h: &Harness, cx: &mut VisualTestContext) {
    assert_eq!(
        h.store.read_with(cx, |s, _| s.card_presence()),
        Presence::Unknown
    );
}

#[gpui::test]
fn renews_every_fifty_seconds_and_expires_without_another_event(cx: &mut TestAppContext) {
    let (h, cx) = online_with_people(cx);
    h.store
        .update(cx, |s, _| s.set_presence_clock(Clock::fixed(NOW, 0)));
    let first = ready(&h, cx);
    assert_hidden(&h, cx);
    h.feed(cx, [sample("anna", Some(first), ONLINE)]);
    assert!(shown(cx, "user-card-dot"));
    assert!(shown(cx, "user-card-presence"));
    pass(cx, Duration::from_secs(49));
    assert!(h.commands().is_empty());
    pass(cx, Duration::from_secs(1));
    let second = the_subscription(h.commands(), "anna");
    assert!(second > first);
    assert!(shown(cx, "user-card-dot"));
    h.store.update(cx, |s, _| {
        s.set_presence_clock(Clock::fixed(NOW + 60_000_000, 0))
    });
    pass(cx, Duration::from_secs(10));
    assert_eq!(
        h.store.read_with(cx, |s, _| s.card_presence()),
        Presence::LastSeen(NOW)
    );
    assert!(shown(cx, "user-card-presence"));
    pass(cx, Duration::from_secs(40));
    let third = the_subscription(h.commands(), "anna");
    assert!(third > second);
    h.feed(cx, [sample("anna", Some(third), Presence::Unknown)]);
    assert_hidden(&h, cx);
}

#[gpui::test]
fn expiry_uses_the_server_clock_even_when_local_time_is_ahead(cx: &mut TestAppContext) {
    let (h, cx) = online_with_people(cx);
    h.store.update(cx, |s, _| {
        s.set_presence_clock(Clock::fixed(NOW + 90_000_000, 0))
    });
    let first = ready(&h, cx);
    h.feed(
        cx,
        [
            sample("anna", Some(first), ONLINE),
            ClientEvent::OwnStatus {
                status: Some(OwnStatus {
                    change: StatusChange::builtin(Availability::Default, None),
                    set_at: None,
                }),
                server_time_micros: Some(NOW),
            },
        ],
    );
    assert!(shown(cx, "user-card-dot"));
    let wakes = std::rc::Rc::new(std::cell::Cell::new(0));
    let count = wakes.clone();
    let _observer = cx.update(|_, cx| cx.observe(&h.store, move |_, _| count.set(count.get() + 1)));
    pass(cx, Duration::from_secs(59));
    assert_eq!(wakes.get(), 0);
    h.store.update(cx, |s, _| {
        s.set_presence_clock(Clock::fixed(NOW + 150_000_000, 0))
    });
    pass(cx, Duration::from_secs(1));
    assert_eq!(wakes.get(), 1);
    assert_eq!(
        h.store.read_with(cx, |s, _| s.card_presence()),
        Presence::LastSeen(NOW)
    );
}

#[gpui::test]
fn fresh_push_beats_late_answers_and_older_heartbeats(cx: &mut TestAppContext) {
    let (h, cx) = online_with_people(cx);
    h.store
        .update(cx, |s, _| s.set_presence_clock(Clock::fixed(NOW, 0)));
    let old = ready(&h, cx);
    click(cx, "user-card-close");
    let current = ready(&h, cx);
    h.feed(
        cx,
        [
            sample("anna", Some(old), ONLINE),
            sample("bob", None, ONLINE),
            sample("bob", Some(current), ONLINE),
        ],
    );
    assert_hidden(&h, cx);
    h.feed(cx, [sample("anna", None, ONLINE)]);
    assert!(shown(cx, "user-card-dot"));
    h.feed(
        cx,
        [
            sample("anna", Some(current), Presence::Unknown),
            sample("anna", None, Presence::LastSeen(NOW - 90_000_000)),
        ],
    );
    assert!(shown(cx, "user-card-dot"));
    click(cx, "user-card-close");
    h.feed(cx, [sample("anna", None, ONLINE)]);
    pass(cx, Duration::from_secs(100));
    assert!(h.commands().is_empty());
    ready(&h, cx);
    assert_hidden(&h, cx);
}

#[gpui::test]
fn a_new_heartbeat_moves_the_deadline_but_not_the_renewal(cx: &mut TestAppContext) {
    let (h, cx) = online_with_people(cx);
    h.store
        .update(cx, |s, _| s.set_presence_clock(Clock::fixed(NOW, 0)));
    let first = ready(&h, cx);
    h.feed(cx, [sample("anna", Some(first), ONLINE)]);
    pass(cx, Duration::from_secs(30));
    h.store.update(cx, |s, _| {
        s.set_presence_clock(Clock::fixed(NOW + 30_000_000, 0))
    });
    let later = Presence::Online {
        last_seen: NOW + 30_000_000,
        until: NOW + 90_000_000,
    };
    h.feed(cx, [sample("anna", None, later)]);
    pass(cx, Duration::from_secs(20));
    let renewal = the_subscription(h.commands(), "anna");
    h.feed(cx, [sample("anna", Some(first), Presence::Unknown)]);
    h.store.update(cx, |s, _| {
        s.set_presence_clock(Clock::fixed(NOW + 60_000_000, 0))
    });
    pass(cx, Duration::from_secs(10));
    assert_eq!(h.store.read_with(cx, |s, _| s.card_presence()), later);
    h.feed(cx, [sample("anna", Some(renewal), Presence::Unknown)]);
    assert_hidden(&h, cx);
}

#[gpui::test]
fn a_repeated_heartbeat_does_not_drop_the_renewal_reply(cx: &mut TestAppContext) {
    let (h, cx) = online_with_people(cx);
    h.store
        .update(cx, |s, _| s.set_presence_clock(Clock::fixed(NOW, 0)));
    let first = ready(&h, cx);
    h.feed(cx, [sample("anna", Some(first), ONLINE)]);
    pass(cx, Duration::from_secs(50));
    let renewal = the_subscription(h.commands(), "anna");
    let later = Presence::Online {
        last_seen: NOW + 30_000_000,
        until: NOW + 90_000_000,
    };
    h.feed(
        cx,
        [
            sample("anna", None, ONLINE),
            sample("anna", Some(renewal), later),
        ],
    );
    assert_eq!(h.store.read_with(cx, |s, _| s.card_presence()), later);
}

#[gpui::test]
fn replacing_the_card_then_signing_out_cancels_both_subscriptions(cx: &mut TestAppContext) {
    let (h, cx) = online_with_people(cx);
    let first = ready(&h, cx);
    h.feed(cx, [sample("anna", Some(first), Presence::LastSeen(NOW))]);
    assert!(shown(cx, "user-card-presence"));
    assert!(!shown(cx, "user-card-dot"));
    pass(cx, Duration::from_secs(20));
    h.store
        .update(cx, |s, cx| s.open_user_card(card_seed("bob", "Боб"), cx));
    let request = the_load(h.commands(), "bob");
    h.feed(
        cx,
        [
            card_answer(request, card_of("bob", "Боб")),
            sample("anna", None, ONLINE),
        ],
    );
    card_reads(h.commands(), "bob", request);
    assert_hidden(&h, cx);
    pass(cx, Duration::from_secs(30));
    assert!(h.commands().is_empty());
    h.feed(cx, [ClientEvent::SignedOut]);
    pass(cx, Duration::from_secs(100));
    assert!(h.commands().is_empty());
    assert_eq!(card_view(&h, cx), None);
}

#[gpui::test]
fn self_deleted_and_disconnected_cards_neither_read_nor_show_presence(cx: &mut TestAppContext) {
    let (h, cx) = online_with_people(cx);
    for (me, deleted) in [(true, false), (false, true)] {
        let request = open_card(&h, cx, "anna", "Анна");
        let card = UserCard {
            me,
            deleted,
            ..card_of("anna", "Анна")
        };
        h.feed(
            cx,
            [card_answer(request, card), sample("anna", None, ONLINE)],
        );
        pass(cx, Duration::from_secs(50));
        assert!(h.commands().is_empty());
        assert_hidden(&h, cx);
        assert!(!shown(cx, "user-card-dot"));
        assert!(!shown(cx, "user-card-presence"));
        assert!(!shown(cx, "user-card-common"));
        click(cx, "user-card-close");
    }
    let request = ready(&h, cx);
    h.feed(cx, [sample("anna", Some(request), Presence::LastSeen(NOW))]);
    assert!(shown(cx, "user-card-presence"));
    h.feed(
        cx,
        [
            ClientEvent::Connection(ConnectionState::Offline),
            sample("anna", None, ONLINE),
        ],
    );
    pass(cx, Duration::from_secs(100));
    assert!(h.commands().is_empty());
    assert_hidden(&h, cx);
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Online)]);
    let load = the_load(h.commands(), "anna");
    h.feed(cx, [card_answer(load, card_of("anna", "Анна"))]);
    let fresh = card_reads(h.commands(), "anna", load);
    assert_ne!(fresh, request);
    h.feed(cx, [sample("anna", Some(request), Presence::LastSeen(NOW))]);
    assert_hidden(&h, cx);
    h.feed(cx, [sample("anna", Some(fresh), Presence::LastSeen(NOW))]);
    assert!(shown(cx, "user-card-presence"));
}
