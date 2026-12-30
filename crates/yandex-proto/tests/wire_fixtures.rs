use serde_json::Value;
use yandex_proto::bucket::{BucketWrite, ChatMuting, parse_chat_mutings};
use yandex_proto::manage::{created_chat_id, parse_created_chat};
use yandex_proto::media_list::{MediaItem, parse_media_list};
use yandex_proto::presence::{WirePresence, parse_presence};
use yandex_proto::request::{MediaKind, SearchEntity};
use yandex_proto::rights::{Rights, parse_chat_rights, parse_member_rights};
use yandex_proto::search::{parse_in_chat, parse_search};
use yandex_proto::wire::{
    DEFAULT_EXCLUDED_NAMESPACES, PushEvent, ReactionAction, Relation, THREAD_LIST_LIMIT, WireBody,
    WireCall, WireChatKind, WireMemberRole, WireOwnStatus, WireReactionCount, WireReactions,
    WireReactor, WireThreadState, decode_push, namespace_of, parse_chat_list, parse_history,
    parse_members, parse_own_status, parse_profile, parse_reactors, parse_server_message,
    parse_status_subscription, parse_threads, parse_user_card, parse_users,
};
use yandex_proto::write::{Availability, Notifications};

#[test]
fn synthetic_common_chats_preserve_order_and_skip_only_unaddressable_rows() {
    use yandex_proto::common_chats::{CommonChat, parse_common_chats};

    let data = serde_json::json!({"chats": [
        {"chat_id": "0/0/z", "name": "Team", "avatar_id": "picture"},
        {"name": "No id"},
        {"chat_id": ""},
        {"chat_id": "1/0/a", "name": "", "avatar_id": null}
    ]});
    assert_eq!(
        parse_common_chats(&data).unwrap(),
        [
            CommonChat {
                chat: "0/0/z".into(),
                title: Some("Team".into()),
                avatar: Some("picture".into()),
            },
            CommonChat {
                chat: "1/0/a".into(),
                title: None,
                avatar: None,
            }
        ]
    );
    assert!(
        parse_common_chats(&serde_json::json!({"chats": []}))
            .unwrap()
            .is_empty()
    );
    assert!(parse_common_chats(&serde_json::json!({"chats": {}})).is_err());
}

