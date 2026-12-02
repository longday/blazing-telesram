//! The closed write of one registry bucket, and the reader of its record in `get_buckets`.
//!
//! A bucket is a named, versioned record of the account's settings. The registry reads all of
//! them with `get_buckets` (a read, see [`crate::request::ReadRequest::GetBuckets`]) and writes
//! one with `set_bucket`. [`BucketWrite`] is the only way to build a `set_bucket`: each variant
//! fixes its bucket name, and the name is not a parameter, so no other bucket (the account's
//! `preferences`, its folders, its statuses) can be expressed. [`SET_BUCKET_METHODS`] lists the
//! one wire method it can produce; it is disjoint from [`crate::request::ALLOWED_METHODS`] and
//! [`crate::manage::MANAGE_METHODS`], so a bucket write cannot be built through either.
//!
//! The write is CSRF-guarded and sent at most once ([`crate::registry::RegistryClient::write_bucket`]).
//! The reader keeps the one record it is asked for and drops every other bucket unread: their
//! values are the account's data and appear in no output, field or log line.

use std::collections::BTreeMap;
use std::fmt;

use serde_json::{Value as Json, json};

use crate::error::ProtoError;

/// Every wire method [`BucketWrite`] can put on the wire.
pub const SET_BUCKET_METHODS: [&str; 1] = ["set_bucket"];

/// The bucket that holds the account's muted chats, keyed by chat id.
const CHAT_MUTINGS: &str = "chat_mutings";

/// One write of one bucket. Each variant names its bucket itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BucketWrite {
    /// Sets the mute of one chat in `chat_mutings`. The body carries only that chat's key (the
    /// server merges by key: other chats' entries are not sent) and `version`, the version of
    /// the bucket the caller read. `mute_mentions` is the chat's existing value, kept so that a
    /// mention-only mute set in another session is not cleared.
    ChatMuting {
        chat: String,
        muted: bool,
        mute_mentions: bool,
        version: u64,
    },
}

impl BucketWrite {
    pub fn method(&self) -> &'static str {
        match self {
            Self::ChatMuting { .. } => SET_BUCKET_METHODS[0],
        }
    }

    /// The bucket this variant writes.
    pub fn bucket_name(&self) -> &'static str {
        match self {
            Self::ChatMuting { .. } => CHAT_MUTINGS,
        }
    }

    /// Value of the multipart field `request`.
    pub(crate) fn registry_body(&self) -> String {
        let (value, version) = match self {
            Self::ChatMuting {
                chat,
                muted,
                mute_mentions,
                version,
            } => (
                json!({ chat: { "mute": muted, "mute_mentions": mute_mentions } }),
                version,
            ),
        };
        json!({
            "method": self.method(),
            "params": {
                "bucket_name": self.bucket_name(),
                "bucket_value": value,
                "version": version,
            },
        })
        .to_string()
    }
}

/// The mute of one chat as the bucket holds it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ChatMuting {
    pub mute: bool,
    pub mute_mentions: bool,
}

/// The record `chat_mutings` of a `get_buckets` reply: its version and one [`ChatMuting`] per
/// chat. Its `Debug` shows the version and the number of entries, never a chat id.
#[derive(Clone, PartialEq, Eq)]
pub struct ChatMutings {
    version: u64,
    chats: BTreeMap<String, ChatMuting>,
}

impl ChatMutings {
    /// The version of the bucket as read: the `version` of the write built from it.
    pub fn version(&self) -> u64 {
        self.version
    }

    /// How many chats the bucket has an entry for.
    pub fn entry_count(&self) -> usize {
        self.chats.len()
    }

    /// The entry of `chat`, `None` when the bucket has none.
    pub fn get(&self, chat: &str) -> Option<ChatMuting> {
        self.chats.get(chat).copied()
    }

    /// The write that sets `chat` to `muted` on top of this record: its version, and the chat's
    /// own `mute_mentions` (`false` for a chat with no entry).
    pub fn set(&self, chat: &str, muted: bool) -> BucketWrite {
        BucketWrite::ChatMuting {
            chat: chat.to_owned(),
            muted,
            mute_mentions: self.get(chat).is_some_and(|entry| entry.mute_mentions),
            version: self.version,
        }
    }
}

