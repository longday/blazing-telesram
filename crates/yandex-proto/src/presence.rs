//! Pushes and replies of the person-presence `subscribe` (`ReadRequest::SubscribePresence`, body type
//! `HEARTBEAT`): whether one person is online, or when they were last seen
//! (`add-user-card-actions` unit R).
//!
//! The server sends no boolean and no text. The reply carries the person's **last heartbeat
//! message**, and the web client computes the rest (`research-presence.md` R-bundle, findings 8
//! to 10): the heartbeat's `ServerMessageInfo.Timestamp` is the last-seen time, and the person
//! is online while the clock is before that time plus the heartbeat's `OnlineUntil` seconds (one
//! minute when it has none). Read both `LastMessage` (observed) and `LastMessages[]`
//! (as in a status subscription). A reply with
//! no usable heartbeat is [`WirePresence::Unknown`], never an error. Decoding is tolerant, as in
//! `wire.rs`: an entry that cannot be used is skipped. Nothing here is logged or printed.

use serde_json::Value as Json;

use crate::error::ProtoError;
use crate::wire::{Micros, check_status, int_field};

/// How long a heartbeat keeps its sender online when it names no `OnlineUntil`: the web
/// client's default window of one minute.
const DEFAULT_ONLINE_SECS: i64 = 60;

/// A person's presence from a subscription reply or a heartbeat push.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WirePresence {
    /// Absolute heartbeat time and exclusive expiry, both in microseconds.
    Online { last_seen: Micros, until: Micros },
    /// Offline: the time of the last heartbeat, in microseconds.
    LastSeen(Micros),
    /// No heartbeat of this person in the reply (no key, an empty list, only other people's or
    /// other kinds of messages, or no time): the card shows nothing.
    Unknown,
}

/// Reads the reply of a presence subscription for `user`. `local_now_micros` is the clock to
/// judge the window by when the reply has no `CurrentTime` of its own; the server's clock is
/// preferred because the heartbeat time is the server's too, so the two never differ by the
/// machine's clock error. A refusal (`Status`) is an error; everything else is a presence.
///
/// An entry whose `ServerMessageInfo.From.Guid` names another person is dropped (the reply of a
/// subscription of one person must be about that person); an entry with no author is kept, as
/// the web client's reader of the reply never looks at it. The newest heartbeat wins.
pub fn parse_presence(
    body: &Json,
    user: &str,
    local_now_micros: Micros,
) -> Result<WirePresence, ProtoError> {
    check_status(body)?;
    let newest = messages(body)?
        .filter_map(heartbeat)
        .filter(|beat| beat.author.is_none_or(|guid| guid == user))
        .max_by_key(|beat| beat.last_seen);
    let now = int_field(body, "CurrentTime")
        .filter(|now| *now > 0)
        .unwrap_or(local_now_micros);
    Ok(match newest {
        None => WirePresence::Unknown,
        Some(beat) if now < beat.until => beat.online(),
        Some(beat) => WirePresence::LastSeen(beat.last_seen),
    })
}

/// The messages a reply carries: the bundle's single `LastMessage` and the `LastMessages` list of
/// the live status subscription. Entries that are not objects are skipped; a `LastMessages` that
/// is neither absent, null nor a list is a protocol error (the reply is not what was asked for).
fn messages(body: &Json) -> Result<impl Iterator<Item = &Json>, ProtoError> {
    let single = body.get("LastMessage").filter(|m| m.is_object());
    let list = match body.get("LastMessages") {
        None | Some(Json::Null) => &[][..],
        Some(Json::Array(items)) => items.as_slice(),
        Some(_) => {
            return Err(ProtoError::Protocol(
                "presence reply: LastMessages is not a list".into(),
            ));
        }
    };
    Ok(single.into_iter().chain(list))
}

struct Heartbeat<'a> {
    author: Option<&'a str>,
    last_seen: Micros,
    until: Micros,
}

impl Heartbeat<'_> {
    fn online(&self) -> WirePresence {
        WirePresence::Online {
            last_seen: self.last_seen,
            until: self.until,
        }
    }
}

/// Unlike a subscription reply, a push has no implied person. Pass its absolute
/// window to the consumer, which can expire it against its own clock.
pub(crate) fn presence_push(body: &Json) -> Option<(&str, WirePresence)> {
    let beat = heartbeat(body)?;
    let user = beat.author.filter(|guid| !guid.trim().is_empty())?;
    Some((user, beat.online()))
}