fn fixture(name: &str) -> Value {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn fixtures_hold_no_credentials() {
    let research = [
        "chat-list",
        "history-page",
        "users",
        "push-edit",
        "push-deleted",
        "push-reaction-removed",
        "history-important",
        "history-voice",
        "history-video",
        "chat-pinned",
        "push-pin",
        "push-pin-replaced",
        "push-pin-replaced-newer",
        "push-pin-removed",
        "reactors-page",
    ]
    .map(|n| format!("research-{n}"));
    let live = ["message", "seen-marker", "typing", "reaction", "heartbeat"]
        .map(|n| format!("live-push-{n}"));
    let members = [
        "members-group",
        "members-private",
        "whoami",
        "create-private",
        "user-record",
        "own-status",
        "create-chat",
        "create-channel",
    ]
    .map(|n| format!("live-{n}"));
    let synthetic = [
        "history-calls",
        "own-status-whoami",
        "status-subscribe-reply",
        "presence-subscribe-reply",
        "push-user-status",
        "buckets-chat-mutings",
        "media-files",
        "media-links",
        "buckets-saved-statuses",
        "chat-rights",
    ]
    .map(|n| format!("synthetic-{n}"));
    for name in research
        .iter()
        .chain(&live)
        .chain(&members)
        .chain(&synthetic)
    {
        let text = fixture(&format!("{name}.json")).to_string().to_lowercase();
        for needle in ["session_id", "sessionid2", "csrf", "cookie", "@yandex"] {
            assert!(!text.contains(needle), "{name} contains {needle}");
        }
    }
}

#[test]
fn chat_list_fixture() {
    let chats = parse_chat_list(
        &fixture("research-chat-list.json"),
        &DEFAULT_EXCLUDED_NAMESPACES,
    )
    .unwrap();
    assert_eq!(chats.len(), 3, "namespaces 95 and 5 are excluded");

    let private = &chats[0];
    assert_eq!(private.kind, WireChatKind::Private);
    assert_eq!(private.title.as_deref(), Some("Boris Test"));
    assert_eq!(
        private.avatar_id.as_deref(),
        Some("user_avatar/yapic/1000/abcdef")
    );
    assert_eq!(private.unread, 3);
    assert!(!private.muted);
    assert_eq!(private.last_activity, Some(1_784_117_592_261_029));
    let last = private.last_message.as_ref().unwrap();
    assert!(matches!(&last.body, WireBody::Text(t) if t == "See you at the call"));

    let group = &chats[1];
    assert_eq!(group.kind, WireChatKind::Group);
    assert_eq!(group.title.as_deref(), Some("Team chat"));
    assert!(group.muted);
    assert_eq!(group.unread, 0);
    assert!(group.last_message.is_none());

    let channel = &chats[2];
    assert_eq!(channel.kind, WireChatKind::Channel);
    assert_eq!(channel.unread, 3);
    let last = channel.last_message.as_ref().unwrap();
    assert!(matches!(last.body, WireBody::Image(_)));
    assert_eq!(
        last.from.as_ref().unwrap().display_name.as_deref(),
        Some("Announcements")
    );
    assert!(
        channel.raw.get("Messages").is_none(),
        "raw chat keeps no message rows"
    );
}

/// Synthetic list (`research-chat-pinned.json`, built from the documented `PinnedMessageInfo` /
/// `PinnedMessageTimestamps` shapes, not a live capture).
#[test]
fn synthetic_chat_list_carries_the_pin() {
    let chats = parse_chat_list(
        &fixture("research-chat-pinned.json"),
        &DEFAULT_EXCLUDED_NAMESPACES,
    )
    .unwrap();
    let pins: Vec<_> = chats
        .iter()
        .map(|c| (c.title.as_deref().unwrap(), c.pinned, c.pin_action_ts))
        .collect();
    assert_eq!(
        pins,
        [
            (
                "Pinned by info",
                Some(1_784_000_000_003_333),
                Some(1_784_000_000_004_444)
            ),
            ("Pinned by array", Some(1_784_000_000_005_555), None),
            ("Unpinned snapshot", None, Some(1_784_000_000_007_777)),
            ("No pin keys", None, None),
        ],
        "info wins over the array; the array's first positive entry; an unpin keeps its action time"
    );
    assert!(chats[0].raw.get("PinnedMessageInfo").is_some());

    // Entries that predate the pin keys carry no pin.
    let old = parse_chat_list(
        &fixture("research-chat-list.json"),
        &DEFAULT_EXCLUDED_NAMESPACES,
    )
    .unwrap();
    assert!(
        old.iter()
            .all(|c| c.pinned.is_none() && c.pin_action_ts.is_none())
    );
}

#[test]
fn history_fixture_covers_every_message_type() {
    let chat = "0/0/33333333-3333-4333-8333-333333333333";
    let page = parse_history(&fixture("research-history-page.json"), chat, 50).unwrap();
    assert_eq!(page.messages.len(), 14);
    assert!(page.reached_start);
    assert_eq!(page.skipped, 0);
    assert!(
        page.messages
            .windows(2)
            .all(|w| w[0].timestamp < w[1].timestamp)
    );
    let by_ts = |n: i64| &page.messages[(n - 1001) as usize];

    assert!(matches!(&by_ts(1001).body, WireBody::Text(t) if t == "plain text"));
    assert_eq!(
        by_ts(1001).from.as_ref().unwrap().guid.as_deref(),
        Some("g-anna")
    );
    assert!(!by_ts(1001).edited);

    assert!(by_ts(1002).edited);
    assert_eq!(by_ts(1002).version, Some(2));

    assert_eq!(by_ts(1003).body, WireBody::Deleted);

    let Relation::Forward { originals } = &by_ts(1004).relation else {
        panic!("forward")
    };
    assert_eq!(by_ts(1004).body, WireBody::Empty);
    assert_eq!(
        originals[0].from.as_ref().unwrap().display_name.as_deref(),
        Some("Olga")
    );
    assert!(matches!(&originals[0].body, WireBody::Text(t) if t == "original of the forward"));

    let Relation::Reply {
        quote,
        original,
        reference,
    } = &by_ts(1005).relation
    else {
        panic!("reply")
    };
    assert_eq!(quote.as_deref(), Some("plain text"));
    assert_eq!(
        original
            .as_ref()
            .unwrap()
            .from
            .as_ref()
            .unwrap()
            .display_name
            .as_deref(),
        Some("Anna")
    );
    assert_eq!(
        reference.as_ref().unwrap().timestamp,
        Some(1_784_000_000_001_001)
    );
    assert!(matches!(&by_ts(1005).body, WireBody::Text(t) if t == "this is a reply"));

    let WireBody::Image(image) = &by_ts(1006).body else {
        panic!("image")
    };
    assert_eq!(
        (image.file.id.as_str(), image.width, image.height),
        ("bucket-a/99999999-9999-4999-8999-999999999999", 1280, 720)
    );

    let WireBody::File(file) = &by_ts(1007).body else {
        panic!("file")
    };
    assert_eq!(
        (file.name.as_deref(), file.size),
        (Some("report.pdf"), Some(99000))
    );

    assert!(matches!(
        &by_ts(1008).body,
        WireBody::Voice {
            duration: Some(12),
            waveform: None,
            ..
        }
    ));
    assert!(
        matches!(&by_ts(1009).body, WireBody::Gallery { items, text: Some(_) } if items.len() == 2)
    );
    assert!(matches!(&by_ts(1010).body, WireBody::Sticker { id, .. } if id == "sticker-1"));
    assert!(matches!(&by_ts(1011).body, WireBody::Poll { title } if title == "Lunch?"));
    assert!(
        matches!(&by_ts(1012).body, WireBody::System { kind, .. } if kind == "ParticipantsChangedDiffV2")
    );
    assert_eq!(by_ts(1013).body, WireBody::Other("Hologram".into()));

    let custom = by_ts(1014).from.as_ref().unwrap();
    assert_eq!(
        (custom.guid.as_deref(), custom.display_name.as_deref()),
        (None, Some("Team Bot"))
    );

    // Paging: a smaller limit means the page may not reach the start.
    assert!(
        !parse_history(&fixture("research-history-page.json"), chat, 14)
            .unwrap()
            .reached_start
    );
}

#[test]
fn synthetic_history_decodes_personal_and_group_calls() {
    let raw = fixture("synthetic-history-calls.json");
    let page = |index: usize| {
        let chat = raw["Chats"][index]["ChatId"].as_str().unwrap();
        parse_history(&raw, chat, 50).unwrap()
    };
    let personal = page(0);
    assert_eq!((personal.messages.len(), personal.skipped), (3, 0));
    let audio = |reason, duration_secs| {
        WireBody::Call(WireCall::Personal {
            reason,
            duration_secs,
            video: false,
        })
    };
    assert_eq!(personal.messages[0].body, audio(Some(2), Some(312)));
    // IncrementUnreadCounter beside the second body is not the message kind.
    assert_eq!(personal.messages[1].body, audio(Some(1), None));
    assert_eq!(personal.messages[2].body, audio(None, None));

    let group = page(1);
    assert_eq!((group.messages.len(), group.skipped), (3, 0));
    assert_eq!(
        group.messages[0].body,
        WireBody::Call(WireCall::GroupStarted)
    );
    assert_eq!(group.messages[1].body, WireBody::Call(WireCall::GroupEnded));
    assert_eq!(group.messages[2].body, WireBody::Call(WireCall::GroupEnded));
}

fn decode_system(system: Value) -> WireBody {
    let raw = serde_json::json!({
        "ClientMessage": {"SystemMessage": system},
        "ServerMessageInfo": {"Timestamp": 1}
    });
    parse_server_message(&raw, Some("chat")).unwrap().body
}

#[test]
fn personal_call_fields_distinguish_missing_from_invalid_values() {
    use serde_json::json;

    for (fields, reason, duration_secs, video) in [
        (json!({}), None, None, true),
        (json!(null), None, None, true),
        (
            json!({"CallType": 0, "Reason": 0, "DurationSeconds": 0}),
            Some(0),
            Some(0),
            true,
        ),
        (
            json!({"CallType": 9, "Reason": -1, "DurationSeconds": -1}),
            Some(-1),
            None,
            false,
        ),
        (
            json!({"CallType": "VIDEO", "Reason": "TIMEOUT", "DurationSeconds": "42"}),
            None,
            None,
            false,
        ),
        (
            json!({"CallType": null, "Reason": 1.5, "DurationSeconds": 0.5}),
            None,
            None,
            false,
        ),
        (
            json!({"CallType": "0", "Reason": "2", "DurationSeconds": u64::MAX}),
            None,
            Some(u64::MAX),
            false,
        ),
    ] {
        assert_eq!(
            decode_system(json!({"PersonalMeetingEndedMessage": fields})),
            WireBody::Call(WireCall::Personal {
                reason,
                duration_secs,
                video,
            }),
            "{fields}"
        );
    }
}

#[test]
fn call_keys_take_priority_without_changing_other_system_events() {
    use serde_json::json;

    assert_eq!(
        decode_system(json!({"MeetingEndedMessage": {}})),
        WireBody::Call(WireCall::GroupEnded)
    );
    assert_eq!(
        decode_system(json!({"MeetingStartedMessage": {}, "MeetingEndedMessage": {}})),
        WireBody::Call(WireCall::GroupStarted)
    );
    assert_eq!(
        decode_system(json!({
            "MeetingStartedMessage": {},
            "MeetingEndedMessage": {},
            "PersonalMeetingEndedMessage": {}
        })),
        WireBody::Call(WireCall::Personal {
            reason: None,
            duration_secs: None,
            video: true,
        })
    );
    for kind in ["CallInfo", "ParticipantsChangedDiffV2"] {
        assert_eq!(
            decode_system(json!({(kind): {}})),
            WireBody::System {
                kind: kind.into(),
                text: None,
            }
        );
    }
}

/// A live history frame (2026-11-28, `research-history-voice.json`) holding one voice message the
/// app account sent from the web client: ids, names and the transcript are placeholders, every
/// number (timestamps, `Duration`, `Size`) and the `Waveform` string are verbatim. `Duration` is
/// the raw wire integer (milliseconds); the waveform is base64 of packed 4-bit levels (200 here).
#[test]
fn live_voice_history_fixture() {
    let chat = "0/0/33333333-3333-4333-8333-333333333333";
    let raw = fixture("research-history-voice.json");
    let page = parse_history(&raw, chat, 50).unwrap();
    assert_eq!((page.messages.len(), page.skipped), (1, 0));
    let message = &page.messages[0];
    assert_eq!(message.timestamp, 1_785_853_413_266_064);
    let WireBody::Voice {
        file,
        duration,
        waveform,
    } = &message.body
    else {
        panic!("voice: {:?}", message.body)
    };
    assert_eq!(file.id, "bucket-b/bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb");
    assert_eq!(
        (file.name.as_deref(), file.size),
        (Some("voice.ogg"), Some(4517))
    );
    assert_eq!(*duration, Some(2494));
    let levels = waveform.as_deref().expect("the live Waveform decodes");
    assert_eq!(levels.len(), 200);
    assert!(levels.iter().all(|&l| l <= 15));
    assert_eq!(&levels[..14], [0; 14]);
    assert_eq!(&levels[14..20], [3, 6, 5, 4, 5, 5]);
    assert_eq!(levels.iter().map(|&l| u32::from(l)).sum::<u32>(), 1002);

    // Without the waveform, or with one that is not base64, the message is still a voice message.
    for waveform in [None, Some("not base64!"), Some("")] {
        let mut raw = raw.clone();
        let voice =
            &mut raw["Chats"][0]["Messages"][0]["ServerMessage"]["ClientMessage"]["Plain"]["Voice"];
        match waveform {
            Some(text) => voice["Waveform"] = text.into(),
            None => {
                voice.as_object_mut().unwrap().remove("Waveform");
            }
        }
        let page = parse_history(&raw, chat, 50).unwrap();
        assert!(
            matches!(
                &page.messages[0].body,
                WireBody::Voice {
                    duration: Some(2494),
                    waveform: None,
                    ..
                }
            ),
            "{waveform:?}"
        );
    }
}

/// A live history frame (2026-11-28, `research-history-video.json`) holding one video file with a
/// `PreviewHint.VideoPreview`: ids, the file name, the display name, the payload and the
/// `BlurHash` are placeholders, every number (timestamps, `Size`, `Source`, `Width`, `Height`,
/// `DurationMs`) is verbatim. The reaction siblings of the message were removed.
#[test]
fn live_video_history_fixture() {
    let chat = "0/0/33333333-3333-4333-8333-333333333333";
    let raw = fixture("research-history-video.json");
    let page = parse_history(&raw, chat, 50).unwrap();
    assert_eq!((page.messages.len(), page.skipped), (1, 0));
    let message = &page.messages[0];
    assert_eq!(message.timestamp, 1_795_535_249_425_210);
    let WireBody::Video(video) = &message.body else {
        panic!("video: {:?}", message.body)
    };
    assert_eq!(
        video.file.id,
        "bucket-b/cccccccc-cccc-4ccc-8ccc-cccccccccccc"
    );
    assert_eq!(
        (video.file.name.as_deref(), video.file.size),
        (Some("video.mp4"), Some(60_344_549))
    );
    assert_eq!(
        (video.width, video.height, video.duration_ms),
        (1920, 1080, 221_769)
    );

    // Without the hint (88 % of the live video files) the same message is a plain file.
    let mut raw = raw;
    raw["Chats"][0]["Messages"][0]["ServerMessage"]["ClientMessage"]["Plain"]["MiscFile"]
        .as_object_mut()
        .unwrap()
        .remove("PreviewHint");
    let page = parse_history(&raw, chat, 50).unwrap();
    let WireBody::File(file) = &page.messages[0].body else {
        panic!("file: {:?}", page.messages[0].body)
    };
    assert_eq!(file.name.as_deref(), Some("video.mp4"));
}

#[test]
fn users_fixture() {
    let users = parse_users(&fixture("research-users.json")["data"]).unwrap();
    assert_eq!(users.len(), 2);
    assert_eq!(users[0].uid.as_deref(), Some("4001"));
    assert_eq!(users[0].avatar_id.as_deref(), Some("user_avatar/yapic/1/a"));
    assert_eq!(users[1].uid.as_deref(), Some("4002"));
    assert_eq!(
        users[1].avatar_id, None,
        "an empty avatar id means no avatar"
    );
}

/// One record per observed kind (`live-user-record.json`, shapes of research R1, placeholder
/// values): every line decodes, and the lines a record lacks are absent.
#[test]
fn live_user_record_fixture() {
    let data = fixture("live-user-record.json");
    let guid = |n: u8| format!("00000000-0000-4000-8000-00000000000{n}");
    let card = |n: u8| {
        parse_user_card(&data, &guid(n))
            .unwrap()
            .unwrap_or_else(|| panic!("record {n} decodes"))
    };
    // Every record decodes to its own guid, and an unknown guid is not found.
    for n in 1..=6 {
        assert_eq!(card(n).guid, guid(n));
    }
    assert_eq!(parse_user_card(&data, &guid(7)), Ok(None));

    let colleague = card(1);
    assert_eq!(
        (
            colleague.display_name.as_deref(),
            colleague.avatar_id.as_deref(),
            colleague.position.as_deref(),
            colleague.department.as_deref(),
            colleague.email.as_deref(),
        ),
        (
            Some("<name>"),
            Some("user_avatar/yapic/1/placeholder"),
            Some("<position>"),
            Some("<department>"),
            Some("<email>")
        )
    );
    assert_eq!((colleague.nickname, colleague.deleted), (None, false));

    // An external person: a name and nothing else.
    let external = card(2);
    assert_eq!(external.display_name.as_deref(), Some("<name>"));
    assert_eq!(
        (
            external.avatar_id,
            external.position,
            external.department,
            external.email,
            external.nickname,
            external.deleted
        ),
        (None, None, None, None, None, false)
    );

    // A deleted account: a blank `public_name`, the lines still decoded, the flag set.
    let deleted = card(3);
    assert!(deleted.deleted);
    assert_eq!(deleted.display_name.as_deref(), Some("<name>"));
    assert_eq!(
        (deleted.position.as_deref(), deleted.email.as_deref()),
        (Some("<position>"), Some("<email>"))
    );

    // Employment removed, the account alive: no position, not deleted, the rest as it is.
    let removed = card(4);
    assert!(!removed.deleted);
    assert_eq!(removed.position, None);
    assert_eq!(removed.department.as_deref(), Some("<department>"));
    assert_eq!(removed.email.as_deref(), Some("<email>"));

    // A bot: a nickname, no email, no avatar; `status` and `is_robot` are not read.
    let bot = card(5);
    assert_eq!(bot.nickname.as_deref(), Some("<nickname>"));
    assert_eq!((bot.email, bot.avatar_id, bot.position), (None, None, None));

    // The account itself: the top-level `email` and `nickname`, `organizations` ignored.
    let own = card(6);
    assert_eq!(
        (own.email.as_deref(), own.nickname.as_deref()),
        (Some("<email>"), Some("<nickname>"))
    );
    assert_eq!(own.position.as_deref(), Some("<position>"));
}

#[test]
fn push_fixtures() {
    let Ok(PushEvent::MessageUpserted(edit)) = decode_push(&fixture("research-push-edit.json"))
    else {
        panic!("edit")
    };
    assert!(edit.edited);
    assert_eq!(edit.timestamp, 1_784_000_000_001_001);
    assert!(matches!(&edit.body, WireBody::Text(t) if t == "edited via push"));

    assert_eq!(
        decode_push(&fixture("research-push-deleted.json")),
        Ok(PushEvent::MessageDeleted {
            chat: "0/0/33333333-3333-4333-8333-333333333333".into(),
            timestamp: 1_784_000_000_001_002
        })
    );
}

/// Live captures of `Pin` pushes (`research-push-pin*.json`, 2026-11-27, chat id and guids replaced by
/// placeholders, timestamps verbatim): a `Timestamp` pins, its absence unpins; the action time is
/// `LastEditTimestamp`, never the pinned message's own `Timestamp`.
#[test]
fn live_pin_push_fixtures() {
    let chat = "00000001-0000-4000-8000-000000000001_00000002-0000-4000-8000-000000000002";
    // Pin of A (the older message).
    assert_eq!(
        decode_push(&fixture("research-push-pin.json")),
        Ok(PushEvent::PinChanged {
            chat: chat.into(),
            pinned: Some(1_795_800_545_954_038),
            at: Some(1_795_800_682_870_038)
        })
    );
    // B (newer) replaces A: the pinned message is newer, the action time later.
    assert_eq!(
        decode_push(&fixture("research-push-pin-replaced-newer.json")),
        Ok(PushEvent::PinChanged {
            chat: chat.into(),
            pinned: Some(1_795_800_549_275_038),
            at: Some(1_795_800_826_776_038)
        })
    );
    // A (older) replaces B: the pinned message is older than the replaced one, the action time newer.
    assert_eq!(
        decode_push(&fixture("research-push-pin-replaced.json")),
        Ok(PushEvent::PinChanged {
            chat: chat.into(),
            pinned: Some(1_795_800_545_954_038),
            at: Some(1_795_800_969_725_038)
        })
    );
    assert_eq!(
        decode_push(&fixture("research-push-pin-removed.json")),
        Ok(PushEvent::PinChanged {
            chat: chat.into(),
            pinned: None,
            at: Some(1_795_801_115_044_038)
        })
    );
}

/// Synthetic page (`research-history-important.json`, built from the documented `IsImportant`
/// shape, not a live capture): the flag is true only for a literal JSON `true` on a live message.
#[test]
fn synthetic_history_marks_important_rows() {
    let chat = "0/0/44444444-4444-4444-8444-444444444444";
    let page = parse_history(&fixture("research-history-important.json"), chat, 50).unwrap();
    assert_eq!(page.messages.len(), 7);
    assert_eq!(page.skipped, 0);
    let flags: Vec<bool> = page.messages.iter().map(|m| m.important).collect();
    assert_eq!(
        flags,
        [true, false, false, false, true, false, true],
        "true, false, missing, non-bool, photo, deleted, edited"
    );
    assert!(matches!(&page.messages[0].body, WireBody::Text(t) if t == "important text"));
    assert!(matches!(page.messages[4].body, WireBody::Image(_)));
    assert_eq!(page.messages[5].body, WireBody::Deleted);
    assert!(page.messages[6].edited);
    assert_eq!(
        page.messages[0].raw["ClientMessage"]["Plain"]["IsImportant"], true,
        "raw keeps the flag"
    );
}

/// Every existing fixture predates the importance flag: all of its messages are not important.
#[test]
fn existing_fixtures_decode_as_not_important() {
    let chat = "0/0/33333333-3333-4333-8333-333333333333";
    let page = parse_history(&fixture("research-history-page.json"), chat, 50).unwrap();
    assert!(page.messages.iter().all(|m| !m.important));

    let chats = parse_chat_list(
        &fixture("research-chat-list.json"),
        &DEFAULT_EXCLUDED_NAMESPACES,
    )
    .unwrap();
    let last: Vec<_> = chats
        .iter()
        .filter_map(|c| c.last_message.as_ref())
        .collect();
    assert!(!last.is_empty());
    assert!(last.iter().all(|m| !m.important));

    for name in ["research-push-edit.json", "live-push-message.json"] {
        let Ok(PushEvent::MessageUpserted(m)) = decode_push(&fixture(name)) else {
            panic!("{name}")
        };
        assert!(!m.important, "{name}");
    }
}

/// Pushes captured on a live account (2026-11-20), identifiers and text replaced.
#[test]
fn live_push_fixtures() {
    let Ok(PushEvent::MessageUpserted(message)) = decode_push(&fixture("live-push-message.json"))
    else {
        panic!("message")
    };
    assert_eq!(message.timestamp, 1_795_172_236_485_108);
    assert!(matches!(&message.body, WireBody::Text(t) if t == "live sample text"));
    assert_eq!(
        message.from.unwrap().display_name.as_deref(),
        Some("Test User")
    );

    // Read on another device: `NotificationBehaviour` comes along and must not hide it.
    assert_eq!(
        decode_push(&fixture("live-push-seen-marker.json")),
        Ok(PushEvent::ChatChanged {
            chat: "100/0/00000003-0000-4000-8000-000000000003_1795070677887127".into()
        })
    );
    assert_eq!(
        decode_push(&fixture("live-push-typing.json")),
        Ok(PushEvent::Typing {
            chat: "100/0/00000005-0000-4000-8000-000000000005_1795170823506046".into(),
            user: "00000006-0000-4000-8000-000000000006".into(),
            name: None,
            timeout_secs: None,
        })
    );
}

#[test]
fn live_heartbeat_push_fixture() {
    let mut body = fixture("live-push-heartbeat.json");
    let expected = |until| {
        Ok(PushEvent::Presence {
            user: "00000001-0000-4000-8000-000000000001".into(),
            presence: WirePresence::Online {
                last_seen: 1_795_172_228_977_025,
                until,
            },
        })
    };
    assert_eq!(decode_push(&body), expected(1_795_172_288_977_025));
    body["ClientMessage"]["Heartbeat"]["OnlineUntil"] = 300.into();
    assert_eq!(decode_push(&body), expected(1_795_172_528_977_025));
    body["ServerMessageInfo"]["From"] = serde_json::Value::Null;
    assert_eq!(
        decode_push(&body),
        Ok(PushEvent::Ignored {
            kind: "Heartbeat".into()
        })
    );
}

/// The reaction push captured live: a first reaction (`Replace`) with its counts and the actor's own entry.
#[test]
fn live_reaction_push_fixture() {
    assert_eq!(
        decode_push(&fixture("live-push-reaction.json")),
        Ok(PushEvent::Reaction {
            chat: "0/0/00000003-0000-4000-8000-000000000003".into(),
            timestamp: 1_795_070_677_887_127,
            actor: Some("00000007-0000-4000-8000-000000000007".into()),
            action: Some(ReactionAction::Replace),
            code: Some(100101),
            reactions: WireReactions {
                counts: vec![WireReactionCount {
                    code: 100101,
                    count: 1
                }],
                version: Some(2),
                recent: vec![WireReactor {
                    user: Some("00000007-0000-4000-8000-000000000007".into()),
                    code: 100101,
                    timestamp: Some(1_795_172_185_683_559),
                }],
            },
        })
    );
}

/// Removing the last reaction: no `Reactions` key, only a newer `ReactionsVersion` (synthetic).
#[test]
fn removed_reaction_push_fixture_decodes_with_empty_counts() {
    assert_eq!(
        decode_push(&fixture("research-push-reaction-removed.json")),
        Ok(PushEvent::Reaction {
            chat: "0/0/00000003-0000-4000-8000-000000000003".into(),
            timestamp: 1_795_070_677_887_127,
            actor: Some("00000007-0000-4000-8000-000000000007".into()),
            action: Some(ReactionAction::Remove),
            code: None,
            reactions: WireReactions {
                counts: vec![],
                version: Some(3),
                recent: vec![]
            },
        })
    );
}

/// The echo of an own send carries the `PayloadId` the sender chose.
#[test]
fn live_echo_fixture_carries_the_payload_id() {
    let Ok(PushEvent::MessageUpserted(message)) = decode_push(&fixture("live-push-message.json"))
    else {
        panic!("message")
    };
    assert_eq!(message.payload_id.as_deref(), Some("fake-payload-id"));
}

/// The `search` reply of a real account (2026-11-24, redacted: names, texts, titles, e-mail and
/// organisation names are `<...>`, ids are `00000000-0000-4000-8000-0000000000NN`; keys, structure
/// and numbers are kept). The three sets come from three queries: a common word (messages), a
/// chat-title word (chats) and a name prefix (users); each set is complete as received.
///
/// Observed item shape. Every item is `{data, entity, matches, type}`; chats also carry a
/// top-level `member_count`.
/// - messages: `type: "messages"`, `entity: "message"`, `matches.text` = matched word forms
///   (stemming: `всем` matched `всему`); `data` = `{ClientMessage: {Plain: {ChatId, PayloadId,
///   Text: {MessageText}}}, ServerMessageInfo: {From: {AvatarId, DisplayName, Guid, PhoneId,
///   Version}, PrevTimestamp?, SeqNo, Timestamp, Version}}`, i.e. a `ServerMessage`.
///   `PrevTimestamp` is absent on a chat's first message. The hit carries no chat title. Only
///   `Plain` bodies were observed, so decoding tolerates any `ClientMessage` shape.
/// - users: `type: "users_pvp"`, `entity: "user"`, `matches: {}`, `data` = `{account_category,
///   avatar_id, contacts[], display_name, employee_info{..}, employees_info[..], gender, guid,
///   phone_id, public_name, registration_status, version}`. The set is not the chat partners
///   (about 15 name queries matched one unrelated record), so it is usually empty.
/// - chats: `type: "chats"`, `entity: "chat"`, `matches.name` (word prefix: `Dev` matched
///   `DevOps`), `data` = `{avatar_id?, chat_id, create_timestamp, description, members[guid],
///   members_count, name, public, rights[], role, role_version, roles{admin: [guid]}, version}`;
///   `chat_id` has the chat-list format (`0/22/<guid>`), and a hit can be absent from the loaded
///   chat list. Server matching is not the local substring filter.
///
/// Paging: `total` is the number of items in this reply (`total == min(limit, matches)`), `limit`
/// echoes the request, `page` and `pages` were always 1, so the server never reports that more
/// exists. An extra page parameter changes nothing: `page` (0, 1, 2, also next to `limit`),
/// `page_num`, `pageNumber`, `page_number`, `offset`, `skip`, `start`, `from`, `after`, `cursor`
/// and `next_page` all returned the first page unchanged, without an error code. Pagination is
/// therefore unsupported and stays a follow-up.
#[test]
fn live_search_fixture() {
    let raw = fixture("live-search.json");
    let text = raw.to_string().to_lowercase();
    for needle in ["session_id", "sessionid2", "csrf", "cookie", "@yandex"] {
        assert!(!text.contains(needle), "live-search contains {needle}");
    }

    let all = [
        SearchEntity::Messages,
        SearchEntity::Users,
        SearchEntity::Chats,
    ];
    let reply = parse_search(&raw, &all).unwrap();
    for set in [&reply.messages, &reply.users, &reply.chats] {
        assert_eq!((set.limit, set.page, set.pages), (10, 1, 1));
        assert_eq!(set.total as usize, set.items.len(), "every set is complete");
    }
    let hits = &reply.decoded;
    assert_eq!(hits.skipped, 0, "every captured item has an address");

    assert_eq!(hits.messages.len(), 7);
    let first = &hits.messages[0];
    assert_eq!(first.chat, "0/22/00000000-0000-4000-8000-000000000001");
    assert_eq!(first.timestamp, 1_790_838_566_171_053);
    assert!(matches!(&first.body, WireBody::Text(t) if t == "<message text>"));
    let from = first.from.as_ref().unwrap();
    assert_eq!(
        from.guid.as_deref(),
        Some("00000000-0000-4000-8000-000000000002")
    );
    assert_eq!(from.display_name.as_deref(), Some("<name>"));
    assert_eq!(
        from.avatar_id.as_deref(),
        Some("user_avatar/yapic/1/placeholder")
    );
    assert_eq!(
        hits.messages
            .iter()
            .filter(|m| m.chat.ends_with("0001"))
            .count(),
        5
    );
    // The last hit has no `PrevTimestamp`: still decoded.
    assert_eq!(hits.messages[6].timestamp, 1_769_608_744_339_002);

    let [user] = hits.users.as_slice() else {
        panic!("{:?}", hits.users)
    };
    assert_eq!(user.guid, "00000000-0000-4000-8000-000000000009");
    assert_eq!(user.display_name.as_deref(), Some("<name>"));
    assert_eq!(
        user.avatar_id.as_deref(),
        Some("user_avatar/yapic/1/placeholder")
    );

    let [with_avatar, without_avatar] = hits.chats.as_slice() else {
        panic!("{:?}", hits.chats)
    };
    assert_eq!(with_avatar.id, "0/22/00000000-0000-4000-8000-000000000011");
    assert_eq!(with_avatar.kind, WireChatKind::Group);
    assert_eq!(with_avatar.title.as_deref(), Some("<chat title>"));
    assert!(
        with_avatar
            .avatar_id
            .as_deref()
            .unwrap()
            .starts_with("chat_avatar/")
    );
    assert_eq!(with_avatar.members_count, Some(4));
    assert_eq!(
        without_avatar.id,
        "0/22/00000000-0000-4000-8000-000000000017"
    );
    assert_eq!(without_avatar.avatar_id, None);
    assert_eq!(without_avatar.members_count, Some(5));
}

/// The messages set of the global capture stands in for an in-chat reply until the live task 0.3
/// records one: both carry the same item shape (`data` is a bare `ServerMessage`), so the in-chat
/// parser keeps the five hits of the first chat and drops the two of other chats.
#[test]
fn the_in_chat_parser_reads_the_message_hits_of_the_asked_chat_from_the_live_shape() {
    let raw = fixture("live-search.json");
    let reply = parse_in_chat(&raw, "0/22/00000000-0000-4000-8000-000000000001").unwrap();
    assert_eq!(reply.hits.len(), 5);
    assert_eq!((reply.foreign, reply.skipped), (2, 0));
    assert!(
        reply
            .hits
            .iter()
            .all(|h| h.chat == "0/22/00000000-0000-4000-8000-000000000001")
    );
    let first = &reply.hits[0];
    assert_eq!(first.timestamp, 1_790_838_566_171_053);
    assert!(matches!(&first.body, WireBody::Text(t) if t == "<message text>"));
    assert_eq!(
        first.from.as_ref().and_then(|f| f.guid.as_deref()),
        Some("00000000-0000-4000-8000-000000000002")
    );
    let other = parse_in_chat(&raw, "0/22/not-in-the-capture").unwrap();
    assert_eq!((other.hits.len(), other.foreign), (0, 7));
}

/// A `get_chat_members` page of a real group (2026-11-24; four users from different groups to
/// cover every key seen, placeholders for names, e-mails, positions, organisations and ids).
/// `groups` and `departments` were empty in all 70 groups probed, so they are not modelled.
#[test]
fn live_members_group_fixture() {
    let members = parse_members(&fixture("live-members-group.json")).unwrap();
    assert_eq!(members.skipped, 0);
    let [admin, member, required_only, deleted] = members.users.as_slice() else {
        panic!("{:?}", members.users)
    };

    assert_eq!(
        (admin.guid.as_str(), &admin.role),
        (
            "00000000-0000-4000-8000-000000000001",
            &WireMemberRole::Admin
        )
    );
    assert_eq!(admin.display_name.as_deref(), Some("<name>"));
    assert_eq!(
        admin.avatar_id.as_deref(),
        Some("user_avatar/yapic/1/placeholder")
    );
    assert!(!admin.deleted);

    assert_eq!(member.role, WireMemberRole::Member);
    assert!(!member.deleted);

    // Only the keys every user carries: no avatar.
    assert_eq!(required_only.guid, "00000000-0000-4000-8000-000000000003");
    assert_eq!(required_only.role, WireMemberRole::Member);
    assert_eq!(
        (
            required_only.display_name.as_deref(),
            required_only.avatar_id.as_deref()
        ),
        (Some("<name>"), None)
    );

    assert!(deleted.deleted);
    assert_eq!(deleted.role, WireMemberRole::Member);

    // Empty `groups` and `departments` change nothing; neither does a page without them.
    let raw = fixture("live-members-group.json");
    assert_eq!(raw["groups"], serde_json::json!([]));
    assert_eq!(raw["departments"], serde_json::json!([]));
    let users_only = serde_json::json!({ "users": raw["users"] });
    assert_eq!(parse_members(&users_only).unwrap(), members);
}

/// What the server says for private chats, the self chat and channels: an error body, no users.
#[test]
fn live_members_refusal_fixture() {
    let refusal = fixture("live-members-private.json");
    assert_eq!(refusal["status"], "error");
    assert_eq!(
        refusal["data"]["code"],
        "no_permissions_for_this_chat_operation"
    );
    assert!(
        parse_members(&refusal["data"]).is_err(),
        "an error body is not a member page"
    );
}

/// Live `create_private_chat` reply (task 5.1, 2026-11-27, request `{guid, wait_for_update: true}`
/// with no `onetime_user_token`): `status: ok`, `data` = the chat (`data.chat.chat_id`) and the
/// partner's user object. The chat already existed, so this is the "open an existing chat" answer.
#[test]
fn live_create_private_fixture() {
    let reply = fixture("live-create-private.json");
    assert_eq!(reply["status"], "ok");
    let data = &reply["data"];
    assert_eq!(
        created_chat_id(data).as_deref(),
        Some("00000000-0000-4000-8000-0000000000b1_00000000-0000-4000-8000-0000000000a1")
    );
    assert_eq!(data["chat"]["private"], true);
    assert_eq!(data["chat"]["members_count"], 2);
    // The group parser reads the same envelope without inventing refusals.
    let created = parse_created_chat(data);
    assert!(created.refused.is_empty());
    assert_eq!(created.chat, created_chat_id(data));
}

/// Live `create_chat` reply (task 6.2, 2026-11-27, flag-on payload): `status: ok` and `data` is
/// the new chat itself, so the id is `data.chat_id` (not `data.chat.chat_id` as the web bundle
/// suggested); there is no `errors` key when every participant was added.
#[test]
fn live_create_chat_fixture() {
    let reply = fixture("live-create-chat.json");
    assert_eq!(reply["status"], "ok");
    let data = &reply["data"];
    let created = parse_created_chat(data);
    assert_eq!(
        created.chat.as_deref(),
        Some("0/0/00000000-0000-4000-8000-0000000000c1")
    );
    assert!(created.refused.is_empty());
    assert_eq!(data["members_count"], 2);
    assert_eq!(data["role"], "admin");
}

/// Live `create_chat` reply for a channel (task 2.2 of `move-create-actions-to-menu`, 2026-11-30,
/// body `{channel: true, is_public: true, permissions: {users: []}}`, no organisation header):
/// the same envelope as a group's (`data` is the chat, `data.chat_id`, no `errors`), with a
/// namespace-1 id, `channel: true`, `public: true` and an `invite_hash`, and the creator as the
/// only member and `admin`. Names, ids and the invite hash are placeholders.
#[test]
fn live_create_channel_fixture() {
    let reply = fixture("live-create-channel.json");
    assert_eq!(reply["status"], "ok");
    let data = &reply["data"];
    let created = parse_created_chat(data);
    assert_eq!(
        created.chat.as_deref(),
        Some("1/0/00000000-0000-4000-8000-0000000000d1")
    );
    assert!(created.refused.is_empty());
    assert_eq!(created.chat, created_chat_id(data));
    // The id's namespace is the channel's: the list rule `namespace_of == 1` names it a channel.
    assert_eq!(namespace_of(created.chat.as_deref().unwrap()), Some(1));
    assert_eq!(data["channel"], true);
    assert_eq!(data["public"], true);
    assert!(data["invite_hash"].is_string());
    assert_eq!(data["role"], "admin");
    assert_eq!(data["members_count"], 1);
    assert!(data.get("errors").is_none());
}

/// A live `list_reactions` page (2026-11-27, `research-reactors-page.json`: the first four entries
/// of a group message with 16 reactors, `Limit` 4, identities replaced by placeholders and
/// timestamps rebased): newest first, every entry carries `Type`, `Timestamp` and a full
/// `UserInfo`, and the reply has a top-level `ReadsVersion` the client ignores. The variants
/// below (a user without an avatar or a name, a missing `Timestamp`) were not observed live.
#[test]
fn live_reactors_page() {
    let mut raw = fixture("research-reactors-page.json");
    let rows = |page: &yandex_proto::wire::WireReactors| {
        page.entries
            .iter()
            .map(|e| {
                (
                    e.guid.rsplit('-').next().unwrap().to_owned(),
                    e.display_name.clone(),
                    e.avatar_id.is_some(),
                    e.code,
                    e.timestamp,
                )
            })
            .collect::<Vec<_>>()
    };
    let page = parse_reactors(&raw).unwrap();
    assert_eq!((page.skipped, page.raw), (0, 4));
    assert_eq!(page.oldest, Some(1795171900000000));
    assert_eq!(
        rows(&page),
        [
            (
                "000000000001".to_owned(),
                Some("Test User 1".to_owned()),
                true,
                100108,
                Some(1795489105771133)
            ),
            (
                "000000000002".to_owned(),
                Some("Test User 2".to_owned()),
                true,
                100108,
                Some(1795176644017321)
            ),
            (
                "000000000003".to_owned(),
                Some("Test User 3".to_owned()),
                true,
                100108,
                Some(1795172896602932)
            ),
            (
                "000000000004".to_owned(),
                Some("Test User 4".to_owned()),
                true,
                100104,
                Some(1795171900000000)
            ),
        ]
    );

    // Not observed live: the third user without an avatar, the fourth without a name and an
    // avatar, the second without a timestamp (it still counts as a raw entry).
    raw["UserReactions"][2]["UserInfo"]
        .as_object_mut()
        .unwrap()
        .remove("AvatarId");
    let fourth = raw["UserReactions"][3]["UserInfo"].as_object_mut().unwrap();
    fourth.remove("AvatarId");
    fourth.remove("DisplayName");
    raw["UserReactions"][1]
        .as_object_mut()
        .unwrap()
        .remove("Timestamp");
    let page = parse_reactors(&raw).unwrap();
    assert_eq!((page.skipped, page.raw), (0, 4));
    assert_eq!(page.oldest, Some(1795171900000000));
    let rows = rows(&page);
    assert_eq!(rows[1].4, None);
    assert_eq!((rows[2].1.is_some(), rows[2].2), (true, false));
    assert_eq!((rows[3].1.clone(), rows[3].2), (None, false));
}

/// What the server answered live (2026-11-27) for a message nobody reacted to, and for a read it
/// refuses: an empty list has no `UserReactions` key (only `ReadsVersion`); a refusal is
/// `Status` 4 with an `ErrorInfo {Message, WorkerId}` and no `Details` ("message not found" for a
/// timestamp that does not exist, "chat not found" for an unknown chat id, "reactions are
/// anonymous" for a channel message).
#[test]
fn live_reactors_empty_and_refused_replies() {
    let empty = parse_reactors(&serde_json::json!({ "ReadsVersion": 6539 })).unwrap();
    assert_eq!((empty.raw, empty.skipped, empty.oldest), (0, 0, None));
    assert!(empty.entries.is_empty());

    let refused = serde_json::json!({
        "ErrorInfo": { "Message": "reactions are anonymous", "WorkerId": 137 },
        "ReadsVersion": 2648,
        "Status": 4
    });
    let err = parse_reactors(&refused).unwrap_err();
    assert!(
        err.to_string().contains("ENTITY_NOT_FOUND"),
        "a refused read is an error, not an empty page: {err}"
    );
    // The reason is the server's `ErrorInfo.Message`, not lost with the missing `Details`.
    let yandex_proto::error::ProtoError::Protocol(text) = &err else {
        panic!("a refusal is a protocol error: {err}");
    };
    assert_eq!(
        yandex_proto::wire::refusal_reason(text),
        Some("reactions are anonymous")
    );
}

/// The `whoami` reply of a real account (2026-11-24, placeholders): no status set, so
/// `UserStatus` is `{}`. The populated shape was not observed live; the variants below are
/// synthetic and follow the web client's `CustomStatus.Text` path.
#[test]
fn live_whoami_fixture() {
    let mut raw = fixture("live-whoami.json");
    let profile = parse_profile(&raw).unwrap();
    assert_eq!(
        profile.guid.as_deref(),
        Some("00000000-0000-4000-8000-000000000001")
    );
    assert_eq!(profile.name.as_deref(), Some("<name>"));
    assert_eq!(
        profile.avatar_id.as_deref(),
        Some("user_avatar/yapic/1/placeholder")
    );
    assert_eq!(
        profile.status_text, None,
        "an empty UserStatus is no status"
    );

    raw["UserStatusInfo"]["UserStatus"] = serde_json::json!({ "Availability": "Away", "CustomStatus": { "Emoji": "x", "Text": "Out of office" } });
    assert_eq!(
        parse_profile(&raw).unwrap().status_text.as_deref(),
        Some("Out of office")
    );
    raw["UserStatusInfo"]["UserStatus"] = serde_json::json!({ "text": "Out of office" });
    assert_eq!(
        parse_profile(&raw).unwrap().status_text,
        None,
        "the flat `text` key is not the server's shape"
    );
}

/// Synthetic captures of the status shapes (the live ones are task 0.4's): a `whoami` with a
/// populated `UserStatus`, a `subscribe` reply with `LastMessages[]`, and a custom status push.
#[test]
fn synthetic_own_status_fixtures() {
    let status = parse_own_status(&fixture("synthetic-own-status-whoami.json")).unwrap();
    assert_eq!(status.availability, Availability::Away);
    assert_eq!(status.notifications, Notifications::Disabled);
    assert_eq!(
        status.duration_secs.map(std::num::NonZeroU32::get),
        Some(1800)
    );
    assert_eq!(status.set_at_micros, Some(1_700_000_000_000_000));
    assert_eq!(status.server_time_micros, Some(1_700_000_600_000_000));
    let custom = status.custom.expect("a custom status");
    assert_eq!(
        (custom.text.as_str(), custom.emoji.as_str()),
        ("synthetic status text", "<emoji>")
    );

    // The unset live shape is the other end of the same reader.
    let unset = parse_own_status(&fixture("live-whoami.json")).unwrap();
    assert_eq!(unset.availability, Availability::Default);
    assert_eq!(unset.custom, None);
    assert_eq!(unset.duration_secs, None);
    assert_eq!(unset.server_time_micros, Some(1_700_000_000_000_000));

    let entries =
        parse_status_subscription(&fixture("synthetic-status-subscribe-reply.json")).unwrap();
    assert_eq!(entries.len(), 2, "the heartbeat entry is not a status");
    assert_eq!(entries[0].guid, "00000000-0000-4000-8000-000000000001");
    assert_eq!(entries[0].status.availability, Availability::Busy);
    assert_eq!(entries[0].status.notifications, Notifications::Enabled);
    assert_eq!(
        entries[0]
            .status
            .duration_secs
            .map(std::num::NonZeroU32::get),
        Some(3600)
    );
    assert_eq!(entries[0].status.set_at_micros, Some(1_700_000_100_000_000));
    assert!(
        entries
            .iter()
            .all(|e| e.status.server_time_micros == Some(1_700_000_600_000_000)),
        "every entry carries the reply's CurrentTime"
    );
    assert_eq!(entries[1].guid, "00000000-0000-4000-8000-000000000002");
    assert_eq!(entries[1].status.availability, Availability::Default);

    let mut body = fixture("synthetic-push-user-status.json");
    let push = decode_push(&body).unwrap();
    let debug = format!("{push:?}");
    let PushEvent::UserStatus { guid, at, status } = push else {
        panic!("expected a user status");
    };
    assert_eq!(guid, entries[0].guid);
    assert_eq!(at, Some(1_700_000_700_000_000));
    assert_eq!(status.set_at_micros, at);
    assert_eq!(status.server_time_micros, None);
    assert_eq!(status.availability, Availability::DoNotDisturb);
    assert_eq!(status.notifications, Notifications::Disabled);
    assert_eq!(status.duration_secs, std::num::NonZeroU32::new(900));
    assert_eq!(status.custom, Some(custom));
    assert!(!debug.contains("synthetic status text"));
    assert!(!debug.contains("<emoji>"));

    body["ServerMessageInfo"]["From"] = Value::Null;
    assert_eq!(
        decode_push(&body),
        Ok(PushEvent::Ignored {
            kind: "UserStatus".into()
        })
    );
}

/// The thread fixtures are synthetic: no value of the real account, no credential.
#[test]
fn thread_fixtures_hold_no_credentials() {
    for name in ["threads-list", "thread-history"] {
        let text = fixture(&format!("{name}.json")).to_string().to_lowercase();
        for needle in ["session_id", "sessionid2", "csrf", "cookie", "@yandex"] {
            assert!(!text.contains(needle), "{name} contains {needle}");
        }
    }
}

/// The rights, the version and the description of a chat entry. The version is the chat's own
/// (`ChatInfo.Version`): the relation's (`MyRole.Version`, another number on the channel) and a
/// private chat's (`PrivateChatInfo.Version`) are never taken for it.
#[test]
fn a_chat_entry_carries_its_rights_version_and_description() {
    let chats = parse_chat_list(
        &fixture("synthetic-chat-rights.json"),
        &DEFAULT_EXCLUDED_NAMESPACES,
    )
    .unwrap();
    let entry = |title: &str| {
        let chat = chats
            .iter()
            .find(|chat| chat.title.as_deref() == Some(title))
            .unwrap_or_else(|| panic!("no entry {title}"));
        (
            chat.rights.map(|rights| (rights.leave, rights.change)),
            chat.version,
            chat.description.as_deref(),
        )
    };
    assert_eq!(
        entry("Synthetic group"),
        (Some((true, true)), Some(7), Some("Synthetic description"))
    );
    assert_eq!(
        entry("Synthetic member group"),
        (Some((true, false)), Some(3), None)
    );
    assert_eq!(
        entry("Synthetic group without a role"),
        (None, Some(4), None)
    );
    assert_eq!(
        entry("Synthetic channel"),
        (Some((true, true)), Some(12), None)
    );
    assert_eq!(entry("Synthetic Anna"), (Some((false, false)), None, None));
    assert_eq!(entry("Synthetic Self"), (Some((false, false)), None, None));
    assert_eq!(
        entry("Synthetic group without the leave right"),
        (Some((false, false)), Some(6), None)
    );
}

/// `leave` is bit 1 and `change` is bit 4, in the mask and by name.
#[test]
fn the_leave_and_change_rights_are_bits_one_and_four() {
    let none = Rights::default();
    let leave = Rights {
        leave: true,
        ..none
    };
    let change = Rights {
        change: true,
        ..none
    };
    assert_eq!(Rights::from_mask(1 << 1), leave);
    assert_eq!(Rights::from_mask(1 << 4), change);
    assert_eq!(Rights::from_mask(!(1 << 4)).change, none.change);
    assert_eq!(Rights::from_mask(!(1 << 1)).leave, none.leave);
    assert_eq!(
        parse_member_rights(&serde_json::json!({ "chat_member": { "rights": ["change"] } })),
        Some(change)
    );
}

/// The answer to a thread subscription: `{chat_member}` with the rights as names.
#[test]
fn the_rights_after_a_thread_subscription_are_read_from_the_member() {
    let member = |member: serde_json::Value| {
        parse_member_rights(&serde_json::json!({ "chat_member": member }))
    };
    assert_eq!(
        member(serde_json::json!({
            "rights": ["leave", "read", "write", "write_to_thread"], "role": "member", "version": 1,
        })),
        Some(Rights {
            leave: true,
            write: true,
            write_to_thread: true,
            ..Rights::default()
        })
    );
    // An empty list says "no rights"; anything but a list of names says nothing.
    assert_eq!(
        member(serde_json::json!({ "rights": [] })),
        Some(Rights::default())
    );
    for odd in [
        serde_json::json!({}),
        serde_json::json!({ "rights": null }),
        serde_json::json!({ "rights": 3 }),
        serde_json::json!({ "rights": ["join", 7] }),
        serde_json::json!([]),
        serde_json::json!("join"),
        serde_json::json!(null),
    ] {
        assert_eq!(member(odd.clone()), None, "{odd}");
    }
    assert_eq!(parse_member_rights(&serde_json::json!(null)), None);
}

/// The answer to `leave` is the relation itself, not wrapped in `chat_member`.
#[test]
fn the_rights_after_a_leave_are_read_from_the_relation() {
    let relation = serde_json::json!({ "rights": ["join", "read"], "role": "none", "version": 8 });
    assert_eq!(
        parse_member_rights(&relation),
        Some(Rights {
            join: true,
            ..Rights::default()
        })
    );
    assert_eq!(
        parse_member_rights(&serde_json::json!({ "role": "none", "version": 8 })),
        None
    );
}

const PRIVATE_THREAD: &str = "110/0/00000000-0000-4000-8000-000000000002_00000000-0000-4000-8000-000000000003_1784000000001101";
const CHANNEL_THREAD: &str = "101/0/bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb_1784000000001201";

/// The synthetic list answer, built from the key paths of `research-live.md` R5: three good
/// entries in server order (the parent inline on two of them) and three malformed ones.
#[test]
fn thread_list_fixture() {
    let (rows, skipped) = parse_threads(&fixture("threads-list.json"));
    assert_eq!(skipped, 3, "no ChatId, no LastTsMcs, no LastSeqNo");
    let ids: Vec<_> = rows.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, [THREAD, PRIVATE_THREAD, CHANNEL_THREAD]);

    let group = &rows[0];
    assert_eq!(group.last_ts, 1_784_000_000_002_003);
    assert_eq!((group.last_seq, group.last_seen_seq), (3, 1));
    assert!(!group.muted);
    assert_eq!(
        group.parent_state,
        Some(WireThreadState {
            last_seq_no: 3,
            last_ts_mcs: 1_784_000_000_002_003
        })
    );
    let parent = group
        .parent
        .as_ref()
        .expect("the parent rides on the entry");
    assert_eq!(parent.chat, "0/0/aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa");
    assert_eq!(parent.timestamp, 1_784_000_000_001_001);
    assert!(
        matches!(&parent.body, WireBody::Text(t) if t == "synthetic parent of the group thread")
    );
    assert_eq!(
        parent.from.as_ref().and_then(|f| f.display_name.as_deref()),
        Some("Synthetic Anna")
    );

    let private = &rows[1];
    assert_eq!(private.last_ts, 1_784_000_000_003_005);
    assert_eq!((private.last_seq, private.last_seen_seq), (5, 5));
    assert!(private.muted, "Muted: true reads as true");
    assert_eq!(private.parent_state.map(|s| s.last_seq_no), Some(5));
    assert_eq!(
        private.parent.as_ref().map(|p| p.chat.as_str()),
        Some("00000000-0000-4000-8000-000000000002_00000000-0000-4000-8000-000000000003")
    );
}

