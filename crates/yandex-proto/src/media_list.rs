//! Reply of the registry `get_media_messages` method: the files, links, pictures or important
//! messages of one chat, one page at a time (`add-chat-content-lists`). Not the avatar and file
//! transfer code of [`crate::media`].
//!
//! The reply is `{info, messages, metadata}`: `messages` holds history rows (`{ServerMessage}`,
//! the shape [`crate::wire::parse_history`] reads) oldest first, `metadata` is parallel to
//! `messages` for files and links (`metadata[i]` belongs to `messages[i]`; the links tab's carries
//! the addresses and previews) and an empty array for pictures and the important list, and
//! `info.has_prev` says whether older items exist. Decoding is tolerant, as in
//! `wire.rs`: a row that cannot be used is skipped and counted, never an error, and unknown keys
//! are ignored. The page lists newest first.

use std::cmp::Reverse;

use serde_json::{Value as Json, json};

use crate::error::ProtoError;
use crate::request::MediaKind;
use crate::wire::{
    Micros, Relation, WireBody, WireFile, WireImage, WireMessage, WireSender, parse_server_message,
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

/// What `pick` finds in the body of the first original of `message` that it accepts. `wire.rs`
/// keeps one original for a forward with its own comment (it reads as a reply), so the originals
/// are read from the raw `ForwardedMessages`, each as a message of its own to reuse the body
/// parser. A deleted message (no relation) has none.
fn first_original<T>(message: &WireMessage, pick: impl Fn(&WireBody) -> Option<T>) -> Option<T> {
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
            pick(&parsed.body)
        })
}

/// The file of the first original of `message` that holds one.
fn forwarded_file(message: &WireMessage) -> Option<WireFile> {
    first_original(message, |body| file_of(body).cloned())
}

/// The pictures a body carries: an image gives one, a gallery its items in order; none for any
/// other body (and none for a gallery without a readable item).
fn own_pictures(body: &WireBody) -> Option<Vec<WireImage>> {
    let pictures = match body {
        WireBody::Image(image) => vec![image.clone()],
        WireBody::Gallery { items, .. } => items.clone(),
        _ => return None,
    };
    (!pictures.is_empty()).then_some(pictures)
}