fn heartbeat(message: &Json) -> Option<Heartbeat<'_>> {
    let beat = message
        .get("ClientMessage")?
        .get("Heartbeat")
        .filter(|beat| beat.is_object())?;
    let info = message.get("ServerMessageInfo")?;
    let author = info
        .get("From")
        .and_then(|from| from.get("Guid"))
        .and_then(Json::as_str);
    let at = int_field(info, "Timestamp").filter(|at| *at > 0)?;
    let window_secs = int_field(beat, "OnlineUntil")
        .filter(|secs| *secs > 0)
        .unwrap_or(DEFAULT_ONLINE_SECS);
    Some(Heartbeat {
        author,
        last_seen: at,
        until: at.saturating_add(window_secs.saturating_mul(1_000_000)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const USER: &str = "00000000-0000-4000-8000-000000000001";
    const OTHER: &str = "00000000-0000-4000-8000-000000000002";
    const SECOND: i64 = 1_000_000;
    const BEAT: i64 = 1_700_000_000 * SECOND;
    const ONLINE: WirePresence = WirePresence::Online {
        last_seen: BEAT,
        until: BEAT + 60 * SECOND,
    };

    fn heartbeat(guid: Option<&str>, at: Option<i64>, online_until: Option<i64>) -> Json {
        let mut beat = json!({ "Type": 2 });
        if let Some(secs) = online_until {
            beat["OnlineUntil"] = json!(secs);
        }
        let mut info = json!({});
        if let Some(guid) = guid {
            info["From"] = json!({ "Guid": guid });
        }
        if let Some(at) = at {
            info["Timestamp"] = json!(at);
        }
        json!({ "ClientMessage": { "Heartbeat": beat }, "ServerMessageInfo": info })
    }

    fn single(message: Json, now: Option<i64>) -> Json {
        let mut reply = json!({ "LastMessage": message, "RequestId": "rid" });
        if let Some(now) = now {
            reply["CurrentTime"] = json!(now);
        }
        reply
    }

    fn list(messages: Vec<Json>, now: Option<i64>) -> Json {
        let mut reply = json!({ "LastMessages": messages, "RequestId": "rid" });
        if let Some(now) = now {
            reply["CurrentTime"] = json!(now);
        }
        reply
    }

    fn read(body: &Json) -> WirePresence {
        parse_presence(body, USER, 0).unwrap()
    }

    #[test]
    fn a_heartbeat_inside_the_default_minute_is_online() {
        let reply = single(
            heartbeat(Some(USER), Some(BEAT), None),
            Some(BEAT + 59 * SECOND),
        );
        assert_eq!(read(&reply), ONLINE);
    }

    #[test]
    fn a_heartbeat_past_its_window_is_the_last_seen_time() {
        let reply = list(
            vec![heartbeat(Some(USER), Some(BEAT), None)],
            Some(BEAT + 61 * SECOND),
        );
        assert_eq!(read(&reply), WirePresence::LastSeen(BEAT));
    }

    #[test]
    fn the_window_ends_exactly_at_the_heartbeat_time_plus_its_length() {
        let at = |secs| {
            single(
                heartbeat(Some(USER), Some(BEAT), None),
                Some(BEAT + secs * SECOND),
            )
        };
        assert_eq!(read(&at(59)), ONLINE);
        assert_eq!(read(&at(60)), WirePresence::LastSeen(BEAT));
    }

    #[test]
    fn online_until_names_the_window_in_seconds() {
        let at = |secs| {
            single(
                heartbeat(Some(USER), Some(BEAT), Some(300)),
                Some(BEAT + secs * SECOND),
            )
        };
        assert_eq!(
            read(&at(299)),
            WirePresence::Online {
                last_seen: BEAT,
                until: BEAT + 300 * SECOND,
            }
        );
        assert_eq!(read(&at(300)), WirePresence::LastSeen(BEAT));
    }

    #[test]
    fn an_unusable_online_until_falls_back_to_the_default_minute() {
        for bad in [json!(0), json!(-5), json!("soon"), json!(null), json!({})] {
            let mut message = heartbeat(Some(USER), Some(BEAT), None);
            message["ClientMessage"]["Heartbeat"]["OnlineUntil"] = bad.clone();
            let inside = single(message.clone(), Some(BEAT + 59 * SECOND));
            let outside = single(message, Some(BEAT + 61 * SECOND));
            assert_eq!(read(&inside), ONLINE, "{bad}");
            assert_eq!(read(&outside), WirePresence::LastSeen(BEAT), "{bad}");
        }
    }

    #[test]
    fn the_reply_clock_is_preferred_and_the_local_one_is_the_fallback() {
        let message = heartbeat(Some(USER), Some(BEAT), None);
        // The local clock is an hour off; the reply's own clock decides.
        let with_clock = single(message.clone(), Some(BEAT + 10 * SECOND));
        assert_eq!(
            parse_presence(&with_clock, USER, BEAT + 3600 * SECOND).unwrap(),
            ONLINE
        );
        // Without it the caller's clock decides.
        let without = single(message, None);
        assert_eq!(
            parse_presence(&without, USER, BEAT + 10 * SECOND).unwrap(),
            ONLINE
        );
        assert_eq!(
            parse_presence(&without, USER, BEAT + 3600 * SECOND).unwrap(),
            WirePresence::LastSeen(BEAT)
        );
    }

    #[test]
    fn the_newest_heartbeat_of_the_person_wins() {
        let reply = list(
            vec![
                heartbeat(Some(USER), Some(BEAT - 500 * SECOND), None),
                heartbeat(Some(USER), Some(BEAT), None),
                heartbeat(Some(USER), Some(BEAT - 900 * SECOND), None),
            ],
            Some(BEAT + 600 * SECOND),
        );
        assert_eq!(read(&reply), WirePresence::LastSeen(BEAT));
    }

    #[test]
    fn a_reply_about_another_person_is_dropped() {
        let reply = single(
            heartbeat(Some(OTHER), Some(BEAT), None),
            Some(BEAT + SECOND),
        );
        assert_eq!(read(&reply), WirePresence::Unknown);
        // Among entries, only the person's own counts.
        let mixed = list(
            vec![
                heartbeat(Some(OTHER), Some(BEAT + 5 * SECOND), None),
                heartbeat(Some(USER), Some(BEAT - 500 * SECOND), None),
            ],
            Some(BEAT + 6 * SECOND),
        );
        assert_eq!(read(&mixed), WirePresence::LastSeen(BEAT - 500 * SECOND));
    }

    #[test]
    fn an_entry_without_an_author_is_read_as_the_subscribed_persons() {
        let reply = single(heartbeat(None, Some(BEAT), None), Some(BEAT + SECOND));
        assert_eq!(read(&reply), ONLINE);
    }

    #[test]
    fn a_heartbeat_without_a_usable_time_says_nothing() {
        for at in [None, Some(0), Some(-1)] {
            let reply = single(heartbeat(Some(USER), at, None), Some(BEAT));
            assert_eq!(read(&reply), WirePresence::Unknown, "{at:?}");
        }
        let mut text = heartbeat(Some(USER), None, None);
        text["ServerMessageInfo"]["Timestamp"] = json!("when");
        assert_eq!(read(&single(text, Some(BEAT))), WirePresence::Unknown);
    }

    #[test]
    fn anything_but_a_heartbeat_says_nothing() {
        let status = json!({
            "ClientMessage": { "UserStatus": { "Availability": 1 } },
            "ServerMessageInfo": { "From": { "Guid": USER }, "Timestamp": BEAT },
        });
        let text = json!({
            "ClientMessage": { "Plain": { "ChatId": "c" } },
            "ServerMessageInfo": { "From": { "Guid": USER }, "Timestamp": BEAT },
        });
        let beat_not_object = json!({
            "ClientMessage": { "Heartbeat": 2 },
            "ServerMessageInfo": { "From": { "Guid": USER }, "Timestamp": BEAT },
        });
        for message in [status, text, beat_not_object] {
            assert_eq!(
                read(&list(vec![message], Some(BEAT))),
                WirePresence::Unknown
            );
        }
    }

    #[test]
    fn a_reply_without_the_key_or_with_nothing_in_it_is_unknown() {
        for body in [
            json!({}),
            json!({ "CurrentTime": BEAT, "RequestId": "rid" }),
            json!({ "LastMessages": [] }),
            json!({ "LastMessage": null }),
            json!({ "LastMessage": 7 }),
            json!({ "LastMessage": {} }),
            json!({ "LastMessages": [null, 3, {}] }),
        ] {
            assert_eq!(read(&body), WirePresence::Unknown, "{body}");
        }
    }

    #[test]
    fn a_list_that_is_not_a_list_is_a_protocol_error() {
        assert!(matches!(
            parse_presence(&json!({ "LastMessages": 7 }), USER, 0),
            Err(ProtoError::Protocol(m)) if m.contains("LastMessages")
        ));
    }

    #[test]
    fn a_refusal_is_an_error_not_an_unknown_presence() {
        assert!(matches!(
            parse_presence(&json!({ "Status": 4 }), USER, 0),
            Err(ProtoError::Protocol(m)) if m.contains("ENTITY_NOT_FOUND")
        ));
        assert_eq!(
            parse_presence(&json!({ "Status": 6 }), USER, 0),
            Err(ProtoError::SessionExpired)
        );
    }

    #[test]
    fn the_background_and_the_foreground_heartbeat_both_count() {
        for kind in [1, 2] {
            let mut message = heartbeat(Some(USER), Some(BEAT), None);
            message["ClientMessage"]["Heartbeat"]["Type"] = json!(kind);
            assert_eq!(read(&single(message, Some(BEAT + SECOND))), ONLINE);
        }
    }
}