/// Absent keys: no parent is no error, an absent `LastSeenByMeSeqNo` is 0 and an absent `Muted`
/// is false (the `parse_chat` rules; the second is an assumption, design D3).
#[test]
fn a_thread_entry_without_parent_seen_position_or_mute_flag() {
    let (rows, _) = parse_threads(&fixture("threads-list.json"));
    let bare = &rows[2];
    assert_eq!(bare.id, CHANNEL_THREAD);
    assert_eq!(bare.parent, None);
    assert_eq!(bare.parent_state, None);
    assert_eq!((bare.last_seq, bare.last_seen_seq), (2, 0));
    assert_eq!(bare.last_ts, 1_784_000_000_004_002);
    assert!(!bare.muted);
}

/// `MyRole.Rights` is a mask: `join` is bit 0, `leave` bit 1, `write` bit 3, `change` bit 4 and
/// `write_to_thread` bit 15. Every other bit is ignored, and an entry that does not say is unknown.
#[test]
fn a_thread_entry_carries_the_accounts_rights_when_it_states_them() {
    let rights = |role: serde_json::Value| {
        let mut body = fixture("threads-list.json");
        body["Chats"][0]["MyRole"] = role;
        parse_threads(&body).0[0].rights
    };
    let mask = |mask: i64| rights(serde_json::json!({ "Role": 1, "Rights": mask }));
    let none = Rights::default();
    assert_eq!(mask(0), Some(none));
    assert_eq!(mask(1), Some(Rights { join: true, ..none }));
    assert_eq!(
        mask(1 << 1),
        Some(Rights {
            leave: true,
            ..none
        })
    );
    assert_eq!(
        mask(1 << 3),
        Some(Rights {
            write: true,
            ..none
        })
    );
    assert_eq!(
        mask(1 << 15),
        Some(Rights {
            write_to_thread: true,
            ..none
        })
    );
    assert_eq!(mask(!(1 | 1 << 1 | 1 << 3 | 1 << 4 | 1 << 15)), Some(none));
    for odd in [
        serde_json::json!(null),
        serde_json::json!({}),
        serde_json::json!({ "Rights": null }),
        serde_json::json!({ "Rights": ["leave"] }),
        serde_json::json!(3),
    ] {
        assert_eq!(rights(odd.clone()), None, "{odd}");
    }
}

