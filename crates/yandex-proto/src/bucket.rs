//! Closed registry bucket writes and their versioned `get_buckets` records.
//!
//! A bucket is a named, versioned record of the account's settings. The registry reads all of
//! them with `get_buckets` (a read, see [`crate::request::ReadRequest::GetBuckets`]) and writes
//! one with `set_bucket`. [`BucketWrite`] is the only way to build a `set_bucket`: each variant
//! fixes its bucket name, and the name is not a parameter, so no other bucket (the account's
//! `preferences` or its folders) can be expressed. [`SET_BUCKET_METHODS`] lists the
//! one wire method it can produce; it is disjoint from [`crate::request::ALLOWED_METHODS`] and
//! [`crate::manage::MANAGE_METHODS`], so a bucket write cannot be built through either.
//!
//! The write is CSRF-guarded and sent at most once ([`crate::registry::RegistryClient::write_bucket`]).
//! The reader keeps the one record it is asked for and drops every other bucket unread: their
//! values are the account's data and appear in no output, field or log line.

use std::collections::BTreeMap;
use std::fmt;

use serde_json::{Value as Json, json};
use unicode_properties::UnicodeEmoji;
use unicode_segmentation::UnicodeSegmentation;

use crate::error::ProtoError;
use crate::manage::ManageError;
use crate::wire::{SAVED_STATUS_LIMIT, WireSavedStatus, parse_saved_statuses};
use crate::write::{Availability, Notifications};

/// Every wire method [`BucketWrite`] can put on the wire.
pub const SET_BUCKET_METHODS: [&str; 1] = ["set_bucket"];

/// The bucket that holds the account's muted chats, keyed by chat id.
const CHAT_MUTINGS: &str = "chat_mutings";
const CUSTOM_STATUSES: &str = "custom_user_statuses";

/// The longest text of a saved status, in `char`s (the web client's form limit).
pub const SAVED_STATUS_TEXT: usize = 75;

/// The registry replaces this entire list. Only a complete, valid list can enter a write.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomStatuses(Vec<WireSavedStatus>);

impl TryFrom<Vec<WireSavedStatus>> for CustomStatuses {
    type Error = ProtoError;

    fn try_from(entries: Vec<WireSavedStatus>) -> Result<Self, Self::Error> {
        if entries.len() > SAVED_STATUS_LIMIT {
            return Err(ProtoError::Protocol("too many saved statuses".into()));
        }
        for entry in &entries {
            Self::validate_entry(entry)?;
        }
        Ok(Self(entries))
    }
}

impl CustomStatuses {
    /// Also used before opening a connection for a probe edit.
    pub fn validate_entry(entry: &WireSavedStatus) -> Result<(), ProtoError> {
        let text = &entry.custom.text;
        if text.trim().is_empty()
            || text.chars().nth(SAVED_STATUS_TEXT).is_some()
            || text.contains(['\r', '\n'])
        {
            return Err(ProtoError::Protocol("invalid saved status text".into()));
        }
        if !usable_emoji(&entry.custom.emoji) {
            return Err(ProtoError::Protocol("invalid saved status emoji".into()));
        }
        Ok(())
    }
}

fn usable_emoji(emoji: &str) -> bool {
    let Some(first) = emoji.chars().next() else {
        return false;
    };
    if !first.is_emoji_char() || emoji.graphemes(true).next() != Some(emoji) {
        return false;
    }
    match first {
        '#' | '*' | '0'..='9' => emoji.ends_with('\u{20e3}'),
        '\u{1f1e6}'..='\u{1f1ff}' => emoji
            .chars()
            .nth(1)
            .is_some_and(|c| matches!(c, '\u{1f1e6}'..='\u{1f1ff}')),
        _ => !first.is_emoji_component() && !emoji.ends_with('\u{200d}'),
    }
}

fn saved_entry(entry: &WireSavedStatus) -> Json {
    let availability = match entry.availability {
        Availability::Default => 0,
        Availability::Away => 1,
        Availability::Busy => 2,
        Availability::DoNotDisturb => 3,
    };
    let mode = match entry.notifications {
        Notifications::Enabled => 0,
        Notifications::Disabled => 1,
    };
    json!({"text": entry.custom.text, "emoji": entry.custom.emoji,
           "availability": availability, "notification_mode": mode})
}

/// Unlike the display reader, a read for editing must not drop malformed entries or unknown
/// fields: a subsequent whole-list write would delete them. Never guess a missing version.
pub fn saved_status_snapshot(data: &Json) -> Result<(u64, Vec<WireSavedStatus>), ProtoError> {
    let invalid = || ProtoError::Protocol("incomplete saved status record".into());
    let mut records = data["buckets"]
        .as_array()
        .ok_or_else(invalid)?
        .iter()
        .filter(|record| record["bucket_name"] == CUSTOM_STATUSES);
    let record = records.next().ok_or_else(invalid)?;
    let version = record["version"].as_u64().ok_or_else(invalid)?;
    let value = &record["bucket_value"];
    if records.next().is_some() || value.as_object().is_none_or(|map| map.len() != 1) {
        return Err(invalid());
    }
    let raw = value["statuses"].as_array().ok_or_else(invalid)?;
    let parsed = parse_saved_statuses(data)?;
    // The display reader requires all four known fields; a fifth would be lost on write.
    if parsed.skipped != 0
        || raw
            .iter()
            .any(|entry| entry.as_object().is_none_or(|map| map.len() != 4))
    {
        return Err(invalid());
    }
    Ok((version, parsed.statuses))
}

