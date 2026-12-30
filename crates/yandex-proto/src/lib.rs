//! Client for the Yandex Telemost web messenger protocol: reads, and a closed set of writes.

pub mod bootstrap;
pub mod bucket;
pub mod client;
pub mod common_chats;
pub mod error;
pub mod frame;
pub mod log;
pub mod manage;
pub mod media;
pub mod media_list;
mod net;
pub mod presence;
pub mod registry;
pub mod request;
pub mod rights;
pub mod runtime;
pub mod search;
pub mod session;
#[cfg(test)]
mod test_log;
pub mod wire;
pub mod write;
pub mod ws;
pub mod xiva;

pub use bucket::{
    BucketWrite, ChatMuting, ChatMutings, CustomStatuses, SAVED_STATUS_TEXT, SET_BUCKET_METHODS,
    SavedStatusError, parse_chat_mutings, saved_status_snapshot,
};
pub use client::{ChatInfoWritten, ChatLeft, Client, ClientConfig, MuteWritten};
pub use error::ProtoError;
pub use manage::{
    CreatedChat, MANAGE_METHODS, MAX_CHAT_DESCRIPTION, MAX_CHAT_TITLE, ManageError, ManageRequest,
    check_chat_texts, created_chat_id, parse_created_chat,
};
pub use net::HttpSettings;
