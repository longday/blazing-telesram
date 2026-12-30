use super::*;
use crate::status_form::{EMOJI, StatusDialog};
use bt_chat_core::model::{ChangeOutcome, SavedStatusEdit};

fn entry(text: &str) -> SavedStatus {
    SavedStatus {
        availability: Availability::Default,
        notifications: Notifications::Enabled,
        custom: CustomStatus {
            text: text.into(),
            emoji: EMOJI[0].into(),
        },
    }
}

fn listed(saved: &[SavedStatus]) -> ClientEvent {
    ClientEvent::SavedStatuses(saved.to_vec())
}

fn with_saved<'a>(
    cx: &'a mut TestAppContext,
    saved: &[SavedStatus],
) -> (Harness, &'a mut VisualTestContext) {
    let (h, cx) = with_connection(cx, ConnectionState::Online);
    h.feed(cx, [listed(saved)]);
    h.commands();
    click(cx, "status-pill");
    (h, cx)
}

fn type_text(h: &Harness, cx: &mut VisualTestContext, text: &str) {
    let input = h.desktop.read_with(cx, |d, _| match d.status_dialog() {
        Some(StatusDialog::Form(form)) => form.text.clone(),
        _ => panic!("the form is not open"),
    });
    input.update(cx, |input, cx| input.set_text(text, cx));
    cx.run_until_parked();
}

/// The text and the notice of the open form.
fn form(h: &Harness, cx: &mut VisualTestContext) -> Option<(String, Option<String>)> {
    h.desktop.read_with(cx, |d, cx| match d.status_dialog() {
        Some(StatusDialog::Form(form)) => {
            Some((form.text.read(cx).content.to_string(), form.notice.clone()))
        }
        _ => None,
    })
}

fn sent(before: &[SavedStatus], after: &[SavedStatus]) -> Vec<Command> {
    vec![Command::EditSavedStatuses(SavedStatusEdit {
        before: before.to_vec(),
        after: after.to_vec(),
    })]
}

#[gpui::test]
fn a_new_status_is_added_once_and_goes_on_to_its_duration(cx: &mut TestAppContext) {
    let old = [entry("Обед")];
    let (h, cx) = with_saved(cx, &old);
    click(cx, "status-menu-create");
    for text in ["", "   ", &"я".repeat(76), &format!("{} ", "я".repeat(75))] {
        type_text(&h, cx, text);
        click(cx, "status-form-save");
        assert!(h.commands().is_empty(), "{text:?} is not saved");
    }
    type_text(&h, cx, &"я".repeat(75));
    click(cx, "status-form-emoji-1");
    click(cx, "status-form-notify");
    let mut new = entry(&"я".repeat(75));
    new.custom.emoji = EMOJI[1].into();
    new.availability = Availability::DoNotDisturb;
    new.notifications = Notifications::Disabled;
    let after = [old[0].clone(), new.clone()];
    click(cx, "status-form-save");
    click(cx, "status-form-save");
    assert_eq!(h.commands(), sent(&old, &after));
    // Another device moved the new entry to the front before the list was read.
    h.feed(
        cx,
        [
            listed(&[new.clone(), old[0].clone()]),
            ClientEvent::SavedStatusesEdited(ChangeOutcome::Accepted),
        ],
    );
    assert_eq!(form(&h, cx), None);
    click(cx, "status-duration-1h");
    let commands = h.commands();
    let [Command::SetStatus(change)] = commands.as_slice() else {
        panic!("{commands:?}");
    };
    assert_eq!(change.custom.as_ref(), Some(&new.custom));
}

#[gpui::test]
fn the_fifth_status_hides_the_create_entry(cx: &mut TestAppContext) {
    let (_h, cx) = with_saved(cx, &["1", "2", "3", "4", "5"].map(entry));
    assert!(shown(cx, "status-menu-saved-4"));
    assert!(!shown(cx, "status-menu-create"));
}