/// The one-chat `get_chats_info` answer names the rights in the relation, or on the record.
#[test]
fn the_rights_of_one_chat_are_read_from_its_relation() {
    let relation = serde_json::json!({ "rights": ["join", "read"], "role": "none", "version": 1 });
    let joinable = Some(Rights {
        join: true,
        ..Rights::default()
    });
    let first = |record: serde_json::Value| {
        parse_chat_rights(&serde_json::json!({ "chats": [record] }), THREAD)
    };
    assert_eq!(
        first(serde_json::json!({ "chat_id": THREAD, "relations": relation })),
        joinable
    );
    assert_eq!(
        first(serde_json::json!({ "chat_member": relation })),
        joinable
    );
    // `create_chat` and `search` put the names on the record: the same reading, on a live capture.
    let group = fixture("live-create-chat.json")["data"].clone();
    assert_eq!(
        parse_chat_rights(
            &serde_json::json!({ "chats": [group] }),
            group["chat_id"].as_str().unwrap()
        ),
        Some(Rights {
            join: false,
            leave: true,
            write: true,
            change: true,
            write_to_thread: true,
        })
    );
    // Another chat's record, a record that does not say and an empty or odd answer are unknown.
    assert_eq!(
        first(serde_json::json!({ "chat_id": "0/0/other", "relations": relation })),
        None
    );
    assert_eq!(first(serde_json::json!({ "relations": [] })), None);
    assert_eq!(first(serde_json::json!("x")), None);
    for odd in [
        serde_json::json!({ "chats": [] }),
        serde_json::json!({ "chats": {} }),
        serde_json::json!({}),
        serde_json::json!(null),
    ] {
        assert_eq!(parse_chat_rights(&odd, THREAD), None, "{odd}");
    }
}

