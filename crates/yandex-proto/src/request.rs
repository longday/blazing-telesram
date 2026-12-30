//! The closed set of read requests this client can express.
//!
//! There is deliberately no "call any method" entry point: every read is a variant of
//! [`ReadRequest`], its wire method comes from [`ReadRequest::method`], and
//! [`ALLOWED_METHODS`] lists every name it can put on the wire. Writes (messages, edits,
//! deletions, read markers, typing, reactions, the account's own status; all the socket method
//! `push`) are a separate closed set in [`crate::write`]; pins and every other mutating variant
//! are not representable at all. A presence *subscription* ([`ReadRequest::SubscribePresence`]) is
//! a read of the person's last heartbeat; the heartbeat itself, a message only the sender side of
//! the web client sends, is not a request this client can express (`heartbeat` stays in
//! [`MUTATING_MARKERS`]). Reading who reacted is a read, not a
//! write: [`ReadRequest::ListReactions`] (socket `list_reactions`) only ever sends `Mode: 0`
//! (reactions, no read markers) and has no invite hash.

use serde_json::{Value, json};

use crate::frame::RequestFrame;

/// Rows per history page, from the web client's `historyChunkSize`.
pub const HISTORY_CHUNK: u32 = 50;

/// Every method name `ReadRequest` can put on the wire.
pub const ALLOWED_METHODS: [&str; 11] = [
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
    "get_chats_info",
];

/// Reactor entries per `list_reactions` page: the web client's `2 x 15`. Provisional until the
/// live check of `add-reaction-list` task 3.1 fixes the largest honoured `Limit`.
pub const REACTORS_PAGE: u32 = 30;

/// Members per `get_chat_members` page, what the web client asks for (the server default is 20).
pub const MEMBERS_PAGE: u32 = 50;

/// Rows per result set requested from `search` (the server default), the same for every entity.
pub const SEARCH_LIMIT: u32 = 10;

/// Rows requested from an in-chat `search`: the web client's own `limit` for it. The reply has no
/// paging cursor, so this is also the most one query can show.
pub const IN_CHAT_SEARCH_LIMIT: u32 = 100;

/// Rows per `get_media_messages` page: what the web client asks for in the panel's files, links
/// and important lists (the picture grid asks 36). The largest honoured value is not determined
/// (research 0.4 reads it).
pub const MEDIA_PAGE: u32 = 40;

/// The favicon size the links tab asks for in `link_options` (the web client's value; the app
/// does not fetch the icon).
const MEDIA_FAVICON_SIZE: u32 = 120;

/// Lifetime of one app-level chat subscription (the web client's `TtlMcs`).
pub(crate) const SUBSCRIPTION_TTL_MCS: i64 = 60_000_000;

pub(crate) const USER_AGENT: &str = "chats-web/3.22.0";

/// The `MessageBodyTypes` value of a user-status subscription (the web client's `USER_STATUS`).
pub(crate) const USER_STATUS_BODY_TYPE: u32 = 26;

/// The `MessageBodyType` value of a person-presence subscription (the web client's `HEARTBEAT`).
/// The subscription asks for the person's last heartbeat; the client never sends one itself.
pub(crate) const PRESENCE_BODY_TYPE: u32 = 2;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReadRequest {
    /// Registry HTTP; needs a CSRF token.
    RequestUser,
    /// Registry HTTP; works on the bare cookie.
    GetUsersData { guids: Vec<String> },
    /// Registry `get_chats_info` in the web client's `common_with` form, without CSRF.
    CommonChats { guid: String },
    /// Registry `get_chats_info` of one chat or thread, without its members and without CSRF.
    ChatInfo { chat: String },
    /// Socket `history` without a chat id: metadata of every chat plus its newest message.
    ChatList,
    /// Socket `history` of one chat: up to `limit` messages strictly older than `before`
    /// (`MaxTimestamp` is an exclusive bound), newest page when `before` is `None`.
    History {
        chat: String,
        before: Option<i64>,
        limit: u32,
    },
    /// Socket `subscribe` for live events of one chat.
    SubscribeChat { chat: String },
    /// Socket `subscribe` to the statuses of the listed users (`ToGuids`, body type
    /// `USER_STATUS`). The reply carries each user's last status in `LastMessages`; the
    /// subscription lives `TtlMcs`, so a longer watch renews it. An empty list has no frame.
    SubscribeUserStatuses { guids: Vec<String> },
    /// Socket `subscribe` to the presence of one person (`ToGuid`, body type `HEARTBEAT`): the web
    /// client's `subscribeHeartbeat`. The reply carries the person's last heartbeat message
    /// (`crate::presence` reads it); the subscription lives `TtlMcs`, so a longer watch renews
    /// it, and it is one request per person. A read: the heartbeat as a *request* stays
    /// unrepresentable (it is the sender side of the web client, a write).
    SubscribePresence { guid: String },
    /// Registry `search`; works on the bare cookie. One result set per requested entity.
    Search {
        query: String,
        limit: u32,
        entities: Vec<SearchEntity>,
    },
    /// Registry `search` of the messages of one chat; works on the bare cookie. `important_only`
    /// adds `messages_filter: { is_important: true }` (the key is never sent as `false`), and an
    /// empty `query` is legal with it, as in the web client. No invite hash is sent.
    SearchInChat {
        chat: String,
        query: String,
        limit: u32,
        important_only: bool,
    },
    /// Registry `get_media_messages`; works on the bare cookie. One page of the chat's messages of
    /// one [`MediaKind`], newest first after the reader's reversal: up to `limit` items older than
    /// the pivot `before` (a microsecond timestamp; `prev` counts older items and `next` is
    /// always 0). `before: None` leaves `pivot_id` out, which the web client never does (its first
    /// page is `now - 1`, as [`crate::Client::media_messages`] sends it). No query, no message
    /// filter and no invite hash is sent; the link options are sent for [`MediaKind::Link`] only.
    MediaMessages {
        chat: String,
        kind: MediaKind,
        before: Option<i64>,
        limit: u32,
    },
    /// Socket `whoami`: the profile of the signed-in account (`guid` is the session's own).
    Whoami { guid: String },
    /// Registry `get_chat_members`; works on the bare cookie. One page of up to `limit` users;
    /// the next page starts after `guid_offset` (the guid of the previous page's last user).
    /// Answers group chats only: private chats, the self chat and channels are refused with
    /// `no_permissions_for_this_chat_operation`. `get_group_members` is deliberately not
    /// representable: it answers `bad_request` for every shape and no client code calls it.
    ChatMembers {
        chat: String,
        limit: u32,
        guid_offset: Option<String>,
        roles: Option<Vec<RoleFilter>>,
    },
    /// Socket `list_reactions`: who reacted to the message `timestamp` of `chat`. One page of up
    /// to `limit` entries; `before` is the `MaxTimestamp` cursor for the next (older) page. The
    /// wire `Mode` is always 0 (reactions only) and no invite hash is sent.
    ListReactions {
        chat: String,
        timestamp: i64,
        before: Option<i64>,
        limit: u32,
    },
    /// Socket `history` of the account's threads: every thread chat entry (`Threads: true`,
    /// `Limit: 0`, so entries without messages). `min_timestamp` is the resync cursor
    /// (`MinTimestamp`, microseconds; omitted when `None`); `drop_parent` is the value of
    /// `MessageDataFilter.DropThreadParentMessage` (the web client sends its lazy-parents flag, so
    /// both values are legal): `true` leaves the parent message out of the entries, to be
    /// fetched with [`ReadRequest::ThreadParents`]. `only_timestamps` and `drop_payload` are the
    /// two further `MessageDataFilter` keys of the web client's resync form (`OnlyTimestamps`,
    /// `DropPayload`); each is sent only when `true`, so a read without them is byte-identical to
    /// the earlier body.
    /// `limit` is the body's `Limit`: 0 is the web client's value (entries only, no messages);
    /// the probe sends another value to see whether it bounds the number of entries.
    ThreadList {
        min_timestamp: Option<i64>,
        drop_parent: bool,
        only_timestamps: bool,
        drop_payload: bool,
        limit: u32,
    },
    /// Socket `history` for the parent messages of the listed threads (`Threads: true`,
    /// `ChatIds`): the lazy batch the web client asks for as rows become visible.
    ThreadParents { threads: Vec<String> },
    /// Registry `get_buckets`; works on the bare cookie. The account's settings buckets (saved
    /// statuses, preferences, mutes, ...) newer than `version`, the highest bucket version the
    /// caller knows (0 before any was read); the per-bucket `versions` map the web client sends
    /// is empty for the same reason. A read: the bucket write `set_bucket` is not representable.
    GetBuckets { version: u64 },
}