#[gpui::test]
fn a_changed_status_replaces_its_entry_and_keeps_an_untouched_mode(cx: &mut TestAppContext) {
    let mut old = ["Обед", "Дома"].map(entry);
    // Made elsewhere: an emoji outside the choices and a mode the switch alone cannot give.
    old[1].availability = Availability::Away;
    old[1].custom.emoji = "\u{1f9ea}".into();
    let (h, cx) = with_saved(cx, &old);
    click(cx, "status-menu-saved-1");
    click(cx, "status-saved-edit");
    assert_eq!(form(&h, cx), Some(("Дома".into(), None)));
    click(cx, "status-form-save");
    assert!(h.commands().is_empty(), "nothing changed");
    type_text(&h, cx, " В гостях ");
    click(cx, "status-form-save");
    let mut after = old.clone();
    after[1].custom.text = "В гостях".into();
    assert_eq!(h.commands(), sent(&old, &after));
    h.feed(
        cx,
        [
            listed(&after),
            ClientEvent::SavedStatusesEdited(ChangeOutcome::Accepted),
        ],
    );
    assert_eq!(form(&h, cx), None);
    assert_eq!(account_menu(&h, cx), AccountMenu::Closed);
    assert!(h.commands().is_empty());
}

#[gpui::test]
fn a_removal_is_confirmed_and_leaves_the_current_status(cx: &mut TestAppContext) {
    let old = ["Обед", "Дома"].map(entry);
    let (h, cx) = with_saved(cx, &old);
    h.feed(
        cx,
        [ClientEvent::OwnStatus {
            status: Some(OwnStatus {
                change: StatusChange {
                    availability: old[0].availability,
                    notifications: old[0].notifications,
                    duration: None,
                    custom: Some(old[0].custom.clone()),
                },
                set_at: Some(1),
            }),
            server_time_micros: Some(2),
        }],
    );
    let text = |cx: &mut VisualTestContext| {
        h.store
            .read_with(cx, |s, _| s.status_view().text.map(str::to_owned))
    };
    click(cx, "status-menu-saved-0");
    click(cx, "status-saved-remove");
    click(cx, "status-remove-cancel");
    assert!(h.commands().is_empty());
    click(cx, "status-pill");
    click(cx, "status-menu-saved-0");
    click(cx, "status-saved-remove");
    click(cx, "status-remove-confirm");
    assert_eq!(h.commands(), sent(&old, &old[1..]));
    h.feed(
        cx,
        [
            listed(&old[1..]),
            ClientEvent::SavedStatusesEdited(ChangeOutcome::Accepted),
        ],
    );
    assert_eq!(text(cx).as_deref(), Some("Обед"));
    assert!(h.commands().is_empty(), "no status change follows");
}

#[gpui::test]
fn escape_and_an_offline_save_send_nothing(cx: &mut TestAppContext) {
    let (h, cx) = with_saved(cx, &[]);
    click(cx, "status-menu-create");
    type_text(&h, cx, "Дома");
    let edits = |h: &Harness| {
        (h.commands().iter())
            .filter(|c| matches!(c, Command::EditSavedStatuses(_)))
            .count()
    };
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Offline)]);
    click(cx, "status-form-save");
    assert_eq!(edits(&h), 0);
    assert!(shown(cx, "status-form-notice"));
    assert_eq!(form(&h, cx).unwrap().0, "Дома");
    cx.simulate_keystrokes("escape");
    assert_eq!(form(&h, cx), None);
    assert_eq!(edits(&h), 0);
}

#[gpui::test]
fn a_refusal_keeps_the_form_and_a_changed_list_drops_it(cx: &mut TestAppContext) {
    let old = [entry("Обед")];
    let refused =
        |reason: &str| ClientEvent::SavedStatusesEdited(ChangeOutcome::Refused(reason.into()));
    let (h, cx) = with_saved(cx, &old);
    click(cx, "status-menu-saved-0");
    click(cx, "status-saved-edit");
    type_text(&h, cx, "Ужин");
    click(cx, "status-form-save");
    assert_eq!(h.commands().len(), 1);
    h.feed(cx, [listed(&old), refused("запрещено")]);
    let (text, notice) = form(&h, cx).unwrap();
    assert_eq!(text, "Ужин");
    assert!(notice.unwrap().contains("запрещено"));
    // The same text and emoji with another availability, changed on another device.
    let mut fresh = old.clone();
    fresh[0].availability = Availability::Busy;
    click(cx, "status-form-save");
    assert_eq!(h.commands().len(), 1);
    h.feed(cx, [listed(&fresh), refused("список изменился")]);
    assert_eq!(form(&h, cx), None);
    assert!(shown(cx, "toast"));
    assert!(h.commands().is_empty(), "no second write");
    h.store
        .read_with(cx, |s, _| assert_eq!(s.saved_statuses(), fresh));
}