/// A malformed entry never fails the list and is counted, so the adapter can call the list
/// incomplete; the rows before and after it survive.
#[test]
fn a_malformed_thread_entry_is_skipped_and_counted_not_a_failure() {
    let mut body = fixture("threads-list.json");
    let entries = body["Chats"].as_array_mut().unwrap();
    // Keep the first good entry between two bad ones, and add a third bad one in front.
    let good = entries[0].clone();
    let bad = entries[3].clone();
    entries.clear();
    entries.extend([bad.clone(), good.clone(), bad]);
    let (rows, skipped) = parse_threads(&body);
    assert_eq!((rows.len(), skipped), (1, 2));
    assert_eq!(rows[0].id, THREAD);
}

/// The size from which an answer is not known to be the whole list: 300, what every answer held until
/// a live one of 302 (design D4).
#[test]
fn the_thread_list_limit_is_three_hundred() {
    assert_eq!(THREAD_LIST_LIMIT, 300);
}

const THREAD: &str = "100/0/aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa_1784000000001001";

/// A thread's history is an ordinary history page of the thread's id (no new parser): the
/// replies come oldest first with no `ThreadState` on them, and the parent rides on the entry,
/// not among the messages. An empty page, which ends paging, is the same entry without `Messages`.
#[test]
fn thread_history_parses_through_the_chat_history_parser() {
    let page = parse_history(&fixture("thread-history.json"), THREAD, 5).unwrap();
    assert_eq!(page.chat, THREAD);
    assert_eq!(page.skipped, 0);
    assert_eq!(
        page.messages.len(),
        2,
        "the parent is not a row of the page"
    );
    assert!(page.reached_start, "two rows for a limit of five");
    let times: Vec<_> = page.messages.iter().map(|m| m.timestamp).collect();
    assert_eq!(times, [1_784_000_000_002_001, 1_784_000_000_002_002]);
    assert!(page.messages.iter().all(|m| m.chat == THREAD));
    assert!(matches!(&page.messages[0].body, WireBody::Text(t) if t == "synthetic first reply"));
    assert_eq!(page.messages[1].seq_no, Some(2));

    // A full page at its limit does not end paging.
    let full = parse_history(&fixture("thread-history.json"), THREAD, 2).unwrap();
    assert!(!full.reached_start);

    // The empty page: the entry keeps `ThreadParentMessage` and has no `Messages` key.
    let mut empty = fixture("thread-history.json");
    empty["Chats"][0]
        .as_object_mut()
        .unwrap()
        .remove("Messages")
        .expect("the fixture has replies");
    assert!(empty["Chats"][0].get("ThreadParentMessage").is_some());
    let end = parse_history(&empty, THREAD, 2).unwrap();
    assert!(end.messages.is_empty());
    assert!(end.reached_start);
    assert_eq!(end.skipped, 0);
}

