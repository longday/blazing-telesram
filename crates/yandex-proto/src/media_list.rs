//! Reply of the registry `get_media_messages` method: the files, links, pictures or important
//! messages of one chat, one page at a time (`add-chat-content-lists`). Not the avatar and file
//! transfer code of [`crate::media`].
//!
//! The reply is `{info, messages, metadata}`: `messages` holds history rows (`{ServerMessage}`,
//! the shape [`crate::wire::parse_history`] reads) oldest first, `metadata` is a parallel array
//! (`metadata[i]` belongs to `messages[i]`) that carries the addresses and previews of the links
//! tab, and `info.has_prev` says whether older items exist. Decoding is tolerant, as in
//! `wire.rs`: a row that cannot be used is skipped and counted, never an error, and unknown keys
//! are ignored. The page lists newest first.

use std::cmp::Reverse;

use serde_json::{Value as Json, json};

use crate::error::ProtoError;
use crate::request::MediaKind;
use crate::wire::{
    Micros, Relation, WireBody, WireFile, WireMessage, WireSender, parse_server_message,
};

/// One item of the files tab: a message that has a file, with the sender and the file's handle.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WireFileItem {
    /// Of the message (the forwarding one when the file is a forwarded original's).
    pub timestamp: Micros,
    /// The sender of the message.
    pub from: Option<WireSender>,
    /// `FileInfo`: the name, the size and `Id2`, the handle a download needs.
    pub file: WireFile,
    /// The file is the one of a forwarded or quoted original, not of the message's own body.
    pub forwarded: bool,
}

/// One item of the links tab: one address of a message (a message with three addresses gives
/// three items with the same timestamp).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WireLinkItem {
    pub timestamp: Micros,
    pub from: Option<WireSender>,
    /// As received (a `mailto:` prefix is kept).
    pub address: String,
    /// `preview.title` of the address; `None` when the reply has no usable preview. The preview's
    /// favicon URL is not carried: nothing in the app fetches it.
    pub title: Option<String>,
}

/// One item of a page; which variant occurs follows the [`MediaKind`] that was asked.
#[derive(Clone, Debug, PartialEq)]
pub enum MediaItem {
    File(WireFileItem),
    Link(WireLinkItem),
    /// The whole message (pictures and the important list).
    Message(Box<WireMessage>),
}

/// One page of `get_media_messages`, newest first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MediaPage {
    pub items: Vec<MediaItem>,
    /// Rows on the wire page, whatever became of them.
    pub rows: usize,
    /// Rows without a usable message, or without what the asked kind lists (a file, an address).
    pub skipped: usize,
    /// Rows of another chat than the one asked, left out of `items`.
    pub foreign: usize,
    /// `info.has_prev`: older items exist. `None` when the reply does not say.
    pub has_prev: Option<bool>,
    /// `info.has_next`: newer items exist. `None` when the reply does not say.
    pub has_next: Option<bool>,
    /// The smallest timestamp over every usable row of the wire page, foreign ones included, so
    /// the cursor of the next page does not depend on which rows could be shown.
    pub oldest: Option<Micros>,
}

impl MediaPage {
    /// The pivot of the next, older page: the oldest timestamp of this page minus one.
    pub fn next_pivot(&self) -> Option<Micros> {
        self.oldest.map(|oldest| oldest - 1)
    }

    /// Whether to offer a next page: `info.has_prev` when the reply carries it (the web client
    /// trusts only that), else whether the page came back full.
    pub fn more(&self, limit: u32) -> bool {
        self.has_prev.unwrap_or(self.rows >= limit as usize)
    }
}

