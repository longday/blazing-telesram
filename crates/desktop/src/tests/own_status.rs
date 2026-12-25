use super::*;
use crate::widgets::painted::{self, Entry};
use std::num::NonZeroU32;

const ENTRIES: [&str; 4] = [
    "status-menu-default",
    "status-menu-away",
    "status-menu-busy",
    "status-menu-dnd",
];

fn status(availability: Availability) -> OwnStatus {
    OwnStatus {
        change: StatusChange::builtin(availability, None),
        set_at: Some(1_000_000),
    }
}

fn read_status(status: OwnStatus, now: i64) -> ClientEvent {
    ClientEvent::OwnStatus {
        status: Some(status),
        server_time_micros: Some(now),
    }
}

fn title(h: &Harness, cx: &mut VisualTestContext) -> &'static str {
    h.store.read_with(cx, |s, _| s.status_view().title)
}

fn sent(h: &Harness) -> StatusChange {
    let Command::SetStatus(change) = h.commands.try_recv().expect("a status choice") else {
        panic!("expected a status write");
    };
    assert!(h.commands().is_empty(), "exactly one command");
    change
}

#[gpui::test]
fn pill_below_the_header_and_above_the_filters(cx: &mut TestAppContext) {
    let (_h, cx) = with_connection(cx, ConnectionState::Online);
    let button = bounds(cx, "menu-button").unwrap();
    let search = bounds(cx, "search").unwrap();
    let pill = bounds(cx, "status-pill").unwrap();
    assert_eq!(button.size, size(px(40.), px(40.)));
    assert_eq!(search.left(), button.right() + px(8.));
    assert_eq!(
        search.right() + px(8.),
        bounds(cx, "log-button").unwrap().left()
    );
    assert!(pill.top() >= button.bottom() && pill.top() >= search.bottom());
    assert!(pill.bottom() <= bounds(cx, "filter-all").unwrap().top());
    click(cx, "status-pill");
    assert!(bounds(cx, "status-menu").unwrap().top() >= pill.bottom());
    assert_eq!(bounds(cx, "menu-button"), Some(button));
    assert_eq!(bounds(cx, "search"), Some(search));
}

#[gpui::test]
fn custom_status_fits_one_row_with_its_emoji_and_availability(cx: &mut TestAppContext) {
    let (h, cx) = with_connection(cx, ConnectionState::Online);
    let original = bounds(cx, "status-pill").unwrap();
    let mut busy = status(Availability::Busy);
    busy.change.custom = Some(CustomStatus {
        emoji: "☕".into(),
        text: "Перерыв\nдо окончания совещания ".repeat(2),
    });
    h.feed(cx, [read_status(busy, 1_000_000)]);
    assert_eq!(title(&h, cx), "Отвечу позже");
    let pill = bounds(cx, "status-pill").unwrap();
    let emoji = bounds(cx, "status-emoji").unwrap();
    let text = bounds(cx, "status-text").unwrap();
    assert_eq!(pill.size.height, original.size.height);
    assert!(pill.right() <= bounds(cx, "log-button").unwrap().right());
    assert!(emoji.size.width > px(0.) && emoji.right() <= text.left());
    assert!(text.size.width > px(0.) && text.right() <= pill.right());
    assert!(h.commands().is_empty());
}

#[gpui::test]
fn disabled_choices_cannot_open_durations_or_send(cx: &mut TestAppContext) {
    for state in [ConnectionState::Offline, ConnectionState::Connecting] {
        let (h, cx) = with_connection(cx, state);
        click(cx, "status-pill");
        assert!(shown(cx, "status-menu"));
        for disabled in [
            "status-menu-default-disabled",
            "status-menu-away-disabled",
            "status-menu-busy-disabled",
            "status-menu-dnd-disabled",
        ] {
            assert!(shown(cx, disabled));
        }
        for entry in ENTRIES {
            click(cx, entry);
            assert!(!shown(cx, "status-duration-30m"));
            assert!(h.commands().is_empty());
        }
    }
}

#[gpui::test]
fn connection_drop_disables_the_open_duration_panel(cx: &mut TestAppContext) {
    let (h, cx) = with_connection(cx, ConnectionState::Online);
    click(cx, "status-pill");
    click(cx, "status-menu-away");
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Offline)]);
    assert!(shown(cx, "status-menu-away-disabled"));
    click(cx, "status-duration-1h");
    assert!(h.commands().is_empty());
    assert_ne!(account_menu(&h, cx), AccountMenu::Closed);
}