/// Role names `get_chat_members` accepts in `roles` (any other value is `bad_request`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoleFilter {
    Admin,
    Member,
}

impl RoleFilter {
    /// Name in the `roles` request parameter.
    pub const fn wire_name(self) -> &'static str {
        match self {
            Self::Admin => "admin",
            Self::Member => "member",
        }
    }
}

/// What a `search` can look for. `contacts` is deliberately not representable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchEntity {
    Messages,
    Users,
    Chats,
}

impl SearchEntity {
    /// Name in the `entities` request parameter.
    pub const fn wire_name(self) -> &'static str {
        match self {
            Self::Messages => "messages",
            Self::Users => "users",
            Self::Chats => "chats",
        }
    }
}

/// What `get_media_messages` lists. The wire `types` values are the web client's
/// (`research-media.md`): `["file"]`, `["link"]`, `["image","gallery"]` and `["important"]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaKind {
    File,
    Link,
    /// Pictures and multi-picture messages. No `video` type exists in the web client.
    Media,
    /// The messages marked important: the web client's «Важные сообщения» list.
    Important,
}

impl MediaKind {
    pub fn wire_types(self) -> &'static [&'static str] {
        match self {
            Self::File => &["file"],
            Self::Link => &["link"],
            Self::Media => &["image", "gallery"],
            Self::Important => &["important"],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    Registry { csrf: bool },
    Socket,
}

/// Per-frame values the socket layer owns.
pub(crate) struct SocketContext<'a> {
    pub req_id: u64,
    /// Backend correlation id carried in the JSON body.
    pub request_id: &'a str,
    /// Xiva subscription id from the `subscribed` operation frame.
    pub subscription_id: Option<&'a str>,
}

