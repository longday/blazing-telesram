//! The running meetings of the chats, in memory only.
//!
//! The server tells of them in two ways, a list of all chats and the entry of one chat, and the
//! answers arrive in any order. Every start of a list read and every entry gets the next number of
//! one clock, and the later number decides.

use crate::model::{ChatId, ChatSummary, MeetingLink};
use std::collections::HashMap;

#[derive(Default)]
pub(crate) struct Meetings {
    running: HashMap<ChatId, MeetingLink>,
    clock: u64,
    /// The start of the read whose list was taken last.
    listed: u64,
    /// The chats whose own entry is later than that list.
    told: HashMap<ChatId, u64>,
}

impl Meetings {
    /// A list read starts: the number to give back with its answer.
    pub fn read(&mut self) -> u64 {
        self.clock += 1;
        self.clock
    }

    /// The whole list of the read `read`.
    pub fn list(&mut self, chats: &[ChatSummary], read: u64) {
        if read < self.listed {
            return;
        }
        self.listed = read;
        self.told.retain(|_, at| *at > read);
        let told = &self.told;
        self.running.retain(|chat, _| told.contains_key(chat));
        for chat in chats.iter().filter(|chat| !told.contains_key(&chat.id)) {
            if let Some(meeting) = chat.meeting.clone() {
                self.running.insert(chat.id.clone(), meeting);
            }
        }
    }

    /// The entry of one chat, taken from a read or, with a number of its own, from a push.
    pub fn entry(&mut self, chat: &ChatSummary, read: u64) {
        if read
            < self
                .listed
                .max(self.told.get(&chat.id).copied().unwrap_or(0))
        {
            return;
        }
        self.told.insert(chat.id.clone(), read);
        match chat.meeting.clone() {
            Some(meeting) => self.running.insert(chat.id.clone(), meeting),
            None => self.running.remove(&chat.id),
        };
    }

    pub fn runs(&self, chat: &ChatId) -> bool {
        self.running.contains_key(chat)
    }

    /// Puts the meetings on summaries on their way out: most come from the cache, which has none.
    pub fn mark(&self, chats: &mut [ChatSummary]) {
        for chat in chats {
            chat.meeting = self.running.get(&chat.id).cloned();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::chat;

    fn row(id: &str, runs: bool) -> ChatSummary {
        ChatSummary {
            meeting: runs.then(|| MeetingLink::parse("https://telemost.yandex.ru/j/1").unwrap()),
            ..chat(id, None, None)
        }
    }

    fn runs(meetings: &Meetings, id: &str) -> bool {
        meetings.runs(&ChatId(id.into()))
    }

    fn push(meetings: &mut Meetings, id: &str, runs: bool) {
        let at = meetings.read();
        meetings.entry(&row(id, runs), at);
    }

    #[test]
    fn a_later_list_decides_about_every_chat() {
        let mut meetings = Meetings::default();
        push(&mut meetings, "a", true);
        let read = meetings.read();
        meetings.list(&[row("a", false), row("b", true)], read);
        assert!(!runs(&meetings, "a") && runs(&meetings, "b"));
        let read = meetings.read();
        meetings.list(&[], read);
        assert!(!runs(&meetings, "b"), "a chat that left the list");
    }

    #[test]
    fn a_push_between_two_reads_outlives_the_first_answer_whatever_the_order() {
        let mut meetings = Meetings::default();
        push(&mut meetings, "a", true);
        let old = meetings.read();
        push(&mut meetings, "a", false);
        let new = meetings.read();
        meetings.list(&[row("a", true)], old);
        assert!(!runs(&meetings, "a"), "the second read may still fail");
        meetings.list(&[row("a", false), row("b", true)], new);
        meetings.list(&[row("a", true)], old);
        assert!(!runs(&meetings, "a") && runs(&meetings, "b"));
    }

    #[test]
    fn an_entry_of_a_read_yields_to_what_came_after_its_start() {
        let mut meetings = Meetings::default();
        push(&mut meetings, "a", true);
        let read = meetings.read();
        meetings.entry(&row("a", false), read);
        assert!(
            !runs(&meetings, "a"),
            "a missed end is found by a later read"
        );
        let read = meetings.read();
        push(&mut meetings, "a", true);
        meetings.entry(&row("a", false), read);
        assert!(runs(&meetings, "a"));
        let (old, new) = (meetings.read(), meetings.read());
        meetings.list(&[row("a", false)], new);
        meetings.entry(&row("a", true), old);
        assert!(!runs(&meetings, "a"));
    }
}