#[gpui::test]
fn availabilities_in_order_and_default_is_immediate(cx: &mut TestAppContext) {
    let (h, cx) = with_connection(cx, ConnectionState::Online);
    click(cx, "status-pill");
    let rows = ENTRIES.map(|id| bounds(cx, id).unwrap());
    assert!(rows.windows(2).all(|w| w[0].bottom() <= w[1].top()));
    assert!(h.commands().is_empty());
    click(cx, "status-menu-default");
    assert_eq!(account_menu(&h, cx), AccountMenu::Closed);
    assert_eq!(
        sent(&h),
        StatusChange {
            availability: Availability::Default,
            notifications: Notifications::Enabled,
            duration: None,
            custom: None,
        }
    );
}

#[gpui::test]
fn only_a_duration_commits_and_only_do_not_disturb_mutes(cx: &mut TestAppContext) {
    for (entry, availability, notifications) in [
        (
            "status-menu-away",
            Availability::Away,
            Notifications::Enabled,
        ),
        (
            "status-menu-busy",
            Availability::Busy,
            Notifications::Enabled,
        ),
        (
            "status-menu-dnd",
            Availability::DoNotDisturb,
            Notifications::Disabled,
        ),
    ] {
        let (h, cx) = with_connection(cx, ConnectionState::Online);
        for (id, seconds) in [
            ("status-duration-30m", 1800),
            ("status-duration-1h", 3600),
            ("status-duration-4h", 14400),
            // The harness clock is 10 ms after midnight UTC; round up.
            ("status-duration-midnight", 86400),
            ("status-duration-none", 0),
        ] {
            click(cx, "status-pill");
            click(cx, entry);
            let row = bounds(cx, entry).unwrap();
            let first = bounds(cx, "status-duration-30m").unwrap();
            assert!(first.left() >= row.right());
            assert_eq!(first.top(), row.top());
            assert!(h.commands().is_empty());
            click(cx, id);
            let change = sent(&h);
            assert_eq!(change.availability, availability);
            assert_eq!(change.notifications, notifications);
            assert_eq!(change.duration, NonZeroU32::new(seconds));
            assert_eq!(change.custom, None);
            assert_eq!(account_menu(&h, cx), AccountMenu::Closed);
            h.feed(
                cx,
                [ClientEvent::StatusSent(OwnStatus {
                    change,
                    set_at: None,
                })],
            );
        }
    }
}

fn saved(emoji: &str, text: &str, availability: Availability) -> SavedStatus {
    SavedStatus {
        availability,
        notifications: Notifications::Disabled,
        custom: CustomStatus {
            emoji: emoji.into(),
            text: text.into(),
        },
    }
}

#[gpui::test]
fn saved_statuses_follow_the_separator_in_server_order_only_when_present(cx: &mut TestAppContext) {
    let (h, cx) = with_connection(cx, ConnectionState::Online);
    click(cx, "status-pill");
    assert!(ENTRIES.iter().all(|id| shown(cx, id)));
    assert!(!shown(cx, "status-menu-separator"));
    assert!(!shown(cx, "status-menu-saved-0"));

    painted::clear();
    h.feed(
        cx,
        [ClientEvent::SavedStatuses(vec![
            saved("\u{2615}", "Перерыв", Availability::Away),
            saved("\u{2708}", "В пути", Availability::Default),
        ])],
    );
    let divider = bounds(cx, "status-menu-separator").unwrap();
    let first = bounds(cx, "status-menu-saved-0").unwrap();
    let second = bounds(cx, "status-menu-saved-1").unwrap();
    assert!(bounds(cx, "status-menu-dnd").unwrap().bottom() <= divider.top());
    assert!(divider.bottom() <= first.top() && first.bottom() <= second.top());
    assert!(!shown(cx, "status-menu-saved-2"));
    let labels = painted::take();
    for (row, label) in [(first, "\u{2615} Перерыв"), (second, "\u{2708} В пути")] {
        assert!(labels.iter().any(|entry| matches!(
            entry,
            Entry::Painted { bounds, kept, .. }
                if kept == label && bounds.top() >= row.top() && bounds.bottom() <= row.bottom()
        )));
    }
    assert!(h.commands().is_empty());
}

