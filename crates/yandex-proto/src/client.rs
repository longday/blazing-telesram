//! Facade over the socket, registry and media clients: reads, and the closed write set of
//! [`WriteRequest`]. This is what the adapter in `bt-chat-core` maps to its `Backend` trait.

use std::io::Write;

use serde_json::Value as Json;

use crate::bootstrap::RegistryEndpoints;
use crate::bucket::{
    BucketWrite, ChatMutings, CustomStatuses, SavedStatusError, parse_chat_mutings,
};
use crate::common_chats::{CommonChat, parse_common_chats};
use crate::error::ProtoError;
use crate::manage::{
    CreatedChat, ManageError, ManageRequest, check_chat_texts, created_chat_id, parse_created_chat,
};
use crate::media::{MediaClient, MediaConfig, MediaTarget};
use crate::media_list::{MediaPage, parse_media_list};
use crate::net::HttpSettings;
use crate::presence::{WirePresence, parse_presence};
use crate::registry::RegistryClient;
use crate::request::{HISTORY_CHUNK, MediaKind, ReadRequest, SEARCH_LIMIT, SearchEntity};
use crate::rights::{Rights, parse_member_rights};
use crate::search::{InChatReply, SearchReply, parse_in_chat};
use crate::session::Session;
use crate::wire::{
    DEFAULT_EXCLUDED_NAMESPACES, WireChat, WireChatKind, WireHistory, WireMembers, WireOwnStatus,
    WireProfile, WireReactors, WireThread, WireUser, WireUserCard, WireUserStatus, int_field,
    is_thread_id, parse_members, parse_own_status, parse_profile, parse_reactors,
    parse_status_subscription, parse_threads, parse_user_card,
};
use crate::write::{Committed, WriteRequest};
use crate::ws::TungsteniteConnector;
use crate::xiva::{Connector, XivaConfig, XivaEvents, XivaHandle};

#[derive(Clone, Debug)]
pub struct ClientConfig {
    pub xiva: XivaConfig,
    pub registry: RegistryEndpoints,
    pub media: MediaConfig,
    pub http: HttpSettings,
    pub excluded_namespaces: Vec<u32>,
    pub history_limit: u32,
}

impl ClientConfig {
    pub fn production() -> Self {
        Self {
            xiva: XivaConfig::production(),
            registry: RegistryEndpoints::production(),
            media: MediaConfig::production(),
            http: HttpSettings::default(),
            excluded_namespaces: DEFAULT_EXCLUDED_NAMESPACES.to_vec(),
            history_limit: HISTORY_CHUNK,
        }
    }
}

/// What [`Client::set_chat_muted`] sent a write on top of, and what the server answered.
pub struct MuteWritten {
    /// The bucket as the one read before the write returned it.
    pub before: ChatMutings,
    /// The reply's `data`.
    pub reply: Json,
}

impl std::fmt::Debug for MuteWritten {
    /// The reply holds the account's settings: it is not shown.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MuteWritten")
            .field("before", &self.before)
            .finish_non_exhaustive()
    }
}

/// What [`Client::edit_chat_info`] sent a write on top of, and what the server answered.
pub struct ChatInfoWritten {
    /// The chat entry as the one read before the write returned it.
    pub before: WireChat,
    /// The reply's `data` (the web client reads it as the chat's record).
    pub reply: Json,
}

impl std::fmt::Debug for ChatInfoWritten {
    /// Both hold the chat's texts: neither is shown.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChatInfoWritten").finish_non_exhaustive()
    }
}

/// What the server answered to [`Client::leave_chat`]: the account's relation to the chat after
/// the change. A field is `None` when the reply does not say.
pub struct ChatLeft {
    pub rights: Option<Rights>,
    /// The account's role, the server's own word.
    pub role: Option<String>,
    /// The relation's version, not the chat's.
    pub version: Option<i64>,
    /// The reply's `data`.
    pub reply: Json,
}

impl std::fmt::Debug for ChatLeft {
    /// The shape of the reply is not confirmed live, so it is not shown.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChatLeft")
            .field("rights", &self.rights)
            .finish_non_exhaustive()
    }
}

#[derive(Clone)]
pub struct Client {
    xiva: XivaHandle,
    registry: RegistryClient,
    media: MediaClient,
    excluded_namespaces: Vec<u32>,
    history_limit: u32,
    guid: String,
}

impl Client {
    /// Connects to production Xiva. Must run inside a Tokio runtime; the returned stream
    /// carries connection state and pushes.
    pub fn start(
        session: &Session,
        config: ClientConfig,
    ) -> Result<(Self, XivaEvents), ProtoError> {
        Self::start_with(TungsteniteConnector::default(), session, config)
    }

    pub fn start_with<C: Connector>(
        connector: C,
        session: &Session,
        config: ClientConfig,
    ) -> Result<(Self, XivaEvents), ProtoError> {
        let registry = RegistryClient::new(&config.registry, &config.http, &session.cookies)?;
        let media = MediaClient::new(config.media, &config.http, session.cookies.clone())?;
        let user = session.identity.xiva_user().to_owned();
        let (xiva, events) =
            XivaHandle::spawn(connector, config.xiva, user, session.cookies.clone());
        let client = Self {
            xiva,
            registry,
            media,
            excluded_namespaces: config.excluded_namespaces,
            history_limit: config.history_limit,
            guid: session.identity.guid.clone(),
        };
        Ok((client, events))
    }

    /// All chats with their newest message, in server order.
    pub async fn chat_list(&self) -> Result<Vec<WireChat>, ProtoError> {
        self.xiva.chat_list(&self.excluded_namespaces).await
    }

    /// One page of up to `history_limit` messages older than `before` (newest page when `None`).
    pub async fn history(
        &self,
        chat: &str,
        before: Option<i64>,
    ) -> Result<WireHistory, ProtoError> {
        self.history_page(chat, before, self.history_limit).await
    }

    /// `history` with the page size chosen by the caller (one message to read a single row).
    pub async fn history_page(
        &self,
        chat: &str,
        before: Option<i64>,
        limit: u32,
    ) -> Result<WireHistory, ProtoError> {
        self.xiva.history(chat, before, limit).await
    }

    /// Sends one write. Fails fast with `ProtoError::Network` while the push socket is not
    /// subscribed; a refusing commit status is `ProtoError::Commit`.
    pub async fn push(&self, request: WriteRequest) -> Result<Committed, ProtoError> {
        self.xiva.push(request).await
    }

    /// `push` for a caller that classifies the acknowledgement itself (`bt-probe status-set`):
    /// the reply body as sent, even when its `Status` is absent or `9`. Fails like `push` while
    /// the push socket is not subscribed.
    pub async fn push_raw(&self, request: WriteRequest) -> Result<serde_json::Value, ProtoError> {
        self.xiva.push_raw(request).await
    }

    pub async fn users(&self, guids: &[String]) -> Result<Vec<WireUser>, ProtoError> {
        self.registry.users(guids).await
    }

    /// The card of one person: a single `get_users_data` for `guid` alone, the entry of that
    /// guid. `None` when the server has no such person (an empty `users` array or the HTTP 404
    /// with an empty body it sends for an unknown guid, `ProtoError::NotFound`). Nothing else is
    /// asked: no `whoami`, which the server refuses for another person.
    pub async fn user_card(&self, guid: &str) -> Result<Option<WireUserCard>, ProtoError> {
        let data = match self.users_raw(&[guid.to_owned()]).await {
            Ok(data) => data,
            Err(ProtoError::NotFound) => return Ok(None),
            Err(e) => return Err(e),
        };
        parse_user_card(&data, guid)
    }

    /// The app's search: first page of messages, users and chats matching `query`.
    pub async fn search(&self, query: &str) -> Result<SearchReply, ProtoError> {
        self.search_with(
            query,
            SEARCH_LIMIT,
            &[
                SearchEntity::Messages,
                SearchEntity::Users,
                SearchEntity::Chats,
            ],
        )
        .await
    }

    /// `search` with an explicit page size and entity set (what `bt-probe search` exposes).
    pub async fn search_with(
        &self,
        query: &str,
        limit: u32,
        entities: &[SearchEntity],
    ) -> Result<SearchReply, ProtoError> {
        self.registry.search(query, limit, entities).await
    }

    /// The messages of one chat that match `query` (registry `search` with `chat_id`, first page
    /// of up to `limit` hits, `bt-probe search-chat`): one cookie-only read, never a write.
    /// `important_only` adds the importance filter, with which `query` may be empty. A hit of
    /// another chat is dropped, see [`parse_in_chat`]. The query goes on the wire and into the
    /// `trace` log only.
    pub async fn search_in_chat(
        &self,
        chat: &str,
        query: &str,
        limit: u32,
        important_only: bool,
    ) -> Result<InChatReply, ProtoError> {
        let request = ReadRequest::SearchInChat {
            chat: chat.to_owned(),
            query: query.to_owned(),
            limit,
            important_only,
        };
        parse_in_chat(&self.registry.execute(&request).await?, chat)
    }

    /// One page of the chat's files, links, pictures or important messages (registry
    /// `get_media_messages`, one cookie-only read, never a write): up to `limit` items older than
    /// the pivot `before`, a microsecond timestamp, which is the previous page's
    /// [`MediaPage::next_pivot`]. `None` asks for the newest page the way the web client does,
    /// with the pivot `now - 1`. A row of another chat is dropped, see [`parse_media_list`].
    pub async fn media_messages(
        &self,
        chat: &str,
        kind: MediaKind,
        before: Option<i64>,
        limit: u32,
    ) -> Result<MediaPage, ProtoError> {
        parse_media_list(
            &self.media_raw(chat, kind, before, limit).await?,
            chat,
            kind,
        )
    }

    /// The unparsed `data` object of [`Client::media_messages`], for the probe's shape research
    /// (`bt-probe media`); it carries names and texts, so it is never logged above `trace`.
    pub async fn media_raw(
        &self,
        chat: &str,
        kind: MediaKind,
        before: Option<i64>,
        limit: u32,
    ) -> Result<Json, ProtoError> {
        self.registry
            .execute(&ReadRequest::MediaMessages {
                chat: chat.to_owned(),
                kind,
                before: Some(media_pivot(before, now_micros())),
                limit,
            })
            .await
    }

    /// The signed-in account's profile (socket `whoami`).
    pub async fn whoami(&self) -> Result<WireProfile, ProtoError> {
        parse_profile(&self.whoami_raw(&self.guid).await?)
    }

    /// The signed-in account's own status (the `UserStatusInfo` of a socket `whoami` of the
    /// session's guid). A read: nothing is written.
    pub async fn own_status(&self) -> Result<WireOwnStatus, ProtoError> {
        parse_own_status(&self.whoami_raw(&self.guid).await?)
    }

    /// Subscribes to the statuses of `guids` (socket `subscribe`, body type `USER_STATUS`) and
    /// returns each user's last status. The subscription lives one `TtlMcs` (60 s); the caller
    /// that keeps watching subscribes again. An empty list is refused before anything is sent.
    /// Subsequent updates arrive separately as `PushEvent::UserStatus`.
    pub async fn subscribe_user_statuses(
        &self,
        guids: &[String],
    ) -> Result<Vec<WireUserStatus>, ProtoError> {
        if guids.is_empty() {
            return Err(ProtoError::Protocol(
                "a status subscription needs at least one guid".into(),
            ));
        }
        let reply = self
            .xiva
            .request(ReadRequest::SubscribeUserStatuses {
                guids: guids.to_vec(),
            })
            .await?;
        parse_status_subscription(&reply)
    }

    /// Subscribes to the presence of one person (socket `subscribe`, body type `HEARTBEAT`) and
    /// reads the answer: [`WirePresence::Online`], the last-seen time or `Unknown`. A read: the
    /// client never sends a heartbeat. The subscription lives one `TtlMcs` (60 s); the caller
    /// that keeps watching subscribes again. A blank guid is refused before anything is sent.
    /// Later heartbeats arrive as `PushEvent::Presence` on the socket's event stream.
    pub async fn subscribe_presence(&self, guid: &str) -> Result<WirePresence, ProtoError> {
        parse_presence(
            &self.subscribe_presence_raw(guid).await?,
            guid,
            now_micros(),
        )
    }

    /// The unparsed reply of [`Client::subscribe_presence`], for the probe's shape research
    /// (`bt-probe presence`); it carries a guid and a time, so it is never logged above `trace`.
    pub async fn subscribe_presence_raw(&self, guid: &str) -> Result<Json, ProtoError> {
        if guid.trim().is_empty() {
            return Err(ProtoError::Protocol(
                "a presence subscription needs a guid".into(),
            ));
        }
        self.xiva
            .request(ReadRequest::SubscribePresence {
                guid: guid.to_owned(),
            })
            .await
    }