/// A `PLAIN` push whose chat id has the thread shape is an ordinary message push for that id:
/// nothing in the decoder knows thread ids, and none is needed for the live path.
#[test]
fn a_push_for_a_thread_id_is_a_message_upsert_of_that_chat() {
    let mut push = fixture("live-push-message.json");
    *push.pointer_mut("/ClientMessage/Plain/ChatId").unwrap() = Value::String(THREAD.into());
    let Ok(PushEvent::MessageUpserted(message)) = decode_push(&push) else {
        panic!("a thread reply decodes as a message upsert")
    };
    assert_eq!(message.chat, THREAD);
    assert!(matches!(&message.body, WireBody::Text(t) if t == "live sample text"));
}

#[test]
fn live_presence_fixtures() {
    let replies = fixture("live-presence-subscribe-reply.json");
    const ASKED: &str = "00000001-0000-4000-8000-000000000001";
    let read = |case: &str| parse_presence(&replies[case], ASKED, 0);
    assert_eq!(
        read("online"),
        Ok(WirePresence::Online {
            last_seen: 1_700_000_000_000_000,
            until: 1_700_000_060_000_000,
        })
    );
    assert_eq!(
        read("last_seen"),
        Ok(WirePresence::LastSeen(1_700_000_000_000_000))
    );
    assert_eq!(read("nothing_known"), Ok(WirePresence::Unknown));
}