/// The pictures of a message listed under `image` or `gallery`: its own (an image gives one, a
/// gallery its items in order), else those of the first original, in the order of the raw
/// `ForwardedMessages`, that holds some (a forward with a comment and a reply keep one original in
/// `wire.rs`, so the originals are read from the raw message, as [`forwarded_file`] does). A
/// message's own pictures win over a forwarded one; a deleted message and one with no original
/// and no picture of its own have none.
pub fn pictures_of(message: &WireMessage) -> Vec<WireImage> {
    own_pictures(&message.body)
        .or_else(|| first_original(message, own_pictures))
        .unwrap_or_default()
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

/// One item per address of `metadata.links`. An address's title is the `title` of the preview
/// whose own `url` equals the address (both trimmed): `metadata.preview` is an array of objects
/// that may be absent or shorter than `links`, so a preview is never matched by position, and an
/// address no preview names has no title. A single object is read as an array of one. The first
/// preview with a given `url` decides, even when its title is null or blank. A preview's favicon
/// and description are not carried.
fn link_items<'a>(
    message: &'a WireMessage,
    metadata: Option<&'a Json>,
) -> impl Iterator<Item = WireLinkItem> + 'a {
    let links = metadata
        .and_then(|meta| meta.get("links"))
        .and_then(Json::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let previews = match metadata.and_then(|meta| meta.get("preview")) {
        Some(Json::Array(previews)) => previews.as_slice(),
        Some(single @ Json::Object(_)) => std::slice::from_ref(single),
        _ => &[],
    };
    links.iter().filter_map(move |link| {
        let address = link.as_str().map(str::trim).filter(|a| !a.is_empty())?;
        let title = previews
            .iter()
            .find(|p| p.get("url").and_then(Json::as_str).map(str::trim) == Some(address))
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

    /// A link title of the live shape: the preview's `url` is the key.
    fn preview(url: &str, title: Json) -> Json {
        json!({ "url": url, "title": title, "description": "unused", "favicon": "unused" })
    }

    /// The titles of the items of one message whose `links` are `addresses` and whose `preview` is
    /// `previews`, in the addresses' order.
    fn titles(addresses: &[&str], previews: Json) -> Vec<Option<String>> {
        let page = links(
            vec![link_row(100)],
            vec![json!({ "links": addresses, "preview": previews })],
        );
        link_items(&page)
            .iter()
            .map(|item| item.title.clone())
            .collect()
    }

    fn some(title: &str) -> Option<String> {
        Some(title.to_owned())
    }

    #[test]
    fn a_links_page_gives_one_item_per_address_with_the_title_of_its_preview() {
        let page = links(
            vec![link_row(100), link_row(200)],
            vec![
                json!({ "links": ["https://one.example/a"], "preview": [preview("https://one.example/a", json!("One"))] }),
                json!({
                    "links": ["https://two.example/a", "https://two.example/b", "mailto:x@y.example"],
                    "preview": [
                        preview("https://two.example/a", json!("Two A")),
                        { "url": "https://two.example/b", "description": "no title" },
                    ],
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
    fn previews_in_another_order_than_the_addresses_give_each_address_its_own_title() {
        let titles = titles(
            &[
                "https://a.example",
                "https://b.example",
                "https://c.example",
            ],
            json!([
                preview("https://c.example", json!("C")),
                preview("https://a.example", json!("A")),
                preview("https://b.example", json!("B")),
            ]),
        );
        assert_eq!(titles, [some("A"), some("B"), some("C")]);
    }

    #[test]
    fn fewer_previews_than_addresses_title_only_the_address_they_name() {
        // One preview for three addresses, and it is the second's: the first must not take it.
        let titles = titles(
            &[
                "https://a.example",
                "https://b.example",
                "https://c.example",
            ],
            json!([preview("https://b.example", json!("B"))]),
        );
        assert_eq!(titles, [None, some("B"), None]);
    }

    #[test]
    fn previews_that_name_no_address_give_no_title_even_when_the_counts_are_equal() {
        let titles = titles(
            &["https://a.example", "https://b.example"],
            json!([
                preview("https://x.example", json!("X")),
                preview("https://y.example", json!("Y")),
            ]),
        );
        assert_eq!(titles, [None, None]);
    }

    #[test]
    fn a_preview_without_a_url_is_ignored() {
        let titles = titles(
            &["https://a.example", "https://b.example"],
            json!([
                { "title": "No url" },
                { "url": null, "title": "Null url" },
                { "url": "  ", "title": "Blank url" },
                preview("https://b.example", json!("B")),
            ]),
        );
        assert_eq!(titles, [None, some("B")]);
    }

    #[test]
    fn a_null_an_absent_and_a_blank_title_are_no_title() {
        let titles = titles(
            &[
                "https://a.example",
                "https://b.example",
                "https://c.example",
                "https://d.example",
                "https://e.example",
            ],
            json!([
                preview("https://a.example", Json::Null),
                { "url": "https://b.example", "description": "description only" },
                preview("https://c.example", json!("   ")),
                preview("https://d.example", json!(7)),
                preview("https://e.example", json!("E")),
            ]),
        );
        assert_eq!(titles, [None, None, None, None, some("E")]);
    }

    #[test]
    fn blanks_around_a_url_or_an_address_do_not_prevent_a_match() {
        let titles = titles(
            &["  https://a.example  ", "https://b.example"],
            json!([
                preview("\thttps://a.example ", json!("  A  ")),
                preview(" https://b.example", json!("B")),
            ]),
        );
        assert_eq!(titles, [some("A"), some("B")]);
    }

    #[test]
    fn the_first_preview_of_an_address_decides_even_with_no_title() {
        let first_wins = titles(
            &["https://a.example"],
            json!([
                preview("https://a.example", json!("First")),
                preview("https://a.example", json!("Second")),
            ]),
        );
        assert_eq!(first_wins, [some("First")]);
        // A match with a null title does not fall through to a later preview of the same url.
        let null_first = titles(
            &["https://a.example"],
            json!([
                preview("https://a.example", Json::Null),
                preview("https://a.example", json!("Later")),
            ]),
        );
        assert_eq!(null_first, [None]);
    }

    #[test]
    fn two_addresses_with_the_same_string_both_get_the_title() {
        let titles = titles(
            &["https://a.example", "https://a.example"],
            json!([preview("https://a.example", json!("A"))]),
        );
        assert_eq!(titles, [some("A"), some("A")]);
    }

    #[test]
    fn a_single_preview_object_is_matched_by_its_url_and_not_given_to_the_first_address() {
        // The form of the synthetic fixture, never seen live: read as an array of one.
        let second = titles(
            &["https://a.example", "https://b.example"],
            preview("https://b.example", json!("Second")),
        );
        assert_eq!(second, [None, some("Second")]);
        let unnamed = titles(&["https://a.example"], json!({ "title": "Nobody's" }));
        assert_eq!(unnamed, [None]);
    }

    #[test]
    fn a_preview_that_is_no_array_or_object_gives_no_title() {
        for odd in [Json::Null, json!("https://a.example"), json!(5)] {
            assert_eq!(titles(&["https://a.example"], odd), [None]);
        }
    }

    #[test]
    fn a_blank_title_is_no_title_and_a_row_without_addresses_or_metadata_is_skipped() {
        let page = links(
            vec![link_row(100), link_row(200), link_row(300)],
            vec![
                json!({ "links": ["https://a.example"], "preview": [{ "url": "https://a.example", "title": "   " }] }),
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
        // The live reply has `"metadata": []` for both; the rows have no parallel entry.
        for kind in [MediaKind::Media, MediaKind::Important] {
            let page = parse_media_list(
                &reply(
                    vec![text_row(CHAT, 10), text_row(OTHER, 20), text_row(CHAT, 30)],
                    Some(vec![]),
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

    fn picture(id: &str) -> Json {
        json!({ "Image": { "FileInfo": { "Id2": id, "Name": "p.png", "Size": 1 }, "Width": 4, "Height": 3 } })
    }

    fn gallery(ids: &[&str]) -> Json {
        let items: Vec<Json> = ids.iter().map(|id| picture(id)).collect();
        json!({ "Gallery": { "Items": items } })
    }

    fn original(payload: Json) -> Json {
        json!({ "Payload": payload, "ServerMessageInfo": { "Timestamp": 5 } })
    }

    /// A message of `CHAT` as `parse_server_message` reads it: `own` is the plain body, `extra`
    /// the siblings of `ClientMessage` (`ForwardedMessages`, `Deleted`...).
    fn message(own: Json, extra: Json) -> WireMessage {
        let mut plain = json!({ "ChatId": CHAT });
        plain
            .as_object_mut()
            .unwrap()
            .extend(own.as_object().unwrap().clone());
        let mut server = json!({
            "ClientMessage": { "Plain": plain },
            "ServerMessageInfo": { "Timestamp": 10, "From": sender("g", "G") },
        });
        server
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        parse_server_message(&server, Some(CHAT)).unwrap()
    }

    fn picture_ids(message: &WireMessage) -> Vec<String> {
        pictures_of(message)
            .into_iter()
            .map(|image| image.file.id)
            .collect()
    }

    #[test]
    fn an_own_image_is_its_one_picture() {
        let pictures = pictures_of(&message(picture("b/one"), json!({})));
        assert_eq!(pictures.len(), 1);
        assert_eq!(pictures[0].file.id, "b/one");
        assert_eq!((pictures[0].width, pictures[0].height), (4, 3));
    }

    #[test]
    fn a_gallery_keeps_its_order() {
        let m = message(gallery(&["b/3", "b/1", "b/2"]), json!({}));
        assert_eq!(picture_ids(&m), ["b/3", "b/1", "b/2"]);
    }

    #[test]
    fn a_forward_without_text_of_an_image_or_a_gallery_gives_the_originals_pictures() {
        let image = message(
            json!({}),
            json!({ "ForwardedMessages": [original(json!({ "ChatId": "0/0/src", "Image": picture("b/orig")["Image"].clone() }))] }),
        );
        assert!(matches!(image.relation, Relation::Forward { .. }));
        assert_eq!(picture_ids(&image), ["b/orig"]);

        let mut payload = gallery(&["b/g2", "b/g1"]);
        payload["ChatId"] = json!("0/0/src");
        let album = message(
            json!({}),
            json!({ "ForwardedMessages": [original(payload)] }),
        );
        assert_eq!(picture_ids(&album), ["b/g2", "b/g1"]);
    }

    #[test]
    fn a_forward_with_a_comment_finds_the_picture_in_the_second_original() {
        let commented = message(
            json!({ "Text": { "MessageText": "look" } }),
            json!({ "ForwardedMessages": [
                original(json!({ "ChatId": CHAT, "Text": { "MessageText": "first" } })),
                original(json!({ "ChatId": CHAT, "Image": picture("b/second")["Image"].clone() })),
            ] }),
        );
        // `wire.rs` keeps one original for a commented forward; the picture is in the other.
        assert!(matches!(commented.relation, Relation::Reply { .. }));
        assert_eq!(picture_ids(&commented), ["b/second"]);
    }

    #[test]
    fn the_first_original_that_holds_pictures_wins() {
        let m = message(
            json!({}),
            json!({ "ForwardedMessages": [
                original(json!({ "ChatId": CHAT, "Text": { "MessageText": "words" } })),
                original(json!({ "ChatId": CHAT, "Image": picture("b/early")["Image"].clone() })),
                original(json!({ "ChatId": CHAT, "Image": picture("b/late")["Image"].clone() })),
            ] }),
        );
        assert_eq!(picture_ids(&m), ["b/early"]);
    }

    #[test]
    fn a_reply_that_quotes_a_picture_gives_the_quoted_picture() {
        let m = message(
            json!({
                "Text": { "MessageText": "nice" },
                "ForwardedMessageStyles": [{ "Quote": "the picture" }],
            }),
            json!({ "ForwardedMessages": [
                original(json!({ "ChatId": CHAT, "Image": picture("b/quoted")["Image"].clone() })),
            ] }),
        );
        assert!(matches!(m.relation, Relation::Reply { .. }));
        assert_eq!(picture_ids(&m), ["b/quoted"]);
    }

    #[test]
    fn own_pictures_win_over_a_forwarded_one() {
        let m = message(
            picture("b/own"),
            json!({ "ForwardedMessages": [
                original(json!({ "ChatId": CHAT, "Image": picture("b/forwarded")["Image"].clone() })),
            ] }),
        );
        assert_eq!(picture_ids(&m), ["b/own"]);
    }

    #[test]
    fn a_message_with_neither_and_a_deleted_one_have_no_pictures() {
        assert!(
            pictures_of(&message(
                json!({ "Text": { "MessageText": "words" } }),
                json!({})
            ))
            .is_empty()
        );
        let no_picture_original = message(
            json!({}),
            json!({ "ForwardedMessages": [original(json!({ "ChatId": CHAT, "Text": { "MessageText": "words" } }))] }),
        );
        assert!(pictures_of(&no_picture_original).is_empty());
        let deleted = message(
            json!({}),
            json!({
                "ServerMessageInfo": { "Timestamp": 90, "Deleted": true },
                "ForwardedMessages": [original(json!({ "ChatId": CHAT, "Image": picture("b/gone")["Image"].clone() }))],
            }),
        );
        assert!(pictures_of(&deleted).is_empty());
    }
}