impl fmt::Debug for ChatMutings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ChatMutings")
            .field("version", &self.version)
            .field("entries", &self.chats.len())
            .finish()
    }
}

/// The `chat_mutings` record of a `get_buckets` reply (`data` = `{buckets: [...]}`) or of a
/// `set_bucket` reply, which carries the bucket in the same shape. A reply without the record,
/// or whose record has no integer `version` or no object `bucket_value`, is a protocol error:
/// nothing is guessed, so nothing is written on top of it. An entry that is not an object of
/// booleans reads as unmuted. Every other bucket is skipped without being looked into.
pub fn parse_chat_mutings(data: &Json) -> Result<ChatMutings, ProtoError> {
    let record = data
        .get("buckets")
        .and_then(Json::as_array)
        .and_then(|records| {
            records.iter().find(|record| {
                record.get("bucket_name").and_then(Json::as_str) == Some(CHAT_MUTINGS)
            })
        })
        .ok_or_else(|| ProtoError::Protocol("buckets reply has no chat_mutings record".into()))?;
    let version = record
        .get("version")
        .and_then(Json::as_u64)
        .ok_or_else(|| ProtoError::Protocol("chat_mutings record has no version".into()))?;
    let value = record
        .get("bucket_value")
        .and_then(Json::as_object)
        .ok_or_else(|| {
            ProtoError::Protocol("chat_mutings record has no bucket_value object".into())
        })?;
    let flag = |entry: &Json, key: &str| entry.get(key).and_then(Json::as_bool).unwrap_or(false);
    let chats = value
        .iter()
        .map(|(chat, entry)| {
            (
                chat.clone(),
                ChatMuting {
                    mute: flag(entry, "mute"),
                    mute_mentions: flag(entry, "mute_mentions"),
                },
            )
        })
        .collect();
    Ok(ChatMutings { version, chats })
}

#[cfg(test)]
mod tests {
    use serde_json::{Value as Json, json};

    use super::*;
    use crate::manage::MANAGE_METHODS;
    use crate::request::ALLOWED_METHODS;

    const CHAT: &str = "0/0/chat-a";

    fn body(write: &BucketWrite) -> Json {
        serde_json::from_str(&write.registry_body()).unwrap()
    }

    fn write(muted: bool, mute_mentions: bool) -> BucketWrite {
        BucketWrite::ChatMuting {
            chat: CHAT.into(),
            muted,
            mute_mentions,
            version: 41,
        }
    }

    /// A `get_buckets` reply: three buckets, the muting record keyed by chat id, sentinels in the
    /// buckets this module must never read.
    fn reply() -> Json {
        json!({"buckets": [
            {"bucket_name": "custom_user_statuses", "version": 7,
             "bucket_value": {"statuses": [{"text": "SENTINEL-STATUS", "emoji": "SENTINEL-EMOJI"}]}},
            {"bucket_name": "chat_mutings", "version": 41, "bucket_value": {
                "0/0/chat-a": {"mute": false, "mute_mentions": true},
                "0/0/chat-b": {"mute": true, "mute_mentions": false}}},
            {"bucket_name": "folders", "version": 3, "bucket_value": {"SENTINEL-FOLDER": []}},
        ]})
    }

    #[test]
    fn the_body_names_the_muting_bucket_and_only_the_chat_written() {
        for (muted, mentions) in [(true, false), (false, false), (true, true), (false, true)] {
            assert_eq!(
                body(&write(muted, mentions)),
                json!({"method": "set_bucket", "params": {
                    "bucket_name": "chat_mutings",
                    "bucket_value": {CHAT: {"mute": muted, "mute_mentions": mentions}},
                    "version": 41,
                }}),
                "muted {muted}, mentions {mentions}"
            );
        }
    }

    #[test]
    fn the_write_keeps_the_mentions_flag_of_the_chat_and_writes_false_for_a_new_chat() {
        let mutings = parse_chat_mutings(&reply()).unwrap();
        // chat-a is a mention-only mute in the reply: muting it keeps that flag.
        assert_eq!(mutings.set(CHAT, true), write(true, true));
        assert_eq!(mutings.set(CHAT, false), write(false, true));
        // A chat with no entry yet is written with `false`; only its own key is in the body.
        let fresh = body(&mutings.set("0/0/chat-new", true));
        assert_eq!(
            fresh["params"]["bucket_value"],
            json!({"0/0/chat-new": {"mute": true, "mute_mentions": false}})
        );
        assert_eq!(fresh["params"]["version"], 41);
    }