#[test]
fn synthetic_presence_fixtures() {
    const ASKED: &str = "00000000-0000-4000-8000-000000000001";
    let replies = fixture("synthetic-presence-subscribe-reply.json");
    let read = |case: &str| parse_presence(&replies[case], ASKED, 0);
    assert_eq!(
        read("online_single"),
        Ok(WirePresence::Online {
            last_seen: 1_700_000_000_000_000,
            until: 1_700_000_060_000_000,
        })
    );
    assert_eq!(
        read("stale_list"),
        Ok(WirePresence::LastSeen(1_700_000_100_000_000)),
        "the newest heartbeat of the asked person, not the other person's newer one"
    );
    assert_eq!(
        read("window_still_open"),
        Ok(WirePresence::Online {
            last_seen: 1_700_000_000_000_000,
            until: 1_700_000_300_000_000,
        })
    );
    assert_eq!(
        read("window_lapsed"),
        Ok(WirePresence::LastSeen(1_700_000_000_000_000))
    );
    assert_eq!(read("other_person_only"), Ok(WirePresence::Unknown));
    assert_eq!(read("no_heartbeat"), Ok(WirePresence::Unknown));
    assert_eq!(read("nothing_known"), Ok(WirePresence::Unknown));
    assert!(read("refused").is_err());

    // The status subscribe's reply carries the third person's heartbeat entry (no `OnlineUntil`):
    // 300 s before the reply's clock is past the default window.
    let status_reply = fixture("synthetic-status-subscribe-reply.json");
    assert_eq!(
        parse_presence(&status_reply, "00000000-0000-4000-8000-000000000003", 0),
        Ok(WirePresence::LastSeen(1_700_000_300_000_000))
    );
    assert_eq!(
        parse_presence(&status_reply, "00000000-0000-4000-8000-000000000001", 0),
        Ok(WirePresence::Unknown),
        "a status entry is not a heartbeat"
    );
}

/// The live capture of the own status (task 0.4, R8): one write of «Нет на месте» for 30
/// minutes and the reset. The server echoes neither `NotificationMode` 0 nor a custom text that
/// was not sent, and one `Timestamp` (the reply's `TimestampMcs`) is the `set_at` of every
/// later read of that write (`whoami`, the `subscribe` reply). A reset is an empty `UserStatus`
/// with the reset's own `Timestamp`, not an absent one.
#[test]
fn live_own_status_fixture() {
    let capture = fixture("live-own-status.json");
    let acknowledged = |reply: &str| capture[reply]["MessageInfo"]["TimestampMcs"].as_i64();
    let current_time = |reply: &str| capture[reply]["CurrentTime"].as_i64();
    // A subscribe entry and a `whoami` of the same write differ only in the clock of their reply.
    let same_but_the_clock = |entry: &WireOwnStatus, whoami: &WireOwnStatus| {
        WireOwnStatus {
            server_time_micros: whoami.server_time_micros,
            ..entry.clone()
        } == *whoami
    };
    let guid = "00000000-0000-4000-8000-000000000001";

    let away = parse_own_status(&capture["whoami_away"]).unwrap();
    assert_eq!(away.availability, Availability::Away);
    assert_eq!(away.notifications, Notifications::Enabled);
    assert_eq!(
        away.duration_secs.map(std::num::NonZeroU32::get),
        Some(1800)
    );
    assert_eq!(away.custom, None);
    assert_eq!(away.set_at_micros, acknowledged("set_reply"));
    assert!(away.set_at_micros.is_some());
    assert_eq!(away.server_time_micros, current_time("whoami_away"));
    assert!(away.server_time_micros > away.set_at_micros);

    let before = parse_status_subscription(&capture["subscribe_before"]).unwrap();
    assert_eq!(before.len(), 1);
    assert_eq!(before[0].guid, guid);
    assert_eq!(before[0].status.availability, Availability::Default);
    assert_eq!(before[0].status.duration_secs, None);
    assert!(
        before[0].status.set_at_micros.is_some(),
        "an unset status still carries a Timestamp"
    );
    assert_eq!(
        before[0].status.server_time_micros,
        current_time("subscribe_before")
    );
    assert!(before[0].status.server_time_micros.is_some());

    let subscribed = parse_status_subscription(&capture["subscribe_away"]).unwrap();
    assert_eq!(subscribed.len(), 1);
    assert_eq!(subscribed[0].guid, guid);
    assert_eq!(
        subscribed[0].status.server_time_micros,
        current_time("subscribe_away")
    );
    assert!(same_but_the_clock(&subscribed[0].status, &away));

    let reset = parse_own_status(&capture["whoami_reset"]).unwrap();
    assert_eq!(reset.availability, Availability::Default);
    assert_eq!(reset.duration_secs, None);
    assert_eq!(reset.custom, None);
    assert_eq!(reset.set_at_micros, acknowledged("reset_reply"));
    assert!(reset.set_at_micros > away.set_at_micros);
    assert_eq!(reset.server_time_micros, current_time("whoami_reset"));
    let after = parse_status_subscription(&capture["subscribe_reset"]).unwrap();
    assert_eq!(after.len(), 1);
    assert_eq!(
        after[0].status.server_time_micros,
        current_time("subscribe_reset")
    );
    assert!(same_but_the_clock(&after[0].status, &reset));

    // A reply that carries no (or an unusable) clock gives `None`, not an error.
    for clock in [
        None,
        Some(serde_json::json!("x")),
        Some(serde_json::json!("1795000144052697")),
        Some(serde_json::json!(1795000144052697.0)),
        Some(serde_json::json!(1.5)),
    ] {
        let strip = |reply: &str| {
            let mut body = capture[reply].clone();
            match &clock {
                Some(value) => body["CurrentTime"] = value.clone(),
                None => {
                    body.as_object_mut().unwrap().remove("CurrentTime");
                }
            }
            body
        };
        let own = parse_own_status(&strip("whoami_away")).unwrap();
        assert_eq!(own.server_time_micros, None, "{clock:?}");
        assert_eq!(own.set_at_micros, away.set_at_micros, "{clock:?}");
        let entries = parse_status_subscription(&strip("subscribe_away")).unwrap();
        assert_eq!(entries.len(), 1, "{clock:?}");
        assert_eq!(entries[0].status.server_time_micros, None, "{clock:?}");
        assert_eq!(
            entries[0].status.set_at_micros, away.set_at_micros,
            "{clock:?}"
        );
    }

    for (push, expected) in [("set_push", away), ("reset_push", reset)] {
        assert_eq!(
            decode_push(&capture[push]),
            Ok(PushEvent::UserStatus {
                guid: guid.into(),
                at: expected.set_at_micros,
                status: WireOwnStatus {
                    server_time_micros: None,
                    ..expected
                },
            })
        );
    }
}

/// A synthetic `get_buckets` reply (the live record of `chat_mutings` was never read: the probe
/// names the bucket and nothing more): the reader returns that record only, and a write built
/// from it keeps the chat's own `mute_mentions` and carries no other bucket.
#[test]
fn synthetic_buckets_fixture_yields_the_muting_record_and_nothing_else() {
    let data = fixture("synthetic-buckets-chat-mutings.json");
    let mutings = parse_chat_mutings(&data).unwrap();
    assert_eq!(mutings.version(), 305);
    assert_eq!(mutings.entry_count(), 3);
    let chat = |n: u8| format!("0/0/00000000-0000-4000-8000-0000000000a{n}");
    let entry = |mute, mute_mentions| ChatMuting {
        mute,
        mute_mentions,
    };
    assert_eq!(mutings.get(&chat(1)), Some(entry(true, false)));
    assert_eq!(mutings.get(&chat(2)), Some(entry(false, true)));
    assert_eq!(mutings.get(&chat(3)), Some(entry(true, true)));
    assert_eq!(mutings.get(&chat(4)), None);

    // The mention-only mute of the second chat survives a toggle; a new chat starts with `false`.
    let write = |chat: String, muted, mute_mentions| BucketWrite::ChatMuting {
        chat,
        muted,
        mute_mentions,
        version: 305,
    };
    assert_eq!(mutings.set(&chat(2), true), write(chat(2), true, true));
    assert_eq!(mutings.set(&chat(1), false), write(chat(1), false, false));
    assert_eq!(mutings.set(&chat(4), true), write(chat(4), true, false));

    let shown = format!("{mutings:?}");
    for sentinel in ["SENTINEL", "0000000000a"] {
        assert!(!shown.contains(sentinel), "{shown}");
    }
    // The same reader on the reply without the record is an error, not an empty bucket.
    let mut without = data.clone();
    without["buckets"].as_array_mut().unwrap().remove(1);
    assert!(parse_chat_mutings(&without).is_err());
}

/// A synthetic `get_buckets` reply in the shape R7 observed (`bucket_value.statuses[]`, the enums
/// numbers): the saved statuses are exactly the two entries of the record found by name, in the
/// server's order, and nothing of the other buckets reaches the result or its `Debug`.
#[test]
fn synthetic_saved_statuses_fixture_yields_the_two_entries_and_nothing_else() {
    use yandex_proto::wire::parse_saved_statuses;
    let saved = parse_saved_statuses(&fixture("synthetic-buckets-saved-statuses.json")).unwrap();
    assert_eq!(saved.skipped, 0);
    let shown: Vec<_> = saved
        .statuses
        .iter()
        .map(|s| {
            (
                s.custom.text.as_str(),
                s.custom.emoji.as_str(),
                s.availability,
                s.notifications,
            )
        })
        .collect();
    assert_eq!(
        shown,
        [
            (
                "SENTINEL-SAVED-TEXT-1",
                "SENTINEL-EMOJI-1",
                Availability::Away,
                Notifications::Enabled
            ),
            (
                "SENTINEL-SAVED-TEXT-2",
                "SENTINEL-EMOJI-2",
                Availability::DoNotDisturb,
                Notifications::Disabled
            ),
        ]
    );
    // The text and the emoji are the user's own words: `Debug` names neither.
    let debug = format!("{saved:?}");
    assert!(!debug.contains("SENTINEL"), "{debug}");
}