/// Reads the `data` object of a `get_media_messages` reply for `chat` and `kind`. `messages`
/// must be an array, otherwise `ProtoError::Protocol` (naming no value). A row of another chat is
/// dropped and counted: the server is not trusted to scope the read, and a list of one chat must
/// never show a line of another.
pub fn parse_media_list(data: &Json, chat: &str, kind: MediaKind) -> Result<MediaPage, ProtoError> {
    let rows = data
        .get("messages")
        .and_then(Json::as_array)
        .ok_or_else(|| {
            ProtoError::Protocol("get_media_messages reply has no messages array".into())
        })?;
    let metadata = data
        .get("metadata")
        .and_then(Json::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let flag = |key: &str| data.get("info")?.get(key)?.as_bool();
    let mut page = MediaPage {
        rows: rows.len(),
        has_prev: flag("has_prev"),
        has_next: flag("has_next"),
        ..MediaPage::default()
    };

    // The rows of the asked chat with the metadata that stands at the same position of the wire
    // page (the arrays are parallel, oldest first).
    let mut own: Vec<(WireMessage, Option<&Json>)> = Vec::new();
    for (at, row) in rows.iter().enumerate() {
        let Some(message) = row
            .get("ServerMessage")
            .and_then(|raw| parse_server_message(raw, Some(chat)).ok())
        else {
            page.skipped += 1;
            continue;
        };
        page.oldest = Some(
            page.oldest
                .map_or(message.timestamp, |o| o.min(message.timestamp)),
        );
        if message.chat == chat {
            own.push((message, metadata.get(at)));
        } else {
            page.foreign += 1;
        }
    }
    own.sort_by_key(|(message, _)| Reverse(message.timestamp));
    own.dedup_by_key(|(message, _)| message.timestamp);

    for (message, meta) in own {
        match kind {
            MediaKind::File => match file_item(&message) {
                Some(item) => page.items.push(MediaItem::File(item)),
                None => page.skipped += 1,
            },
            MediaKind::Link => {
                let before = page.items.len();
                page.items
                    .extend(link_items(&message, meta).map(MediaItem::Link));
                if page.items.len() == before {
                    page.skipped += 1;
                }
            }
            MediaKind::Media | MediaKind::Important => {
                page.items.push(MediaItem::Message(Box::new(message)));
            }
        }
    }
    Ok(page)
}

/// The file a body carries: the file itself, a video's, a voice message's, a picture's or the
/// first picture of a gallery.
fn file_of(body: &WireBody) -> Option<&WireFile> {
    match body {
        WireBody::File(file) | WireBody::Voice { file, .. } => Some(file),
        WireBody::Video(video) => Some(&video.file),
        WireBody::Image(image) => Some(&image.file),
        WireBody::Gallery { items, .. } => items.first().map(|image| &image.file),
        _ => None,
    }
}

/// The file of the first original of `message` that holds one. `wire.rs` keeps one original for a
/// forward with its own comment (it reads as a reply), so the originals are read from the raw
/// `ForwardedMessages`, each as a message of its own to reuse the body parser. A deleted message
/// (no relation) has none.
fn forwarded_file(message: &WireMessage) -> Option<WireFile> {
    if matches!(message.relation, Relation::None) {
        return None;
    }
    message
        .raw
        .get("ForwardedMessages")?
        .as_array()?
        .iter()
        .find_map(|original| {
            let shell = json!({
                "ClientMessage": { "Plain": original.get("Payload")? },
                "ServerMessageInfo": { "Timestamp": 0 },
            });
            let parsed = parse_server_message(&shell, Some(&message.chat)).ok()?;
            file_of(&parsed.body).cloned()
        })
}

/// The file of a message the server listed under `file`: its own, else the one of a forwarded
/// or quoted original (the web client lists those under the forwarding message too).
fn file_item(message: &WireMessage) -> Option<WireFileItem> {
    let (file, forwarded) = match file_of(&message.body) {
        Some(file) => (file.clone(), false),
        None => (forwarded_file(message)?, true),
    };
    Some(WireFileItem {
        timestamp: message.timestamp,
        from: message.from.clone(),
        file,
        forwarded,
    })
}

/// One item per address of `metadata.links`; `metadata.preview` is one object (the first address's)
/// or an array that stands at the addresses' positions.
fn link_items<'a>(
    message: &'a WireMessage,
    metadata: Option<&'a Json>,
) -> impl Iterator<Item = WireLinkItem> + 'a {
    let links = metadata
        .and_then(|meta| meta.get("links"))
        .and_then(Json::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let preview = metadata.and_then(|meta| meta.get("preview"));
    links.iter().enumerate().filter_map(move |(at, link)| {
        let address = link.as_str().map(str::trim).filter(|a| !a.is_empty())?;
        let preview = match preview {
            Some(Json::Array(previews)) => previews.get(at),
            Some(single) if at == 0 => Some(single),
            _ => None,
        };
        let title = preview
            .and_then(|p| p.get("title")?.as_str())
            .map(str::trim)
            .filter(|title| !title.is_empty());
        Some(WireLinkItem {
            timestamp: message.timestamp,
            from: message.from.clone(),
            address: address.to_owned(),
            title: title.map(str::to_owned),
        })
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const CHAT: &str = "0/0/chat-a";
    const OTHER: &str = "0/0/chat-b";

    fn sender(guid: &str, name: &str) -> Json {
        json!({ "Guid": guid, "DisplayName": name })
    }

    fn row(chat: &str, ts: i64, body: Json, from: Json) -> Json {
        let mut plain = json!({ "ChatId": chat });
        plain
            .as_object_mut()
            .unwrap()
            .extend(body.as_object().unwrap().clone());
        json!({ "ServerMessage": {
            "ClientMessage": { "Plain": plain },
            "ServerMessageInfo": { "Timestamp": ts, "From": from },
        }})
    }

    fn file_row(chat: &str, ts: i64, id: &str, name: &str, size: u64) -> Json {
        row(
            chat,
            ts,
            json!({ "MiscFile": { "FileInfo": { "Id2": id, "Name": name, "Size": size } } }),
            sender("g-anna", "Anna"),
        )
    }

    fn text_row(chat: &str, ts: i64) -> Json {
        row(
            chat,
            ts,
            json!({ "Text": { "MessageText": "words" } }),
            sender("g-anna", "Anna"),
        )
    }

    fn reply(rows: Vec<Json>, metadata: Option<Vec<Json>>, info: Json) -> Json {
        let mut data = json!({ "info": info, "messages": rows });
        if let Some(metadata) = metadata {
            data["metadata"] = Json::Array(metadata);
        }
        data
    }

    fn files(rows: Vec<Json>) -> MediaPage {
        parse_media_list(
            &reply(rows, None, json!({ "has_prev": false })),
            CHAT,
            MediaKind::File,
        )
        .unwrap()
    }

    fn file_items(page: &MediaPage) -> Vec<&WireFileItem> {
        page.items
            .iter()
            .map(|item| match item {
                MediaItem::File(file) => file,
                other => panic!("not a file item: {other:?}"),
            })
            .collect()
    }

    #[test]
    fn a_files_page_yields_name_size_sender_time_and_handle_newest_first() {
        // The wire order is oldest first.
        let page = files(vec![
            file_row(CHAT, 100, "bucket/older", "older.pdf", 10),
            file_row(CHAT, 300, "bucket/newer", "newer.zip", 3_000),
            file_row(CHAT, 200, "bucket/middle", "middle.txt", 200),
        ]);
        let items = file_items(&page);
        assert_eq!(
            items.iter().map(|i| i.timestamp).collect::<Vec<_>>(),
            [300, 200, 100]
        );
        assert_eq!(items[0].file.id, "bucket/newer");
        assert_eq!(items[0].file.name.as_deref(), Some("newer.zip"));
        assert_eq!(items[0].file.size, Some(3_000));
        assert_eq!(
            items[0].from.as_ref().and_then(|f| f.guid.as_deref()),
            Some("g-anna")
        );
        assert_eq!(
            items[0]
                .from
                .as_ref()
                .and_then(|f| f.display_name.as_deref()),
            Some("Anna")
        );
        assert!(!items[0].forwarded);
        assert_eq!((page.rows, page.skipped, page.foreign), (3, 0, 0));
    }

    #[test]
    fn a_voice_a_video_and_a_picture_sent_as_files_are_file_items_too() {
        let page = files(vec![
            row(
                CHAT,
                1,
                json!({ "Voice": { "FileInfo": { "Id2": "b/voice", "Name": "v.ogg", "Size": 5 }, "Duration": 1000 } }),
                sender("g", "G"),
            ),
            row(
                CHAT,
                2,
                json!({ "MiscFile": {
                    "FileInfo": { "Id2": "b/video", "Name": "v.mp4", "Size": 6 },
                    "PreviewHint": { "VideoPreview": { "Width": 1, "Height": 1, "DurationMs": 5 } },
                } }),
                sender("g", "G"),
            ),
            row(
                CHAT,
                3,
                json!({ "Image": { "FileInfo": { "Id2": "b/image", "Name": "p.png", "Size": 7 }, "Width": 2, "Height": 2 } }),
                sender("g", "G"),
            ),
        ]);
        let handles: Vec<&str> = file_items(&page)
            .iter()
            .map(|i| i.file.id.as_str())
            .collect();
        assert_eq!(handles, ["b/image", "b/video", "b/voice"]);
    }

    #[test]
    fn a_forwarded_file_is_listed_under_the_forwarding_message_and_its_sender() {
        let forward = json!({ "ServerMessage": {
            "ClientMessage": { "Plain": { "ChatId": CHAT } },
            "ServerMessageInfo": { "Timestamp": 500, "From": sender("g-boris", "Boris") },
            "ForwardedMessages": [{
                "Payload": {
                    "ChatId": "0/0/source",
                    "MiscFile": { "FileInfo": { "Id2": "b/original", "Name": "orig.docx", "Size": 9 } },
                },
                "ServerMessageInfo": { "Timestamp": 40, "From": sender("g-anna", "Anna") },
            }],
        }});
        let page = files(vec![forward]);
        let items = file_items(&page);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].timestamp, 500);
        assert!(items[0].forwarded);
        assert_eq!(items[0].file.id, "b/original");
        assert_eq!(
            items[0].from.as_ref().and_then(|f| f.guid.as_deref()),
            Some("g-boris")
        );
    }

    #[test]
    fn a_row_of_another_chat_is_dropped_and_counted_and_still_moves_the_cursor() {
        let page = files(vec![
            file_row(OTHER, 50, "b/foreign", "x.bin", 1),
            file_row(CHAT, 100, "b/own", "own.bin", 2),
        ]);
        assert_eq!(file_items(&page).len(), 1);
        assert_eq!(file_items(&page)[0].file.id, "b/own");
        assert_eq!((page.rows, page.foreign, page.skipped), (2, 1, 0));
        assert_eq!(page.oldest, Some(50));
        assert_eq!(page.next_pivot(), Some(49));
    }

    #[test]
    fn the_next_pivot_is_the_oldest_timestamp_minus_one() {
        let page = files(vec![
            file_row(CHAT, 700, "b/1", "a", 1),
            file_row(CHAT, 650, "b/2", "b", 1),
            file_row(CHAT, 900, "b/3", "c", 1),
        ]);
        assert_eq!(page.oldest, Some(650));
        assert_eq!(page.next_pivot(), Some(649));
        assert_eq!(files(vec![]).next_pivot(), None);
    }

    #[test]
    fn rows_that_are_no_message_or_hold_no_file_are_skipped_and_counted() {
        let page = files(vec![
            text_row(CHAT, 10),
            json!({ "entity": "not a message" }),
            json!({ "ServerMessage": { "ClientMessage": { "Plain": { "ChatId": CHAT } } } }),
            file_row(CHAT, 20, "b/ok", "ok.bin", 1),
        ]);
        assert_eq!(file_items(&page).len(), 1);
        assert_eq!((page.rows, page.skipped, page.foreign), (4, 3, 0));
        // A row without any timestamp gives no cursor; the text row still does.
        assert_eq!(page.oldest, Some(10));
    }

    #[test]
    fn a_message_listed_twice_is_one_item() {
        let page = files(vec![
            file_row(CHAT, 100, "b/a", "a", 1),
            file_row(CHAT, 100, "b/a", "a", 1),
        ]);
        assert_eq!(file_items(&page).len(), 1);
    }

    #[test]
    fn more_follows_has_prev_and_falls_back_to_a_full_page_only_without_it() {
        let rows = || {
            vec![
                file_row(CHAT, 1, "b/a", "a", 1),
                file_row(CHAT, 2, "b/b", "b", 1),
            ]
        };
        let with = |has_prev: Json| {
            parse_media_list(
                &reply(
                    rows(),
                    None,
                    json!({ "has_prev": has_prev, "has_next": false }),
                ),
                CHAT,
                MediaKind::File,
            )
            .unwrap()
        };
        // A full page that says there is nothing older has no next page.
        assert!(!with(json!(false)).more(2));
        // A short page that says there is more has one.
        assert!(with(json!(true)).more(40));
        assert_eq!(with(json!(true)).has_next, Some(false));
        let silent =
            parse_media_list(&reply(rows(), None, json!({})), CHAT, MediaKind::File).unwrap();
        assert_eq!((silent.has_prev, silent.has_next), (None, None));
        assert!(silent.more(2));
        assert!(!silent.more(3));
        let missing =
            parse_media_list(&json!({ "messages": rows() }), CHAT, MediaKind::File).unwrap();
        assert_eq!(missing.has_prev, None);
    }

    fn link_row(ts: i64) -> Json {
        row(
            CHAT,
            ts,
            json!({ "Text": { "MessageText": "see the links" } }),
            sender("g-anna", "Anna"),
        )
    }

    fn links(rows: Vec<Json>, metadata: Vec<Json>) -> MediaPage {
        parse_media_list(
            &reply(rows, Some(metadata), json!({ "has_prev": false })),
            CHAT,
            MediaKind::Link,
        )
        .unwrap()
    }

    fn link_items(page: &MediaPage) -> Vec<&WireLinkItem> {
        page.items
            .iter()
            .map(|item| match item {
                MediaItem::Link(link) => link,
                other => panic!("not a link item: {other:?}"),
            })
            .collect()
    }

    #[test]
    fn a_links_page_gives_one_item_per_address_with_the_title_of_its_preview() {
        let page = links(
            vec![link_row(100), link_row(200)],
            vec![
                json!({ "links": ["https://one.example/a"], "preview": { "title": "One", "favicon": "https://f.example/i" } }),
                json!({
                    "links": ["https://two.example/a", "https://two.example/b", "mailto:x@y.example"],
                    "preview": [{ "title": "Two A" }, { "description": "no title" }],
                }),
            ],
        );
        let items = link_items(&page);
        let seen: Vec<(i64, &str, Option<&str>)> = items
            .iter()
            .map(|i| (i.timestamp, i.address.as_str(), i.title.as_deref()))
            .collect();
        assert_eq!(
            seen,
            [
                (200, "https://two.example/a", Some("Two A")),
                (200, "https://two.example/b", None),
                (200, "mailto:x@y.example", None),
                (100, "https://one.example/a", Some("One")),
            ]
        );
        assert_eq!(
            items[0].from.as_ref().and_then(|f| f.guid.as_deref()),
            Some("g-anna")
        );
        assert_eq!((page.rows, page.skipped), (2, 0));
    }

    #[test]
    fn a_single_preview_object_belongs_to_the_first_address_only() {
        let page = links(
            vec![link_row(100)],
            vec![
                json!({ "links": ["https://a.example", "https://b.example"], "preview": { "title": "First" } }),
            ],
        );
        let titles: Vec<Option<&str>> = link_items(&page)
            .iter()
            .map(|i| i.title.as_deref())
            .collect();
        assert_eq!(titles, [Some("First"), None]);
    }

    #[test]
    fn a_blank_title_is_no_title_and_a_row_without_addresses_or_metadata_is_skipped() {
        let page = links(
            vec![link_row(100), link_row(200), link_row(300)],
            vec![
                json!({ "links": ["https://a.example"], "preview": { "title": "   " } }),
                json!({ "links": [] }),
            ],
        );
        let items = link_items(&page);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, None);
        assert_eq!((page.rows, page.skipped), (3, 2));
    }

    #[test]
    fn a_links_row_of_another_chat_is_dropped_with_its_addresses() {
        let page = links(
            vec![
                row(
                    OTHER,
                    100,
                    json!({ "Text": { "MessageText": "x" } }),
                    sender("g", "G"),
                ),
                link_row(200),
            ],
            vec![
                json!({ "links": ["https://foreign.example"] }),
                json!({ "links": ["https://own.example"] }),
            ],
        );
        let items = link_items(&page);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].address, "https://own.example");
        assert_eq!(page.foreign, 1);
    }

    #[test]
    fn pictures_and_the_important_list_give_the_messages_themselves() {
        for kind in [MediaKind::Media, MediaKind::Important] {
            let page = parse_media_list(
                &reply(
                    vec![text_row(CHAT, 10), text_row(OTHER, 20), text_row(CHAT, 30)],
                    None,
                    json!({ "has_prev": true }),
                ),
                CHAT,
                kind,
            )
            .unwrap();
            let stamps: Vec<i64> = page
                .items
                .iter()
                .map(|item| match item {
                    MediaItem::Message(m) => m.timestamp,
                    other => panic!("{other:?}"),
                })
                .collect();
            assert_eq!(stamps, [30, 10], "{kind:?}");
            assert_eq!((page.foreign, page.has_prev), (1, Some(true)), "{kind:?}");
        }
    }

    #[test]
    fn a_reply_without_a_messages_array_is_a_protocol_error_that_leaks_no_values() {
        for bad in [
            json!("secret text"),
            json!({ "messages": "secret text" }),
            json!({ "messages": { "secret": "text" } }),
            json!({ "info": { "has_prev": true } }),
        ] {
            let err = parse_media_list(&bad, CHAT, MediaKind::File).unwrap_err();
            assert!(
                matches!(&err, ProtoError::Protocol(m) if !m.contains("secret")),
                "{err:?}"
            );
        }
    }

    #[test]
    fn an_empty_page_is_not_an_error() {
        let page = parse_media_list(
            &json!({ "info": { "has_prev": false }, "messages": [], "metadata": [] }),
            CHAT,
            MediaKind::Link,
        )
        .unwrap();
        assert!(page.items.is_empty());
        assert_eq!((page.rows, page.skipped, page.foreign), (0, 0, 0));
        assert!(!page.more(40));
    }

    #[test]
    fn a_file_of_a_quoted_original_is_listed_under_the_replying_message() {
        // A reply that quotes a file message holds the quoted file, which the server lists only
        // because it matched the asked type: the item points at the quoted file.
        let reply_row = json!({ "ServerMessage": {
            "ClientMessage": { "Plain": {
                "ChatId": CHAT,
                "Text": { "MessageText": "answer" },
                "ForwardedMessageStyles": [{ "Quote": "q" }],
            } },
            "ServerMessageInfo": { "Timestamp": 70, "From": sender("g", "G") },
            "ForwardedMessages": [{
                "Payload": { "ChatId": CHAT, "MiscFile": { "FileInfo": { "Id2": "b/quoted", "Name": "q.bin", "Size": 1 } } },
                "ServerMessageInfo": { "Timestamp": 60 },
            }],
        }});
        let page = files(vec![reply_row]);
        let items = file_items(&page);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].file.id, "b/quoted");
        assert!(items[0].forwarded);
    }

    #[test]
    fn a_commented_forward_lists_the_file_of_any_original_not_only_the_first() {
        // The wire models a forward with its own comment as a reply and keeps one original, so
        // the file is found in the raw `ForwardedMessages`: a text original, then a file one.
        let original = |body: Json| {
            json!({
                "Payload": body,
                "ServerMessageInfo": { "Timestamp": 60 },
            })
        };
        let commented = json!({ "ServerMessage": {
            "ClientMessage": { "Plain": { "ChatId": CHAT, "Text": { "MessageText": "look" } } },
            "ServerMessageInfo": { "Timestamp": 80, "From": sender("g", "G") },
            "ForwardedMessages": [
                original(json!({ "ChatId": CHAT, "Text": { "MessageText": "first" } })),
                original(json!({ "ChatId": CHAT, "MiscFile": { "FileInfo": { "Id2": "b/second", "Name": "s.bin", "Size": 2 } } })),
            ],
        }});
        let page = files(vec![commented]);
        let items = file_items(&page);
        assert_eq!(items.len(), 1);
        assert_eq!(page.skipped, 0);
        assert_eq!(items[0].file.id, "b/second");
        assert_eq!(items[0].timestamp, 80);
        assert!(items[0].forwarded);
    }

    #[test]
    fn a_deleted_message_lists_no_forwarded_file() {
        let deleted = json!({ "ServerMessage": {
            "ClientMessage": { "Plain": { "ChatId": CHAT } },
            "ServerMessageInfo": { "Timestamp": 90, "Deleted": true },
            "ForwardedMessages": [{
                "Payload": { "ChatId": CHAT, "MiscFile": { "FileInfo": { "Id2": "b/gone", "Name": "g.bin", "Size": 1 } } },
                "ServerMessageInfo": { "Timestamp": 60 },
            }],
        }});
        let page = files(vec![deleted]);
        assert!(page.items.is_empty());
        assert_eq!(page.skipped, 1);
    }
}
