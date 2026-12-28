//! The closed set of writes this client can express.
//!
//! Every write is the socket method `push` (the web client's only mutation channel) carrying one
//! `ClientMessage` variant. [`WriteRequest`] is the only way to build such a frame, so presence
//! heartbeats, pins and every other mutating variant stay unrepresentable;
//! [`WRITE_METHODS`] and [`CLIENT_MESSAGE_VARIANTS`] state the whole surface and tests pin it.
//!
//! Wire forms: yandex-messenger-mcp `src/protocol/push.ts` and `src/protocol/mutations.ts`
//! (send, edit, delete and `SeenMarker` confirmed live there; reply and `Typing` are checked
//! live by `bt-probe`, see the change `add-sending`). A reaction is `Reaction {ChatId, Timestamp,
//! Type, Action}`: `Type` is a JSON integer, `Action` 2 (`REPLACE`, also the add) or 1 (`REMOVE`,
//! without `Type`); see the change `add-message-reactions`. The account's own status is
//! `UserStatus {Availability, NotificationMode, Duration, CustomStatus}`: `NotificationMode` is
//! always sent (`0` included), `Duration` (whole seconds) and `CustomStatus {Text, Emoji}` only
//! when the status has an end or a custom text; see the change `add-own-status`.

use std::fmt;
use std::num::NonZeroU32;

use serde_json::{Value, json};

use crate::error::ProtoError;
use crate::frame::RequestFrame;
use crate::request::{SocketContext, USER_AGENT};
use crate::wire::int_field;

/// Every method name `WriteRequest` can put on the wire.
pub const WRITE_METHODS: [&str; 1] = ["push"];

/// Every `ClientMessage` variant `WriteRequest` can build.
pub const CLIENT_MESSAGE_VARIANTS: [&str; 5] =
    ["Plain", "SeenMarker", "Typing", "Reaction", "UserStatus"];

/// `ReactionAction` of the wire: `REMOVE`.
const REACTION_REMOVE: i64 = 1;
/// `ReactionAction` of the wire: `REPLACE`.
const REACTION_REPLACE: i64 = 2;

/// The web client's `serviceId` (`X-Origin-Service-ID`), sent as `Meta.Origin`.
const ORIGIN_SERVICE_ID: u32 = 27;

/// Original of a reply: the quoted message of the same chat.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplyRef {
    pub timestamp: i64,
    /// The fragment the user quoted, written as given (no cut, padding kept); `None` is a
    /// whole-message reply and writes no quote.
    pub quote: Option<String>,
}

/// What a [`WriteRequest::Reaction`] does to the account's reaction on a message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReactionChange {
    /// The reaction type becomes this code; `REPLACE` also adds when there is none yet.
    Set(i64),
    /// Takes the account's reaction away; the wire form carries no type.
    Remove,
}

/// `Availability` of the wire: `DEFAULT` 0, `AWAY` 1, `BUSY` 2, `DO_NOT_DISTURB` 3.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Availability {
    Default,
    Away,
    Busy,
    DoNotDisturb,
}

impl Availability {
    fn wire(self) -> u8 {
        match self {
            Self::Default => 0,
            Self::Away => 1,
            Self::Busy => 2,
            Self::DoNotDisturb => 3,
        }
    }
}

/// `NotificationMode` of the wire: `DEFAULT` 0, `DISABLED` 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notifications {
    Enabled,
    Disabled,
}

impl Notifications {
    fn wire(self) -> u8 {
        match self {
            Self::Enabled => 0,
            Self::Disabled => 1,
        }
    }
}

/// The text and emoji of a custom status. They are the user's own words, so `Debug` names
/// neither.
#[derive(Clone, PartialEq, Eq)]
pub struct CustomStatus {
    pub text: String,
    pub emoji: String,
}

impl fmt::Debug for CustomStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CustomStatus").finish_non_exhaustive()
    }
}

/// What a [`WriteRequest::SetStatus`] sets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusChange {
    pub availability: Availability,
    pub notifications: Notifications,
    /// Whole seconds until the status ends. `None` is a status with no end and leaves the key
    /// out, as the web client does; it never sends a `0`.
    pub duration: Option<NonZeroU32>,
    /// A saved status carries its own text and emoji; the built-in entries have none.
    pub custom: Option<CustomStatus>,
}