/// A version refusal terminates the edit. The caller may refresh the list but not reapply it.
#[derive(Debug, thiserror::Error)]
pub enum SavedStatusError {
    #[error("saved status list changed (object_version_is_mismatch)")]
    ListChanged,
    #[error(transparent)]
    Write(ManageError),
}

impl From<ManageError> for SavedStatusError {
    fn from(error: ManageError) -> Self {
        if matches!(&error, ManageError::Rejected(ProtoError::Protocol(message))
            if message == "set_bucket failed: object_version_is_mismatch")
        {
            Self::ListChanged
        } else {
            Self::Write(error)
        }
    }
}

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
    /// Replaces only the saved statuses, conditional on the version read before the edit.
    CustomStatuses {
        statuses: CustomStatuses,
        version: u64,
    },
}

impl BucketWrite {
    pub fn method(&self) -> &'static str {
        match self {
            Self::ChatMuting { .. } | Self::CustomStatuses { .. } => SET_BUCKET_METHODS[0],
        }
    }

    /// The bucket this variant writes.
    pub fn bucket_name(&self) -> &'static str {
        match self {
            Self::ChatMuting { .. } => CHAT_MUTINGS,
            Self::CustomStatuses { .. } => CUSTOM_STATUSES,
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
            Self::CustomStatuses { statuses, version } => {
                let entries = statuses.0.iter().map(saved_entry).collect();
                (json!({"statuses": Json::Array(entries)}), version)
            }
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

    fn saved(text: &str, emoji: &str) -> WireSavedStatus {
        WireSavedStatus {
            availability: Availability::Away,
            notifications: Notifications::Disabled,
            custom: crate::write::CustomStatus {
                text: text.into(),
                emoji: emoji.into(),
            },
        }
    }

    #[test]
    fn saved_statuses_write_the_whole_list_and_its_read_version_only() {
        let emoji = "\u{1f469}\u{200d}\u{1f4bb}";
        let write = BucketWrite::CustomStatuses {
            statuses: CustomStatuses::try_from(vec![saved("preferences", emoji)]).unwrap(),
            version: 17,
        };
        assert_eq!(write.method(), "set_bucket");
        assert_eq!(
            body(&write),
            json!({"method":"set_bucket","params":{
                "bucket_name":"custom_user_statuses","version":17,
                "bucket_value":{"statuses":[{"text":"preferences","emoji":emoji,
                    "availability":1,"notification_mode":1}]}
            }})
        );
        let debug = format!("{write:?}");
        assert!(!debug.contains("preferences") && !debug.contains(emoji));
        let empty = BucketWrite::CustomStatuses {
            statuses: CustomStatuses::try_from(vec![]).unwrap(),
            version: 18,
        };
        assert_eq!(
            body(&empty)["params"]["bucket_value"],
            json!({"statuses":[]})
        );
    }

    #[test]
    fn saved_statuses_require_usable_entries_and_at_most_five() {
        let entry = saved(&"я".repeat(75), "\u{2615}");
        assert!(CustomStatuses::try_from(vec![entry.clone(); 5]).is_ok());
        assert!(CustomStatuses::try_from(vec![entry; 6]).is_err());
        for invalid in [
            saved(" \t", "\u{2615}"),
            saved(&"я".repeat(76), "\u{2615}"),
            saved("text", ""),
            saved("text", " "),
            saved("text", "x"),
            saved("text", "\u{2615}\u{2615}"),
        ] {
            assert!(CustomStatuses::try_from(vec![invalid]).is_err());
        }
    }

    #[test]
    fn a_partial_or_ambiguous_read_cannot_replace_the_saved_list() {
        let record = json!({"bucket_name":"custom_user_statuses","version":9,
            "bucket_value":{"statuses":[{"text":"keep","emoji":"\u{2615}",
                "availability":2,"notification_mode":0}]}});
        let mut data = json!({"buckets":[record]});
        let (version, entries) = saved_status_snapshot(&data).unwrap();
        assert_eq!(version, 9);
        assert_eq!(entries[0].custom.text, "keep");
        assert!(saved_status_snapshot(&json!({"buckets":[record,record]})).is_err());
        assert!(saved_status_snapshot(&json!({"buckets":[]})).is_err());
        for path in [
            "/buckets/0/version",
            "/buckets/0/bucket_value/statuses",
            "/buckets/0/bucket_value/statuses/0/availability",
        ] {
            let mut bad = data.clone();
            *bad.pointer_mut(path).unwrap() = Json::Null;
            assert!(saved_status_snapshot(&bad).is_err());
        }
        data["buckets"][0]["bucket_value"]["statuses"][0]["extra"] = json!(true);
        assert!(saved_status_snapshot(&data).is_err());
    }

    #[test]
    fn a_version_conflict_drops_the_edit_instead_of_retrying_it() {
        let conflict =
            || ProtoError::Protocol("set_bucket failed: object_version_is_mismatch".into());
        assert!(matches!(
            SavedStatusError::from(ManageError::Rejected(conflict())),
            SavedStatusError::ListChanged
        ));
        for error in [
            ManageError::Unknown(conflict()),
            ManageError::NotSent(conflict()),
            ManageError::Rejected(ProtoError::Protocol("set_bucket failed: denied".into())),
        ] {
            assert!(matches!(
                SavedStatusError::from(error),
                SavedStatusError::Write(_)
            ));
        }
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
        // The bucket read stays on the read side.
        assert!(ALLOWED_METHODS.contains(&"get_buckets"));
    }

    #[test]
    fn no_variant_takes_a_bucket_name() {
        // Even a chat id spelling another bucket's name cannot select it.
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
