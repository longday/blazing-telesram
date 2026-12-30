//! What the account may do in one thread (or chat), as the server states it.

use serde_json::Value as Json;

/// The rights this client reads; the server's list has more.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Rights {
    /// The account may subscribe to the thread.
    pub join: bool,
    /// The account may leave the chat, or unsubscribe from the thread.
    pub leave: bool,
    pub write: bool,
    /// The account may change the chat's settings (title, description).
    pub change: bool,
    /// The account may discuss the messages of the chat in threads.
    pub write_to_thread: bool,
}

impl Rights {
    /// From the integer `MyRole.Rights` of a chat or thread list entry. The bits follow the order
    /// of the web client's right list.
    pub fn from_mask(mask: i64) -> Self {
        let has = |bit: u32| mask & (1 << bit) != 0;
        Self {
            join: has(0),
            leave: has(1),
            write: has(3),
            change: has(4),
            write_to_thread: has(15),
        }
    }

    /// From the `rights` names of a registry relation or chat record. `None` when there is no
    /// such list or it holds something other than names.
    fn from_names(record: &Json) -> Option<Self> {
        let names = record
            .get("rights")?
            .as_array()?
            .iter()
            .map(Json::as_str)
            .collect::<Option<Vec<_>>>()?;
        Some(Self {
            join: names.contains(&"join"),
            leave: names.contains(&"leave"),
            write: names.contains(&"write"),
            change: names.contains(&"change"),
            write_to_thread: names.contains(&"write_to_thread"),
        })
    }
}

/// The rights in the `data` of a successful `join_to_thread` or `leave_thread` (the relation is
/// under `chat_member`) or `leave` (`data` is the relation): the account's relation to the thread
/// or chat after the change. `None` when the answer does not say.
pub fn parse_member_rights(data: &Json) -> Option<Rights> {
    Rights::from_names(data.get("chat_member").unwrap_or(data))
}

/// The rights in the `data` of the one-chat `get_chats_info` read of `chat`: the relation of the
/// first record, as `relations` or `chat_member`, or the names on the record itself (the form
/// `create_chat` and `search` answer with). `None` when the record does not say or is of
/// another chat.
pub fn parse_chat_rights(data: &Json, chat: &str) -> Option<Rights> {
    let record = data.get("chats")?.get(0)?;
    let id = record.get("chat_id").and_then(Json::as_str);
    if id.is_some_and(|id| id != chat) {
        return None;
    }
    ["relations", "chat_member"]
        .iter()
        .find_map(|key| Rights::from_names(record.get(key)?))
        .or_else(|| Rights::from_names(record))
}