    #[test]
    fn the_closed_write_list_is_set_bucket_only_and_disjoint_from_the_other_lists() {
        assert_eq!(SET_BUCKET_METHODS, ["set_bucket"]);
        assert_eq!(write(true, false).method(), "set_bucket");
        for method in SET_BUCKET_METHODS {
            assert!(!ALLOWED_METHODS.contains(&method), "{method} is a read");
            assert!(
                !MANAGE_METHODS.contains(&method),
                "{method} is a manage call"
            );
        }
        // The read side holds reads only and the manage list is the creation pair.
        assert_eq!(ALLOWED_METHODS.len(), 10);
        assert!(ALLOWED_METHODS.contains(&"get_buckets"));
        assert_eq!(MANAGE_METHODS, ["create_chat", "create_private_chat"]);
    }

    #[test]
    fn no_variant_takes_a_bucket_name() {
        // Every variant of the write fixes its bucket: the one there is writes `chat_mutings`
        // whatever it carries, so no other bucket can be expressed.
        assert_eq!(write(true, false).bucket_name(), "chat_mutings");
        let body = body(&BucketWrite::ChatMuting {
            chat: "preferences".into(),
            muted: true,
            mute_mentions: false,
            version: 1,
        });
        assert_eq!(body["params"]["bucket_name"], "chat_mutings");
    }

    #[test]
    fn the_reader_returns_the_muting_record_and_nothing_of_the_other_buckets() {
        let mutings = parse_chat_mutings(&reply()).unwrap();
        assert_eq!(mutings.version(), 41);
        assert_eq!(mutings.entry_count(), 2);
        assert_eq!(
            mutings.get(CHAT),
            Some(ChatMuting {
                mute: false,
                mute_mentions: true
            })
        );
        assert_eq!(
            mutings.get("0/0/chat-b"),
            Some(ChatMuting {
                mute: true,
                mute_mentions: false
            })
        );
        assert_eq!(mutings.get("0/0/none"), None);
        // Nothing of the other buckets is in the value, and the Debug text names no chat.
        let shown = format!("{mutings:?}");
        for sentinel in ["SENTINEL", "chat-a", "chat-b"] {
            assert!(!shown.contains(sentinel), "{shown}");
        }
        assert!(shown.contains("41") && shown.contains('2'), "{shown}");
    }

    #[test]
    fn a_reply_without_the_muting_record_or_its_parts_is_an_error() {
        let named = |record: Json| json!({"buckets": [record]});
        let cases = [
            json!({"buckets": []}),
            json!({}),
            json!(null),
            named(json!({"bucket_name": "folders", "version": 1, "bucket_value": {}})),
            named(json!({"bucket_name": "chat_mutings", "bucket_value": {}})),
            named(json!({"bucket_name": "chat_mutings", "version": "1", "bucket_value": {}})),
            named(json!({"bucket_name": "chat_mutings", "version": 1})),
            named(json!({"bucket_name": "chat_mutings", "version": 1, "bucket_value": []})),
        ];
        for case in cases {
            let error = parse_chat_mutings(&case).unwrap_err();
            assert!(
                matches!(error, crate::error::ProtoError::Protocol(_)),
                "{case}: {error:?}"
            );
        }
    }

    #[test]
    fn an_entry_that_is_not_an_object_of_booleans_reads_as_unmuted() {
        let reply = json!({"buckets": [{"bucket_name": "chat_mutings", "version": 2, "bucket_value": {
            "a": {"mute": "yes"}, "b": 5, "c": {}}}]});
        let mutings = parse_chat_mutings(&reply).unwrap();
        assert_eq!(mutings.entry_count(), 3);
        for chat in ["a", "b", "c"] {
            assert_eq!(mutings.get(chat), Some(ChatMuting::default()), "{chat}");
        }
    }
}