/// An entry the reader cannot use whole is dropped and counted, never shown half-parsed: a blank
/// text, a missing or empty emoji, an availability outside 0-3 or not an integer (a string, a
/// float), a notification mode outside 0-1, missing or not an integer. Only the first five
/// entries of the server's list are read: the web client's limit.
#[test]
fn saved_statuses_drop_and_count_what_they_cannot_use() {
    use serde_json::json;
    use yandex_proto::wire::{SAVED_STATUS_LIMIT, parse_saved_statuses};
    let entry = |text: &str| json!({"text": text, "emoji": "SENTINEL-EMOJI", "availability": 2, "notification_mode": 0});
    let reply = |entries: Vec<Value>| {
        json!({"buckets": [{"bucket_name": "custom_user_statuses", "version": 1,
                            "bucket_value": {"statuses": entries}}]})
    };
    let broken = [
        json!({"text": "  \t", "emoji": "e", "availability": 1, "notification_mode": 0}),
        json!({"emoji": "e", "availability": 1, "notification_mode": 0}),
        json!({"text": "t", "availability": 1, "notification_mode": 0}),
        json!({"text": "t", "emoji": "", "availability": 1, "notification_mode": 0}),
        json!({"text": "t", "emoji": "e", "notification_mode": 0}),
        json!({"text": "t", "emoji": "e", "availability": 4, "notification_mode": 0}),
        json!({"text": "t", "emoji": "e", "availability": -1, "notification_mode": 0}),
        json!({"text": "t", "emoji": "e", "availability": "AWAY", "notification_mode": 0}),
        json!({"text": "t", "emoji": "e", "availability": "1", "notification_mode": 0}),
        json!({"text": "t", "emoji": "e", "availability": 1.5, "notification_mode": 0}),
        json!({"text": "t", "emoji": "e", "availability": 1}),
        json!({"text": "t", "emoji": "e", "availability": 1, "notification_mode": 2}),
        json!({"text": "t", "emoji": "e", "availability": 1, "notification_mode": "DISABLED"}),
        json!({"text": "t", "emoji": "e", "availability": 1, "notification_mode": null}),
        json!("not an object"),
    ];
    for bad in broken {
        let saved = parse_saved_statuses(&reply(vec![entry("kept"), bad.clone()])).unwrap();
        assert_eq!(
            (saved.statuses.len(), saved.skipped),
            (1, 1),
            "{bad} must be dropped and counted"
        );
        assert_eq!(saved.statuses[0].custom.text, "kept");
    }

    // A usable entry keeps its text as sent (no trimming) and each availability and mode.
    let saved = parse_saved_statuses(&reply(vec![
        json!({"text": " padded ", "emoji": "e", "availability": 0, "notification_mode": 1}),
    ]))
    .unwrap();
    assert_eq!(saved.statuses[0].custom.text, " padded ");
    assert_eq!(saved.statuses[0].availability, Availability::Default);
    assert_eq!(saved.statuses[0].notifications, Notifications::Disabled);

    // A sixth entry is dropped and counted whatever it holds, so is every one after it; a
    // dropped entry among the first five does not let a later one in.
    assert_eq!(SAVED_STATUS_LIMIT, 5);
    let names = ["a", "b", "c", "d", "e", "f", "g"].map(entry);
    let saved = parse_saved_statuses(&reply(names.to_vec())).unwrap();
    assert_eq!((saved.statuses.len(), saved.skipped), (5, 2));
    assert_eq!(saved.statuses[4].custom.text, "e");
    let mut with_blank = names.to_vec();
    with_blank[1] = entry(" ");
    let saved = parse_saved_statuses(&reply(with_blank)).unwrap();
    let texts: Vec<_> = saved
        .statuses
        .iter()
        .map(|s| s.custom.text.as_str())
        .collect();
    assert_eq!((texts, saved.skipped), (["a", "c", "d", "e"].to_vec(), 3));
}

/// No record, an empty list and a record with no list are an empty list, not an error: an account
/// that never saved a status may not have the record. A reply that is not a bucket reply, or
/// whose list has the wrong type, is a protocol error, so "none" is never guessed.
#[test]
fn a_reply_without_saved_statuses_is_an_empty_list_and_a_wrong_shape_is_an_error() {
    use serde_json::json;
    use yandex_proto::wire::parse_saved_statuses;
    let record = |value: Value| {
        json!({"buckets": [{"bucket_name": "custom_user_statuses", "version": 1,
                            "bucket_value": value}]})
    };
    for empty in [
        json!({"buckets": []}),
        json!({"buckets": [{"bucket_name": "preferences", "version": 1,
                            "bucket_value": {"telemost_auto_status": true}}]}),
        record(json!({"statuses": []})),
        record(json!({})),
        // The record is found by name and read from `bucket_value` only (R7): another container
        // key is not read.
        json!({"buckets": [{"bucket_name": "custom_user_statuses", "version": 1,
                            "data": {"statuses": [{"text": "t", "emoji": "e",
                                                   "availability": 1, "notification_mode": 0}]}}]}),
    ] {
        let saved = parse_saved_statuses(&empty).unwrap();
        assert_eq!((saved.statuses.len(), saved.skipped), (0, 0), "{empty}");
    }
    for wrong in [
        json!({}),
        json!({"buckets": {}}),
        json!([]),
        record(json!({"statuses": {"text": "t"}})),
        record(json!({"statuses": "none"})),
        record(json!("none")),
    ] {
        assert!(parse_saved_statuses(&wrong).is_err(), "{wrong}");
    }
}

/// The record is found by `bucket_name`, wherever it stands, and no other bucket is read, even
/// one that carries a `statuses` list of its own.
#[test]
fn saved_statuses_come_from_the_named_record_only() {
    use serde_json::json;
    use yandex_proto::wire::parse_saved_statuses;
    let usable =
        |text: &str| json!({"text": text, "emoji": "e", "availability": 1, "notification_mode": 0});
    let reply = json!({"buckets": [
        {"bucket_name": "preferences", "version": 1,
         "bucket_value": {"statuses": [usable("SENTINEL-OTHER-BUCKET")]}},
        {"bucket_name": "folders", "version": 1, "bucket_value": {"SENTINEL-FOLDER": []}},
        {"bucket_name": "custom_user_statuses", "version": 1,
         "bucket_value": {"statuses": [usable("mine")]}},
    ]});
    let saved = parse_saved_statuses(&reply).unwrap();
    assert_eq!(saved.statuses.len(), 1);
    assert_eq!(saved.statuses[0].custom.text, "mine");
    assert_eq!(saved.skipped, 0);
}

const MEDIA_CHAT: &str = "0/0/00000000-0000-4000-8000-0000000000c1";

/// A synthetic `get_media_messages` reply of the files list (no live reply was read): the page
/// is newest first, an item has the name, size, sender, time and handle, a file of another chat is
/// dropped, and the next page starts one microsecond before the oldest row.
#[test]
fn synthetic_media_files_fixture_yields_file_items_of_the_asked_chat() {
    let data = fixture("synthetic-media-files.json");
    let page = parse_media_list(&data, MEDIA_CHAT, MediaKind::File).unwrap();
    assert_eq!((page.rows, page.foreign, page.skipped), (3, 1, 0));
    let files: Vec<_> = page
        .items
        .iter()
        .map(|item| match item {
            MediaItem::File(file) => file,
            other => panic!("not a file item: {other:?}"),
        })
        .collect();
    assert_eq!(files.len(), 2);
    assert_eq!(files[0].timestamp, 1_000_000_300);
    assert_eq!(files[0].file.name.as_deref(), Some("file-b.zip"));
    assert_eq!(files[0].file.size, None);
    assert_eq!(
        files[0]
            .from
            .as_ref()
            .and_then(|s| s.display_name.as_deref()),
        Some("Synthetic Other")
    );
    assert_eq!(files[1].timestamp, 1_000_000_100);
    assert_eq!(files[1].file.name.as_deref(), Some("file-a.pdf"));
    assert_eq!(files[1].file.size, Some(1024));
    assert_eq!(
        files[1].file.id,
        "synthetic-bucket/00000000-0000-4000-8000-00000000f001"
    );
    assert!(files.iter().all(|file| !file.forwarded));
    // The next page asks for what is older than the oldest row of the reply.
    assert_eq!(page.oldest, Some(1_000_000_100));
    assert_eq!(page.next_pivot(), Some(1_000_000_099));
    assert_eq!(page.has_prev, Some(true));
    assert!(page.more(40));
}

/// The same for the links list: one item per address of a row's `metadata.links`, the title of the
/// preview at the address's position, a row of another chat dropped with its addresses.
#[test]
fn synthetic_media_links_fixture_yields_one_item_per_address() {
    let data = fixture("synthetic-media-links.json");
    let page = parse_media_list(&data, MEDIA_CHAT, MediaKind::Link).unwrap();
    assert_eq!((page.rows, page.foreign, page.skipped), (3, 1, 0));
    let links: Vec<_> = page
        .items
        .iter()
        .map(|item| match item {
            MediaItem::Link(link) => (link.timestamp, link.address.as_str(), link.title.as_deref()),
            other => panic!("not a link item: {other:?}"),
        })
        .collect();
    assert_eq!(
        links,
        [
            (
                1_000_000_300,
                "https://two.example/b",
                Some("Synthetic page two")
            ),
            (1_000_000_300, "https://three.example/c", None),
            (
                1_000_000_100,
                "https://one.example/a",
                Some("Synthetic page one")
            ),
        ]
    );
    assert_eq!(page.next_pivot(), Some(1_000_000_099));
    assert!(!page.more(40));
}

#[test]
fn a_chat_entry_names_its_meeting_only_while_it_runs() {
    // The keys and kinds of a live entry (2026-12-30); the address is made up.
    let address = "https://telemost.360.yandex.ru/j/00000000000000000000000000000000000001";
    let read = |changes: serde_json::Value| {
        let mut info = serde_json::json!({
            "ChatId": "0/0/g", "MeetingId": address, "Version": 1,
            "CreateTimestamp": 1, "MaxParticipantsCount": 1
        });
        let changes = changes.as_object().unwrap().clone();
        info.as_object_mut().unwrap().extend(changes);
        let body = serde_json::json!({"Chats": [{
            "ChatId": "0/0/g", "ChatInfo": {"Name": "Team"}, "MeetingInfo": info
        }]});
        parse_chat_list(&body, &[]).unwrap()[0].meeting.clone()
    };
    for running in [
        serde_json::json!({}),
        serde_json::json!({"Status": 0}),
        serde_json::json!({"Status": 1, "ParticipantsCount": 2}),
    ] {
        assert_eq!(read(running.clone()).as_deref(), Some(address), "{running}");
    }
    for over in [
        serde_json::json!({"Status": 1}),
        serde_json::json!({"Status": 1, "ParticipantsCount": 0}),
        serde_json::json!({"Status": 2, "ParticipantsCount": 2}),
        serde_json::json!({"Status": 3, "ParticipantsCount": 2}),
        serde_json::json!({"Status": "ACTIVE", "ParticipantsCount": 2}),
        serde_json::json!({"MeetingId": 7}),
    ] {
        assert_eq!(read(over.clone()), None, "{over}");
    }
}