    /// The unparsed socket `whoami` reply for `guid` (the account's own or another user's), for
    /// the probe's shape research (`bt-probe user-keys`). Sent as `ReadRequest::Whoami`; the reply
    /// is returned as received, a refusal included, and is never logged above `trace`.
    pub async fn whoami_raw(&self, guid: &str) -> Result<Json, ProtoError> {
        self.xiva
            .request(ReadRequest::Whoami {
                guid: guid.to_owned(),
            })
            .await
    }

    /// The unparsed `data` object of `get_users_data` for `guids`, for `user_card` and for the
    /// probe's shape research (`bt-probe user-keys`); never logged above `trace`.
    pub async fn users_raw(&self, guids: &[String]) -> Result<Json, ProtoError> {
        self.registry
            .execute(&ReadRequest::GetUsersData {
                guids: guids.to_vec(),
            })
            .await
    }

    /// The unparsed `data` object of the registry's `get_buckets` for the highest bucket
    /// `version` the caller knows (0 for every bucket), for the probe's shape research
    /// (`bt-probe buckets`). A read: nothing is written. The reply holds the account's settings,
    /// so it is never logged above `trace`.
    pub async fn buckets_raw(&self, version: u64) -> Result<Json, ProtoError> {
        self.registry
            .execute(&ReadRequest::GetBuckets { version })
            .await
    }

    /// One conditional replacement of the saved list. Never retry, even on a version conflict.
    pub async fn set_saved_statuses(
        &self,
        statuses: CustomStatuses,
        version: u64,
    ) -> Result<Json, SavedStatusError> {
        self.registry
            .write_bucket(&BucketWrite::CustomStatuses { statuses, version })
            .await
            .map_err(SavedStatusError::from)
    }

    /// The account's chat mutings: the `chat_mutings` record of one `get_buckets` read, the other
    /// buckets dropped unread. A reply without the record is `ProtoError::Protocol`.
    pub async fn chat_mutings(&self) -> Result<ChatMutings, ProtoError> {
        parse_chat_mutings(&self.buckets_raw(0).await?)
    }

    /// Sets the mute of `chat` in the account's `chat_mutings` bucket (`set_bucket`): one read
    /// of the bucket, then one CSRF-guarded write that carries only that chat's key, the version
    /// just read and the chat's own `mute_mentions`. Never repeated and never re-read after a
    /// refusal, not even for `object_version_is_mismatch`: the caller decides. `Ok` holds the
    /// bucket as that one read returned it (the snapshot the write was built from) and the
    /// reply's `data` (the bucket with its new version, as the web client reads it). A failed or
    /// unusable read is `ManageError::NotSent` (nothing was changed); a refused or lost write is
    /// `Rejected` or `Unknown`, see [`ManageError`]. Nothing here logs an id or a value.
    pub async fn set_chat_muted(
        &self,
        chat: &str,
        muted: bool,
    ) -> Result<MuteWritten, ManageError> {
        let before = self.chat_mutings().await.map_err(ManageError::NotSent)?;
        let reply = self.registry.write_bucket(&before.set(chat, muted)).await?;
        Ok(MuteWritten { before, reply })
    }

    /// The unparsed reply to the thread-list read (`ReadRequest::ThreadList`, socket `history`
    /// with `Threads: true`): every thread chat entry the account has, or those newer than
    /// `min_timestamp` (microseconds). `drop_parent` is `MessageDataFilter.DropThreadParentMessage`;
    /// `only_timestamps` and `drop_payload` add `OnlyTimestamps` and `DropPayload` to the filter,
    /// the web client's resync form (each only when `true`). `limit` is the body's `Limit` (0, the
    /// web client's value, unless the probe is measuring it).
    /// For the probe's shape research (`bt-probe threads`), which stays on this layer; a refused
    /// status is the usual `ProtoError`, the body is returned as received.
    pub async fn threads_raw(
        &self,
        min_timestamp: Option<i64>,
        drop_parent: bool,
        only_timestamps: bool,
        drop_payload: bool,
        limit: u32,
    ) -> Result<Json, ProtoError> {
        self.xiva
            .request(ReadRequest::ThreadList {
                min_timestamp,
                drop_parent,
                only_timestamps,
                drop_payload,
                limit,
            })
            .await
    }

    /// The unparsed reply to the parent-message read of the listed threads
    /// (`ReadRequest::ThreadParents`, socket `history`), for the probe
    /// (`bt-probe thread-parents`); same rules as [`Client::threads_raw`].
    pub async fn thread_parents_raw(&self, threads: &[String]) -> Result<Json, ProtoError> {
        self.xiva
            .request(ReadRequest::ThreadParents {
                threads: threads.to_vec(),
            })
            .await
    }

    /// Every thread the account lists, in server order, and the number of entries the answer
    /// held that could not be read (design D3). The app's one list body: no `MinTimestamp`,
    /// `OnlyTimestamps` or `DropPayload` (inert, `research-live.md` R5b) and the parent message
    /// inline. An answer of [`THREAD_LIST_LIMIT`](crate::wire::THREAD_LIST_LIMIT) entries may be
    /// cut by the server; deciding that is the caller's. A refused read and an answer whose
    /// `Chats` is not an array are errors, never an empty list.
    pub async fn threads(&self) -> Result<(Vec<WireThread>, usize), ProtoError> {
        thread_rows(&self.threads_raw(None, false, false, false, 0).await?)
    }

    /// The parent messages of the listed `threads` (one `history` read of those ids), as
    /// [`Client::threads`] reads its entries; the shape of this answer is not observed live, so
    /// a row that lacks a counter is counted as skipped, not guessed.
    pub async fn thread_parents(
        &self,
        threads: &[String],
    ) -> Result<(Vec<WireThread>, usize), ProtoError> {
        thread_rows(&self.thread_parents_raw(threads).await?)
    }

    /// The unparsed reply to one `history` page of `chat` (`limit` rows older than `before`, the
    /// newest page when `None`): a thread's pages use its id as `chat`. For the probe
    /// (`bt-probe thread-history`); same rules as [`Client::threads_raw`].
    pub async fn history_raw(
        &self,
        chat: &str,
        before: Option<i64>,
        limit: u32,
    ) -> Result<Json, ProtoError> {
        self.xiva
            .request(ReadRequest::History {
                chat: chat.to_owned(),
                before,
                limit,
            })
            .await
    }

    /// Chats shared with this person, in registry order.
    pub async fn common_chats(&self, guid: &str) -> Result<Vec<CommonChat>, ProtoError> {
        parse_common_chats(&self.common_chats_raw(guid).await?)
    }

    /// Registry `data` for `bt-probe common-chats`, including any page metadata.
    pub async fn common_chats_raw(&self, guid: &str) -> Result<Json, ProtoError> {
        if guid.trim().is_empty() {
            return Err(ProtoError::Protocol("common chats needs a guid".into()));
        }
        self.registry
            .execute(&ReadRequest::CommonChats {
                guid: guid.to_owned(),
            })
            .await
    }

    /// Registry `data` of the `get_chats_info` read of one chat or thread, for
    /// `bt-probe thread-rights`.
    pub async fn chat_info_raw(&self, chat: &str) -> Result<Json, ProtoError> {
        self.registry
            .execute(&ReadRequest::ChatInfo {
                chat: chat.to_owned(),
            })
            .await
    }

    /// One page of up to `limit` members of a **group** chat (`get_chat_members`): the first page
    /// when `guid_offset` is `None`, else the users after that guid. The server sends no paging
    /// marker, so a page shorter than `limit` is the last. Private chats, the self chat and
    /// channels are refused with `no_permissions_for_this_chat_operation`, which surfaces as
    /// `ProtoError::Protocol` carrying that code.
    pub async fn members(
        &self,
        chat: &str,
        limit: u32,
        guid_offset: Option<&str>,
    ) -> Result<WireMembers, ProtoError> {
        let request = ReadRequest::ChatMembers {
            chat: chat.to_owned(),
            limit,
            guid_offset: guid_offset.map(str::to_owned),
            roles: None,
        };
        parse_members(&self.registry.execute(&request).await?)
    }

    /// One page of up to `limit` users who reacted to the message `timestamp` of `chat`
    /// (socket `list_reactions`, `Mode` 0), in server order. `before` is the cursor for an older
    /// page (sent as `MaxTimestamp`); `None` asks for the first page. The reply carries no total
    /// and no paging marker, see [`WireReactors`]. A refused read (deleted message, unreadable
    /// chat) is the usual `ProtoError`.
    pub async fn reactors(
        &self,
        chat: &str,
        timestamp: i64,
        before: Option<i64>,
        limit: u32,
    ) -> Result<WireReactors, ProtoError> {
        let request = ReadRequest::ListReactions {
            chat: chat.to_owned(),
            timestamp,
            before,
            limit,
        };
        parse_reactors(&self.xiva.request(request).await?)
    }

    /// Opens (creating it when missing) the private chat with the user `guid`: one CSRF-guarded
    /// registry mutation, sent at most once and never retried. `Ok` is the server's `ok` answer;
    /// its value is the id of the chat when the reply names one and `None` otherwise (a success
    /// without an id is still a success; the caller refreshes the chat list). A failure says
    /// whether a repeat could duplicate the chat, see [`ManageError`].
    pub async fn create_private_chat(&self, guid: &str) -> Result<Option<String>, ManageError> {
        let data = self
            .registry
            .manage(&ManageRequest::CreatePrivateChat {
                guid: guid.to_owned(),
            })
            .await?;
        Ok(created_chat_id(&data))
    }

    /// Creates a group chat named `title` with the participants `users` (guids, never the
    /// caller's own): one CSRF-guarded registry mutation, sent at most once and never retried.
    /// `Ok` is the server's `ok` answer; `CreatedChat::chat` is the id of the group when the
    /// reply names one and `refused` lists the codes for the participants the server could not
    /// add (the group exists anyway). A failure says whether a repeat could duplicate the group,
    /// see [`ManageError`]. The payload is the web client's, not yet confirmed live.
    pub async fn create_chat(
        &self,
        title: &str,
        users: &[String],
    ) -> Result<CreatedChat, ManageError> {
        let request = ManageRequest::CreateChat {
            title: title.to_owned(),
            users: users.to_vec(),
        };
        Ok(parse_created_chat(&self.registry.manage(&request).await?))
    }

    /// Creates a channel named `title` (no participants, `is_public: true`, see
    /// [`ManageRequest::CreateChannel`]): one CSRF-guarded registry mutation, sent at most once
    /// and never retried. `Ok` is the server's `ok` answer; `CreatedChat::chat` is the id of the
    /// channel when the reply names one. A failure says whether a repeat could duplicate the
    /// channel, see [`ManageError`]. The payload is the web client's, not yet confirmed live.
    pub async fn create_channel(&self, title: &str) -> Result<CreatedChat, ManageError> {
        let request = ManageRequest::CreateChannel {
            title: title.to_owned(),
        };
        Ok(parse_created_chat(&self.registry.manage(&request).await?))
    }

    /// Subscribes the account to `thread`: one CSRF-guarded registry mutation, sent at most once
    /// and never retried. `Ok` holds the account's rights in the thread after the change, `None`
    /// when the answer does not say (it is a success all the same).
    pub async fn join_thread(&self, thread: &str) -> Result<Option<Rights>, ManageError> {
        let request = ManageRequest::JoinThread {
            thread: thread.to_owned(),
        };
        Ok(parse_member_rights(&self.registry.manage(&request).await?))
    }

    /// Unsubscribes the account from `thread`; same rules as [`Client::join_thread`].
    pub async fn leave_thread(&self, thread: &str) -> Result<Option<Rights>, ManageError> {
        let request = ManageRequest::LeaveThread {
            thread: thread.to_owned(),
        };
        Ok(parse_member_rights(&self.registry.manage(&request).await?))
    }