#[gpui::test]
fn saved_status_duration_sends_only_the_selected_status_with_its_own_mode(cx: &mut TestAppContext) {
    let (h, cx) = with_connection(cx, ConnectionState::Online);
    let choice = saved("\u{2615}", "Перерыв", Availability::Away);
    h.feed(
        cx,
        [ClientEvent::SavedStatuses(vec![
            saved("\u{2708}", "В пути", Availability::Away),
            choice.clone(),
        ])],
    );
    click(cx, "status-pill");
    click(cx, "status-menu-saved-1");
    let row = bounds(cx, "status-menu-saved-1").unwrap();
    let duration = bounds(cx, "status-duration-1h").unwrap();
    assert!(duration.left() >= row.right());
    let bottom = bounds(cx, "status-duration-none").unwrap().bottom();
    assert!((bottom - row.bottom()).abs() <= px(1.));
    assert!(h.commands().is_empty());
    click(cx, "status-duration-1h");
    let change = sent(&h);
    assert_eq!(
        change,
        StatusChange {
            availability: Availability::Away,
            notifications: Notifications::Disabled,
            custom: Some(choice.custom),
            duration: NonZeroU32::new(3600),
        }
    );
    assert_eq!(account_menu(&h, cx), AccountMenu::Closed);
    h.feed(
        cx,
        [ClientEvent::StatusSent(OwnStatus {
            change,
            set_at: None,
        })],
    );
    assert!(shown(cx, "status-muted"));
    assert!(h.commands().is_empty());
}

#[gpui::test]
fn saved_status_clips_only_the_label_and_default_still_requires_duration(cx: &mut TestAppContext) {
    let (h, cx) = with_connection(cx, ConnectionState::Online);
    let choice = saved(
        "\u{2708}",
        &"Долгая поездка ".repeat(5),
        Availability::Default,
    );
    h.feed(cx, [ClientEvent::SavedStatuses(vec![choice.clone()])]);
    painted::clear();
    click(cx, "status-pill");
    let label = format!("\u{2708} {}", choice.custom.text);
    assert!(painted::take().iter().any(|entry| matches!(
        entry,
        Entry::Painted { of, kept, .. }
            if of == &label && kept != of && painted::is_cut_of(kept, of)
    )));
    click(cx, "status-menu-saved-0");
    assert!(h.commands().is_empty());
    click(cx, "status-duration-none");
    let change = sent(&h);
    assert_eq!(change.custom, Some(choice.custom));
    assert_eq!(change.duration, None);
}

#[gpui::test]
fn last_saved_status_has_all_durations_in_the_smallest_window(cx: &mut TestAppContext) {
    let (h, cx) = with_connection(cx, ConnectionState::Online);
    cx.simulate_resize(size(px(850.), px(560.)));
    let choices = (1..=5)
        .map(|i| saved("\u{2615}", &format!("Перерыв {i}"), Availability::Away))
        .collect();
    h.feed(cx, [ClientEvent::SavedStatuses(choices)]);
    click(cx, "status-pill");
    click(cx, "status-menu-saved-4");
    assert!(bounds(cx, "status-duration-30m").unwrap().top() >= px(0.));
    assert!(bounds(cx, "status-duration-none").unwrap().bottom() <= px(560.));
    click(cx, "status-duration-none");
    let change = sent(&h);
    assert_eq!(change.custom.unwrap().text, "Перерыв 5");
    assert_eq!(change.duration, None);
}

#[gpui::test]
fn saved_status_cannot_be_applied_across_a_disconnect(cx: &mut TestAppContext) {
    let (h, cx) = with_connection(cx, ConnectionState::Online);
    h.feed(
        cx,
        [ClientEvent::SavedStatuses(vec![saved(
            "\u{2615}",
            "Перерыв",
            Availability::Away,
        )])],
    );
    click(cx, "status-pill");
    click(cx, "status-menu-saved-0");
    let duration = bounds(cx, "status-duration-1h").unwrap().center();
    painted::clear();
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Offline)]);
    h.store.read_with(cx, |s, _| {
        assert_eq!(s.connection(), ConnectionState::Offline);
        assert!(s.saved_statuses().is_empty());
    });
    assert_eq!(account_menu(&h, cx), AccountMenu::Status(None));
    // debug_bounds retains earlier frames; inspect the newly painted labels instead.
    assert!(
        !painted::take()
            .iter()
            .any(|line| line.of().contains("Перерыв"))
    );
    // The former duration now lies over the chat list, which may request history.
    cx.simulate_click(duration, Modifiers::none());
    assert!(
        !h.commands()
            .iter()
            .any(|c| matches!(c, Command::SetStatus(_)))
    );
    if account_menu(&h, cx) == AccountMenu::Closed {
        click(cx, "status-pill");
    }
    painted::clear();
    h.feed(
        cx,
        [
            ClientEvent::Connection(ConnectionState::Online),
            ClientEvent::SavedStatuses(vec![saved("\u{2708}", "В пути", Availability::Busy)]),
        ],
    );
    assert!(
        painted::take()
            .iter()
            .any(|line| line.of().contains("В пути"))
    );
    assert_eq!(account_menu(&h, cx), AccountMenu::Status(None));
    assert!(
        !h.commands()
            .iter()
            .any(|c| matches!(c, Command::SetStatus(_)))
    );
}

