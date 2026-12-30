//! The running meeting of a chat lives in the engine only and is on every summary it sends out.

use super::*;

fn link() -> MeetingLink {
    MeetingLink::parse("https://telemost.yandex.ru/j/4711").unwrap()
}

fn row(chat_id: &str, meeting: Option<MeetingLink>) -> ChatSummary {
    ChatSummary {
        meeting,
        ..chat(chat_id, Some(1), None)
    }
}

/// The meeting on the next update of the row `a`.
fn updated(h: &Harness) -> Option<MeetingLink> {
    match h.next(
        "row update",
        |e| matches!(e, ClientEvent::ChatUpdated(c) if c.id.0 == "a"),
    ) {
        ClientEvent::ChatUpdated(row) => row.meeting,
        _ => unreachable!(),
    }
}

#[test]
fn a_meeting_outlives_the_updates_of_its_row_and_ends_with_the_entry_that_drops_it() {
    let h = start(
        |s, _| s.chats = vec![row("a", Some(link())), row("b", None)],
        50,
    );
    h.next("the list with the meeting", |e| {
        matches!(e, ClientEvent::ChatsReplaced(chats)
            if chats.iter().filter_map(|c| c.meeting.as_ref()).eq([&link()]))
    });
    h.online();
    // A message updates the row from the cache, which does not know the meeting.
    h.fake.push(LiveEvent::MessageUpserted(msg("a", 2, "x")));
    assert_eq!(updated(&h), Some(link()));
    h.fake.push(LiveEvent::ChatChanged(row("a", None)));
    assert_eq!(updated(&h), None);
    h.fake.push(LiveEvent::MessageUpserted(msg("a", 3, "y")));
    assert_eq!(updated(&h), None);
    h.fake.push(LiveEvent::ChatChanged(row("a", Some(link()))));
    assert_eq!(updated(&h), Some(link()));
}

#[test]
fn a_meeting_is_not_written_to_the_cache() {
    let mut cache = Cache::open_in_memory().unwrap();
    cache.replace_chats(&[row("a", Some(link()))]).unwrap();
    assert_eq!(cache.chats().unwrap(), [row("a", None)]);
}
