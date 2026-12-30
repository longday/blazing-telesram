//! The controls of the info panel that change the chat (`restructure-chat-info-panel`).

use super::*;
use bt_chat_core::model::{ChangeOutcome, ChatChange};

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
            "Звук чата: изменение не применено. нет прав",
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