    /// Changes the title and/or the description of the group `chat` (`None`: that text stays):
    /// one read of the chat list, then one CSRF-guarded `set_chat_info` built from the entry
    /// just read, which gives the text that stays and the version. Never repeated and never
    /// re-read after a refusal, not even for `object_version_is_mismatch`: the caller decides.
    /// `Ok(None)` is an edit that differs from that entry in nothing: no write was sent.
    /// `ManageError::NotSent` also stands for a thread id and a text [`check_chat_texts`] refuses
    /// (both before the read), a failed read, and an entry that is missing, is no group, carries
    /// no version, does not give the account the `change` right or holds a text to repeat that
    /// cannot be read. A refused or lost write is `Rejected` or `Unknown`.
    pub async fn edit_chat_info(
        &self,
        chat: &str,
        title: Option<&str>,
        description: Option<&str>,
    ) -> Result<Option<ChatInfoWritten>, ManageError> {
        check_chat_texts(title, description).map_err(ManageError::NotSent)?;
        let before = self.listed_chat(chat).await?;
        let Some(request) = chat_info_change(&before, title, description)? else {
            return Ok(None);
        };
        let reply = self.registry.manage(&request).await?;
        Ok(Some(ChatInfoWritten { before, reply }))
    }

    /// Takes the account out of `chat`: one read of the chat list, then one CSRF-guarded `leave`
    /// with the version of the entry just read. Never repeated and never re-read after a
    /// refusal. `Ok` is any `ok` answer; whether the chat is gone from the list is not known
    /// from it. `ManageError::NotSent` also stands for a thread id (before the read), a failed
    /// read, and an entry that is missing, carries no version or does not give the account the
    /// `leave` right (no private chat does).
    pub async fn leave_chat(&self, chat: &str) -> Result<ChatLeft, ManageError> {
        let entry = self.listed_chat(chat).await?;
        if !entry.rights.is_some_and(|rights| rights.leave) {
            return Err(not_allowed("no_leave_right"));
        }
        let request = ManageRequest::Leave {
            version: listed_version(&entry)?,
            chat: entry.id,
        };
        let reply = self.registry.manage(&request).await?;
        Ok(ChatLeft {
            rights: parse_member_rights(&reply),
            role: reply.get("role").and_then(Json::as_str).map(str::to_owned),
            version: int_field(&reply, "version"),
            reply,
        })
    }

    /// The entry of `chat` in one fresh read of the chat list, for a change built from it. A
    /// thread is refused unread: listed, it would parse as a group.
    async fn listed_chat(&self, chat: &str) -> Result<WireChat, ManageError> {
        if is_thread_id(chat) {
            return Err(not_allowed("thread_id"));
        }
        self.chat_list()
            .await
            .map_err(ManageError::NotSent)?
            .into_iter()
            .find(|entry| entry.id == chat)
            .ok_or_else(|| not_allowed("not_listed"))
    }

    pub async fn fetch_media(&self, target: &MediaTarget) -> Result<Vec<u8>, ProtoError> {
        self.media.fetch(target).await
    }

    /// Streams an original file into `out` without buffering it and without a size cap or
    /// total deadline (see [`MediaClient::download`]). Returns the byte count.
    pub async fn download_media(
        &self,
        target: &MediaTarget,
        out: &mut (dyn Write + Send),
        progress: &(dyn Fn(u64, Option<u64>) + Send + Sync),
    ) -> Result<u64, ProtoError> {
        self.media.download(target, out, progress).await
    }

    /// Chats to subscribe for live events (see the live-update assumptions in the design).
    pub fn watch_chats(&self, chats: Vec<String>) {
        self.xiva.watch_chats(chats);
    }
}

/// A change the client itself refuses: nothing was sent. `code` is one machine word, so the
/// error has the form of a server refusal, `<method> failed: <code>`.
fn not_allowed(code: &str) -> ManageError {
    ManageError::NotSent(ProtoError::Protocol(format!("chat_check failed: {code}")))
}

/// The version a change of `entry` names.
fn listed_version(entry: &WireChat) -> Result<i64, ManageError> {
    entry.version.ok_or_else(|| not_allowed("no_version"))
}

/// `ChatInfo.<key>` of `entry` as an edit repeats it, empty when absent or null. A value that is
/// no string is an error: sending anything in its place would overwrite it.
fn listed_text<'a>(entry: &'a WireChat, key: &str) -> Result<&'a str, ManageError> {
    match entry.raw.get("ChatInfo").and_then(|info| info.get(key)) {
        None | Some(Json::Null) => Ok(""),
        Some(Json::String(text)) => Ok(text),
        Some(_) => Err(not_allowed("unreadable_text")),
    }
}

/// The `set_chat_info` that gives the group `entry` the wanted texts and repeats the others from
/// it; `None` when nothing differs.
fn chat_info_change(
    entry: &WireChat,
    title: Option<&str>,
    description: Option<&str>,
) -> Result<Option<ManageRequest>, ManageError> {
    if entry.kind != WireChatKind::Group {
        return Err(not_allowed("not_a_group"));
    }
    if !entry.rights.is_some_and(|rights| rights.change) {
        return Err(not_allowed("no_change_right"));
    }
    let version = listed_version(entry)?;
    let old_title = listed_text(entry, "Name");
    let old_description = listed_text(entry, "Description");
    // An unreadable old text equals nothing, so replacing it is a change.
    let same = |new: Option<&str>, old: &Result<&str, ManageError>| {
        new.is_none_or(|new| old.as_ref().is_ok_and(|old| *old == new))
    };
    if same(title, &old_title) && same(description, &old_description) {
        return Ok(None);
    }
    let name = title.map_or(old_title, Ok)?;
    if name.is_empty() {
        return Err(not_allowed("no_title"));
    }
    Ok(Some(ManageRequest::SetChatInfo {
        chat: entry.id.clone(),
        version,
        name: name.to_owned(),
        description: description.map_or(old_description, Ok)?.to_owned(),
    }))
}

/// The typed form of a thread-list or parent-lookup answer. A body that is not an object (an
/// empty reply decodes as `Json::Null`) and a `Chats` that is not an array are protocol errors,
/// because reading either as an empty list would let the caller treat the list as complete and
/// prune. An object without `Chats` (or with a null one) is an account without threads.
fn thread_rows(body: &Json) -> Result<(Vec<WireThread>, usize), ProtoError> {
    if !body.is_object() {
        return Err(ProtoError::Protocol("thread reply is not an object".into()));
    }
    match body.get("Chats") {
        None | Some(Json::Null | Json::Array(_)) => Ok(parse_threads(body)),
        Some(_) => Err(ProtoError::Protocol("Chats is not an array".into())),
    }
}

/// The pivot of a `get_media_messages` read: the caller's cursor, or for the first page `now - 1`
/// microseconds, the web client's own choice.
fn media_pivot(before: Option<i64>, now_micros: i64) -> i64 {
    before.unwrap_or(now_micros - 1)
}

