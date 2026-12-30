//! The controls of the info panel that change the chat (`restructure-chat-info-panel`).

use super::*;
use crate::chat_dialog::ChatDialog;
use bt_chat_core::model::{ChangeOutcome, ChatChange, ChatRights};

fn mute(muted: bool) -> Command {
    let (chat, change) = (chat_g(), ChatChange::Muted(muted));
    Command::ChangeChat { chat, change }
}

fn answer(muted: bool, outcome: ChangeOutcome) -> ClientEvent {
    let (chat, change) = (chat_g(), ChatChange::Muted(muted));
    ClientEvent::ChatChanged {
        chat,
        change,
        outcome,
    }
}

fn listed(muted: bool) -> ClientEvent {
    let mut group = chat("g", ChatKind::Group, "Команда", Some(1));
    group.muted = muted;
    ClientEvent::ChatsReplaced(vec![group])
}

#[gpui::test]
fn sound_sends_one_request_and_follows_the_chat_list(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_info(&h, cx);
    click(cx, "info-tile-sound");
    assert_eq!(h.commands(), [mute(true)]);
    let muted = |h: &Harness, cx: &mut VisualTestContext| {
        h.store
            .read_with(cx, |s, _| s.chat(&chat_g()).unwrap().muted)
    };
    assert!(!muted(&h, cx), "nothing changes before the list says so");
    click(cx, "info-tile-sound");
    assert!(h.commands().is_empty(), "one request at a time");

    h.feed(cx, [listed(true), answer(true, ChangeOutcome::Accepted)]);
    assert!(muted(&h, cx));
    assert_eq!(toast(&h, cx), None);
    h.commands();
    click(cx, "info-tile-sound");
    assert_eq!(h.commands(), [mute(false)]);
}

#[gpui::test]
fn a_sound_change_that_did_not_work_is_told_and_can_be_tried_again(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_info(&h, cx);
    for (outcome, notice) in [
        (
            ChangeOutcome::Refused("нет прав".into()),
            "Звук чата: не выполнено. нет прав",
        ),
        (
            ChangeOutcome::Unknown,
            "Звук чата: результат неизвестен, ответ не получен",
        ),
    ] {
        click(cx, "info-tile-sound");
        assert_eq!(h.commands(), [mute(true)]);
        h.feed(cx, [listed(false), answer(true, outcome)]);
        assert_eq!(toast(&h, cx).as_deref(), Some(notice));
        h.commands();
    }
}

#[gpui::test]
fn after_an_unknown_outcome_sound_shows_what_the_list_says(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_info(&h, cx);
    click(cx, "info-tile-sound");
    h.feed(cx, [listed(true), answer(true, ChangeOutcome::Unknown)]);
    h.commands();
    click(cx, "info-tile-sound");
    assert_eq!(h.commands(), [mute(false)], "the entry says muted");
    h.feed(
        cx,
        [
            ClientEvent::ChatsReplaced(vec![]),
            answer(false, ChangeOutcome::Unknown),
        ],
    );
    assert!(
        !info_open(&h, cx),
        "the chat is gone, and the panel with it"
    );
    assert!(h.commands().is_empty());
}

#[gpui::test]
fn sound_does_nothing_offline(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_info(&h, cx);
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Offline)]);
    h.commands();
    click(cx, "info-tile-sound");
    assert!(h.commands().is_empty());
}

/// The open group "g" the account may edit and leave, with its panel.
fn open_admin_info(h: &Harness, cx: &mut VisualTestContext) {
    open_info(h, cx);
    h.feed(cx, [described("Команда", "О чате")]);
    h.commands();
}

fn described(title: &str, description: &str) -> ClientEvent {
    let mut group = chat("g", ChatKind::Group, title, Some(1));
    group.description = Some(description.into());
    group.rights = ChatRights {
        edit: true,
        leave: true,
    };
    ClientEvent::ChatsReplaced(vec![group])
}

fn type_settings(
    h: &Harness,
    cx: &mut VisualTestContext,
    title: Option<&str>,
    description: Option<&str>,
) {
    let (title_input, description_input) = h.desktop.read_with(cx, |d, _| match d.chat_dialog() {
        Some(ChatDialog::Settings(s)) => (s.title.clone(), s.description.clone()),
        _ => panic!("the settings are not open"),
    });
    for (input, text) in [(title_input, title), (description_input, description)] {
        if let Some(text) = text {
            input.update(cx, |input, cx| input.set_text(text, cx));
        }
    }
    cx.run_until_parked();
}

/// The title, the description and the notice of the open settings.
fn settings(h: &Harness, cx: &mut VisualTestContext) -> Option<(String, String, Option<String>)> {
    h.desktop.read_with(cx, |d, cx| match d.chat_dialog() {
        Some(ChatDialog::Settings(s)) => Some((
            s.title.read(cx).content.to_string(),
            s.description.read(cx).content.to_string(),
            s.notice.clone(),
        )),
        _ => None,
    })
}

