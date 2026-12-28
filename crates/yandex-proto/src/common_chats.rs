//! Common chats from the registry's `get_chats_info` read.

use serde_json::Value;

use crate::ProtoError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommonChat {
    pub chat: String,
    pub title: Option<String>,
    pub avatar: Option<String>,
}

/// Decode the registry `data` object in server order. Only the id is required;
/// an unrecognised envelope is not evidence that two people share no chats.
pub fn parse_common_chats(data: &Value) -> Result<Vec<CommonChat>, ProtoError> {
    let chats = data["chats"]
        .as_array()
        .ok_or_else(|| ProtoError::Protocol("get_chats_info: expected chats array".into()))?;
    Ok(chats
        .iter()
        .filter_map(|row| {
            let text = |key: &str| {
                row[key]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
            };
            Some(CommonChat {
                chat: text("chat_id")?,
                title: text("name"),
                avatar: text("avatar_id"),
            })
        })
        .collect())
}