impl StatusChange {
    /// One of the four built-in entries: notifications are off for «Не беспокоить» and on for the
    /// others, and there is no custom text.
    pub fn builtin(availability: Availability, duration: Option<NonZeroU32>) -> Self {
        let notifications = match availability {
            Availability::DoNotDisturb => Notifications::Disabled,
            Availability::Default | Availability::Away | Availability::Busy => {
                Notifications::Enabled
            }
        };
        Self {
            availability,
            notifications,
            duration,
            custom: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WriteRequest {
    /// New text message. `payload_id` is the server's deduplication key: resending the same id
    /// answers `DUPLICATE` instead of storing a second copy.
    SendText {
        chat: String,
        payload_id: String,
        text: String,
        reply: Option<ReplyRef>,
    },
    /// Rewrites the whole `Plain`, so a reply must be repeated or the server drops its quote. An
    /// important message repeats `IsImportant: true` too (the key is sent only when set).
    Edit {
        chat: String,
        timestamp: i64,
        text: String,
        reply: Option<ReplyRef>,
        important: bool,
    },
    /// A `Plain` without content addresses the message for deletion.
    Delete {
        chat: String,
        timestamp: i64,
    },
    /// Moves the read position of `chat` to the message with `timestamp` and `seq_no` (the
    /// message's own numbers, from one server row). `SeqNo` is required: a timestamp-only marker
    /// is answered `DUPLICATE` and leaves the position where it is (live research).
    Seen {
        chat: String,
        timestamp: i64,
        seq_no: i64,
    },
    Typing {
        chat: String,
    },
    /// Sets, replaces or removes the account's reaction on a message of `chat`.
    Reaction {
        chat: String,
        timestamp: i64,
        change: ReactionChange,
    },
    /// Sets the account's own status; colleagues see it.
    SetStatus(StatusChange),
}

/// Reply refs and, for a fragment quote only, the quote of a `Plain` (a reply is a forward with a
/// quote); the original is in the same chat. A `None` quote writes no `ForwardedMessageStyles`
/// key: a whole-message reply. A `Some` quote is written as given, never cut.
fn add_reply(plain: &mut Value, chat: &str, reply: &ReplyRef) {
    plain["ForwardedMessageRefs"] = json!([{ "ChatId": chat, "Timestamp": reply.timestamp }]);
    if let Some(quote) = &reply.quote {
        plain["ForwardedMessageStyles"] = json!([{ "Quote": quote }]);
    }
}

impl WriteRequest {
    pub fn method(&self) -> &'static str {
        WRITE_METHODS[0]
    }

    /// Short name for logs; never the content.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::SendText { .. } => "send",
            Self::Edit { .. } => "edit",
            Self::Delete { .. } => "delete",
            Self::Seen { .. } => "seen",
            Self::Typing { .. } => "typing",
            Self::Reaction { .. } => "reaction",
            Self::SetStatus(_) => "status",
        }
    }

    /// The `ClientMessage` variant, without `LogData`.
    fn client_message(&self) -> Value {
        match self {
            Self::SendText {
                chat,
                payload_id,
                text,
                reply,
            } => {
                let mut plain = json!({ "ChatId": chat, "PayloadId": payload_id, "Text": { "MessageText": text } });
                if let Some(reply) = reply {
                    add_reply(&mut plain, chat, reply);
                }
                json!({ "Plain": plain })
            }
            Self::Edit {
                chat,
                timestamp,
                text,
                reply,
                important,
            } => {
                let mut plain = json!({ "ChatId": chat, "Timestamp": timestamp, "Text": { "MessageText": text } });
                if let Some(reply) = reply {
                    add_reply(&mut plain, chat, reply);
                }
                if *important {
                    plain["IsImportant"] = json!(true);
                }
                json!({ "Plain": plain })
            }
            Self::Delete { chat, timestamp } => {
                json!({ "Plain": { "ChatId": chat, "Timestamp": timestamp } })
            }
            Self::Seen {
                chat,
                timestamp,
                seq_no,
            } => {
                json!({ "SeenMarker": { "ChatId": chat, "SeqNo": seq_no, "Timestamp": timestamp } })
            }
            Self::Typing { chat } => json!({ "Typing": { "ChatId": chat } }),
            Self::Reaction {
                chat,
                timestamp,
                change,
            } => {
                let mut reaction = json!({ "ChatId": chat, "Timestamp": timestamp });
                match change {
                    ReactionChange::Set(code) => {
                        reaction["Type"] = json!(code);
                        reaction["Action"] = json!(REACTION_REPLACE);
                    }
                    ReactionChange::Remove => reaction["Action"] = json!(REACTION_REMOVE),
                }
                json!({ "Reaction": reaction })
            }
            Self::SetStatus(change) => {
                let mut status = json!({
                    "Availability": change.availability.wire(),
                    "NotificationMode": change.notifications.wire(),
                });
                if let Some(seconds) = change.duration {
                    status["Duration"] = json!(seconds.get());
                }
                if let Some(custom) = &change.custom {
                    status["CustomStatus"] = json!({ "Text": custom.text, "Emoji": custom.emoji });
                }
                json!({ "UserStatus": status })
            }
        }
    }