fn info(title: Option<&str>, description: Option<&str>) -> ChatChange {
    ChatChange::Info {
        title: title.map(Into::into),
        description: description.map(Into::into),
    }
}

fn sent(change: ChatChange) -> Command {
    let chat = chat_g();
    Command::ChangeChat { chat, change }
}

fn answered(change: ChatChange, outcome: ChangeOutcome) -> ClientEvent {
    let chat = chat_g();
    ClientEvent::ChatChanged {
        chat,
        change,
        outcome,
    }
}

#[gpui::test]
fn a_chat_without_rights_offers_neither_settings_nor_leaving(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_info(&h, cx);
    assert!(shown(cx, "info-tile-sound"));
    assert!(!shown(cx, "info-tile-settings"));
    assert!(!shown(cx, "info-tile-leave"));
}

#[gpui::test]
fn saving_sends_only_what_changed_and_an_accepted_save_closes_the_dialog(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_admin_info(&h, cx);
    click(cx, "info-tile-settings");
    assert_eq!(
        settings(&h, cx),
        Some(("Команда".into(), "О чате".into(), None))
    );
    click(cx, "chat-settings-save");
    assert!(h.commands().is_empty(), "nothing changed");
    type_settings(&h, cx, Some(" Новая "), None);
    cx.simulate_keystrokes("enter");
    assert!(h.commands().is_empty(), "Enter does not save");
    click(cx, "chat-settings-save");
    let change = info(Some("Новая"), None);
    assert_eq!(h.commands(), [sent(change.clone())]);
    click(cx, "chat-settings-save");
    assert!(h.commands().is_empty(), "one request at a time");
    h.feed(
        cx,
        [
            described("Новая", "О чате"),
            answered(change, ChangeOutcome::Accepted),
        ],
    );
    assert_eq!(settings(&h, cx), None);
    assert_eq!(toast(&h, cx), None);
    assert!(info_open(&h, cx));

    h.commands();
    click(cx, "info-tile-settings");
    type_settings(&h, cx, None, Some(""));
    click(cx, "chat-settings-save");
    assert_eq!(h.commands(), [sent(info(None, Some("")))]);
    h.feed(
        cx,
        [
            described(" С пробелами ", "О чате"),
            answered(info(None, Some("")), ChangeOutcome::Accepted),
        ],
    );
    h.commands();
    click(cx, "info-tile-settings");
    click(cx, "chat-settings-save");
    assert!(h.commands().is_empty(), "an untouched title is no change");
}

#[gpui::test]
fn settings_that_are_not_valid_cannot_be_saved(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_admin_info(&h, cx);
    click(cx, "info-tile-settings");
    let long_title = "я".repeat(250) + " ";
    let long_description = "я".repeat(501);
    for (title, description) in [
        ("  ", "О чате"),
        (long_title.as_str(), "О чате"),
        ("Команда", long_description.as_str()),
    ] {
        type_settings(&h, cx, Some(title), Some(description));
        click(cx, "chat-settings-save");
        assert!(h.commands().is_empty());
    }
    type_settings(&h, cx, Some(&"я".repeat(250)), Some(&"я".repeat(500)));
    click(cx, "chat-settings-save");
    assert_eq!(h.commands().len(), 1, "the limits themselves are valid");
}

#[gpui::test]
fn a_save_that_did_not_work_keeps_the_dialog_and_what_was_typed(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_admin_info(&h, cx);
    click(cx, "info-tile-settings");
    type_settings(&h, cx, Some("Новая"), None);
    let change = info(Some("Новая"), None);
    for (outcome, notice) in [
        (
            ChangeOutcome::Refused("нет прав".into()),
            "Настройки чата: не выполнено. нет прав",
        ),
        (
            ChangeOutcome::Unknown,
            "Настройки чата: результат неизвестен, ответ не получен",
        ),
    ] {
        click(cx, "chat-settings-save");
        assert_eq!(h.commands(), [sent(change.clone())]);
        h.feed(
            cx,
            [
                described("Чужая", "Чужое"),
                answered(change.clone(), outcome),
            ],
        );
        assert!(h.commands().is_empty(), "nothing is sent by itself");
        assert_eq!(
            settings(&h, cx),
            Some(("Новая".into(), "О чате".into(), Some(notice.into())))
        );
    }
    h.feed(cx, [ClientEvent::ChatsReplaced(vec![])]);
    assert_eq!(settings(&h, cx), None, "the chat is gone");
    assert!(!info_open(&h, cx));
}

#[gpui::test]
fn cancel_and_escape_close_the_dialogs_and_send_nothing(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_admin_info(&h, cx);
    for (tile, cancel) in [
        ("info-tile-settings", "chat-settings-cancel"),
        ("info-tile-leave", "leave-stay"),
    ] {
        for by_key in [false, true] {
            click(cx, tile);
            assert!(h.desktop.read_with(cx, |d, _| d.chat_dialog().is_some()));
            if by_key {
                cx.simulate_keystrokes("escape");
            } else {
                click(cx, cancel);
            }
            assert!(h.desktop.read_with(cx, |d, _| d.chat_dialog().is_none()));
            assert!(info_open(&h, cx), "only the dialog closes");
        }
    }
    assert!(h.commands().is_empty());
}