impl ReadRequest {
    pub fn method(&self) -> &'static str {
        match self {
            Self::RequestUser => "request_user",
            Self::GetUsersData { .. } => "get_users_data",
            Self::CommonChats { .. } | Self::ChatInfo { .. } => "get_chats_info",
            Self::GetBuckets { .. } => "get_buckets",
            Self::ChatList
            | Self::History { .. }
            | Self::ThreadList { .. }
            | Self::ThreadParents { .. } => "history",
            Self::Search { .. } | Self::SearchInChat { .. } => "search",
            Self::Whoami { .. } => "whoami",
            Self::ChatMembers { .. } => "get_chat_members",
            Self::ListReactions { .. } => "list_reactions",
            Self::MediaMessages { .. } => "get_media_messages",
            Self::SubscribeChat { .. }
            | Self::SubscribeUserStatuses { .. }
            | Self::SubscribePresence { .. } => "subscribe",
        }
    }

    pub fn route(&self) -> Route {
        match self {
            Self::RequestUser => Route::Registry { csrf: true },
            Self::GetUsersData { .. }
            | Self::CommonChats { .. }
            | Self::ChatInfo { .. }
            | Self::Search { .. }
            | Self::SearchInChat { .. }
            | Self::ChatMembers { .. }
            | Self::MediaMessages { .. }
            | Self::GetBuckets { .. } => Route::Registry { csrf: false },
            Self::ChatList
            | Self::History { .. }
            | Self::SubscribeChat { .. }
            | Self::SubscribeUserStatuses { .. }
            | Self::SubscribePresence { .. }
            | Self::Whoami { .. }
            | Self::ListReactions { .. }
            | Self::ThreadList { .. }
            | Self::ThreadParents { .. } => Route::Socket,
        }
    }

    /// Value of the multipart field `request`; `None` for socket requests.
    pub(crate) fn registry_body(&self) -> Option<String> {
        let params = match self {
            Self::RequestUser => json!({ "bind_phone_number": false }),
            Self::GetUsersData { guids } => json!({ "guids": guids }),
            Self::CommonChats { guid } => json!({ "common_with": guid }),
            Self::ChatInfo { chat } => {
                json!({ "chat_id": chat, "dont_fill_chat_members": true })
            }
            Self::GetBuckets { version } => json!({ "version": version, "versions": {} }),
            Self::Search {
                query,
                limit,
                entities,
            } => json!({
                "query": query,
                "limit": limit,
                "entities": entities.iter().map(|e| e.wire_name()).collect::<Vec<_>>(),
            }),
            Self::SearchInChat {
                chat,
                query,
                limit,
                important_only,
            } => {
                let mut params = json!({
                    "query": query,
                    "limit": limit,
                    "entities": [SearchEntity::Messages.wire_name()],
                    "chat_id": chat,
                });
                if *important_only {
                    params["messages_filter"] = json!({ "is_important": true });
                }
                params
            }
            Self::MediaMessages {
                chat,
                kind,
                before,
                limit,
            } => {
                let mut params = json!({
                    "chat_id": chat,
                    "prev": limit,
                    "next": 0,
                    "types": kind.wire_types(),
                });
                if let Some(pivot) = before {
                    params["pivot_id"] = Value::from(*pivot);
                }
                if *kind == MediaKind::Link {
                    params["link_options"] = json!({
                        "favicon_size": MEDIA_FAVICON_SIZE,
                        "multiple_links": true,
                        "filter_links": true,
                    });
                }
                params
            }
            Self::ChatMembers {
                chat,
                limit,
                guid_offset,
                roles,
            } => {
                let mut params = json!({ "chat_id": chat, "limit": limit });
                if let Some(offset) = guid_offset {
                    params["guid_offset"] = Value::from(offset.as_str());
                }
                if let Some(roles) = roles {
                    params["roles"] = roles
                        .iter()
                        .map(|r| r.wire_name())
                        .collect::<Vec<_>>()
                        .into();
                }
                params
            }
            _ => return None,
        };
        Some(json!({ "method": self.method(), "params": params }).to_string())
    }

    /// `None` for registry requests, for a subscription before the subscription id is known, and
    /// for a status subscription of no users.
    pub(crate) fn socket_frame(&self, ctx: &SocketContext<'_>) -> Option<RequestFrame> {
        let mut body = match self {
            Self::ChatList => json!({ "Limit": 1, "ChatDataFilter": {} }),
            Self::History {
                chat,
                before,
                limit,
            } => {
                let mut body = json!({ "ChatId": chat, "Limit": limit });
                if let Some(before) = before {
                    body["MaxTimestamp"] = Value::from(*before);
                }
                body
            }
            Self::ListReactions {
                chat,
                timestamp,
                before,
                limit,
            } => {
                let mut body = json!({
                    "ChatId": chat,
                    "Timestamp": timestamp,
                    "Limit": limit,
                    "Mode": 0,
                });
                if let Some(before) = before {
                    body["MaxTimestamp"] = Value::from(*before);
                }
                body
            }
            Self::ThreadList {
                min_timestamp,
                drop_parent,
                only_timestamps,
                drop_payload,
                limit,
            } => {
                let mut body = json!({
                    "Threads": true,
                    "Limit": limit,
                    "ChatDataFilter": {},
                    "MessageDataFilter": { "DropThreadParentMessage": drop_parent },
                });
                if *only_timestamps {
                    body["MessageDataFilter"]["OnlyTimestamps"] = Value::Bool(true);
                }
                if *drop_payload {
                    body["MessageDataFilter"]["DropPayload"] = Value::Bool(true);
                }
                if let Some(min) = min_timestamp {
                    body["MinTimestamp"] = Value::from(*min);
                }
                body
            }
            Self::ThreadParents { threads } => json!({
                "Threads": true,
                "ChatIds": threads,
                "ChatDataFilter": {},
                "Limit": 0,
            }),
            Self::Whoami { guid } => json!({ "Guid": guid }),
            Self::SubscribeChat { chat } => subscription(ctx, json!({ "ChatId": chat }))?,
            Self::SubscribeUserStatuses { guids } if !guids.is_empty() => subscription(
                ctx,
                json!({ "ToGuids": guids, "MessageBodyTypes": [USER_STATUS_BODY_TYPE] }),
            )?,
            Self::SubscribePresence { guid } => subscription(
                ctx,
                json!({ "ToGuid": guid, "MessageBodyType": PRESENCE_BODY_TYPE }),
            )?,
            // No socket frame: registry requests, and a status subscription of no users.
            Self::SubscribeUserStatuses { .. }
            | Self::RequestUser
            | Self::GetUsersData { .. }
            | Self::CommonChats { .. }
            | Self::ChatInfo { .. }
            | Self::Search { .. }
            | Self::SearchInChat { .. }
            | Self::MediaMessages { .. }
            | Self::ChatMembers { .. }
            | Self::GetBuckets { .. } => return None,
        };
        body["RequestId"] = Value::from(ctx.request_id);
        Some(RequestFrame {
            service_index: 0,
            req_id: ctx.req_id,
            method: self.method().to_owned(),
            body,
        })
    }
}