    /// `None` before the `subscribed` frame: the server answers a push without a subscription id
    /// with a misleading status, so nothing is sent.
    pub(crate) fn socket_frame(
        &self,
        ctx: &SocketContext<'_>,
        yandex_uid: &str,
    ) -> Option<RequestFrame> {
        let mut client_message = self.client_message();
        client_message["LogData"] = json!({ "YandexUid": yandex_uid });
        Some(RequestFrame {
            service_index: 0,
            req_id: ctx.req_id,
            method: self.method().to_owned(),
            body: json!({
                "RequestId": ctx.request_id,
                "ClientTransportId": { "XivaSubscriptionId": ctx.subscription_id? },
                "UserAgent": USER_AGENT,
                "ClientMessage": client_message,
                "Meta": { "Origin": ORIGIN_SERVICE_ID },
                "ClientSupportedFeatures": 0,
            }),
        })
    }
}

/// `MessageInfo` of a commit reply: where the server stored the message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MessageInfo {
    pub timestamp_mcs: i64,
    pub prev_timestamp_mcs: Option<i64>,
    pub seq_no: Option<i64>,
    pub version: Option<i64>,
}

/// A `push` the server accepted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Committed {
    /// `FULLY_COMMITTED` (1) or `DUPLICATE` (8).
    pub status: i64,
    /// Present on a new message; a duplicate resend and the target-addressed writes may omit it.
    pub message: Option<MessageInfo>,
}

impl Committed {
    pub fn duplicate(&self) -> bool {
        self.status == STATUS_DUPLICATE
    }
}

const STATUS_FULLY_COMMITTED: i64 = 1;
const STATUS_DUPLICATE: i64 = 8;

/// Name of a commit status and whether the server will keep refusing the same request.
/// Throttling and every unknown code are transient: repeating later may succeed.
fn commit_status(code: i64) -> (&'static str, bool) {
    match code {
        0 => ("UNCOMMITTED", false),
        2 => ("UNIPROXY_COMMITTED", false),
        3 => ("FAILED", false),
        4 => ("NO_SUCH_CHAT", true),
        5 => ("NOT_LEADING", false),
        6 => ("FOREIGN_PARTITION", false),
        7 => ("SENDER_NOT_IN_CHAT", true),
        9 => ("POSTPROC_COMMITTED", false),
        10 => ("KIKIMR_WRITE_FAILED", false),
        11 => ("MESSAGE_NOT_FOUND", true),
        12 => ("DEQUEUED_AFTER_ERROR", false),
        13 => ("BAD_REQUEST", true),
        14 => ("FILESHARE_FAILED", false),
        15 => ("NO_PERMISSION", true),
        16 => ("CONFLICT", false),
        17 => ("NO_SUCH_USER", false),
        18 => ("THROTTLED", false),
        19 => ("BANNED", true),
        20 => ("BLACKLISTED", true),
        21 => ("NOT_FOUND", false),
        22 => ("SPAM_DETECTED", false),
        23 => ("RATE_LIMIT_EXCEEDED", false),
        24 => ("BLOCKED_BY_PRIVACY_SETTINGS", true),
        25 => ("PUSH_UNAUTHORIZED", false),
        _ => ("unknown", false),
    }
}