#[gpui::test]
fn leaving_is_asked_first_and_closes_the_chat_with_its_draft(cx: &mut TestAppContext) {
    leave_with_a_draft(cx, true);
}

#[gpui::test]
fn a_chat_that_goes_before_the_leave_is_confirmed_takes_its_draft_too(cx: &mut TestAppContext) {
    leave_with_a_draft(cx, false);
}

fn leave_with_a_draft(cx: &mut TestAppContext, still_listed: bool) {
    let (h, cx) = harness(cx);
    open_admin_info(&h, cx);
    let input = h.desktop.read_with(cx, |d, _| d.composer_input().clone());
    input.update(cx, |input, cx| input.set_text("черновик", cx));
    writes(&h);
    click(cx, "info-tile-leave");
    assert!(shown(cx, "leave-dialog"));
    assert!(writes(&h).is_empty(), "the tile sends nothing");
    click(cx, "leave-confirm");
    let left = |c: &Command| matches!(c, Command::ChangeChat { .. });
    let sent_now: Vec<_> = writes(&h).into_iter().filter(left).collect();
    assert_eq!(sent_now, [sent(ChatChange::Leave)]);

    if !still_listed {
        h.feed(cx, [ClientEvent::ChatsReplaced(vec![])]);
    }
    h.feed(cx, [answered(ChatChange::Leave, ChangeOutcome::Accepted)]);
    assert!(!info_open(&h, cx));
    assert_eq!(composer_text(&h, cx), "");
    h.store.read_with(cx, |s, _| {
        assert_eq!(s.selected(), None);
        assert!(s.draft(&chat_g()).is_none());
        assert_eq!(s.chat(&chat_g()).is_some(), still_listed);
    });
    type_search(cx, "ко");
    pass(cx, Duration::from_secs(1));
    let searched = |c: &Command| matches!(c, Command::Search { .. });
    assert!(
        h.commands().iter().any(searched),
        "the keyboard still reaches the window"
    );
}

#[gpui::test]
fn a_chat_gone_before_the_answer_to_a_leave_closes_with_its_panel(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_admin_info(&h, cx);
    click(cx, "info-tile-leave");
    click(cx, "leave-confirm");
    h.feed(
        cx,
        [
            ClientEvent::ChatsReplaced(vec![]),
            answered(ChatChange::Leave, ChangeOutcome::Unknown),
        ],
    );
    assert!(!info_open(&h, cx));
    assert!(h.store.read_with(cx, |s, _| s.selected().is_none()));
    let again = writes(&h);
    assert_eq!(again, [sent(ChatChange::Leave)], "sent once");
}

/// A click on a notification opens another chat under the dialog.
#[gpui::test]
fn the_dialogs_close_when_another_chat_opens(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_admin_info(&h, cx);
    for tile in ["info-tile-settings", "info-tile-leave"] {
        let ClientEvent::ChatsReplaced(mut chats) = described("Команда", "О чате")
        else {
            unreachable!()
        };
        chats.push(chat("other", ChatKind::Group, "Другой", Some(2)));
        h.feed(cx, [ClientEvent::ChatsReplaced(chats)]);
        click(cx, tile);
        assert!(h.desktop.read_with(cx, |d, _| d.chat_dialog().is_some()));
        let select = |h: &Harness, cx: &mut VisualTestContext, chat: ChatId| {
            h.store.update(cx, |s, cx| s.select(chat, cx));
            cx.run_until_parked();
        };
        select(&h, cx, ChatId("other".into()));
        assert!(h.desktop.read_with(cx, |d, _| d.chat_dialog().is_none()));
        select(&h, cx, chat_g());
        click(cx, "chat-header");
    }
}

#[gpui::test]
fn offline_the_tiles_open_nothing(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_admin_info(&h, cx);
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Offline)]);
    for tile in ["info-tile-settings", "info-tile-leave"] {
        click(cx, tile);
        assert!(h.desktop.read_with(cx, |d, _| d.chat_dialog().is_none()));
    }
}

#[gpui::test]
fn a_leave_that_did_not_work_is_told_and_leaves_the_panel_open(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_admin_info(&h, cx);
    for (outcome, notice) in [
        (
            ChangeOutcome::Refused("нет прав".into()),
            "Выход из чата: не выполнено. нет прав",
        ),
        (
            ChangeOutcome::Unknown,
            "Выход из чата: результат неизвестен, ответ не получен",
        ),
    ] {
        click(cx, "info-tile-leave");
        click(cx, "leave-confirm");
        assert_eq!(h.commands(), [sent(ChatChange::Leave)]);
        h.feed(cx, [answered(ChatChange::Leave, outcome)]);
        assert_eq!(toast(&h, cx).as_deref(), Some(notice));
        assert!(info_open(&h, cx));
        assert!(h.desktop.read_with(cx, |d, _| d.chat_dialog().is_none()));
        assert!(h.commands().is_empty());
    }
}