/// The body of a socket `subscribe`: the envelope every subscription form carries (its lifetime,
/// the transport's subscription id, the client identity) around `target`, the form's own keys (what
/// it subscribes to and the body type). `None` before the subscription id is known.
fn subscription(ctx: &SocketContext<'_>, mut target: Value) -> Option<Value> {
    target["TtlMcs"] = Value::from(SUBSCRIPTION_TTL_MCS);
    target["ClientTransportId"] = json!({ "XivaSubscriptionId": ctx.subscription_id? });
    target["UserAgent"] = Value::from(USER_AGENT);
    target["ClientSupportedFeatures"] = Value::from(0);
    Some(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One value per variant. The exhaustive `match` makes adding a variant a compile error
    /// here until it is added to this list and therefore checked against the allowlist.
    fn every_request() -> Vec<ReadRequest> {
        let all = vec![
            ReadRequest::RequestUser,
            ReadRequest::GetUsersData {
                guids: vec!["g1".into(), "g2".into()],
            },
            ReadRequest::CommonChats { guid: "g1".into() },
            ReadRequest::ChatInfo {
                chat: "0/0/c".into(),
            },
            ReadRequest::ChatList,
            ReadRequest::History {
                chat: "0/0/c".into(),
                before: None,
                limit: HISTORY_CHUNK,
            },
            ReadRequest::History {
                chat: "0/0/c".into(),
                before: Some(1_784_117_592_261_029),
                limit: 50,
            },
            ReadRequest::SubscribeChat {
                chat: "0/0/c".into(),
            },
            ReadRequest::SubscribeUserStatuses {
                guids: vec!["g-self".into(), "g-other".into()],
            },
            ReadRequest::SubscribePresence {
                guid: "g-other".into(),
            },
            ReadRequest::Search {
                query: "q".into(),
                limit: SEARCH_LIMIT,
                entities: vec![
                    SearchEntity::Messages,
                    SearchEntity::Users,
                    SearchEntity::Chats,
                ],
            },
            ReadRequest::SearchInChat {
                chat: "0/0/c".into(),
                query: "q".into(),
                limit: IN_CHAT_SEARCH_LIMIT,
                important_only: false,
            },
            ReadRequest::SearchInChat {
                chat: "0/0/c".into(),
                query: String::new(),
                limit: 10,
                important_only: true,
            },
            ReadRequest::Whoami {
                guid: "g-self".into(),
            },
            ReadRequest::GetBuckets { version: 0 },
            ReadRequest::GetBuckets { version: 17 },
            ReadRequest::ChatMembers {
                chat: "0/0/c".into(),
                limit: MEMBERS_PAGE,
                guid_offset: None,
                roles: None,
            },
            ReadRequest::ChatMembers {
                chat: "0/0/c".into(),
                limit: 20,
                guid_offset: Some("g-last".into()),
                roles: Some(vec![RoleFilter::Admin, RoleFilter::Member]),
            },
            ReadRequest::ListReactions {
                chat: "0/0/c".into(),
                timestamp: 1_784_117_592_261_029,
                before: None,
                limit: REACTORS_PAGE,
            },
            ReadRequest::ListReactions {
                chat: "0/0/c".into(),
                timestamp: 1_784_117_592_261_029,
                before: Some(1_784_117_500_000_000),
                limit: 15,
            },
            ReadRequest::ThreadList {
                min_timestamp: None,
                drop_parent: false,
                only_timestamps: false,
                drop_payload: false,
                limit: 0,
            },
            ReadRequest::ThreadList {
                min_timestamp: Some(1_784_117_592_261_029),
                drop_parent: true,
                only_timestamps: true,
                drop_payload: true,
                limit: 301,
            },
            ReadRequest::ThreadParents {
                threads: vec!["0/0/c_1784117592261029".into(), "1/0/d_1".into()],
            },
            ReadRequest::MediaMessages {
                chat: "0/0/c".into(),
                kind: MediaKind::File,
                before: Some(1_784_117_592_261_029),
                limit: MEDIA_PAGE,
            },
            ReadRequest::MediaMessages {
                chat: "0/0/c".into(),
                kind: MediaKind::Link,
                before: None,
                limit: 5,
            },
            ReadRequest::MediaMessages {
                chat: "0/0/c".into(),
                kind: MediaKind::Media,
                before: Some(1),
                limit: 36,
            },
            ReadRequest::MediaMessages {
                chat: "0/0/c".into(),
                kind: MediaKind::Important,
                before: Some(1),
                limit: MEDIA_PAGE,
            },
        ];
        for request in &all {
            match request {
                ReadRequest::RequestUser
                | ReadRequest::GetUsersData { .. }
                | ReadRequest::CommonChats { .. }
                | ReadRequest::ChatInfo { .. }
                | ReadRequest::ChatList
                | ReadRequest::History { .. }
                | ReadRequest::SubscribeChat { .. }
                | ReadRequest::SubscribeUserStatuses { .. }
                | ReadRequest::SubscribePresence { .. }
                | ReadRequest::Search { .. }
                | ReadRequest::SearchInChat { .. }
                | ReadRequest::Whoami { .. }
                | ReadRequest::GetBuckets { .. }
                | ReadRequest::ChatMembers { .. }
                | ReadRequest::ListReactions { .. }
                | ReadRequest::ThreadList { .. }
                | ReadRequest::ThreadParents { .. }
                | ReadRequest::MediaMessages { .. } => {}
            }
        }
        all
    }

    fn encode(request: &ReadRequest) -> (String, Value) {
        match request.route() {
            Route::Registry { .. } => {
                let body: Value = serde_json::from_str(&request.registry_body().unwrap()).unwrap();
                (
                    body["method"].as_str().unwrap().to_owned(),
                    body["params"].clone(),
                )
            }
            Route::Socket => {
                let ctx = SocketContext {
                    req_id: 7,
                    request_id: "rid",
                    subscription_id: Some("sub"),
                };
                let frame = request.socket_frame(&ctx).unwrap();
                (frame.method, frame.body)
            }
        }
    }

    #[test]
    fn every_encoded_method_is_on_the_allowlist() {
        for request in every_request() {
            let (method, _) = encode(&request);
            assert_eq!(method, request.method());
            assert!(
                ALLOWED_METHODS.contains(&method.as_str()),
                "{method} is not allowlisted"
            );
        }
    }

    const MUTATING_MARKERS: [&str; 22] = [
        "push",
        "send_message",
        "edit",
        "delete",
        "typing",
        "heartbeat",
        "seen",
        "read",
        "reaction",
        "vote",
        "pin",
        "set_",
        "create_",
        "update_",
        "leave",
        "invite",
        "change_",
        "add_",
        "remove_",
        "kick",
        "join",
        "ban",
    ];

    /// `list_reactions` contains the marker "reaction" but is a read (who reacted); it is the one
    /// reviewed exception. The write set stays `push` only (`crate::write`).
    const READ_ONLY_EXCEPTIONS: [&str; 1] = ["list_reactions"];

    fn looks_mutating(method: &str) -> bool {
        !READ_ONLY_EXCEPTIONS.contains(&method)
            && MUTATING_MARKERS
                .iter()
                .any(|marker| method.contains(marker))
    }

    #[test]
    fn the_marker_list_flags_mutating_names() {
        for method in [
            "create_private_chat",
            "create_chat",
            "change_chat_members",
            "change_chat_role",
            "change_chat_admins",
            "leave_chat",
            "invite_users",
            "add_members",
            "remove_members",
            "kick_user",
            "join_chat",
            "set_status",
            "set_bucket",
            "update_chat",
            "push",
            "heartbeat",
        ] {
            assert!(looks_mutating(method), "{method} must be flagged");
        }
        for method in ["whoami", "get_chat_members", "search", "list_reactions"] {
            assert!(!looks_mutating(method), "{method} must not be flagged");
        }
    }

    #[test]
    fn allowlist_has_no_mutating_or_presence_methods() {
        for method in ALLOWED_METHODS {
            assert!(!looks_mutating(method), "{method} looks mutating");
        }
        assert_eq!(
            ALLOWED_METHODS,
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
        assert!(
            !ALLOWED_METHODS.contains(&"set_bucket"),
            "the bucket write is not a read (a closed write set of its own, unit E)"
        );
        assert!(
            !ALLOWED_METHODS.contains(&"get_group_members"),
            "answers bad_request for every shape"
        );
    }

    #[test]
    fn common_chats_asks_only_for_chats_shared_with_one_person() {
        let request = ReadRequest::CommonChats { guid: "g1".into() };
        assert_eq!(request.route(), Route::Registry { csrf: false });
        assert_eq!(
            encode(&request),
            ("get_chats_info".into(), json!({ "common_with": "g1" }))
        );
    }

    #[test]
    fn one_chat_is_asked_for_by_its_id_without_the_members() {
        let request = ReadRequest::ChatInfo {
            chat: "100/0/c_1784000000001001".into(),
        };
        assert_eq!(request.route(), Route::Registry { csrf: false });
        assert_eq!(
            encode(&request),
            (
                "get_chats_info".into(),
                json!({ "chat_id": "100/0/c_1784000000001001", "dont_fill_chat_members": true })
            )
        );
    }

    #[test]
    fn the_media_read_is_on_the_allowlist_and_is_no_write() {
        assert!(ALLOWED_METHODS.contains(&"get_media_messages"));
        assert!(!looks_mutating("get_media_messages"));
    }

    fn media_params(request: &ReadRequest) -> Value {
        let body: Value = serde_json::from_str(&request.registry_body().unwrap()).unwrap();
        assert_eq!(body["method"], "get_media_messages");
        body["params"].clone()
    }

    fn media(kind: MediaKind, before: Option<i64>) -> ReadRequest {
        ReadRequest::MediaMessages {
            chat: "0/0/c".into(),
            kind,
            before,
            limit: MEDIA_PAGE,
        }
    }

    #[test]
    fn a_files_page_is_a_cookie_only_registry_read_of_the_items_older_than_the_pivot() {
        let request = media(MediaKind::File, Some(1_784_117_592_261_029));
        assert_eq!(MEDIA_PAGE, 40);
        assert_eq!(request.method(), "get_media_messages");
        assert_eq!(request.route(), Route::Registry { csrf: false });
        assert_eq!(
            media_params(&request),
            json!({
                "chat_id": "0/0/c",
                "pivot_id": 1_784_117_592_261_029_i64,
                "prev": 40,
                "next": 0,
                "types": ["file"],
            })
        );
        let ctx = SocketContext {
            req_id: 1,
            request_id: "rid",
            subscription_id: Some("sub"),
        };
        assert!(request.socket_frame(&ctx).is_none());
    }

    #[test]
    fn the_page_size_is_prev_and_next_is_always_zero() {
        let request = ReadRequest::MediaMessages {
            chat: "0/0/c".into(),
            kind: MediaKind::File,
            before: Some(9),
            limit: 7,
        };
        let params = media_params(&request);
        assert_eq!((&params["prev"], &params["next"]), (&json!(7), &json!(0)));
    }

    #[test]
    fn only_the_links_page_carries_the_link_options() {
        let links = media_params(&media(MediaKind::Link, Some(9)));
        assert_eq!(links["types"], json!(["link"]));
        assert_eq!(
            links["link_options"],
            json!({ "favicon_size": 120, "multiple_links": true, "filter_links": true })
        );
        for kind in [MediaKind::File, MediaKind::Media, MediaKind::Important] {
            assert!(
                media_params(&media(kind, Some(9)))
                    .get("link_options")
                    .is_none(),
                "{kind:?}"
            );
        }
    }

    #[test]
    fn the_picture_and_important_pages_name_the_web_clients_types_and_send_no_query_or_filter() {
        let pictures = media_params(&media(MediaKind::Media, Some(9)));
        assert_eq!(pictures["types"], json!(["image", "gallery"]));
        let important = media_params(&media(MediaKind::Important, Some(9)));
        assert_eq!(important["types"], json!(["important"]));
        for params in [pictures, important] {
            let keys: Vec<&str> = params
                .as_object()
                .unwrap()
                .keys()
                .map(String::as_str)
                .collect();
            for absent in ["query", "messages_filter", "invite_hash"] {
                assert!(!keys.contains(&absent), "{absent} is sent: {keys:?}");
            }
        }
    }

    #[test]
    fn no_pivot_means_no_pivot_key() {
        let params = media_params(&media(MediaKind::File, None));
        assert!(params.get("pivot_id").is_none(), "{params}");
    }

    #[test]
    fn whoami_is_a_socket_request_with_the_session_guid() {
        let request = ReadRequest::Whoami {
            guid: "g-self".into(),
        };
        assert_eq!(request.method(), "whoami");
        assert_eq!(request.route(), Route::Socket);
        assert!(request.registry_body().is_none());
        let ctx = SocketContext {
            req_id: 4,
            request_id: "rid",
            subscription_id: None,
        };
        let frame = request.socket_frame(&ctx).unwrap();
        assert_eq!(
            (frame.service_index, frame.req_id, frame.method.as_str()),
            (0, 4, "whoami")
        );
        assert_eq!(frame.body, json!({ "Guid": "g-self", "RequestId": "rid" }));
    }

    /// The web client's `subscribeToUsersStatuses` (research R2): the list key `ToGuids`, the
    /// body-type list `[26]` (`USER_STATUS`), and the envelope every subscription carries.
    #[test]
    fn the_user_status_subscription_is_a_socket_subscribe_with_the_documented_body() {
        let request = ReadRequest::SubscribeUserStatuses {
            guids: vec!["g-self".into(), "g-other".into()],
        };
        assert_eq!(request.method(), "subscribe");
        assert_eq!(request.route(), Route::Socket);
        assert!(request.registry_body().is_none());
        let ctx = SocketContext {
            req_id: 9,
            request_id: "rid",
            subscription_id: Some("sub"),
        };
        let frame = request.socket_frame(&ctx).unwrap();
        assert_eq!(
            (frame.service_index, frame.req_id, frame.method.as_str()),
            (0, 9, "subscribe")
        );
        assert_eq!(
            frame.body,
            json!({
                "ToGuids": ["g-self", "g-other"],
                "TtlMcs": 60_000_000,
                "MessageBodyTypes": [26],
                "ClientTransportId": { "XivaSubscriptionId": "sub" },
                "UserAgent": USER_AGENT,
                "ClientSupportedFeatures": 0,
                "RequestId": "rid",
            })
        );
        // The chat form is a different shape: no list, no body types.
        let chat = ReadRequest::SubscribeChat { chat: "c".into() };
        let chat = chat.socket_frame(&ctx).unwrap().body;
        assert!(chat.get("ToGuids").is_none() && chat.get("MessageBodyTypes").is_none());
    }

    #[test]
    fn a_user_status_subscription_without_a_target_or_a_subscription_id_has_no_frame() {
        let ctx = |subscription_id| SocketContext {
            req_id: 1,
            request_id: "rid",
            subscription_id,
        };
        let none = ReadRequest::SubscribeUserStatuses { guids: vec![] };
        assert!(none.socket_frame(&ctx(Some("sub"))).is_none());
        let one = ReadRequest::SubscribeUserStatuses {
            guids: vec!["g".into()],
        };
        assert!(one.socket_frame(&ctx(None)).is_none());
        assert!(one.socket_frame(&ctx(Some("sub"))).is_some());
    }

    /// The web client's `subscribeHeartbeat` (`research-presence.md` R-bundle, findings 1 and 3):
    /// one person under `ToGuid` (never the list key `ToGuids`), the single body type `2`
    /// (`HEARTBEAT`; the status form's list key `MessageBodyTypes` is not used) and the envelope
    /// every subscription carries. Nothing in it is a message: the client sends no heartbeat.
    #[test]
    fn the_presence_subscription_is_a_socket_subscribe_of_one_person_with_the_heartbeat_type() {
        let request = ReadRequest::SubscribePresence {
            guid: "g-other".into(),
        };
        assert_eq!(request.method(), "subscribe");
        assert_eq!(request.route(), Route::Socket);
        assert!(request.registry_body().is_none());
        let ctx = SocketContext {
            req_id: 9,
            request_id: "rid",
            subscription_id: Some("sub"),
        };
        let frame = request.socket_frame(&ctx).unwrap();
        assert_eq!(
            (frame.service_index, frame.req_id, frame.method.as_str()),
            (0, 9, "subscribe")
        );
        assert_eq!(
            frame.body,
            json!({
                "ToGuid": "g-other",
                "TtlMcs": 60_000_000,
                "MessageBodyType": 2,
                "ClientTransportId": { "XivaSubscriptionId": "sub" },
                "UserAgent": USER_AGENT,
                "ClientSupportedFeatures": 0,
                "RequestId": "rid",
            })
        );
        for absent in [
            "ToGuids",
            "MessageBodyTypes",
            "ChatId",
            "ClientMessage",
            "Heartbeat",
        ] {
            assert!(frame.body.get(absent).is_none(), "{absent}");
        }
    }

    #[test]
    fn a_presence_subscription_has_no_frame_before_the_subscription_id() {
        let request = ReadRequest::SubscribePresence { guid: "g".into() };
        let ctx = |subscription_id| SocketContext {
            req_id: 1,
            request_id: "rid",
            subscription_id,
        };
        assert!(request.socket_frame(&ctx(None)).is_none());
        assert!(request.socket_frame(&ctx(Some("sub"))).is_some());
    }

    /// The three subscription forms share one envelope: they differ only in the target key and
    /// the body-type key.
    #[test]
    fn the_subscription_forms_differ_only_in_target_and_body_type() {
        let ctx = SocketContext {
            req_id: 1,
            request_id: "rid",
            subscription_id: Some("sub"),
        };
        const FORM_KEYS: [&str; 5] = [
            "ChatId",
            "ToGuid",
            "ToGuids",
            "MessageBodyType",
            "MessageBodyTypes",
        ];
        let envelope = |request: ReadRequest| {
            let mut keys: Vec<String> = request
                .socket_frame(&ctx)
                .unwrap()
                .body
                .as_object()
                .unwrap()
                .keys()
                .filter(|key| !FORM_KEYS.contains(&key.as_str()))
                .cloned()
                .collect();
            keys.sort();
            keys
        };
        let chat = envelope(ReadRequest::SubscribeChat { chat: "c".into() });
        assert_eq!(
            chat,
            envelope(ReadRequest::SubscribePresence { guid: "g".into() })
        );
        assert_eq!(
            chat,
            envelope(ReadRequest::SubscribeUserStatuses {
                guids: vec!["g".into()]
            })
        );
    }

    /// The heartbeat stays forbidden as a request: no allowlisted method name looks like it, no
    /// request puts one on the wire, and the marker list that tells reads from writes still
    /// flags it.
    #[test]
    fn heartbeat_is_still_not_a_request_the_client_can_express() {
        assert!(looks_mutating("heartbeat"));
        assert!(MUTATING_MARKERS.contains(&"heartbeat"));
        assert!(!ALLOWED_METHODS.iter().any(|m| m.contains("heartbeat")));
        for request in every_request() {
            let (method, body) = encode(&request);
            assert!(!method.contains("heartbeat"), "{method}");
            assert!(
                !body.to_string().to_lowercase().contains("heartbeat"),
                "{request:?} puts a heartbeat on the wire"
            );
        }
    }

    #[test]
    fn reactors_read_is_a_socket_request_with_mode_zero() {
        let first = ReadRequest::ListReactions {
            chat: "0/0/c".into(),
            timestamp: 1_784_117_592_261_029,
            before: None,
            limit: REACTORS_PAGE,
        };
        assert_eq!(REACTORS_PAGE, 30);
        assert_eq!(first.method(), "list_reactions");
        assert_eq!(first.route(), Route::Socket);
        assert!(first.registry_body().is_none());
        let ctx = SocketContext {
            req_id: 9,
            request_id: "rid",
            subscription_id: None,
        };
        let frame = first.socket_frame(&ctx).unwrap();
        assert_eq!(
            (frame.service_index, frame.req_id, frame.method.as_str()),
            (0, 9, "list_reactions")
        );
        // A first page has no cursor; `Mode` is the integer 0, not a string or an omitted key.
        assert_eq!(
            frame.body,
            json!({
                "ChatId": "0/0/c",
                "Timestamp": 1_784_117_592_261_029_i64,
                "Limit": 30,
                "Mode": 0,
                "RequestId": "rid",
            })
        );
        assert!(frame.body.get("MaxTimestamp").is_none());
        assert!(frame.body["Mode"].is_i64());
        assert_eq!(frame.body["Mode"].as_i64(), Some(0));
    }

    #[test]
    fn a_later_reactors_page_carries_the_cursor() {
        let (method, body) = encode(&ReadRequest::ListReactions {
            chat: "c".into(),
            timestamp: 5,
            before: Some(1_784_117_500_000_000),
            limit: 15,
        });
        assert_eq!(method, "list_reactions");
        assert_eq!(
            body,
            json!({
                "ChatId": "c",
                "Timestamp": 5,
                "Limit": 15,
                "Mode": 0,
                "MaxTimestamp": 1_784_117_500_000_000_i64,
                "RequestId": "rid",
            })
        );
    }

    #[test]
    fn member_read_is_a_cookie_only_registry_request_with_the_documented_body() {
        let ctx = SocketContext {
            req_id: 1,
            request_id: "rid",
            subscription_id: Some("sub"),
        };
        let first = ReadRequest::ChatMembers {
            chat: "0/0/c".into(),
            limit: MEMBERS_PAGE,
            guid_offset: None,
            roles: None,
        };
        assert_eq!(MEMBERS_PAGE, 50);
        assert_eq!(first.method(), "get_chat_members");
        assert_eq!(first.route(), Route::Registry { csrf: false });
        assert!(first.socket_frame(&ctx).is_none());
        let body: Value = serde_json::from_str(&first.registry_body().unwrap()).unwrap();
        assert_eq!(
            body,
            json!({ "method": "get_chat_members", "params": { "chat_id": "0/0/c", "limit": 50 } })
        );
    }

    #[test]
    fn a_paged_member_request_carries_the_offset_and_roles_only_when_given() {
        let paged = ReadRequest::ChatMembers {
            chat: "0/0/c".into(),
            limit: 50,
            guid_offset: Some("00000000-0000-4000-8000-000000000050".into()),
            roles: Some(vec![RoleFilter::Admin]),
        };
        let body: Value = serde_json::from_str(&paged.registry_body().unwrap()).unwrap();
        assert_eq!(
            body,
            json!({ "method": "get_chat_members", "params": {
                "chat_id": "0/0/c",
                "limit": 50,
                "guid_offset": "00000000-0000-4000-8000-000000000050",
                "roles": ["admin"],
            } })
        );
        let both = ReadRequest::ChatMembers {
            chat: "c".into(),
            limit: 1,
            guid_offset: None,
            roles: Some(vec![RoleFilter::Admin, RoleFilter::Member]),
        };
        let body: Value = serde_json::from_str(&both.registry_body().unwrap()).unwrap();
        assert_eq!(
            body["params"],
            json!({ "chat_id": "c", "limit": 1, "roles": ["admin", "member"] })
        );
    }

    #[test]
    fn search_is_a_cookie_only_registry_request_with_the_documented_body() {
        let request = ReadRequest::Search {
            query: "q".into(),
            limit: SEARCH_LIMIT,
            entities: vec![
                SearchEntity::Messages,
                SearchEntity::Users,
                SearchEntity::Chats,
            ],
        };
        assert_eq!(SEARCH_LIMIT, 10);
        assert_eq!(request.method(), "search");
        assert!(ALLOWED_METHODS.contains(&"search"));
        assert_eq!(request.route(), Route::Registry { csrf: false });
        // serde_json orders object keys alphabetically; compare as JSON, not as text.
        let body: Value = serde_json::from_str(&request.registry_body().unwrap()).unwrap();
        let expected: Value = serde_json::from_str(
            r#"{"method":"search","params":{"query":"q","limit":10,"entities":["messages","users","chats"]}}"#,
        )
        .unwrap();
        assert_eq!(body, expected);
        let ctx = SocketContext {
            req_id: 1,
            request_id: "rid",
            subscription_id: Some("sub"),
        };
        assert!(request.socket_frame(&ctx).is_none());
    }

    fn registry_params(request: &ReadRequest) -> Value {
        let body: Value = serde_json::from_str(&request.registry_body().unwrap()).unwrap();
        assert_eq!(body["method"], "search");
        body["params"].clone()
    }

    #[test]
    fn a_plain_in_chat_search_names_the_chat_and_the_messages_entity_and_no_filter() {
        let request = ReadRequest::SearchInChat {
            chat: "0/0/c".into(),
            query: "q".into(),
            limit: IN_CHAT_SEARCH_LIMIT,
            important_only: false,
        };
        assert_eq!(IN_CHAT_SEARCH_LIMIT, 100);
        assert_eq!(request.method(), "search");
        assert!(ALLOWED_METHODS.contains(&"search"));
        assert_eq!(request.route(), Route::Registry { csrf: false });
        assert_eq!(
            registry_params(&request),
            json!({ "query": "q", "limit": 100, "entities": ["messages"], "chat_id": "0/0/c" })
        );
        let ctx = SocketContext {
            req_id: 1,
            request_id: "rid",
            subscription_id: Some("sub"),
        };
        assert!(request.socket_frame(&ctx).is_none());
    }

    #[test]
    fn the_importance_filter_is_sent_only_when_asked_and_never_as_false() {
        let important = ReadRequest::SearchInChat {
            chat: "0/0/c".into(),
            query: String::new(),
            limit: 40,
            important_only: true,
        };
        assert_eq!(
            registry_params(&important),
            json!({
                "query": "",
                "limit": 40,
                "entities": ["messages"],
                "chat_id": "0/0/c",
                "messages_filter": { "is_important": true },
            })
        );
        let plain = ReadRequest::SearchInChat {
            chat: "0/0/c".into(),
            query: "word".into(),
            limit: 40,
            important_only: false,
        };
        assert!(registry_params(&plain).get("messages_filter").is_none());
    }

    #[test]
    fn the_global_search_never_carries_a_chat_id_or_a_filter() {
        let request = ReadRequest::Search {
            query: "q".into(),
            limit: SEARCH_LIMIT,
            entities: vec![SearchEntity::Messages],
        };
        let params = registry_params(&request);
        assert!(params.get("chat_id").is_none(), "{params}");
        assert!(params.get("messages_filter").is_none(), "{params}");
    }

    #[test]
    fn route_and_encoding_agree() {
        for request in every_request() {
            assert_eq!(
                request.registry_body().is_some(),
                matches!(request.route(), Route::Registry { .. })
            );
        }
    }

    #[test]
    fn request_user_body_matches_the_bootstrap_literal() {
        assert_eq!(
            ReadRequest::RequestUser.registry_body().unwrap(),
            r#"{"method":"request_user","params":{"bind_phone_number":false}}"#
        );
        assert_eq!(
            ReadRequest::RequestUser.route(),
            Route::Registry { csrf: true }
        );
        assert_eq!(
            ReadRequest::GetUsersData { guids: vec![] }.route(),
            Route::Registry { csrf: false }
        );
    }

    #[test]
    fn chat_list_is_history_without_a_chat_id() {
        let (method, body) = encode(&ReadRequest::ChatList);
        assert_eq!(method, "history");
        assert_eq!(body["Limit"], 1);
        assert_eq!(body["ChatDataFilter"], json!({}));
        assert_eq!(body["RequestId"], "rid");
        assert!(body.get("ChatId").is_none());
    }

    #[test]
    fn history_pages_with_an_exclusive_max_timestamp() {
        let (_, first) = encode(&ReadRequest::History {
            chat: "c".into(),
            before: None,
            limit: 50,
        });
        assert_eq!(
            first,
            json!({ "ChatId": "c", "Limit": 50, "RequestId": "rid" })
        );
        let (_, older) = encode(&ReadRequest::History {
            chat: "c".into(),
            before: Some(1_784_117_592_261_029),
            limit: 50,
        });
        assert_eq!(older["MaxTimestamp"], 1_784_117_592_261_029_i64);
    }

    #[test]
    fn subscribe_needs_the_subscription_id() {
        let request = ReadRequest::SubscribeChat { chat: "c".into() };
        let ctx = SocketContext {
            req_id: 3,
            request_id: "rid",
            subscription_id: None,
        };
        assert!(request.socket_frame(&ctx).is_none());
        let ctx = SocketContext {
            req_id: 3,
            request_id: "rid",
            subscription_id: Some("abc"),
        };
        let frame = request.socket_frame(&ctx).unwrap();
        assert_eq!(frame.req_id, 3);
        assert_eq!(frame.body["ClientTransportId"]["XivaSubscriptionId"], "abc");
        assert_eq!(frame.body["ChatId"], "c");
    }

    #[test]
    fn frames_use_service_index_zero_and_the_header_method() {
        let ctx = SocketContext {
            req_id: 2,
            request_id: "rid",
            subscription_id: None,
        };
        let frame = ReadRequest::ChatList.socket_frame(&ctx).unwrap();
        assert_eq!(
            (frame.service_index, frame.req_id, frame.method.as_str()),
            (0, 2, "history")
        );
    }
}

#[cfg(test)]
mod thread_request_tests {
    use super::*;

    /// The method, the route and the socket body of a request, as the socket layer builds them
    /// (the frame adds `RequestId`, which is not part of the request's own shape).
    fn socket_body(request: &ReadRequest) -> (&'static str, Route, Value) {
        let ctx = SocketContext {
            req_id: 3,
            request_id: "rid",
            subscription_id: None,
        };
        let frame = request.socket_frame(&ctx).expect("a socket request");
        assert_eq!(frame.method, request.method());
        let mut body = frame.body;
        assert_eq!(
            body.as_object_mut().unwrap().remove("RequestId"),
            Some(json!("rid"))
        );
        (request.method(), request.route(), body)
    }

    fn list(min_timestamp: Option<i64>, drop_parent: bool) -> ReadRequest {
        flagged_list(min_timestamp, drop_parent, false, false)
    }

    fn flagged_list(
        min_timestamp: Option<i64>,
        drop_parent: bool,
        only_timestamps: bool,
        drop_payload: bool,
    ) -> ReadRequest {
        limited_list(min_timestamp, drop_parent, only_timestamps, drop_payload, 0)
    }

    fn limited_list(
        min_timestamp: Option<i64>,
        drop_parent: bool,
        only_timestamps: bool,
        drop_payload: bool,
        limit: u32,
    ) -> ReadRequest {
        ReadRequest::ThreadList {
            min_timestamp,
            drop_parent,
            only_timestamps,
            drop_payload,
            limit,
        }
    }

    #[test]
    fn the_thread_list_limit_is_zero_by_default_and_changes_only_that_value() {
        let (_, _, plain) = socket_body(&list(None, false));
        assert_eq!(plain["Limit"], json!(0));
        let (_, _, same) = socket_body(&limited_list(None, false, false, false, 0));
        assert_eq!(same, plain);
        for limit in [1_u32, 50, 299, 301, 1000] {
            let (method, route, body) =
                socket_body(&limited_list(None, false, false, false, limit));
            assert_eq!((method, route), ("history", Route::Socket));
            let mut expected = plain.clone();
            expected["Limit"] = json!(limit);
            assert_eq!(body, expected, "limit {limit}");
        }
        // With the cursor and the filter flags the limit is still the only difference.
        let (_, _, all) = socket_body(&limited_list(Some(7), true, true, true, 50));
        let (_, _, all_default) = socket_body(&limited_list(Some(7), true, true, true, 0));
        let mut expected = all_default;
        expected["Limit"] = json!(50);
        assert_eq!(all, expected);
    }

    #[test]
    fn the_thread_list_body_is_the_web_clients_with_the_drop_flag_and_an_optional_cursor() {
        let (method, route, body) = socket_body(&list(None, false));
        assert_eq!((method, route), ("history", Route::Socket));
        assert_eq!(
            body,
            json!({
                "Threads": true,
                "Limit": 0,
                "ChatDataFilter": {},
                "MessageDataFilter": { "DropThreadParentMessage": false },
            })
        );

        // `drop_parent` flips that one value.
        let (_, _, dropped) = socket_body(&list(None, true));
        let mut expected = body.clone();
        expected["MessageDataFilter"]["DropThreadParentMessage"] = json!(true);
        assert_eq!(dropped, expected);

        // `Some(t)` adds `MinTimestamp` and changes nothing else; `None` has no such key.
        let (_, _, paged) = socket_body(&list(Some(1_784_117_592_261_029), false));
        let mut expected = body.clone();
        expected["MinTimestamp"] = json!(1_784_117_592_261_029_i64);
        assert_eq!(paged, expected);
        assert!(body.get("MinTimestamp").is_none());
    }

    #[test]
    fn the_resync_flags_enter_the_message_filter_only_when_asked_and_change_nothing_else() {
        let (_, _, plain) = socket_body(&list(None, false));

        // Neither flag: the body of every earlier read, byte for byte, with no such key.
        let (_, _, off) = socket_body(&flagged_list(None, false, false, false));
        assert_eq!(off, plain);
        assert!(off["MessageDataFilter"].get("OnlyTimestamps").is_none());
        assert!(off["MessageDataFilter"].get("DropPayload").is_none());

        // Each flag adds its own key inside `MessageDataFilter` and nothing else.
        let (_, _, only) = socket_body(&flagged_list(None, false, true, false));
        let mut expected = plain.clone();
        expected["MessageDataFilter"]["OnlyTimestamps"] = json!(true);
        assert_eq!(only, expected);
        let (_, _, payload) = socket_body(&flagged_list(None, false, false, true));
        let mut expected = plain.clone();
        expected["MessageDataFilter"]["DropPayload"] = json!(true);
        assert_eq!(payload, expected);

        // Both, with the cursor and the parent flag: the web client's resync body (research R2.7).
        let (method, route, resync) =
            socket_body(&flagged_list(Some(1_784_117_592_261_030), true, true, true));
        assert_eq!((method, route), ("history", Route::Socket));
        assert_eq!(
            resync,
            json!({
                "Threads": true,
                "Limit": 0,
                "ChatDataFilter": {},
                "MessageDataFilter": {
                    "OnlyTimestamps": true,
                    "DropPayload": true,
                    "DropThreadParentMessage": true,
                },
                "MinTimestamp": 1_784_117_592_261_030_i64,
            })
        );
    }

    #[test]
    fn the_thread_parents_body_names_the_chat_ids_and_asks_for_no_messages() {
        let request = ReadRequest::ThreadParents {
            threads: vec!["0/0/c_1784117592261029".into(), "1/0/d_2".into()],
        };
        let (method, route, body) = socket_body(&request);
        assert_eq!((method, route), ("history", Route::Socket));
        assert_eq!(
            body,
            json!({
                "Threads": true,
                "ChatIds": ["0/0/c_1784117592261029", "1/0/d_2"],
                "ChatDataFilter": {},
                "Limit": 0,
            })
        );
    }

    #[test]
    fn the_thread_requests_are_socket_reads_with_no_registry_body() {
        for request in [
            list(None, false),
            ReadRequest::ThreadParents { threads: vec![] },
        ] {
            assert!(request.registry_body().is_none());
            assert!(ALLOWED_METHODS.contains(&request.method()));
        }
    }
}

#[cfg(test)]
mod bucket_request_tests {
    use super::*;

    fn registry_call(request: &ReadRequest) -> Value {
        serde_json::from_str(&request.registry_body().expect("a registry request")).unwrap()
    }

    #[test]
    fn get_buckets_is_a_cookie_only_registry_read_with_the_web_clients_version_and_versions() {
        let request = ReadRequest::GetBuckets { version: 0 };
        assert_eq!(request.method(), "get_buckets");
        assert_eq!(request.route(), Route::Registry { csrf: false });
        // The web client's first sync: `version` is the highest version known (0 before any
        // bucket was read), `versions` the per-bucket map (empty before any bucket was read).
        assert_eq!(
            registry_call(&request),
            json!({ "method": "get_buckets", "params": { "version": 0, "versions": {} } })
        );
        assert_eq!(
            registry_call(&ReadRequest::GetBuckets { version: 17 })["params"]["version"],
            17
        );
        let ctx = SocketContext {
            req_id: 1,
            request_id: "rid",
            subscription_id: Some("sub"),
        };
        assert!(request.socket_frame(&ctx).is_none());
    }

    #[test]
    fn the_read_set_gains_get_buckets_and_no_name_of_the_creation_or_bucket_write_sets() {
        assert!(ALLOWED_METHODS.contains(&"get_buckets"));
        assert!(!ALLOWED_METHODS.contains(&"set_bucket"));
        for method in crate::manage::MANAGE_METHODS {
            assert!(!ALLOWED_METHODS.contains(&method), "{method}");
            assert_ne!(method, "set_bucket");
            assert_ne!(method, "get_buckets");
        }
        // No request of the read set encodes the bucket write.
        for request in [
            ReadRequest::GetBuckets { version: 0 },
            ReadRequest::GetBuckets { version: u64::MAX },
        ] {
            assert_ne!(request.method(), "set_bucket");
            assert!(!request.registry_body().unwrap().contains("set_bucket"));
            assert!(!request.registry_body().unwrap().contains("bucket_value"));
        }
    }
}