/// Parses the reply of a `push`. Its `Status` is a commit status, not the read path's
/// `ResponseStatus`: 1 is success here, while `check_status` reads it as an internal error.
pub(crate) fn parse_commit(body: &Value) -> Result<Committed, ProtoError> {
    let status = int_field(body, "Status")
        .ok_or_else(|| ProtoError::Protocol("push reply has no Status".into()))?;
    if status != STATUS_FULLY_COMMITTED && status != STATUS_DUPLICATE {
        let (name, permanent) = commit_status(status);
        return Err(ProtoError::Commit {
            status,
            name,
            permanent,
        });
    }
    let message = body.get("MessageInfo").and_then(|info| {
        Some(MessageInfo {
            timestamp_mcs: int_field(info, "TimestampMcs")?,
            prev_timestamp_mcs: int_field(info, "PrevTimestampMcs"),
            seq_no: int_field(info, "SeqNo"),
            version: int_field(info, "Version"),
        })
    });
    Ok(Committed { status, message })
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHAT: &str = "0/0/c";

    fn every_request() -> Vec<WriteRequest> {
        let all = vec![
            WriteRequest::SendText {
                chat: CHAT.into(),
                payload_id: "p-1".into(),
                text: "hi".into(),
                reply: None,
            },
            WriteRequest::SendText {
                chat: CHAT.into(),
                payload_id: "p-2".into(),
                text: "re".into(),
                reply: Some(ReplyRef {
                    timestamp: 1_784_117_592_261_029,
                    quote: Some("orig".into()),
                }),
            },
            WriteRequest::SendText {
                chat: CHAT.into(),
                payload_id: "p-3".into(),
                text: "re".into(),
                reply: Some(ReplyRef {
                    timestamp: 1_784_117_592_261_029,
                    quote: None,
                }),
            },
            WriteRequest::Edit {
                chat: CHAT.into(),
                timestamp: 5,
                text: "new".into(),
                reply: None,
                important: false,
            },
            WriteRequest::Edit {
                chat: CHAT.into(),
                timestamp: 5,
                text: "new".into(),
                reply: None,
                important: true,
            },
            WriteRequest::Edit {
                chat: CHAT.into(),
                timestamp: 6,
                text: "newer".into(),
                reply: Some(ReplyRef {
                    timestamp: 4,
                    quote: Some("orig".into()),
                }),
                important: false,
            },
            WriteRequest::Edit {
                chat: CHAT.into(),
                timestamp: 6,
                text: "newer".into(),
                reply: Some(ReplyRef {
                    timestamp: 4,
                    quote: None,
                }),
                important: false,
            },
            WriteRequest::Delete {
                chat: CHAT.into(),
                timestamp: 5,
            },
            WriteRequest::Seen {
                chat: CHAT.into(),
                timestamp: 5,
                seq_no: 3,
            },
            WriteRequest::Typing { chat: CHAT.into() },
            WriteRequest::Reaction {
                chat: CHAT.into(),
                timestamp: 7,
                change: ReactionChange::Set(100_101),
            },
            WriteRequest::Reaction {
                chat: CHAT.into(),
                timestamp: 7,
                change: ReactionChange::Remove,
            },
            status(Availability::Default, None),
            status(Availability::Away, Some(1800)),
            status(Availability::Busy, Some(3600)),
            status(Availability::DoNotDisturb, Some(14_400)),
            WriteRequest::SetStatus(StatusChange {
                availability: Availability::Busy,
                notifications: Notifications::Disabled,
                duration: NonZeroU32::new(60),
                custom: Some(CustomStatus {
                    text: "In a meeting".into(),
                    emoji: "📅".into(),
                }),
            }),
        ];
        // An exhaustive `match`: adding a variant is a compile error until it is listed above.
        for request in &all {
            match request {
                WriteRequest::SendText { .. }
                | WriteRequest::Edit { .. }
                | WriteRequest::Delete { .. }
                | WriteRequest::Seen { .. }
                | WriteRequest::Typing { .. }
                | WriteRequest::Reaction { .. }
                | WriteRequest::SetStatus(_) => {}
            }
        }
        all
    }

    fn status(availability: Availability, seconds: Option<u32>) -> WriteRequest {
        WriteRequest::SetStatus(StatusChange::builtin(
            availability,
            seconds.and_then(NonZeroU32::new),
        ))
    }

    fn frame(request: &WriteRequest) -> RequestFrame {
        let ctx = SocketContext {
            req_id: 4,
            request_id: "rid",
            subscription_id: Some("sub"),
        };
        request.socket_frame(&ctx, "4242").unwrap()
    }

    /// Envelope around one `ClientMessage` variant, as the web client sends it.
    fn envelope(variant: Value) -> Value {
        let mut client_message = variant;
        client_message["LogData"] = json!({ "YandexUid": "4242" });
        json!({
            "RequestId": "rid",
            "ClientTransportId": { "XivaSubscriptionId": "sub" },
            "UserAgent": "chats-web/3.22.0",
            "ClientMessage": client_message,
            "Meta": { "Origin": 27 },
            "ClientSupportedFeatures": 0,
        })
    }

    #[test]
    fn send_is_a_plain_with_payload_id() {
        let request = WriteRequest::SendText {
            chat: CHAT.into(),
            payload_id: "p-1".into(),
            text: "hi".into(),
            reply: None,
        };
        let frame = frame(&request);
        assert_eq!(
            (frame.service_index, frame.req_id, frame.method.as_str()),
            (0, 4, "push")
        );
        assert_eq!(
            frame.body,
            envelope(
                json!({ "Plain": { "ChatId": CHAT, "PayloadId": "p-1", "Text": { "MessageText": "hi" } } })
            )
        );
    }

    #[test]
    fn reply_adds_a_numeric_ref_and_the_quote() {
        let request = WriteRequest::SendText {
            chat: CHAT.into(),
            payload_id: "p-2".into(),
            text: "re".into(),
            reply: Some(ReplyRef {
                timestamp: 1_784_117_592_261_029,
                quote: Some("orig".into()),
            }),
        };
        assert_eq!(
            frame(&request).body,
            envelope(json!({ "Plain": {
                "ChatId": CHAT,
                "PayloadId": "p-2",
                "Text": { "MessageText": "re" },
                "ForwardedMessageRefs": [{ "ChatId": CHAT, "Timestamp": 1_784_117_592_261_029_i64 }],
                "ForwardedMessageStyles": [{ "Quote": "orig" }],
            } }))
        );
    }

    fn reply_of(quote: Option<&str>) -> WriteRequest {
        WriteRequest::SendText {
            chat: CHAT.into(),
            payload_id: "p".into(),
            text: "t".into(),
            reply: Some(ReplyRef {
                timestamp: 1,
                quote: quote.map(str::to_owned),
            }),
        }
    }

    /// The JSON body of the frame as it goes out: the real encoder, then the real decoder.
    fn wire_body(request: &WriteRequest) -> Value {
        let bytes = frame(request).encode();
        match crate::frame::IncomingFrame::decode(&bytes).unwrap() {
            crate::frame::IncomingFrame::Reply { method, body, .. } => {
                assert_eq!(method, "push");
                body
            }
            other => panic!("not a data frame: {other:?}"),
        }
    }

    fn wire_plain(request: &WriteRequest) -> Value {
        wire_body(request)["ClientMessage"]["Plain"].clone()
    }

    /// A `Some` quote reaches the wire as given: uncut (250 and 5000 characters), with a line
    /// break, padding kept, as the only element of `ForwardedMessageStyles`.
    #[test]
    fn a_fragment_quote_reaches_the_wire_as_given() {
        for quote in [
            "я".repeat(250),
            "я".repeat(5000),
            "line one\nline two".to_owned(),
            "  padded \r\n".to_owned(),
            "orig".to_owned(),
        ] {
            let plain = wire_plain(&reply_of(Some(&quote)));
            let styles = plain["ForwardedMessageStyles"].as_array().unwrap();
            assert_eq!(styles.len(), 1);
            assert_eq!(styles[0], json!({ "Quote": quote }));
            assert_eq!(
                plain["ForwardedMessageRefs"],
                json!([{ "ChatId": CHAT, "Timestamp": 1 }])
            );
        }
    }

    /// A whole-message reply (`None`) keeps the refs and has no style key at all.
    #[test]
    fn a_whole_message_reply_writes_the_refs_and_no_style_key() {
        let plain = wire_plain(&reply_of(None));
        assert_eq!(
            plain["ForwardedMessageRefs"],
            json!([{ "ChatId": CHAT, "Timestamp": 1 }])
        );
        assert!(
            plain
                .as_object()
                .unwrap()
                .get("ForwardedMessageStyles")
                .is_none()
        );
        assert_eq!(
            frame(&reply_of(None)).body,
            envelope(json!({ "Plain": {
                "ChatId": CHAT,
                "PayloadId": "p",
                "Text": { "MessageText": "t" },
                "ForwardedMessageRefs": [{ "ChatId": CHAT, "Timestamp": 1 }],
            } }))
        );
    }

    /// The quote is the only thing that differs between a fragment and a whole-message reply.
    #[test]
    fn a_fragment_and_a_whole_reply_differ_only_in_the_style_key() {
        let mut fragment = wire_body(&reply_of(Some("orig")));
        let whole = wire_body(&reply_of(None));
        fragment["ClientMessage"]["Plain"]
            .as_object_mut()
            .unwrap()
            .remove("ForwardedMessageStyles");
        assert_eq!(fragment, whole);
        assert_eq!(reply_of(Some("orig")).kind(), "send");
    }

    #[test]
    fn edit_addresses_the_message_by_a_numeric_timestamp() {
        let request = WriteRequest::Edit {
            chat: CHAT.into(),
            timestamp: 1_784_117_592_261_029,
            text: "new".into(),
            reply: None,
            important: false,
        };
        assert_eq!(
            frame(&request).body,
            envelope(
                json!({ "Plain": { "ChatId": CHAT, "Timestamp": 1_784_117_592_261_029_i64, "Text": { "MessageText": "new" } } })
            )
        );
    }

    /// An edit rewrites the whole `Plain`: without the reply refs the server drops the quote.
    #[test]
    fn editing_a_reply_repeats_its_refs_and_quote() {
        let request = WriteRequest::Edit {
            chat: CHAT.into(),
            timestamp: 20,
            text: "new".into(),
            reply: Some(ReplyRef {
                timestamp: 10,
                quote: Some("orig".into()),
            }),
            important: false,
        };
        assert_eq!(
            frame(&request).body,
            envelope(json!({ "Plain": {
                "ChatId": CHAT,
                "Timestamp": 20,
                "Text": { "MessageText": "new" },
                "ForwardedMessageRefs": [{ "ChatId": CHAT, "Timestamp": 10 }],
                "ForwardedMessageStyles": [{ "Quote": "orig" }],
            } }))
        );
    }

    /// An edit of a whole-message reply repeats the refs and still writes no style key; an edit
    /// of a fragment reply repeats the quote uncut, padding kept.
    #[test]
    fn editing_a_reply_writes_the_style_only_for_a_fragment() {
        let edit = |quote: Option<&str>| WriteRequest::Edit {
            chat: CHAT.into(),
            timestamp: 20,
            text: "new".into(),
            reply: Some(ReplyRef {
                timestamp: 10,
                quote: quote.map(str::to_owned),
            }),
            important: false,
        };
        assert_eq!(
            frame(&edit(None)).body,
            envelope(json!({ "Plain": {
                "ChatId": CHAT,
                "Timestamp": 20,
                "Text": { "MessageText": "new" },
                "ForwardedMessageRefs": [{ "ChatId": CHAT, "Timestamp": 10 }],
            } }))
        );
        let long = format!("  {}\n", "я".repeat(300));
        let plain = wire_plain(&edit(Some(&long)));
        assert_eq!(plain["ForwardedMessageStyles"], json!([{ "Quote": long }]));
        assert_eq!(
            plain["ForwardedMessageRefs"],
            json!([{ "ChatId": CHAT, "Timestamp": 10 }])
        );
    }

    /// An important message keeps its flag only if the edit repeats it (D9): the key is `true`
    /// and sits beside the reply refs; the rest of the frame is the plain edit's.
    #[test]
    fn an_important_edit_carries_the_flag_and_others_do_not() {
        let important = WriteRequest::Edit {
            chat: CHAT.into(),
            timestamp: 20,
            text: "new".into(),
            reply: None,
            important: true,
        };
        assert_eq!(
            frame(&important).body,
            envelope(json!({ "Plain": {
                "ChatId": CHAT,
                "Timestamp": 20,
                "Text": { "MessageText": "new" },
                "IsImportant": true,
            } }))
        );
        let reply = Some(ReplyRef {
            timestamp: 10,
            quote: Some("orig".into()),
        });
        let both = WriteRequest::Edit {
            chat: CHAT.into(),
            timestamp: 20,
            text: "new".into(),
            reply: reply.clone(),
            important: true,
        };
        let plain = frame(&both).body["ClientMessage"]["Plain"].clone();
        assert_eq!(plain["IsImportant"], json!(true));
        assert_eq!(
            plain["ForwardedMessageStyles"],
            json!([{ "Quote": "orig" }])
        );
        // Without the flag the key is absent, not `false`.
        let plain_edit = WriteRequest::Edit {
            chat: CHAT.into(),
            timestamp: 20,
            text: "new".into(),
            reply,
            important: false,
        };
        let body = frame(&plain_edit).body;
        assert!(
            body["ClientMessage"]["Plain"]
                .as_object()
                .unwrap()
                .get("IsImportant")
                .is_none()
        );
    }

    #[test]
    fn delete_is_a_plain_without_content() {
        let request = WriteRequest::Delete {
            chat: CHAT.into(),
            timestamp: 9,
        };
        assert_eq!(
            frame(&request).body,
            envelope(json!({ "Plain": { "ChatId": CHAT, "Timestamp": 9 } }))
        );
    }

    #[test]
    fn seen_is_a_seen_marker_with_seq_no_and_timestamp() {
        let request = WriteRequest::Seen {
            chat: CHAT.into(),
            timestamp: 9,
            seq_no: 4,
        };
        assert_eq!(
            frame(&request).body,
            envelope(json!({ "SeenMarker": { "ChatId": CHAT, "SeqNo": 4, "Timestamp": 9 } }))
        );
    }

    #[test]
    fn typing_names_only_the_chat() {
        let request = WriteRequest::Typing { chat: CHAT.into() };
        assert_eq!(
            frame(&request).body,
            envelope(json!({ "Typing": { "ChatId": CHAT } }))
        );
    }

    /// `REPLACE` (2) with an integer `Type`: also the add, when the user has no reaction yet.
    #[test]
    fn setting_a_reaction_is_a_replace_with_an_integer_type() {
        let request = WriteRequest::Reaction {
            chat: CHAT.into(),
            timestamp: 1_795_070_677_887_127,
            change: ReactionChange::Set(100_101),
        };
        let body = frame(&request).body;
        assert_eq!(
            body,
            envelope(
                json!({ "Reaction": { "ChatId": CHAT, "Timestamp": 1_795_070_677_887_127_i64, "Type": 100_101, "Action": 2 } })
            )
        );
        assert!(body["ClientMessage"]["Reaction"]["Type"].is_i64());
        assert_eq!(request.kind(), "reaction");
    }

    /// `REMOVE` (1) names no `Type`: the server demands it only for add and replace.
    #[test]
    fn removing_a_reaction_is_a_remove_without_a_type() {
        let request = WriteRequest::Reaction {
            chat: CHAT.into(),
            timestamp: 9,
            change: ReactionChange::Remove,
        };
        let body = frame(&request).body;
        assert_eq!(
            body,
            envelope(json!({ "Reaction": { "ChatId": CHAT, "Timestamp": 9, "Action": 1 } }))
        );
        assert!(body["ClientMessage"]["Reaction"].get("Type").is_none());
    }

    /// The web client's `serializeUserStatus`: `NotificationMode` is sent for every status, `0`
    /// included, and only `Duration` and `CustomStatus` are ever left out.
    #[test]
    fn a_status_always_names_its_notification_mode_and_a_duration_only_when_it_ends() {
        for (availability, code, mode) in [
            (Availability::Default, 0, 0),
            (Availability::Away, 1, 0),
            (Availability::Busy, 2, 0),
            (Availability::DoNotDisturb, 3, 1),
        ] {
            let timed = frame(&status(availability, Some(1800))).body;
            assert_eq!(
                timed,
                envelope(
                    json!({ "UserStatus": { "Availability": code, "NotificationMode": mode, "Duration": 1800 } })
                )
            );
            assert!(timed["ClientMessage"]["UserStatus"]["Duration"].is_u64());

            let open = frame(&status(availability, None)).body;
            assert_eq!(
                open,
                envelope(
                    json!({ "UserStatus": { "Availability": code, "NotificationMode": mode } })
                )
            );
            let keys = open["ClientMessage"]["UserStatus"].as_object().unwrap();
            assert!(keys.contains_key("NotificationMode"), "{availability:?}");
            assert!(!keys.contains_key("Duration"), "{availability:?}");
            assert!(!keys.contains_key("CustomStatus"), "{availability:?}");
        }
    }

    #[test]
    fn the_built_in_entries_turn_notifications_off_only_for_do_not_disturb() {
        for (availability, expected) in [
            (Availability::Default, Notifications::Enabled),
            (Availability::Away, Notifications::Enabled),
            (Availability::Busy, Notifications::Enabled),
            (Availability::DoNotDisturb, Notifications::Disabled),
        ] {
            let change = StatusChange::builtin(availability, None);
            assert_eq!(change.notifications, expected, "{availability:?}");
            assert_eq!(change.custom, None);
        }
    }

    /// A saved status sends its own mode, whatever the built-in rule would give.
    #[test]
    fn a_custom_status_sends_its_own_mode_text_and_emoji() {
        let request = WriteRequest::SetStatus(StatusChange {
            availability: Availability::Busy,
            notifications: Notifications::Disabled,
            duration: NonZeroU32::new(3600),
            custom: Some(CustomStatus {
                text: "In a meeting".into(),
                emoji: "📅".into(),
            }),
        });
        assert_eq!(
            frame(&request).body,
            envelope(json!({ "UserStatus": {
                "Availability": 2,
                "NotificationMode": 1,
                "Duration": 3600,
                "CustomStatus": { "Text": "In a meeting", "Emoji": "📅" },
            } }))
        );
        assert_eq!(request.kind(), "status");
    }

    #[test]
    fn a_custom_status_text_and_emoji_stay_out_of_debug() {
        let request = WriteRequest::SetStatus(StatusChange {
            availability: Availability::Away,
            notifications: Notifications::Enabled,
            duration: None,
            custom: Some(CustomStatus {
                text: "SENTINEL-text".into(),
                emoji: "SENTINEL-emoji".into(),
            }),
        });
        let debug = format!("{request:?}");
        assert!(!debug.contains("SENTINEL"), "{debug}");
        assert!(debug.contains("Away"), "{debug}");
    }

    #[test]
    fn push_is_the_only_write_method_and_the_variants_are_closed() {
        assert_eq!(WRITE_METHODS, ["push"]);
        let mut seen = std::collections::BTreeSet::new();
        for request in every_request() {
            let frame = frame(&request);
            assert_eq!(frame.method, "push");
            assert_eq!(request.method(), "push");
            let client_message = frame.body["ClientMessage"].as_object().unwrap();
            for key in client_message.keys().filter(|k| *k != "LogData") {
                assert!(
                    CLIENT_MESSAGE_VARIANTS.contains(&key.as_str()),
                    "{key} is not an allowed variant"
                );
                seen.insert(key.clone());
            }
            assert_eq!(client_message["LogData"], json!({ "YandexUid": "4242" }));
        }
        let mut expected = CLIENT_MESSAGE_VARIANTS.to_vec();
        expected.sort_unstable();
        assert_eq!(
            seen.iter().map(String::as_str).collect::<Vec<_>>(),
            expected
        );
        assert_eq!(
            CLIENT_MESSAGE_VARIANTS,
            ["Plain", "SeenMarker", "Typing", "Reaction", "UserStatus"]
        );
        // A presence heartbeat is not a write this client can express.
        assert!(!CLIENT_MESSAGE_VARIANTS.contains(&"Heartbeat"));
    }

    #[test]
    fn the_read_allowlist_does_not_gain_the_write_method() {
        for method in crate::request::ALLOWED_METHODS {
            assert!(!WRITE_METHODS.contains(&method));
        }
        assert_eq!(
            crate::request::ALLOWED_METHODS,
            [
                "request_user",
                "get_users_data",
                "history",
                "subscribe",
                "search",
                "whoami",
                "get_chat_members",
                "list_reactions",
                "get_buckets",
                "get_media_messages",
                "get_chats_info"
            ]
        );
    }

    #[test]
    fn nothing_is_sent_before_the_subscription_id_is_known() {
        let ctx = SocketContext {
            req_id: 1,
            request_id: "rid",
            subscription_id: None,
        };
        assert!(
            WriteRequest::Typing { chat: CHAT.into() }
                .socket_frame(&ctx, "4242")
                .is_none()
        );
    }

    #[test]
    fn statuses_1_and_8_are_success() {
        let created = parse_commit(&json!({
            "Status": 1,
            "MessageInfo": { "TimestampMcs": 1_795_444_073_973_086_i64, "PrevTimestampMcs": 1_795_170_270_978_086_i64, "SeqNo": 5, "Version": 1 },
            "DebugInfo": { "Anything": true },
        }))
        .unwrap();
        assert_eq!(created.status, 1);
        assert!(!created.duplicate());
        assert_eq!(
            created.message,
            Some(MessageInfo {
                timestamp_mcs: 1_795_444_073_973_086,
                prev_timestamp_mcs: Some(1_795_170_270_978_086),
                seq_no: Some(5),
                version: Some(1),
            })
        );

        let duplicate = parse_commit(&json!({ "Status": 8 })).unwrap();
        assert!(duplicate.duplicate());
        assert_eq!(duplicate.message, None);

        // A message info without a timestamp tells nothing about where the message went.
        assert_eq!(
            parse_commit(&json!({ "Status": 1, "MessageInfo": { "SeqNo": 5 } }))
                .unwrap()
                .message,
            None
        );
    }

    #[test]
    fn refusals_split_into_permanent_and_transient() {
        let refused = |status: i64| match parse_commit(&json!({ "Status": status })) {
            Err(ProtoError::Commit {
                status: s,
                name,
                permanent,
            }) => {
                assert_eq!(s, status);
                (name, permanent)
            }
            other => panic!("{other:?}"),
        };
        assert_eq!(refused(15), ("NO_PERMISSION", true));
        assert_eq!(refused(18), ("THROTTLED", false));
        for (status, name) in [
            (4, "NO_SUCH_CHAT"),
            (7, "SENDER_NOT_IN_CHAT"),
            (11, "MESSAGE_NOT_FOUND"),
            (13, "BAD_REQUEST"),
            (19, "BANNED"),
            (20, "BLACKLISTED"),
            (24, "BLOCKED_BY_PRIVACY_SETTINGS"),
        ] {
            assert_eq!(refused(status), (name, true), "{name}");
        }
        for (status, name) in [
            (3, "FAILED"),
            (23, "RATE_LIMIT_EXCEEDED"),
            (10, "KIKIMR_WRITE_FAILED"),
            (99, "unknown"),
        ] {
            assert_eq!(refused(status), (name, false), "{name}");
        }
    }

    #[test]
    fn a_reply_without_status_is_not_a_commit() {
        assert!(
            matches!(parse_commit(&json!({ "MessageInfo": { "TimestampMcs": 5 } })), Err(ProtoError::Protocol(m)) if m.contains("Status"))
        );
        assert!(matches!(
            parse_commit(&json!({})),
            Err(ProtoError::Protocol(_))
        ));
    }
}