#[gpui::test]
fn escape_pops_one_panel_and_the_two_menus_are_exclusive(cx: &mut TestAppContext) {
    let (h, cx) = with_connection(cx, ConnectionState::Online);
    click(cx, "status-pill");
    let menu = account_menu(&h, cx);
    assert_ne!(menu, AccountMenu::Closed);
    click(cx, "status-menu-away");
    assert_ne!(account_menu(&h, cx), menu);
    cx.simulate_keystrokes("escape");
    assert_eq!(account_menu(&h, cx), menu);
    cx.simulate_keystrokes("escape");
    assert_eq!(account_menu(&h, cx), AccountMenu::Closed);
    click(cx, "status-pill");
    click(cx, "status-menu-busy");
    click(cx, "status-pill");
    assert_eq!(account_menu(&h, cx), AccountMenu::Closed);
    click(cx, "status-pill");
    click(cx, "menu-button");
    assert_eq!(account_menu(&h, cx), AccountMenu::Open);
    cx.simulate_keystrokes("escape");
    assert_eq!(account_menu(&h, cx), AccountMenu::Closed);
    assert!(h.commands().is_empty());
}

#[gpui::test]
fn pending_keeps_the_previous_status_and_blocks_a_second_choice(cx: &mut TestAppContext) {
    let (h, cx) = with_connection(cx, ConnectionState::Online);
    h.feed(cx, [read_status(status(Availability::Away), 1_000_000)]);
    click(cx, "status-pill");
    click(cx, "status-menu-dnd");
    click(cx, "status-duration-none");
    let change = sent(&h);
    assert_eq!(title(&h, cx), "Нет на месте");
    assert!(shown(cx, "status-pending"));
    assert!(!shown(cx, "status-muted"));
    click(cx, "status-pill");
    click(cx, "status-menu-default");
    assert!(h.commands().is_empty());
    h.feed(
        cx,
        [ClientEvent::StatusSent(OwnStatus {
            change,
            set_at: Some(2_000_000),
        })],
    );
    assert_eq!(title(&h, cx), "Не беспокоить");
    assert!(shown(cx, "status-muted"));
}

#[gpui::test]
fn refusal_shows_the_reason_and_preserves_the_confirmed_status(cx: &mut TestAppContext) {
    for reason in ["отказ", "изменение статуса запрещено BT_WRITE_ONLY_CHAT"]
    {
        let (h, cx) = with_connection(cx, ConnectionState::Online);
        h.feed(cx, [read_status(status(Availability::Busy), 1_000_000)]);
        click(cx, "status-pill");
        click(cx, "status-menu-away");
        click(cx, "status-duration-1h");
        assert_eq!(sent(&h).availability, Availability::Away);
        h.feed(
            cx,
            [ClientEvent::StatusFailed {
                reason: reason.into(),
                offline: false,
            }],
        );
        assert!(shown(cx, "status-error"));
        assert_eq!(title(&h, cx), "Отвечу позже");
        h.store.read_with(cx, |s, _| {
            assert_eq!(s.status_error(), Some(reason));
            assert!(!s.status_view().pending);
        });
        assert!(h.commands().is_empty());
    }
}

#[gpui::test]
fn start_reconnect_and_expiry_send_no_status_change(cx: &mut TestAppContext) {
    let (h, cx) = with_connection(cx, ConnectionState::Online);
    assert!(shown(cx, "status-pill"));
    assert_ne!(title(&h, cx), "В сети");
    let mut away = status(Availability::Away);
    away.change.duration = NonZeroU32::new(1800);
    h.feed(cx, [read_status(away.clone(), 1_000_000)]);
    assert_eq!(title(&h, cx), "Нет на месте");
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Offline)]);
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Online)]);
    assert_ne!(title(&h, cx), "Нет на месте");
    h.feed(cx, [read_status(away.clone(), 1_000_000)]);
    assert_eq!(title(&h, cx), "Нет на месте");
    // Advance the server clock to the expiry boundary without waiting on wall time.
    h.feed(cx, [read_status(away, 1_801_000_000)]);
    assert_eq!(title(&h, cx), "В сети");
    assert!(h.commands().is_empty());
}
