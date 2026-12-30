//! Shared builders for unit tests.

use crate::model::*;

pub fn chat(id: &str, last: Option<MessageTs>, pinned: Option<u32>) -> ChatSummary {
    ChatSummary {
        id: ChatId(id.into()),
        kind: ChatKind::Group,
        title: format!("chat {id}"),
        avatar: None,
        last_message: last.map(|timestamp| MessagePreview {
            author: None,
            text: "x".into(),
            timestamp,
        }),
        unread: 0,
        muted: false,
        pinned_rank: pinned,
        partner: None,
        pinned_message: None,
        pin_action_ts: None,
        description: None,
        rights: Default::default(),
        meeting: None,
    }
}

pub fn msg(chat: &str, ts: MessageTs, text: &str) -> Message {
    Message {
        chat: ChatId(chat.into()),
        timestamp: ts,
        author: UserId("u".into()),
        author_name: None,
        author_avatar: None,
        outgoing: false,
        body: MessageBody::Text(text.into()),
        edited: false,
        reply_to: None,
        forwarded_from: None,
        delivery: Delivery::Sent,
        reactions: Default::default(),
        important: false,
        seq: None,
        thread: None,
    }
}

pub fn saved_status() -> SavedStatus {
    SavedStatus {
        availability: Availability::Away,
        notifications: Notifications::Disabled,
        custom: CustomStatus {
            text: "SENTINEL-TEXT".into(),
            emoji: "SENTINEL-EMOJI".into(),
        },
    }
}

pub fn own_status(availability: Availability, set_at: i64) -> OwnStatus {
    OwnStatus {
        change: StatusChange::builtin(availability, None),
        set_at: Some(set_at),
    }
}

pub fn id(chat: &str) -> ChatId {
    ChatId(chat.into())
}

pub fn message_hit(chat: &str, timestamp: MessageTs, text: &str) -> MessageHit {
    MessageHit {
        chat: id(chat),
        chat_title: format!("chat {chat}"),
        timestamp,
        author_name: Some("Sender".into()),
        text: text.into(),
    }
}

pub fn media_file(timestamp: MessageTs, name: &str) -> MediaListItem {
    MediaListItem::File {
        timestamp,
        author: Some("Sender".into()),
        media: MediaRef {
            id: format!("file-{timestamp}"),
            kind: MediaKind::File,
        },
        name: name.into(),
        size: 1024,
    }
}

pub fn reactor(guid: &str, code: i64, at: Option<MessageTs>) -> Reactor {
    Reactor {
        user: UserId(guid.into()),
        name: Some(format!("name {guid}")),
        avatar: None,
        code: crate::reactions::ReactionCode(code),
        at,
        me: false,
    }
}

pub fn common_chat(id: &str, title: &str) -> CommonChat {
    CommonChat {
        chat: ChatId(id.into()),
        title: title.into(),
        avatar: None,
    }
}

pub fn heartbeat(last_seen: i64) -> Presence {
    Presence::Online {
        last_seen,
        until: last_seen + 60_000_000,
    }
}

/// A card of `guid` with a name and nothing else, as a backend answers it.
pub fn user_card(guid: &str, name: &str) -> UserCard {
    UserCard {
        user: UserId(guid.into()),
        name: Some(name.into()),
        avatar: None,
        position: None,
        department: None,
        email: None,
        nickname: None,
        deleted: false,
        me: false,
    }
}

/// The group chat (synthetic uuid) that the threads of `thread` hang from.
pub const THREAD_PARENT: &str = "0/0/00000000-0000-4000-8000-000000000001";

/// The id of the thread of the message `1_700_000_000_000_000 + n` of `THREAD_PARENT`.
pub fn thread_id(n: i64) -> String {
    format!(
        "100/0/00000000-0000-4000-8000-000000000001_{}",
        1_700_000_000_000_000 + n
    )
}

/// A thread row of `thread_id(n)`: no parent message, not muted, the seen position the numbers
/// imply (`replies - unread`).
pub fn thread(n: i64, last_ts: MessageTs, replies: u32, unread: u32) -> ThreadSummary {
    ThreadSummary {
        id: ThreadId(thread_id(n)),
        parent_chat: ChatId(THREAD_PARENT.into()),
        parent_chat_title: "chat parent".into(),
        parent: None,
        replies,
        unread,
        last_ts,
        last_seen_seq: i64::from(replies) - i64::from(unread),
        muted: false,
    }
}
