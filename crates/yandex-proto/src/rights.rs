//! What the account may do in one thread (or chat), as the server states it.

use serde_json::Value as Json;

/// The rights this client reads; the server's list has more.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Rights {
    /// The account may subscribe to the thread.
    pub join: bool,
    /// The account may unsubscribe from the thread.
    pub leave: bool,
    pub write: bool,
    /// The account may discuss the messages of the chat in threads.
    pub write_to_thread: bool,
}

impl Rights {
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
            write_to_thread: names.contains(&"write_to_thread"),
        })
    }
}

/// The rights in the `data` of a successful `join_to_thread` or `leave_thread`: the account's
/// relation to the thread after the change. `None` when the answer does not say.
pub fn parse_member_rights(data: &Json) -> Option<Rights> {
    Rights::from_names(data.get("chat_member")?)
}