#[test]
fn every_offered_emoji_can_be_saved() {
    use yandex_proto::bucket::CustomStatuses;
    use yandex_proto::wire::WireSavedStatus;
    use yandex_proto::write;
    for emoji in EMOJI {
        let entry = WireSavedStatus {
            availability: write::Availability::Default,
            notifications: write::Notifications::Enabled,
            custom: write::CustomStatus {
                text: "a".into(),
                emoji: emoji.into(),
            },
        };
        assert!(CustomStatuses::validate_entry(&entry).is_ok(), "{emoji}");
    }
}

#[gpui::test]
fn what_is_typed_during_a_save_stays_and_an_account_switch_drops_the_form(cx: &mut TestAppContext) {
    let (h, cx) = with_saved(cx, &[]);
    click(cx, "status-menu-create");
    type_text(&h, cx, "Дома");
    click(cx, "status-form-save");
    h.commands();
    type_text(&h, cx, "Дома до пяти");
    h.feed(
        cx,
        [
            listed(&[entry("Дома")]),
            ClientEvent::SavedStatusesEdited(ChangeOutcome::Accepted),
        ],
    );
    assert_eq!(form(&h, cx), Some(("Дома до пяти".into(), None)));
    click(cx, "status-form-save");
    assert_eq!(
        h.commands(),
        sent(&[entry("Дома")], &[entry("Дома до пяти")])
    );
    h.feed(cx, [ClientEvent::AccountSwitched]);
    assert_eq!(form(&h, cx), None);
}

#[gpui::test]
fn typing_during_a_save_keeps_its_own_entry_among_equals_and_outlives_a_lost_one(
    cx: &mut TestAppContext,
) {
    let (h, cx) = with_saved(cx, &["А", "Б"].map(entry));
    click(cx, "status-menu-saved-1");
    click(cx, "status-saved-edit");
    type_text(&h, cx, "А");
    click(cx, "status-form-save");
    h.commands();
    type_text(&h, cx, "В");
    let same = ["А", "А"].map(entry);
    let accepted = || ClientEvent::SavedStatusesEdited(ChangeOutcome::Accepted);
    h.feed(cx, [listed(&same), accepted()]);
    click(cx, "status-form-save");
    assert_eq!(h.commands(), sent(&same, &["А", "В"].map(entry)));
    // Another device removed the entry between the write and the read.
    type_text(&h, cx, "Г");
    let left = [entry("А")];
    h.feed(cx, [listed(&left), accepted()]);
    let (text, notice) = form(&h, cx).unwrap();
    assert!(text == "Г" && notice.is_some());
    click(cx, "status-form-save");
    assert_eq!(h.commands(), sent(&left, &["А", "Г"].map(entry)));
}

#[gpui::test]
fn a_draft_whose_entry_is_gone_takes_no_other_entry_and_no_sixth_place(cx: &mut TestAppContext) {
    let accepted = || ClientEvent::SavedStatusesEdited(ChangeOutcome::Accepted);
    let (h, cx) = with_saved(cx, &["А", "Б"].map(entry));
    click(cx, "status-menu-saved-1");
    click(cx, "status-saved-edit");
    type_text(&h, cx, "А");
    click(cx, "status-form-save");
    h.commands();
    type_text(&h, cx, "В");
    // The second "А", just saved, was removed elsewhere; the first one is another entry.
    let left = [entry("А")];
    h.feed(cx, [listed(&left), accepted()]);
    click(cx, "status-form-save");
    assert_eq!(h.commands(), sent(&left, &["А", "В"].map(entry)));
    type_text(&h, cx, "Г");
    h.feed(
        cx,
        [listed(&["1", "2", "3", "4", "5"].map(entry)), accepted()],
    );
    click(cx, "status-form-save");
    assert!(h.commands().is_empty());
    let (text, notice) = form(&h, cx).unwrap();
    assert!(text == "Г" && notice.unwrap().contains("места"));
}