fn now_micros() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_micros()).unwrap_or(i64::MAX)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::Identity;
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};

    use serde_json::{Value as Json, json};
    use tokio::sync::mpsc;

    use crate::frame::{IncomingFrame, RequestFrame};
    use crate::xiva::{ConnectError, Socket, SocketEvent, Target, XivaEvent};

    #[tokio::test]
    async fn start_builds_a_client_offline() {
        let session = Session {
            cookies: vec![],
            identity: Identity {
                uid: None,
                guid: "g".into(),
                display_name: None,
            },
        };
        let mut config = ClientConfig::production();
        // Nothing listens here: connection attempts fail and requests fail fast.
        config.xiva.base_url = "ws://127.0.0.1:1/v2".into();
        let (client, _events) = Client::start(&session, config).unwrap();
        tokio::task::yield_now().await;
        assert!(client.chat_list().await.is_err());
        assert_eq!(client.history_limit, 50);
        assert_eq!(client.guid, "g");
        assert!(client.whoami().await.is_err());
        assert!(client.whoami_raw("other").await.is_err());
        assert!(client.reactors("0/0/c", 1, None, 30).await.is_err());
    }

    async fn client_with_registry(base: &str) -> Client {
        let session = Session {
            cookies: vec![],
            identity: Identity {
                uid: None,
                guid: "g".into(),
                display_name: None,
            },
        };
        let mut config = ClientConfig::production();
        config.xiva.base_url = "ws://127.0.0.1:1/v2".into();
        config.registry.api_url = format!("{base}/api/");
        config.registry.csrf_url = format!("{base}/csrf/");
        Client::start(&session, config).unwrap().0
    }

    #[tokio::test]
    async fn users_raw_returns_the_data_object_unparsed_for_the_asked_guids() {
        use crate::registry::stub::{json_response, serve};
        let reply =
            r#"{"status":"ok","data":{"users":[{"guid":"g-a","contacts":[{"type":"email"}]}]}}"#;
        let (base, seen) = serve(vec![json_response("200 OK", reply)]);
        let client = client_with_registry(&base).await;

        let data = client.users_raw(&["g-a".to_owned()]).await.unwrap();
        assert_eq!(data["users"][0]["contacts"][0]["type"], "email");
        let request = seen.lock().unwrap()[0].clone();
        assert!(request.contains("get_users_data") && request.contains(r#""guids":["g-a"]"#));
        assert!(!request.to_lowercase().contains("x-csrf-token"));
    }

    /// `bt-probe buckets` reads through this: one cookie-only `get_buckets`, the `data` object
    /// returned as received, and nothing else asked of the server (no `set_bucket`).
    #[tokio::test]
    async fn buckets_raw_sends_one_get_buckets_read_and_returns_the_data_object_unparsed() {
        use crate::registry::stub::{json_response, serve};
        let reply = r#"{"status":"ok","data":{"buckets":[{"bucket_name":"b","version":3}]}}"#;
        let (base, seen) = serve(vec![json_response("200 OK", reply)]);
        let client = client_with_registry(&base).await;

        let data = client.buckets_raw(0).await.unwrap();
        assert_eq!(data["buckets"][0]["version"], 3);
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 1, "one request in all");
        let request = &seen[0];
        assert!(request.contains("get_buckets"), "{request}");
        assert!(
            request.contains(r#""version":0"#) && request.contains(r#""versions":{}"#),
            "{request}"
        );
        assert!(!request.contains("set_bucket") && !request.contains("bucket_value"));
        assert!(!request.to_lowercase().contains("x-csrf-token"));
    }

    #[tokio::test]
    async fn buckets_raw_errors_name_the_method_and_the_servers_code() {
        use crate::registry::stub::{json_response, serve};
        let (base, _) = serve(vec![
            json_response(
                "200 OK",
                r#"{"status":"error","data":{"code":"bad_request"}}"#,
            ),
            json_response("200 OK", r#"{"status":"ok"}"#),
            json_response("401 Unauthorized", "{}"),
        ]);
        let client = client_with_registry(&base).await;
        let refused = client.buckets_raw(0).await.unwrap_err();
        assert!(
            matches!(&refused, ProtoError::Protocol(text) if text == "get_buckets failed: bad_request"),
            "{refused:?}"
        );
        let empty = client.buckets_raw(0).await.unwrap_err();
        assert!(
            matches!(&empty, ProtoError::Protocol(text) if text == "get_buckets reply has no data"),
            "{empty:?}"
        );
        assert!(matches!(
            client.buckets_raw(0).await.unwrap_err(),
            ProtoError::SessionExpired
        ));
    }

    /// One cookie-only `search` for one chat; a hit of another chat in the reply is dropped.
    #[tokio::test]
    async fn search_in_chat_sends_one_cookie_only_search_for_the_chat_and_keeps_its_hits() {
        use crate::registry::stub::{json_response, serve};
        let item = |chat: &str, ts: i64| {
            json!({ "data": {
                "ClientMessage": { "Plain": { "ChatId": chat, "Text": { "MessageText": "t" } } },
                "ServerMessageInfo": { "Timestamp": ts },
            }})
        };
        let reply = json!({ "status": "ok", "data": { "messages": {
            "items": [item("0/0/c", 5), item("0/0/other", 4)],
            "total": 2, "limit": 100, "page": 1, "pages": 1,
        }}})
        .to_string();
        let (base, seen) = serve(vec![json_response("200 OK", &reply)]);
        let client = client_with_registry(&base).await;

        let found = client.search_in_chat("0/0/c", "", 100, true).await.unwrap();
        assert_eq!(found.hits.len(), 1);
        assert_eq!(
            (found.hits[0].chat.as_str(), found.hits[0].timestamp),
            ("0/0/c", 5)
        );
        assert_eq!(found.foreign, 1);
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 1, "one request in all");
        let request = &seen[0];
        assert!(request.contains(r#""method":"search""#), "{request}");
        assert!(request.contains(r#""chat_id":"0/0/c""#), "{request}");
        assert!(request.contains(r#""entities":["messages"]"#), "{request}");
        assert!(
            request.contains(r#""messages_filter":{"is_important":true}"#),
            "{request}"
        );
        assert!(!request.to_lowercase().contains("x-csrf-token"));
    }

    #[test]
    fn the_first_media_page_pivots_one_microsecond_before_now_and_a_later_one_at_its_cursor() {
        assert_eq!(
            media_pivot(None, 1_784_117_592_261_030),
            1_784_117_592_261_029
        );
        assert_eq!(
            media_pivot(Some(1_700_000_000_000_000), 1_784_117_592_261_030),
            1_700_000_000_000_000
        );
        // The clock is read in microseconds, not milliseconds or seconds.
        let now = now_micros();
        assert!(
            (1_700_000_000_000_000..10_000_000_000_000_000).contains(&now),
            "{now}"
        );
    }

    /// One cookie-only `get_media_messages` for one chat and kind; a row of another chat is
    /// dropped, and the first page carries a pivot although the caller gave none.
    #[tokio::test]
    async fn media_messages_sends_one_cookie_only_read_for_the_chat_and_drops_foreign_rows() {
        use crate::registry::stub::{json_response, serve};
        let row = |chat: &str, ts: i64, id: &str| {
            json!({ "ServerMessage": {
                "ClientMessage": { "Plain": { "ChatId": chat, "MiscFile": { "FileInfo": { "Id2": id, "Name": "n", "Size": 1 } } } },
                "ServerMessageInfo": { "Timestamp": ts },
            }})
        };
        let reply = json!({ "status": "ok", "data": {
            "info": { "has_prev": true, "has_next": false },
            "messages": [row("0/0/other", 4, "b/x"), row("0/0/c", 5, "b/y")],
            "metadata": [{}, {}],
        }})
        .to_string();
        let (base, seen) = serve(vec![
            json_response("200 OK", &reply),
            json_response("200 OK", &reply),
        ]);
        let client = client_with_registry(&base).await;

        let asked_at = now_micros();
        let page = client
            .media_messages("0/0/c", MediaKind::File, None, 40)
            .await
            .unwrap();
        let answered_at = now_micros();
        assert_eq!(page.items.len(), 1);
        assert_eq!(
            (page.foreign, page.has_prev, page.next_pivot()),
            (1, Some(true), Some(3))
        );
        let again = client
            .media_messages("0/0/c", MediaKind::File, Some(3), 40)
            .await
            .unwrap();
        assert_eq!(again.items.len(), 1);
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 2);
        for request in seen.iter() {
            assert!(
                request.contains(r#""method":"get_media_messages""#),
                "{request}"
            );
            assert!(request.contains(r#""chat_id":"0/0/c""#), "{request}");
            assert!(request.contains(r#""types":["file"]"#), "{request}");
            assert!(
                request.contains(r#""prev":40"#) && request.contains(r#""next":0"#),
                "{request}"
            );
            assert!(!request.to_lowercase().contains("x-csrf-token"));
        }
        let pivot = |request: &str| -> i64 {
            let rest = request.split(r#""pivot_id":"#).nth(1).expect("a pivot");
            let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
            digits.parse().expect("a number")
        };
        let (first, second) = (pivot(&seen[0]), pivot(&seen[1]));
        assert!(
            (asked_at - 1..=answered_at - 1).contains(&first),
            "the first page's pivot is the clock minus one: {first} not in {asked_at}..{answered_at}"
        );
        assert_eq!(second, 3, "{}", seen[1]);
    }

    fn mutings_reply(version: u64, entries: &str) -> String {
        format!(
            r#"{{"status":"ok","data":{{"buckets":[{{"bucket_name":"folders","version":2,"bucket_value":{{"SENTINEL-FOLDER":[]}}}},{{"bucket_name":"chat_mutings","version":{version},"bucket_value":{entries}}}]}}}}"#
        )
    }

    fn csrf_ok() -> Option<String> {
        crate::registry::stub::json_response("200 OK", r#"{"token":"t0k"}"#)
    }

    /// The mute is one read and then one write, in that order: the version and the chat's own
    /// `mute_mentions` come from the read, and only that chat's key goes out.
    #[tokio::test]
    async fn set_chat_muted_reads_the_bucket_and_then_writes_it_once() {
        use crate::registry::stub::{json_response, serve};
        let entries = r#"{"0/0/c":{"mute":false,"mute_mentions":true},"0/0/other":{"mute":true,"mute_mentions":false}}"#;
        let write_reply = mutings_reply(
            8,
            r#"{"0/0/c":{"mute":true,"mute_mentions":true},"0/0/other":{"mute":true,"mute_mentions":false}}"#,
        );
        let (base, seen) = serve(vec![
            json_response("200 OK", &mutings_reply(7, entries)),
            csrf_ok(),
            json_response("200 OK", &write_reply),
        ]);
        let client = client_with_registry(&base).await;

        let written = client.set_chat_muted("0/0/c", true).await.unwrap();
        assert_eq!(
            crate::bucket::parse_chat_mutings(&written.reply)
                .unwrap()
                .version(),
            8
        );
        // The snapshot is the one read the write was built from.
        assert_eq!(
            (written.before.version(), written.before.entry_count()),
            (7, 2)
        );
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 3, "a read, a token, a write: nothing else");
        assert!(seen[0].contains("get_buckets") && !seen[0].contains("set_bucket"));
        assert!(!seen[0].to_lowercase().contains("x-csrf-token"));
        assert!(seen[1].starts_with("POST /csrf/"));
        let write = seen[2].to_lowercase();
        assert!(write.contains("x-csrf-token: t0k"), "{write}");
        for part in [
            r#""method":"set_bucket""#,
            r#""bucket_name":"chat_mutings""#,
            r#""version":7"#,
            r#""bucket_value":{"0/0/c":{"mute":true,"mute_mentions":true}}"#,
        ] {
            assert!(write.contains(part), "{part}: {write}");
        }
        assert!(!write.contains("0/0/other") && !write.contains("sentinel"));
    }

    #[tokio::test]
    async fn a_saved_status_conflict_never_resends_or_merges_the_edit() {
        use crate::registry::stub::{json_response, serve};
        let (base, seen) = serve(vec![
            csrf_ok(),
            json_response(
                "200 OK",
                r#"{"status":"error","data":{"code":"object_version_is_mismatch"}}"#,
            ),
        ]);
        let client = client_with_registry(&base).await;
        let statuses = CustomStatuses::try_from(vec![]).unwrap();
        assert!(matches!(
            client.set_saved_statuses(statuses, 17).await,
            Err(SavedStatusError::ListChanged)
        ));
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 2);
        assert!(seen[1].contains("custom_user_statuses"));
        assert!(seen[1].contains(r#""version":17"#));
    }

    /// A refusal (a scripted version mismatch) is returned as it is: no second write and no
    /// second read.
    #[tokio::test]
    async fn set_chat_muted_never_repeats_a_rejected_write() {
        use crate::registry::stub::{json_response, serve};
        let (base, seen) = serve(vec![
            json_response("200 OK", &mutings_reply(7, "{}")),
            csrf_ok(),
            json_response(
                "200 OK",
                r#"{"status":"error","data":{"code":"object_version_is_mismatch"}}"#,
            ),
        ]);
        let client = client_with_registry(&base).await;

        let error = client.set_chat_muted("0/0/c", false).await.unwrap_err();
        assert!(
            matches!(&error, ManageError::Rejected(ProtoError::Protocol(text)) if text == "set_bucket failed: object_version_is_mismatch"),
            "{error:?}"
        );
        assert_eq!(
            seen.lock().unwrap().len(),
            3,
            "no second write, no second read"
        );
    }

    /// The probe's whole sequence, one read, one write and one read, is four requests (the
    /// write's CSRF token included), and the report's baseline is the read the write was built
    /// from, not a second one: a bucket that changed between two reads cannot split them.
    #[tokio::test]
    async fn the_mute_sequence_is_one_read_one_write_one_read_on_one_snapshot() {
        use crate::registry::stub::{json_response, serve};
        let (base, seen) = serve(vec![
            json_response(
                "200 OK",
                &mutings_reply(7, r#"{"0/0/c":{"mute":false,"mute_mentions":true}}"#),
            ),
            csrf_ok(),
            json_response(
                "200 OK",
                &mutings_reply(8, r#"{"0/0/c":{"mute":true,"mute_mentions":true}}"#),
            ),
            json_response(
                "200 OK",
                &mutings_reply(8, r#"{"0/0/c":{"mute":true,"mute_mentions":true}}"#),
            ),
        ]);
        let client = client_with_registry(&base).await;

        let written = client.set_chat_muted("0/0/c", true).await.unwrap();
        let after = client.chat_mutings().await.unwrap();
        assert_eq!(written.before.version(), 7);
        assert_eq!(after.version(), 8);
        let seen = seen.lock().unwrap();
        let kinds: Vec<&str> = seen
            .iter()
            .map(|request| {
                if request.starts_with("POST /csrf/") {
                    "csrf"
                } else if request.contains("set_bucket") {
                    "set_bucket"
                } else {
                    assert!(request.contains("get_buckets"), "{request}");
                    "get_buckets"
                }
            })
            .collect();
        assert_eq!(kinds, ["get_buckets", "csrf", "set_bucket", "get_buckets"]);
    }

    /// A bucket reply without the record is an error before anything is written, and a failed
    /// read is `NotSent`: nothing was changed.
    #[tokio::test]
    async fn set_chat_muted_writes_nothing_when_the_read_fails_or_lacks_the_record() {
        use crate::registry::stub::{json_response, serve};
        let (base, seen) = serve(vec![
            json_response(
                "200 OK",
                r#"{"status":"ok","data":{"buckets":[{"bucket_name":"folders","version":1,"bucket_value":{}}]}}"#,
            ),
            json_response(
                "200 OK",
                r#"{"status":"error","data":{"code":"bad_request"}}"#,
            ),
        ]);
        let client = client_with_registry(&base).await;

        for _ in 0..2 {
            let error = client.set_chat_muted("0/0/c", true).await.unwrap_err();
            assert!(
                matches!(error, ManageError::NotSent(ProtoError::Protocol(_))),
                "{error:?}"
            );
        }
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 2, "two reads and no token, no write");
        assert!(seen.iter().all(|request| !request.contains("set_bucket")));
    }

    /// The reader reads and sends no write; its value shows the version and a count only.
    #[tokio::test]
    async fn chat_mutings_is_one_read_and_shows_no_other_bucket() {
        use crate::registry::stub::{json_response, serve};
        let (base, seen) = serve(vec![json_response(
            "200 OK",
            &mutings_reply(9, r#"{"0/0/c":{"mute":true,"mute_mentions":false}}"#),
        )]);
        let client = client_with_registry(&base).await;

        let mutings = client.chat_mutings().await.unwrap();
        assert_eq!((mutings.version(), mutings.entry_count()), (9, 1));
        assert!(mutings.get("0/0/c").is_some_and(|entry| entry.mute));
        assert!(!format!("{mutings:?}").contains("SENTINEL"));
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 1);
        assert!(seen[0].contains("get_buckets") && !seen[0].contains("set_bucket"));
    }

    /// `bt-probe user-keys` tells a server refusal from a broken reply by these texts
    /// (`is_server_refusal`): a failed reply names its code, one without a code reads `unknown`.
    #[tokio::test]
    async fn users_raw_errors_name_the_code_and_a_codeless_failure_reads_unknown() {
        use crate::registry::stub::{json_response, serve};
        let (base, _) = serve(vec![
            json_response(
                "200 OK",
                r#"{"status":"error","data":{"code":"user_not_found"}}"#,
            ),
            json_response("200 OK", "{}"),
            json_response("200 OK", "null"),
            json_response("200 OK", r#"{"status":"ok"}"#),
        ]);
        let client = client_with_registry(&base).await;
        let mut errors = Vec::new();
        for _ in 0..4 {
            errors.push(client.users_raw(&["g".to_owned()]).await.unwrap_err());
        }
        let texts: Vec<String> = errors
            .into_iter()
            .map(|e| match e {
                ProtoError::Protocol(text) => text,
                other => panic!("not a protocol error: {other:?}"),
            })
            .collect();
        assert_eq!(
            texts,
            [
                "get_users_data failed: user_not_found",
                "get_users_data failed: unknown",
                "get_users_data failed: unknown",
                "get_users_data reply has no data",
            ]
        );
    }

    #[tokio::test]
    async fn user_card_sends_one_get_users_data_for_the_guid_and_nothing_else() {
        use crate::registry::stub::{json_response, serve};
        let reply = r#"{"status":"ok","data":{"users":[{"guid":"g-a","display_name":"<name>","contacts":[{"type":"email","value":"<email>","default":true}]}]}}"#;
        let (base, seen) = serve(vec![json_response("200 OK", reply)]);
        let client = client_with_registry(&base).await;

        let card = client.user_card("g-a").await.unwrap().unwrap();
        assert_eq!(card.guid, "g-a");
        assert_eq!(card.display_name.as_deref(), Some("<name>"));
        assert_eq!(card.email.as_deref(), Some("<email>"));
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 1, "one request in all");
        let request = &seen[0];
        assert!(request.contains("get_users_data") && request.contains(r#""guids":["g-a"]"#));
        assert!(!request.to_lowercase().contains("x-csrf-token"));
        assert!(!request.to_lowercase().contains("whoami"));
    }

    #[tokio::test]
    async fn user_card_reads_an_empty_404_and_an_empty_users_array_as_no_record() {
        use crate::registry::stub::{json_response, serve};
        let (base, _) = serve(vec![
            json_response("404 Not Found", ""),
            json_response("200 OK", r#"{"status":"ok","data":{"users":[]}}"#),
            json_response("404 Not Found", r#"{"detail":"moved"}"#),
            json_response("200 OK", r#"{"status":"ok","data":{}}"#),
            json_response("401 Unauthorized", "{}"),
        ]);
        let client = client_with_registry(&base).await;
        assert_eq!(client.user_card("g").await, Ok(None));
        assert_eq!(client.user_card("g").await, Ok(None));
        assert!(matches!(
            client.user_card("g").await,
            Err(ProtoError::Protocol(_))
        ));
        assert!(matches!(
            client.user_card("g").await,
            Err(ProtoError::Protocol(m)) if m.contains("no users")
        ));
        assert_eq!(client.user_card("g").await, Err(ProtoError::SessionExpired));
    }

    #[tokio::test]
    async fn common_chats_reads_registry_data_without_csrf() {
        use crate::registry::stub::{json_response, serve};
        let (base, seen) = serve(vec![json_response(
            "200 OK",
            r#"{"status":"ok","data":{"chats":[{"chat_id":"0/0/c","name":"Team"}]}}"#,
        )]);
        let rows = client_with_registry(&base)
            .await
            .common_chats("g1")
            .await
            .unwrap();
        assert_eq!(rows[0].chat, "0/0/c");
        let requests = seen.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert!(requests[0].contains(r#""common_with":"g1""#));
        assert!(!requests[0].to_lowercase().contains("x-csrf-token"));
    }

    #[tokio::test]
    async fn one_chats_info_is_read_without_csrf() {
        use crate::registry::stub::{json_response, serve};
        let (base, seen) = serve(vec![json_response(
            "200 OK",
            r#"{"status":"ok","data":{"chats":[{"chat_id":"t","relations":{"rights":["join"]}}]}}"#,
        )]);
        let data = client_with_registry(&base)
            .await
            .chat_info_raw("t")
            .await
            .unwrap();
        assert!(crate::rights::parse_chat_rights(&data, "t").unwrap().join);
        let requests = seen.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert!(requests[0].contains(r#""method":"get_chats_info""#));
        assert!(!requests[0].to_lowercase().contains("x-csrf-token"));
    }

    #[tokio::test]
    async fn members_sends_the_paged_body_and_parses_the_live_group_page() {
        use crate::registry::stub::{json_response, serve};
        use crate::wire::WireMemberRole;
        let page = include_str!("../tests/fixtures/live-members-group.json");
        let reply = format!(r#"{{"status":"ok","data":{page}}}"#);
        let (base, seen) = serve(vec![
            json_response("200 OK", &reply),
            json_response("200 OK", &reply),
        ]);
        let client = client_with_registry(&base).await;

        let members = client.members("0/0/c", 50, Some("g-last")).await.unwrap();
        assert_eq!(members.users.len(), 4);
        assert_eq!(members.users[0].role, WireMemberRole::Admin);
        let request = seen.lock().unwrap()[0].clone();
        assert!(
            request.contains("get_chat_members")
                && !request.to_lowercase().contains("x-csrf-token")
        );
        assert!(request.contains(r#""chat_id":"0/0/c""#) && request.contains(r#""limit":50"#));
        assert!(request.contains(r#""guid_offset":"g-last""#) && !request.contains("roles"));

        client.members("0/0/c", 50, None).await.unwrap();
        assert!(!seen.lock().unwrap()[1].contains("guid_offset"));
    }

    #[tokio::test]
    async fn a_refused_member_read_surfaces_the_server_code() {
        use crate::registry::stub::{json_response, serve};
        let refusal = include_str!("../tests/fixtures/live-members-private.json");
        let (base, _) = serve(vec![json_response("403 Forbidden", refusal)]);
        let err = client_with_registry(&base)
            .await
            .members("a_b", 50, None)
            .await
            .unwrap_err();
        assert!(
            matches!(&err, ProtoError::Protocol(m) if m.contains("no_permissions_for_this_chat_operation")),
            "{err:?}"
        );
    }

    #[tokio::test]
    async fn create_private_chat_sends_one_guarded_request_and_returns_the_chat_id() {
        use crate::registry::stub::{json_response, serve};
        let (base, seen) = serve(vec![
            json_response("200 OK", r#"{"token":"t0k"}"#),
            json_response("200 OK", r#"{"status":"ok","data":{"chat_id":"a_b"}}"#),
        ]);
        let created = client_with_registry(&base)
            .await
            .create_private_chat("g-target")
            .await
            .unwrap();
        assert_eq!(created.as_deref(), Some("a_b"));
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 2, "one CSRF exchange and one creation");
        let request = seen[1].to_lowercase();
        assert!(request.contains("x-csrf-token: t0k"), "{request}");
        assert!(
            request.contains("create_private_chat") && request.contains("g-target"),
            "{request}"
        );
    }

    #[tokio::test]
    async fn create_private_chat_success_without_an_id_is_none_and_failures_keep_their_class() {
        use crate::registry::stub::{json_response, serve};
        let csrf = || json_response("200 OK", r#"{"token":"t0k"}"#);
        let (base, _) = serve(vec![
            csrf(),
            json_response("200 OK", r#"{"status":"ok"}"#),
            csrf(),
            json_response(
                "200 OK",
                r#"{"status":"error","data":{"code":"no_permission"}}"#,
            ),
            csrf(),
            json_response("503 Service Unavailable", "{}"),
        ]);
        let client = client_with_registry(&base).await;
        assert_eq!(client.create_private_chat("g").await, Ok(None));
        assert!(matches!(
            client.create_private_chat("g").await,
            Err(ManageError::Rejected(_))
        ));
        assert!(matches!(
            client.create_private_chat("g").await,
            Err(ManageError::Unknown(_))
        ));
    }

    #[tokio::test]
    async fn create_chat_sends_one_guarded_request_with_the_recorded_payload() {
        use crate::registry::stub::{json_response, serve};
        let (base, seen) = serve(vec![
            json_response("200 OK", r#"{"token":"t0k"}"#),
            json_response(
                "200 OK",
                r#"{"status":"ok","data":{"chat":{"chat_id":"0/0/g"},"errors":[{"code":"join_denied"}]}}"#,
            ),
        ]);
        let users = ["g-1".to_owned(), "g-2".to_owned()];
        let created = client_with_registry(&base)
            .await
            .create_chat("Test group", &users)
            .await
            .unwrap();
        assert_eq!(created.chat.as_deref(), Some("0/0/g"));
        assert_eq!(created.refused, ["join_denied"]);
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 2, "one CSRF exchange and one creation");
        let request = seen[1].to_lowercase();
        assert!(request.contains("x-csrf-token: t0k"), "{request}");
        assert!(
            request.contains("create_chat") && request.contains("test group"),
            "{request}"
        );
        assert!(
            request.contains(r#""users":["g-1","g-2"]"#) && request.contains(r#""is_public":true"#),
            "{request}"
        );
    }

    #[tokio::test]
    async fn create_chat_success_without_an_id_and_failures_keep_their_class() {
        use crate::registry::stub::{json_response, serve};
        let csrf = || json_response("200 OK", r#"{"token":"t0k"}"#);
        let (base, _) = serve(vec![
            csrf(),
            json_response("200 OK", r#"{"status":"ok"}"#),
            csrf(),
            json_response(
                "200 OK",
                r#"{"status":"error","data":{"code":"validation_error"}}"#,
            ),
            csrf(),
            json_response("503 Service Unavailable", "{}"),
        ]);
        let client = client_with_registry(&base).await;
        let users = ["g".to_owned()];
        assert_eq!(
            client.create_chat("T", &users).await,
            Ok(CreatedChat::default())
        );
        assert!(matches!(
            client.create_chat("T", &users).await,
            Err(ManageError::Rejected(_))
        ));
        assert!(matches!(
            client.create_chat("T", &users).await,
            Err(ManageError::Unknown(_))
        ));
    }

    #[tokio::test]
    async fn create_channel_sends_one_guarded_request_with_the_channel_payload() {
        use crate::registry::stub::{json_response, serve};
        let (base, seen) = serve(vec![
            json_response("200 OK", r#"{"token":"t0k"}"#),
            json_response("200 OK", r#"{"status":"ok","data":{"chat_id":"1/0/c"}}"#),
        ]);
        let created = client_with_registry(&base)
            .await
            .create_channel("Test channel")
            .await
            .unwrap();
        assert_eq!(created.chat.as_deref(), Some("1/0/c"));
        assert!(created.refused.is_empty());
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 2, "one CSRF exchange and one creation");
        let request = seen[1].to_lowercase();
        assert!(request.contains("x-csrf-token: t0k"), "{request}");
        assert!(
            request.contains("create_chat") && request.contains("test channel"),
            "{request}"
        );
        assert!(
            request.contains(r#""users":[]"#)
                && request.contains(r#""channel":true"#)
                && request.contains(r#""is_public":true"#),
            "{request}"
        );
    }

    #[tokio::test]
    async fn create_channel_success_without_an_id_and_failures_keep_their_class() {
        use crate::registry::stub::{json_response, serve};
        let csrf = || json_response("200 OK", r#"{"token":"t0k"}"#);
        let (base, _) = serve(vec![
            csrf(),
            json_response("200 OK", r#"{"status":"ok"}"#),
            csrf(),
            json_response(
                "200 OK",
                r#"{"status":"error","data":{"code":"validation_error"}}"#,
            ),
            csrf(),
            json_response("503 Service Unavailable", "{}"),
        ]);
        let client = client_with_registry(&base).await;
        assert_eq!(client.create_channel("T").await, Ok(CreatedChat::default()));
        assert!(matches!(
            client.create_channel("T").await,
            Err(ManageError::Rejected(_))
        ));
        assert!(matches!(
            client.create_channel("T").await,
            Err(ManageError::Unknown(_))
        ));
    }

    #[tokio::test]
    async fn a_thread_is_joined_and_left_with_one_guarded_request_each() {
        use crate::registry::stub::{json_response, serve};
        let (base, seen) = serve(vec![
            csrf_ok(),
            json_response(
                "200 OK",
                r#"{"status":"ok","data":{"chat_member":{"rights":["leave","read","write"],"role":"member","version":2}}}"#,
            ),
            csrf_ok(),
            json_response(
                "200 OK",
                r#"{"status":"ok","data":{"chat_member":{"rights":["join","read"],"role":"none","version":3}}}"#,
            ),
        ]);
        let client = client_with_registry(&base).await;
        let thread = "100/0/c_1784000000001001";
        assert_eq!(
            client.join_thread(thread).await,
            Ok(Some(Rights {
                leave: true,
                write: true,
                ..Rights::default()
            }))
        );
        assert_eq!(
            client.leave_thread(thread).await,
            Ok(Some(Rights {
                join: true,
                ..Rights::default()
            }))
        );
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 4, "a token and one request each");
        for (request, method) in [(&seen[1], "join_to_thread"), (&seen[3], "leave_thread")] {
            assert!(request.to_lowercase().contains("x-csrf-token: t0k"));
            let body = format!(r#"{{"method":"{method}","params":{{"thread_id":"{thread}"}}}}"#);
            assert!(request.contains(&body), "{request}");
        }
    }

    #[tokio::test]
    async fn an_unreadable_answer_to_a_join_is_a_success_and_a_failure_is_not_repeated() {
        use crate::registry::stub::{json_response, serve};
        let (base, seen) = serve(vec![
            csrf_ok(),
            json_response("200 OK", r#"{"status":"ok"}"#),
            csrf_ok(),
            json_response(
                "200 OK",
                r#"{"status":"ok","data":{"chat_member":{"rights":7}}}"#,
            ),
            csrf_ok(),
            json_response(
                "200 OK",
                r#"{"status":"error","data":{"code":"no_permission"}}"#,
            ),
            csrf_ok(),
            json_response("503 Service Unavailable", "{}"),
            json_response("503 Service Unavailable", "{}"),
        ]);
        let client = client_with_registry(&base).await;
        assert_eq!(client.join_thread("t").await, Ok(None));
        assert_eq!(client.leave_thread("t").await, Ok(None));
        assert!(matches!(
            client.join_thread("t").await,
            Err(ManageError::Rejected(_))
        ));
        assert!(matches!(
            client.leave_thread("t").await,
            Err(ManageError::Unknown(_))
        ));
        // No token, so nothing was sent.
        assert!(matches!(
            client.join_thread("t").await,
            Err(ManageError::NotSent(_))
        ));
        assert_eq!(seen.lock().unwrap().len(), 9);
    }

    /// A socket that answers each request with the next scripted body (echoing its `RequestId`)
    /// and records the method and body it was asked for.
    struct ScriptedSocket {
        incoming: mpsc::UnboundedReceiver<SocketEvent>,
        echo: mpsc::UnboundedSender<SocketEvent>,
        sent: Arc<Mutex<Vec<(String, Json)>>>,
        replies: VecDeque<Json>,
    }

    impl Socket for ScriptedSocket {
        async fn send(&mut self, frame: Vec<u8>) -> Result<(), String> {
            let IncomingFrame::Reply {
                req_id,
                method,
                body,
                ..
            } = IncomingFrame::decode(&frame).map_err(|e| e.to_string())?
            else {
                return Err("not a request frame".into());
            };
            let mut reply = self.replies.pop_front().ok_or("no reply scripted")?;
            reply["RequestId"] = body["RequestId"].clone();
            self.sent.lock().unwrap().push((method.clone(), body));
            let bytes = RequestFrame {
                service_index: 0,
                req_id,
                method,
                body: reply,
            }
            .encode();
            self.echo
                .send(SocketEvent::Binary(bytes))
                .map_err(|e| e.to_string())
        }
        async fn recv(&mut self) -> SocketEvent {
            self.incoming.recv().await.unwrap_or(SocketEvent::Closed {
                code: None,
                reason: "eof".into(),
            })
        }
        async fn close(&mut self) {}
    }

    struct ScriptedConnector(Mutex<Option<ScriptedSocket>>);

    impl Connector for ScriptedConnector {
        type Socket = ScriptedSocket;
        async fn connect(&self, _: &Target) -> Result<ScriptedSocket, ConnectError> {
            self.0
                .lock()
                .unwrap()
                .take()
                .ok_or_else(|| ConnectError::Failed("one connection only".into()))
        }
    }

    /// The frames a scripted socket was sent: method and body.
    type SentFrames = Arc<Mutex<Vec<(String, Json)>>>;

    /// A connected client whose socket answers with `replies` in order.
    async fn client_with_replies(replies: Vec<Json>) -> (Client, SentFrames) {
        client_with(replies, ClientConfig::production()).await
    }

    /// [`client_with_replies`] whose registry is the stub at `base`.
    async fn client_with_replies_and_registry(
        replies: Vec<Json>,
        base: &str,
    ) -> (Client, SentFrames) {
        let mut config = ClientConfig::production();
        config.registry.api_url = format!("{base}/api/");
        config.registry.csrf_url = format!("{base}/csrf/");
        client_with(replies, config).await
    }

    async fn client_with(replies: Vec<Json>, config: ClientConfig) -> (Client, SentFrames) {
        let (echo, incoming) = mpsc::unbounded_channel();
        echo.send(SocketEvent::Text(
            json!({ "operation": "subscribed", "subscription-id": "s1" }).to_string(),
        ))
        .unwrap();
        let sent = Arc::new(Mutex::new(Vec::new()));
        let socket = ScriptedSocket {
            incoming,
            echo,
            sent: sent.clone(),
            replies: replies.into(),
        };
        let session = Session {
            cookies: vec![],
            identity: Identity {
                uid: None,
                guid: "g".into(),
                display_name: None,
            },
        };
        let (client, mut events) = Client::start_with(
            ScriptedConnector(Mutex::new(Some(socket))),
            &session,
            config,
        )
        .unwrap();
        while !matches!(events.recv().await, Some(XivaEvent::Connected { .. })) {}
        (client, sent)
    }

    /// Entries of the synthetic list: a group the account may change and leave, one it may only
    /// leave, one without `MyRole`, a channel it may change and leave, a private chat.
    const GROUP: &str = "0/0/aaaaaaaa-0000-4000-8000-000000000001";
    const MEMBER_GROUP: &str = "0/0/aaaaaaaa-0000-4000-8000-000000000002";
    const NO_ROLE_GROUP: &str = "0/0/aaaaaaaa-0000-4000-8000-000000000003";
    const CHANNEL: &str = "1/0/aaaaaaaa-0000-4000-8000-000000000004";
    const NO_LEAVE_GROUP: &str = "0/0/aaaaaaaa-0000-4000-8000-000000000005";
    const PRIVATE: &str =
        "00000000-0000-4000-8000-000000000002_00000000-0000-4000-8000-000000000001";

    fn rights_list() -> Json {
        serde_json::from_str(include_str!("../tests/fixtures/synthetic-chat-rights.json")).unwrap()
    }

    fn set_chat_info_body(version: i64, name: &str, description: &str) -> String {
        ManageRequest::SetChatInfo {
            chat: GROUP.into(),
            version,
            name: name.into(),
            description: description.into(),
        }
        .registry_body()
    }

    /// One list read and one write per edit: the field the caller did not change is repeated from
    /// the entry just read, an absent description as an empty one.
    #[tokio::test]
    async fn an_edit_repeats_the_unchanged_field_of_the_fresh_entry() {
        use crate::registry::stub::{json_response, serve};
        let mut bare = rights_list();
        bare["Chats"][0]["ChatInfo"]
            .as_object_mut()
            .unwrap()
            .remove("Description");
        let cases = [
            (
                rights_list(),
                Some("New"),
                None,
                ("New", "Synthetic description"),
            ),
            (bare, Some("New"), None, ("New", "")),
            (
                rights_list(),
                None,
                Some("Other"),
                ("Synthetic group", "Other"),
            ),
            (rights_list(), None, Some(""), ("Synthetic group", "")),
            (rights_list(), Some("New"), Some("Other"), ("New", "Other")),
        ];
        for (list, title, description, (name, text)) in cases {
            let (base, seen) = serve(vec![
                csrf_ok(),
                json_response(
                    "200 OK",
                    r#"{"status":"ok","data":{"chat_id":"x","version":8}}"#,
                ),
            ]);
            let (client, sent) = client_with_replies_and_registry(vec![list], &base).await;
            let written = client
                .edit_chat_info(GROUP, title, description)
                .await
                .unwrap()
                .expect("a changed field is sent");
            assert_eq!(written.before.version, Some(7));
            assert_eq!(written.reply["version"], 8);
            assert_eq!(sent.lock().unwrap().len(), 1, "one read");
            let seen = seen.lock().unwrap();
            assert_eq!(seen.len(), 2, "a token and one write");
            assert!(seen[1].to_lowercase().contains("x-csrf-token: t0k"));
            let body = set_chat_info_body(7, name, text);
            assert!(seen[1].contains(&body), "{body}: {}", seen[1]);
        }
    }

    /// The dialog was opened on an older entry: the write carries the user's title and the
    /// description and version of the entry read at send time. A refusal is returned as it is,
    /// with no second read and no second write.
    #[tokio::test]
    async fn an_edit_takes_the_other_field_and_the_version_at_send_time_and_is_never_repeated() {
        use crate::registry::stub::{json_response, serve};
        let mut fresh = rights_list();
        fresh["Chats"][0]["ChatInfo"]["Description"] = json!("Changed by another person");
        fresh["Chats"][0]["ChatInfo"]["Version"] = json!(9);
        let (base, seen) = serve(vec![
            csrf_ok(),
            json_response(
                "200 OK",
                r#"{"status":"error","data":{"code":"object_version_is_mismatch"}}"#,
            ),
        ]);
        let (client, sent) =
            client_with_replies_and_registry(vec![rights_list(), fresh], &base).await;
        let shown = client.chat_list().await.unwrap();
        assert_eq!(
            (shown[0].version, shown[0].description.as_deref()),
            (Some(7), Some("Synthetic description"))
        );

        let error = client
            .edit_chat_info(GROUP, Some("New"), None)
            .await
            .unwrap_err();
        assert!(
            matches!(&error, ManageError::Rejected(ProtoError::Protocol(text)) if text == "set_chat_info failed: object_version_is_mismatch"),
            "{error:?}"
        );
        assert_eq!(sent.lock().unwrap().len(), 2, "no read after the refusal");
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 2, "no second write");
        let body = set_chat_info_body(9, "New", "Changed by another person");
        assert!(seen[1].contains(&body), "{}", seen[1]);
    }

    /// The limits count characters, not bytes, and are checked before the list is read.
    #[tokio::test]
    async fn an_edit_with_a_blank_or_overlong_text_is_refused_before_any_request() {
        use crate::manage::{MAX_CHAT_DESCRIPTION, MAX_CHAT_TITLE};
        use crate::registry::stub::{json_response, serve};
        let (base, seen) = serve(vec![
            csrf_ok(),
            json_response("200 OK", r#"{"status":"ok"}"#),
        ]);
        let (client, sent) = client_with_replies_and_registry(vec![rights_list()], &base).await;
        let title = "\u{44f}".repeat(MAX_CHAT_TITLE);
        let description = "\u{44f}".repeat(MAX_CHAT_DESCRIPTION);
        let long_title = format!("{title}x");
        let long_description = format!("{description}x");
        for (title, description) in [
            (Some(""), None),
            (Some(" \t"), Some("D")),
            (Some(long_title.as_str()), None),
            (None, Some(long_description.as_str())),
        ] {
            assert!(matches!(
                client.edit_chat_info(GROUP, title, description).await,
                Err(ManageError::NotSent(ProtoError::Protocol(_)))
            ));
        }
        assert!(sent.lock().unwrap().is_empty() && seen.lock().unwrap().is_empty());
        assert!(matches!(
            client
                .edit_chat_info(GROUP, Some(&title), Some(&description))
                .await,
            Ok(Some(_))
        ));
    }

    #[tokio::test]
    async fn an_edit_that_changes_nothing_sends_nothing() {
        use crate::registry::stub::serve;
        let edits = [
            (Some("Synthetic group"), None),
            (None, Some("Synthetic description")),
            (Some("Synthetic group"), Some("Synthetic description")),
            (None, None),
        ];
        let (base, seen) = serve(vec![]);
        let (client, sent) =
            client_with_replies_and_registry(vec![rights_list(); edits.len()], &base).await;
        for (title, description) in edits {
            assert!(matches!(
                client.edit_chat_info(GROUP, title, description).await,
                Ok(None)
            ));
        }
        assert_eq!(sent.lock().unwrap().len(), edits.len());
        assert!(seen.lock().unwrap().is_empty());
    }

    /// The text an edit repeats must be one the client could read: an absent, null or empty
    /// description is repeated as an empty one, but a value that is no string is never replaced.
    #[tokio::test]
    async fn an_edit_never_overwrites_a_text_it_could_not_read() {
        use crate::registry::stub::{json_response, serve};
        let with = |key: &str, value: Json| {
            let mut list = rights_list();
            list["Chats"][0]["ChatInfo"][key] = value;
            list
        };
        for empty in [json!(null), json!("")] {
            let (base, seen) = serve(vec![
                csrf_ok(),
                json_response("200 OK", r#"{"status":"ok"}"#),
            ]);
            let (client, _sent) =
                client_with_replies_and_registry(vec![with("Description", empty)], &base).await;
            let sent = client.edit_chat_info(GROUP, Some("New"), None).await;
            assert!(matches!(sent, Ok(Some(_))));
            let body = set_chat_info_body(7, "New", "");
            assert!(seen.lock().unwrap()[1].contains(&body), "{body}");
        }

        let mut named_by_a_partner = with("Name", json!(7));
        named_by_a_partner["Chats"][0]["PartnerInfo"] = json!({ "DisplayName": "Synthetic Anna" });
        let refused = [
            (with("Description", json!(7)), Some("New"), None),
            (with("Description", json!(["a"])), Some("New"), None),
            (with("Description", json!({ "a": 1 })), Some("New"), None),
            (with("Name", json!(7)), None, Some("New")),
            (with("Name", json!("")), None, Some("New")),
            (named_by_a_partner, None, Some("New")),
        ];
        let (base, seen) = serve(vec![]);
        for (list, title, description) in refused {
            let (client, _sent) = client_with_replies_and_registry(vec![list], &base).await;
            let result = client.edit_chat_info(GROUP, title, description).await;
            assert!(
                matches!(&result, Err(ManageError::NotSent(ProtoError::Protocol(_)))),
                "{result:?}"
            );
        }
        assert!(seen.lock().unwrap().is_empty());

        // A text the user replaces need not be readable, and clearing it is a change.
        let (base, seen) = serve(vec![
            csrf_ok(),
            json_response("200 OK", r#"{"status":"ok"}"#),
        ]);
        let list = with("Description", json!(7));
        let (client, _sent) = client_with_replies_and_registry(vec![list], &base).await;
        let sent = client.edit_chat_info(GROUP, None, Some("")).await;
        assert!(matches!(sent, Ok(Some(_))), "{sent:?}");
        let body = set_chat_info_body(7, "Synthetic group", "");
        assert!(seen.lock().unwrap()[1].contains(&body), "{body}");
    }

    /// A thread is a chat to the server and parses as a group, so a listed one with every right
    /// is refused by its id, before the list is read.
    #[tokio::test]
    async fn a_thread_is_neither_edited_nor_left() {
        use crate::registry::stub::serve;
        const THREAD: &str = "100/0/aaaaaaaa-0000-4000-8000-000000000001_1784000000001001";
        let mut list = rights_list();
        list["Chats"][0]["ChatId"] = json!(THREAD);
        let (base, seen) = serve(vec![]);
        let (client, sent) =
            client_with_replies_and_registry(vec![list.clone(), list], &base).await;
        let edited = client.edit_chat_info(THREAD, Some("New"), None).await;
        assert!(
            matches!(&edited, Err(ManageError::NotSent(ProtoError::Protocol(_)))),
            "{edited:?}"
        );
        let left = client.leave_chat(THREAD).await;
        assert!(
            matches!(&left, Err(ManageError::NotSent(ProtoError::Protocol(_)))),
            "{left:?}"
        );
        assert!(sent.lock().unwrap().is_empty(), "no read");
        assert!(seen.lock().unwrap().is_empty(), "no write");
    }

    /// Without the right, the version or the entry itself, and for a channel or a private chat,
    /// nothing is sent. A failed list read sends nothing either.
    #[tokio::test]
    async fn an_edit_the_fresh_entry_does_not_allow_sends_nothing() {
        use crate::registry::stub::serve;
        let mut no_version = rights_list();
        no_version["Chats"][0]["ChatInfo"]
            .as_object_mut()
            .unwrap()
            .remove("Version");
        let cases = [
            (rights_list(), "0/0/not-listed"),
            (no_version, GROUP),
            (rights_list(), MEMBER_GROUP),
            (rights_list(), NO_ROLE_GROUP),
            (rights_list(), CHANNEL),
            (rights_list(), PRIVATE),
            (json!({ "Status": 4 }), GROUP),
        ];
        let (base, seen) = serve(vec![]);
        for (list, chat) in cases {
            let (client, sent) = client_with_replies_and_registry(vec![list], &base).await;
            assert!(
                matches!(
                    client.edit_chat_info(chat, Some("New"), None).await,
                    Err(ManageError::NotSent(ProtoError::Protocol(_)))
                ),
                "{chat}"
            );
            assert_eq!(sent.lock().unwrap().len(), 1, "{chat}");
        }
        assert!(seen.lock().unwrap().is_empty());
    }

    /// One list read and one write with the chat's own version: the channel's relation has
    /// another one. Any `ok` answer is a success, whatever its `data` holds.
    #[tokio::test]
    async fn a_leave_names_the_chats_own_version_and_any_ok_answer_is_a_success() {
        use crate::registry::stub::{json_response, serve};
        let joinable = Some(Rights {
            join: true,
            ..Rights::default()
        });
        let cases = [
            (
                GROUP,
                7,
                r#"{"status":"ok","data":{"rights":["join","read"],"role":"none","version":8}}"#,
                joinable,
            ),
            (
                CHANNEL,
                12,
                r#"{"status":"ok","data":{"rights":[],"role":"none","version":6}}"#,
                Some(Rights::default()),
            ),
            (
                MEMBER_GROUP,
                3,
                r#"{"status":"ok","data":{"rights":7}}"#,
                None,
            ),
            (GROUP, 7, r#"{"status":"ok"}"#, None),
        ];
        for (chat, version, answer, rights) in cases {
            let (base, seen) = serve(vec![csrf_ok(), json_response("200 OK", answer)]);
            let (client, sent) = client_with_replies_and_registry(vec![rights_list()], &base).await;
            assert_eq!(client.leave_chat(chat).await.unwrap().rights, rights);
            assert_eq!(sent.lock().unwrap().len(), 1, "one read");
            let seen = seen.lock().unwrap();
            assert_eq!(seen.len(), 2, "a token and one write");
            assert!(seen[1].to_lowercase().contains("x-csrf-token: t0k"));
            let body = ManageRequest::Leave {
                chat: chat.into(),
                version,
            }
            .registry_body();
            assert!(seen[1].contains(&body), "{body}: {}", seen[1]);
        }
    }

    /// The relation is read field by field: one that is absent or odd takes nothing from the
    /// others and is no failure. `Debug` shows no value of the reply but the rights.
    #[tokio::test]
    async fn a_leave_reads_the_role_and_the_version_of_the_relation_when_they_are_there() {
        use crate::registry::stub::{json_response, serve};
        let cases = [
            (
                r#"{"status":"ok","data":{"rights":["join"],"role":"SENTINEL","version":987008}}"#,
                Some("SENTINEL"),
                Some(987_008),
            ),
            (
                r#"{"status":"ok","data":{"role":"none"}}"#,
                Some("none"),
                None,
            ),
            (r#"{"status":"ok","data":{"version":8}}"#, None, Some(8)),
            (
                r#"{"status":"ok","data":{"rights":[],"role":7,"version":[]}}"#,
                None,
                None,
            ),
            (r#"{"status":"ok"}"#, None, None),
        ];
        for (answer, role, version) in cases {
            let (base, _seen) = serve(vec![csrf_ok(), json_response("200 OK", answer)]);
            let (client, _sent) =
                client_with_replies_and_registry(vec![rights_list()], &base).await;
            let left = client.leave_chat(GROUP).await.unwrap();
            assert_eq!((left.role.as_deref(), left.version), (role, version));
            let shown = format!("{left:?}");
            assert!(
                !shown.contains("SENTINEL") && !shown.contains("987008"),
                "{shown}"
            );
        }
    }

    #[tokio::test]
    async fn a_refused_leave_is_returned_as_it_is_and_never_repeated() {
        use crate::registry::stub::{json_response, serve};
        let (base, seen) = serve(vec![
            csrf_ok(),
            json_response(
                "409 Conflict",
                r#"{"status":"error","data":{"code":"object_version_is_mismatch"}}"#,
            ),
        ]);
        let (client, sent) = client_with_replies_and_registry(vec![rights_list()], &base).await;
        let error = client.leave_chat(GROUP).await.unwrap_err();
        assert!(
            matches!(&error, ManageError::Rejected(ProtoError::Protocol(text)) if text == "leave failed: object_version_is_mismatch"),
            "{error:?}"
        );
        assert_eq!(sent.lock().unwrap().len(), 1, "no read after the refusal");
        assert_eq!(seen.lock().unwrap().len(), 2, "no second write");
    }

    /// The entry decides: it is missing, has no version, or does not give the right (a group
    /// without the bit, one that does not say, a private chat).
    #[tokio::test]
    async fn a_leave_the_fresh_entry_does_not_allow_sends_nothing() {
        use crate::registry::stub::serve;
        let mut no_version = rights_list();
        no_version["Chats"][0]["ChatInfo"]
            .as_object_mut()
            .unwrap()
            .remove("Version");
        let cases = [
            (rights_list(), "0/0/not-listed"),
            (no_version, GROUP),
            (rights_list(), NO_LEAVE_GROUP),
            (rights_list(), NO_ROLE_GROUP),
            (rights_list(), PRIVATE),
            (json!({ "Status": 4 }), GROUP),
        ];
        let (base, seen) = serve(vec![]);
        for (list, chat) in cases {
            let (client, sent) = client_with_replies_and_registry(vec![list], &base).await;
            assert!(
                matches!(
                    client.leave_chat(chat).await,
                    Err(ManageError::NotSent(ProtoError::Protocol(_)))
                ),
                "{chat}"
            );
            assert_eq!(sent.lock().unwrap().len(), 1, "{chat}");
        }
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn reactors_sends_the_list_reactions_request_and_parses_the_page() {
        let page: Json = serde_json::from_str(include_str!(
            "../tests/fixtures/research-reactors-page.json"
        ))
        .unwrap();
        let (client, sent) = client_with_replies(vec![page.clone(), page]).await;

        let first = client.reactors("0/0/c", 111, None, 30).await.unwrap();
        assert_eq!(first.entries.len(), 4);
        assert_eq!((first.raw, first.skipped), (4, 0));
        assert_eq!(first.oldest, Some(1795171900000000));
        assert_eq!(
            first.entries[0].guid,
            "00000007-0000-4000-8000-000000000001"
        );

        let older = client.reactors("0/0/c", 111, Some(99), 15).await.unwrap();
        assert_eq!(older, first);

        let sent = sent.lock().unwrap();
        let (method, body) = &sent[0];
        assert_eq!(method, "list_reactions");
        assert_eq!(body["ChatId"], "0/0/c");
        assert_eq!(body["Timestamp"], 111);
        assert_eq!(body["Limit"], 30);
        assert_eq!(body["Mode"], 0);
        assert!(body.get("MaxTimestamp").is_none(), "{body}");
        let (method, body) = &sent[1];
        assert_eq!(method, "list_reactions");
        assert_eq!(
            (body["Limit"].as_u64(), body["MaxTimestamp"].as_i64()),
            (Some(15), Some(99))
        );
    }

    #[tokio::test(start_paused = true)]
    async fn history_page_sends_its_limit_and_cursor_while_history_keeps_the_configured_one() {
        let reply = json!({ "Chats": [] });
        let (client, sent) = client_with_replies(vec![reply.clone(), reply.clone(), reply]).await;

        client.history_page("0/0/c", Some(101), 1).await.unwrap();
        client.history_page("0/0/c", None, 7).await.unwrap();
        client.history("0/0/c", Some(55)).await.unwrap();

        let sent = sent.lock().unwrap();
        let frame = |i: usize| {
            let (method, body) = &sent[i];
            assert_eq!(method, "history");
            (
                body["ChatId"].as_str().map(str::to_owned),
                body["Limit"].as_u64(),
                body.get("MaxTimestamp").map(|v| v.as_i64()),
            )
        };
        assert_eq!(frame(0), (Some("0/0/c".into()), Some(1), Some(Some(101))));
        // An absent cursor omits the key.
        assert_eq!(frame(1), (Some("0/0/c".into()), Some(7), None));
        // Ordinary history keeps the page size the client was configured with.
        assert_eq!(frame(2), (Some("0/0/c".into()), Some(50), Some(Some(55))));
    }

    #[tokio::test(start_paused = true)]
    async fn a_refused_reactors_read_is_the_usual_proto_error() {
        let (client, _) = client_with_replies(vec![
            json!({ "Status": 4, "Details": "no such message" }),
            json!({ "Status": 5 }),
            json!({ "UserReactions": 7 }),
            json!({ "Status": 6 }),
        ])
        .await;
        let err = client.reactors("0/0/c", 1, None, 30).await.unwrap_err();
        assert!(
            matches!(&err, ProtoError::Protocol(m) if m.contains("ENTITY_NOT_FOUND") && m.contains("no such message")),
            "{err:?}"
        );
        assert!(matches!(
            client.reactors("0/0/c", 1, None, 30).await,
            Err(ProtoError::Network(_))
        ));
        assert!(matches!(
            client.reactors("0/0/c", 1, None, 30).await,
            Err(ProtoError::Protocol(m)) if m.contains("not an array")
        ));
        assert_eq!(
            client.reactors("0/0/c", 1, None, 30).await,
            Err(ProtoError::SessionExpired)
        );
    }

    #[tokio::test(start_paused = true)]
    async fn the_raw_thread_reads_send_one_history_frame_each_and_return_the_reply_unparsed() {
        let reply = json!({ "Chats": [{ "ChatId": "x", "Unexpected": [1, 2] }] });
        let (client, sent) = client_with_replies(vec![reply.clone(); 4]).await;

        for raw in [
            client
                .threads_raw(None, false, false, false, 0)
                .await
                .unwrap(),
            client
                .threads_raw(Some(77), true, true, true, 50)
                .await
                .unwrap(),
            client
                .thread_parents_raw(&["a".to_owned(), "b".to_owned()])
                .await
                .unwrap(),
            client.history_raw("t", Some(9), 5).await.unwrap(),
        ] {
            assert_eq!(
                raw["Chats"], reply["Chats"],
                "the reply comes back as received"
            );
        }

        let sent = sent.lock().unwrap();
        assert_eq!(sent.len(), 4, "one frame per call, nothing else");
        assert!(
            sent.iter().all(|(method, _)| method == "history"),
            "{sent:?}"
        );
        let body = |i: usize| {
            let mut body = sent[i].1.clone();
            body.as_object_mut().unwrap().remove("RequestId");
            body
        };
        assert_eq!(
            body(0),
            json!({"Threads": true, "Limit": 0, "ChatDataFilter": {},
                   "MessageDataFilter": {"DropThreadParentMessage": false}})
        );
        assert_eq!(
            body(1),
            json!({"Threads": true, "Limit": 50, "ChatDataFilter": {},
                   "MessageDataFilter": {"DropThreadParentMessage": true, "OnlyTimestamps": true,
                                         "DropPayload": true}, "MinTimestamp": 77})
        );
        assert_eq!(
            body(2),
            json!({"Threads": true, "ChatIds": ["a", "b"], "ChatDataFilter": {}, "Limit": 0})
        );
        assert_eq!(
            body(3),
            json!({"ChatId": "t", "Limit": 5, "MaxTimestamp": 9})
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_refused_raw_thread_read_is_the_usual_proto_error() {
        let (client, _) = client_with_replies(vec![
            json!({ "Status": 4, "Details": "gone" }),
            json!({ "Status": 2 }),
            json!({ "Status": 6 }),
        ])
        .await;
        let err = client
            .threads_raw(None, false, false, false, 0)
            .await
            .unwrap_err();
        assert!(
            matches!(&err, ProtoError::Protocol(m) if m.contains("ENTITY_NOT_FOUND")),
            "{err:?}"
        );
        assert!(matches!(
            client.history_raw("t", None, 1).await,
            Err(ProtoError::Protocol(m)) if m.contains("ACCESS_DENIED")
        ));
        assert_eq!(
            client.thread_parents_raw(&["a".to_owned()]).await,
            Err(ProtoError::SessionExpired)
        );
    }

    #[tokio::test(start_paused = true)]
    async fn threads_sends_the_one_list_body_and_returns_the_parsed_rows_and_the_skipped_count() {
        let reply: Json =
            serde_json::from_str(include_str!("../tests/fixtures/threads-list.json")).unwrap();
        let (client, sent) = client_with_replies(vec![reply]).await;

        let (rows, skipped) = client.threads().await.unwrap();
        assert_eq!(rows.len(), 3);
        assert_eq!(
            skipped, 3,
            "the malformed entries are counted, not dropped silently"
        );
        assert!(rows[0].parent.is_some() && rows[2].parent.is_none());

        let sent = sent.lock().unwrap();
        assert_eq!(sent.len(), 1, "one read, nothing else");
        let (method, body) = &sent[0];
        assert_eq!(method, "history");
        let mut body = body.clone();
        body.as_object_mut().unwrap().remove("RequestId");
        assert_eq!(
            body,
            json!({"Threads": true, "Limit": 0, "ChatDataFilter": {},
                   "MessageDataFilter": {"DropThreadParentMessage": false}}),
            "the app's list body: no MinTimestamp, OnlyTimestamps or DropPayload"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn thread_parents_sends_the_ids_and_returns_the_parsed_rows_and_the_skipped_count() {
        let reply: Json =
            serde_json::from_str(include_str!("../tests/fixtures/threads-list.json")).unwrap();
        let (client, sent) = client_with_replies(vec![reply]).await;

        let (rows, skipped) = client
            .thread_parents(&["a".to_owned(), "b".to_owned()])
            .await
            .unwrap();
        assert_eq!((rows.len(), skipped), (3, 3));

        let sent = sent.lock().unwrap();
        assert_eq!(sent.len(), 1);
        let mut body = sent[0].1.clone();
        body.as_object_mut().unwrap().remove("RequestId");
        assert_eq!(
            body,
            json!({"Threads": true, "ChatIds": ["a", "b"], "ChatDataFilter": {}, "Limit": 0})
        );
    }

    /// An answer that is not a list of entries must never read as an empty list: the adapter
    /// would call it complete and the engine would prune every cached thread.
    #[tokio::test(start_paused = true)]
    async fn a_refused_or_shapeless_typed_thread_read_is_a_proto_error_and_an_absent_key_is_empty()
    {
        let (client, _) = client_with_replies(vec![
            json!({ "Status": 4, "Details": "gone" }),
            json!({ "Chats": {} }),
            json!({ "Chats": "x" }),
            json!({}),
            json!({ "Chats": [] }),
            json!({ "Status": 6 }),
        ])
        .await;
        assert!(matches!(
            client.threads().await,
            Err(ProtoError::Protocol(m)) if m.contains("ENTITY_NOT_FOUND")
        ));
        assert!(matches!(
            client.threads().await,
            Err(ProtoError::Protocol(m)) if m.contains("not an array")
        ));
        assert!(matches!(
            client.thread_parents(&["a".to_owned()]).await,
            Err(ProtoError::Protocol(m)) if m.contains("not an array")
        ));
        // An account without threads may answer with no `Chats` key at all.
        assert_eq!(client.threads().await, Ok((Vec::new(), 0)));
        assert_eq!(
            client.thread_parents(&["a".to_owned()]).await,
            Ok((Vec::new(), 0))
        );
        assert_eq!(client.threads().await, Err(ProtoError::SessionExpired));
    }

    /// An empty reply body decodes as `Json::Null` (`frame.rs`): it is no list, so it must not
    /// read as a complete empty one either. (The scripted socket cannot send such a body: it
    /// writes `RequestId` into every reply, so the shared reader is called directly.)
    #[test]
    fn a_thread_reply_that_is_not_an_object_is_a_proto_error_never_an_empty_list() {
        for body in [
            Json::Null,
            json!([]),
            json!([{ "ChatId": "t" }]),
            json!(5),
            json!("x"),
        ] {
            let err = thread_rows(&body).unwrap_err();
            assert!(
                matches!(&err, ProtoError::Protocol(m) if m.contains("not an object")),
                "{body}: {err:?}"
            );
        }
        assert_eq!(thread_rows(&json!({})), Ok((Vec::new(), 0)));
    }

    #[tokio::test(start_paused = true)]
    async fn the_own_status_is_one_whoami_read_of_the_session_guid_and_sends_no_write() {
        use crate::write::Availability;
        let reply = json!({
            "UserInfo": { "Guid": "g" },
            "UserStatusInfo": { "Timestamp": 7, "UserStatus": { "Availability": 1, "Duration": 1800 } },
            "CurrentTime": 9,
        });
        let (client, sent) = client_with_replies(vec![reply]).await;
        let status = client.own_status().await.unwrap();
        assert_eq!(status.availability, Availability::Away);
        assert_eq!(
            status.duration_secs.map(std::num::NonZeroU32::get),
            Some(1800)
        );
        assert_eq!(status.set_at_micros, Some(7));
        let sent = sent.lock().unwrap();
        assert_eq!(sent.len(), 1, "one read, nothing else");
        let (method, body) = &sent[0];
        assert_eq!(
            (method.as_str(), body["Guid"].as_str()),
            ("whoami", Some("g"))
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_refused_or_shapeless_own_status_read_is_a_proto_error_never_no_status() {
        let (client, _) = client_with_replies(vec![
            json!({ "Status": 4, "Details": "gone" }),
            json!({ "UserInfo": { "Guid": "g" } }),
            json!({ "Status": 6 }),
        ])
        .await;
        assert!(matches!(
            client.own_status().await,
            Err(ProtoError::Protocol(m)) if m.contains("ENTITY_NOT_FOUND")
        ));
        assert!(matches!(
            client.own_status().await,
            Err(ProtoError::Protocol(m)) if m.contains("UserStatusInfo")
        ));
        assert_eq!(client.own_status().await, Err(ProtoError::SessionExpired));
    }

    #[tokio::test(start_paused = true)]
    async fn subscribing_to_statuses_sends_the_guid_list_once_and_reads_last_messages() {
        use crate::write::Availability;
        let reply = json!({
            "LastMessages": [{
                "ServerMessageInfo": { "From": { "Guid": "g" }, "Timestamp": 11 },
                "ClientMessage": { "UserStatus": { "Availability": 2 } },
            }],
            "CurrentTime": 9,
        });
        let (client, sent) = client_with_replies(vec![reply]).await;
        let entries = client
            .subscribe_user_statuses(&["g".to_owned(), "h".to_owned()])
            .await
            .unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].guid, "g");
        assert_eq!(entries[0].status.availability, Availability::Busy);
        assert_eq!(entries[0].status.set_at_micros, Some(11));
        let sent = sent.lock().unwrap();
        assert_eq!(sent.len(), 1);
        let (method, body) = &sent[0];
        assert_eq!(method, "subscribe");
        assert_eq!(body["ToGuids"], json!(["g", "h"]));
        assert_eq!(body["MessageBodyTypes"], json!([26]));
        assert_eq!(body["ClientTransportId"]["XivaSubscriptionId"], "s1");
        assert!(body.get("ChatId").is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn an_empty_status_subscription_is_refused_before_anything_is_sent() {
        let (client, sent) = client_with_replies(vec![json!({ "LastMessages": [] })]).await;
        assert!(matches!(
            client.subscribe_user_statuses(&[]).await,
            Err(ProtoError::Protocol(_))
        ));
        assert!(sent.lock().unwrap().is_empty(), "no frame for no guid");
        // The scripted reply is still unused: the next call is the first frame on the wire.
        assert!(
            client
                .subscribe_user_statuses(&["g".to_owned()])
                .await
                .is_ok()
        );
        assert_eq!(sent.lock().unwrap().len(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn subscribing_to_presence_sends_the_one_guid_once_and_reads_the_heartbeat() {
        let reply = json!({
            "LastMessage": {
                "ServerMessageInfo": { "From": { "Guid": "h" }, "Timestamp": 5_000_000 },
                "ClientMessage": { "Heartbeat": { "Type": 2 } },
            },
            "CurrentTime": 6_000_000,
        });
        let (client, sent) = client_with_replies(vec![reply]).await;
        assert_eq!(
            client.subscribe_presence("h").await.unwrap(),
            WirePresence::Online {
                last_seen: 5_000_000,
                until: 65_000_000,
            }
        );
        let sent = sent.lock().unwrap();
        assert_eq!(sent.len(), 1, "one read, nothing else");
        let (method, body) = &sent[0];
        assert_eq!(method, "subscribe");
        assert_eq!(body["ToGuid"], "h");
        assert_eq!(body["MessageBodyType"], 2);
        assert_eq!(body["ClientTransportId"]["XivaSubscriptionId"], "s1");
        for absent in ["ToGuids", "MessageBodyTypes", "ChatId", "ClientMessage"] {
            assert!(body.get(absent).is_none(), "{absent}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn presence_of_another_person_in_the_reply_is_dropped() {
        let reply = json!({
            "LastMessage": {
                "ServerMessageInfo": { "From": { "Guid": "someone-else" }, "Timestamp": 5_000_000 },
                "ClientMessage": { "Heartbeat": { "Type": 2 } },
            },
            "CurrentTime": 6_000_000,
        });
        let (client, _) = client_with_replies(vec![reply]).await;
        assert_eq!(
            client.subscribe_presence("h").await.unwrap(),
            WirePresence::Unknown
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_blank_presence_guid_is_refused_before_anything_is_sent_and_a_refusal_is_an_error() {
        let (client, sent) =
            client_with_replies(vec![json!({ "Status": 4, "Details": "gone" })]).await;
        for blank in ["", "  "] {
            assert!(matches!(
                client.subscribe_presence(blank).await,
                Err(ProtoError::Protocol(_))
            ));
        }
        assert!(sent.lock().unwrap().is_empty(), "no frame for no guid");
        // The scripted refusal is still unused: it is the first frame on the wire.
        assert!(matches!(
            client.subscribe_presence("h").await,
            Err(ProtoError::Protocol(m)) if m.contains("ENTITY_NOT_FOUND")
        ));
        assert_eq!(sent.lock().unwrap().len(), 1);
    }
}
