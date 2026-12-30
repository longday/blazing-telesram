//! `Backend` over the Yandex web protocol: maps wire types to the domain model.

use crate::selection::{body_text, is_fragment};
use bt_chat_core::backend::{SentMessage, WriteError};
use bt_chat_core::model::*;
use bt_chat_core::reactions::{ReactionCode, ReactionCount, Reactions, ReactionsUpdate};
use bt_chat_core::{Backend, BackendError, CreateError, LiveEvent};
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use yandex_proto::bootstrap::bootstrap;
use yandex_proto::bucket::{CustomStatuses, SavedStatusError, saved_status_snapshot};
use yandex_proto::client::{Client, ClientConfig};
use yandex_proto::error::ProtoError;
use yandex_proto::manage::{MAX_CHAT_TITLE, ManageError};
use yandex_proto::media::{AvatarSize, MediaTarget};
use yandex_proto::media_list::{MediaItem, MediaPage, pictures_of};
use yandex_proto::presence::WirePresence;
use yandex_proto::request::MediaKind as WireMediaKind;
use yandex_proto::search::SearchItems;
use yandex_proto::session::Session;
use yandex_proto::wire::{
    PushEvent, ReactionAction, Relation, THREAD_LIST_LIMIT, WireBody, WireCall, WireChat,
    WireChatKind, WireFile, WireMember, WireMemberRole, WireMembers, WireMessage, WireOwnStatus,
    WireProfile, WireReactions, WireReactorEntry, WireReactors, WireSavedStatus, WireSender,
    WireThread, WireUser, WireUserCard, namespace_of, parse_saved_statuses, refusal_reason,
    without_refusal_reason,
};
use yandex_proto::write::{self, Committed, ReactionChange, ReplyRef, WriteRequest};
use yandex_proto::xiva::{SUBSCRIBE_REFRESH, XivaEvent, XivaEvents};

/// How long bootstrap waits for the Xiva subscription before reporting a network error.
const CONNECT_DEADLINE: Duration = Duration::from_secs(30);

/// How long a typing indicator lives when the push does not say. Peers repeat their typing
/// push every 3-5 s while they type (observed in live logs), so a bit more than that.
const TYPING_LIFETIME: Duration = Duration::from_secs(7);

/// Members asked per `get_chat_members` page (what the web client asks).
const MEMBER_PAGE: usize = 50;
/// Page requests per member load: 20 pages of 50, so at most 1000 members are listed.
const MEMBER_PAGE_BOUND: usize = 20;
/// The code `get_chat_members` answers for a chat whose list the account may not read (private
/// chats, the self chat, channels the account does not administer).
const MEMBERS_REFUSED_CODE: &str = "no_permissions_for_this_chat_operation";
/// Why a refused member list is not shown.
const MEMBERS_UNAVAILABLE: &str = "список участников недоступен для этой учётной записи";
/// Leads the server's own reason when it refuses a reactor list (the reason text is the server's).
const REACTORS_REFUSED: &str = "Сервер отказал";

pub struct YandexBackend {
    session: Session,
    config: ClientConfig,
    inner: Mutex<Option<Connection>>,
    users: Arc<Mutex<HashMap<String, WireUser>>>,
    /// What the last `chat_list()` showed; search hits resolve private chats and titles from it.
    known: Mutex<KnownChats>,
    /// Test runs on the real account set `BT_WRITE_ONLY_CHAT`: no write leaves for any other chat.
    write_only: Option<ChatId>,
}

struct Connection {
    client: Client,
    events: Option<XivaEvents>,
    me: String,
}

/// The one place a `ProtoError` becomes a `BackendError` for the engine, which logs and shows it:
/// a refused status loses the server's reason here (code and name stay), so a reason reaches the
/// log or the user only where a caller maps it on purpose (`reactors_error`).
fn backend_error(error: ProtoError) -> BackendError {
    match error {
        ProtoError::SessionExpired => BackendError::SessionExpired,
        ProtoError::Network(e) => BackendError::Network(e),
        ProtoError::Protocol(e) => {
            let kept = without_refusal_reason(&e).len();
            BackendError::Protocol(if kept == e.len() {
                e
            } else {
                e[..kept].to_owned()
            })
        }
        ProtoError::NotFound => BackendError::NotFound,
        ProtoError::Storage(e) => BackendError::Storage(e),
        ProtoError::Commit {
            status,
            name,
            permanent,
        } => BackendError::Rejected {
            reason: format!("{name} ({status})"),
            permanent,
        },
    }
}

/// What `fetch_media` loads into memory: avatars and previews. Originals are streamed by `download`.
fn fetch_target(media: &MediaRef) -> Result<MediaTarget, BackendError> {
    match media.kind {
        MediaKind::Avatar => Ok(MediaTarget::Avatar {
            id: media.id.clone(),
            size: AvatarSize::Small,
        }),
        MediaKind::Thumbnail => Ok(MediaTarget::Thumbnail {
            file_id: media.id.clone(),
        }),
        MediaKind::File | MediaKind::Playback => Err(BackendError::Protocol(
            "originals and playback copies are not fetched into memory; they go through download"
                .into(),
        )),
    }
}

/// What `download` streams: the original of a file or image (`MediaKind::File`) or its playback
/// copy (`MediaKind::Playback`).
fn download_target(media: &MediaRef) -> Result<MediaTarget, BackendError> {
    match media.kind {
        MediaKind::File => Ok(MediaTarget::Original {
            file_id: media.id.clone(),
        }),
        MediaKind::Playback => Ok(MediaTarget::Playback {
            file_id: media.id.clone(),
        }),
        MediaKind::Avatar | MediaKind::Thumbnail => Err(BackendError::Protocol(
            "only originals and playback copies can be downloaded".into(),
        )),
    }
}

/// Requests fail with "not connected" until the subscription is up, so callers must wait here.
async fn wait_connected(events: &mut XivaEvents, deadline: Duration) -> Result<(), BackendError> {
    let wait = async {
        while let Some(event) = events.recv().await {
            match event {
                XivaEvent::Connected { .. } => return Ok(()),
                XivaEvent::SessionExpired => return Err(BackendError::SessionExpired),
                XivaEvent::Disconnected { reason, .. } => {
                    return Err(BackendError::Network(reason));
                }
                _ => {}
            }
        }
        Err(BackendError::Network("live connection stopped".into()))
    };
    tokio::time::timeout(deadline, wait)
        .await
        .unwrap_or_else(|_| Err(BackendError::Network("live connection timed out".into())))
}

/// `BT_WRITE_ONLY_CHAT`: unset means no limit; set, it must name a chat.
pub fn parse_write_only(value: Option<String>) -> Result<Option<ChatId>, String> {
    match value {
        None => Ok(None),
        Some(chat) if chat.trim().is_empty() => Err("BT_WRITE_ONLY_CHAT is set but empty".into()),
        Some(chat) => Ok(Some(ChatId(chat))),
    }
}

fn write_guard(allowed: Option<&ChatId>, chat: &ChatId) -> Result<(), BackendError> {
    match allowed {
        Some(allowed) if allowed != chat => Err(BackendError::Rejected {
            reason: "запись в этот чат запрещена BT_WRITE_ONLY_CHAT".into(),
            permanent: true,
        }),
        _ => Ok(()),
    }
}

/// Creating a chat writes outside any one chat, so `BT_WRITE_ONLY_CHAT` (which limits writes to
/// one existing chat) refuses it whatever the target.
fn creation_guard(allowed: Option<&ChatId>) -> Result<(), BackendError> {
    match allowed {
        Some(_) => Err(BackendError::Rejected {
            reason: "создание чатов запрещено BT_WRITE_ONLY_CHAT".into(),
            permanent: true,
        }),
        None => Ok(()),
    }
}

/// A status is visible outside any one chat, so no chat limit permits a change.
fn status_guard(allowed: Option<&ChatId>, kind: &'static str) -> Result<(), WriteError> {
    if allowed.is_some() {
        tracing::warn!(kind, "write blocked by BT_WRITE_ONLY_CHAT");
        return Err(WriteError::Failed(BackendError::Rejected {
            reason: "изменение статуса запрещено BT_WRITE_ONLY_CHAT".into(),
            permanent: true,
        }));
    }
    Ok(())
}

fn write_outcome<T>(result: &Result<T, WriteError>) -> &'static str {
    match result {
        Ok(_) => "ok",
        Err(WriteError::Failed(_)) => "failed",
        Err(WriteError::Unknown(_)) => "unknown",
    }
}

fn status_request(change: &StatusChange) -> WriteRequest {
    WriteRequest::SetStatus(write::StatusChange {
        availability: wire_availability(change.availability),
        notifications: wire_notifications(change.notifications),
        duration: change.duration,
        custom: change.custom.as_ref().map(wire_custom_status),
    })
}

fn wire_availability(availability: Availability) -> write::Availability {
    match availability {
        Availability::Default => write::Availability::Default,
        Availability::Away => write::Availability::Away,
        Availability::Busy => write::Availability::Busy,
        Availability::DoNotDisturb => write::Availability::DoNotDisturb,
    }
}

fn wire_notifications(notifications: Notifications) -> write::Notifications {
    match notifications {
        Notifications::Enabled => write::Notifications::Enabled,
        Notifications::Disabled => write::Notifications::Disabled,
    }
}

fn wire_custom_status(custom: &CustomStatus) -> write::CustomStatus {
    write::CustomStatus {
        text: custom.text.clone(),
        emoji: custom.emoji.clone(),
    }
}

fn wire_saved_status(saved: &SavedStatus) -> WireSavedStatus {
    WireSavedStatus {
        availability: wire_availability(saved.availability),
        notifications: wire_notifications(saved.notifications),
        custom: wire_custom_status(&saved.custom),
    }
}

/// One edit of the saved statuses. The list is read again first: the write replaces all of it, so it goes
/// out only on top of the list the user edited, with that read's version.
async fn write_saved_statuses(client: &Client, edit: &SavedStatusEdit) -> Result<(), WriteError> {
    let refused = |reason: &str| {
        WriteError::Failed(BackendError::Rejected {
            reason: reason.into(),
            permanent: true,
        })
    };
    let changed = || refused("Список статусов изменился, повторите");
    let after =
        CustomStatuses::try_from(edit.after.iter().map(wire_saved_status).collect::<Vec<_>>())
            .map_err(|_| refused("Такой список статусов сохранить нельзя"))?;
    let data = (client.buckets_raw(0).await).map_err(|e| WriteError::Failed(backend_error(e)))?;
    let (version, current) = saved_status_snapshot(&data)
        .map_err(|_| refused("Список статусов прочитан не полностью, поэтому он не изменён"))?;
    if !current
        .into_iter()
        .eq(edit.before.iter().map(wire_saved_status))
    {
        return Err(changed());
    }
    match client.set_saved_statuses(after, version).await {
        Ok(_) => Ok(()),
        Err(SavedStatusError::ListChanged) => Err(changed()),
        Err(SavedStatusError::Write(ManageError::NotSent(e) | ManageError::Rejected(e))) => {
            Err(WriteError::Failed(backend_error(e)))
        }
        Err(SavedStatusError::Write(ManageError::Unknown(e))) => {
            Err(WriteError::Unknown(e.to_string()))
        }
    }
}

fn availability_of(availability: write::Availability) -> Availability {
    match availability {
        write::Availability::Default => Availability::Default,
        write::Availability::Away => Availability::Away,
        write::Availability::Busy => Availability::Busy,
        write::Availability::DoNotDisturb => Availability::DoNotDisturb,
    }
}

fn notifications_of(notifications: write::Notifications) -> Notifications {
    match notifications {
        write::Notifications::Enabled => Notifications::Enabled,
        write::Notifications::Disabled => Notifications::Disabled,
    }
}

fn custom_status_of(custom: write::CustomStatus) -> CustomStatus {
    CustomStatus {
        text: custom.text,
        emoji: custom.emoji,
    }
}

fn presence_of(wire: WirePresence) -> Presence {
    match wire {
        WirePresence::Online { last_seen, until } => Presence::Online { last_seen, until },
        WirePresence::LastSeen(at) => Presence::LastSeen(at),
        WirePresence::Unknown => Presence::Unknown,
    }
}

fn status_of(wire: WireOwnStatus) -> OwnStatus {
    OwnStatus {
        change: StatusChange {
            availability: availability_of(wire.availability),
            notifications: notifications_of(wire.notifications),
            duration: wire.duration_secs,
            custom: wire.custom.map(custom_status_of),
        },
        set_at: wire.set_at_micros,
    }
}

/// POSTPROC_COMMITTED (9) is not a refusal for a status. Like a lost or unreadable
/// acknowledgement it calls for one fresh read, never another write.
fn status_error(error: ProtoError) -> WriteError {
    match error {
        ProtoError::Commit { status: 9, .. } | ProtoError::Protocol(_) | ProtoError::Network(_) => {
            WriteError::Unknown(backend_error(error).to_string())
        }
        _ => WriteError::Failed(backend_error(error)),
    }
}

/// The snapshot comes from `whoami`, not the subscription reply. Keep renewals on one
/// clock even when the socket is slow, without holding up delivery of pushes.
async fn follow_status(client: &Client, guids: &[String]) {
    let next = tokio::time::Instant::now() + SUBSCRIBE_REFRESH;
    let mut refresh = tokio::time::interval_at(next, SUBSCRIBE_REFRESH);
    refresh.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        let ok = client.subscribe_user_statuses(guids).await.is_ok();
        tracing::debug!(kind = "subscribe_status", ok, "status subscription");
        refresh.tick().await;
    }
}

/// What `create_chat` is never sent: a blank or over-long title (the web client's own limit) or no
/// participant. The same rule as the probe's `create-chat` and the dialog.
fn group_request_check(title: &str, users: &[UserId]) -> Result<(), BackendError> {
    let reason = if title.trim().is_empty() {
        "название группы не задано"
    } else if title.chars().count() > MAX_CHAT_TITLE {
        "название группы слишком длинное"
    } else if users.is_empty() {
        "в группе нет участников"
    } else {
        return Ok(());
    };
    Err(BackendError::Rejected {
        reason: reason.into(),
        permanent: true,
    })
}

/// What `create_chat` is never sent for a channel: a blank or over-long title (the web client's
/// own limit). A channel has no participants at creation. The same rule as the probe's
/// `create-channel` and the dialog.
fn channel_request_check(title: &str) -> Result<(), BackendError> {
    let reason = if title.trim().is_empty() {
        "название канала не задано"
    } else if title.chars().count() > MAX_CHAT_TITLE {
        "название канала слишком длинное"
    } else {
        return Ok(());
    };
    Err(BackendError::Rejected {
        reason: reason.into(),
        permanent: true,
    })
}

impl YandexBackend {
    pub fn new(session: Session, write_only: Option<ChatId>) -> Self {
        Self {
            session,
            config: ClientConfig::production(),
            inner: Mutex::new(None),
            users: Arc::default(),
            known: Mutex::default(),
            write_only,
        }
    }

    fn client(&self) -> Result<(Client, String), BackendError> {
        let inner = self.inner.lock().unwrap();
        let connection = inner
            .as_ref()
            .ok_or_else(|| BackendError::Protocol("not bootstrapped".into()))?;
        Ok((connection.client.clone(), connection.me.clone()))
    }

    async fn map_search(
        &self,
        client: &Client,
        me: &str,
        items: &SearchItems,
        limit: usize,
    ) -> Result<SearchHits, BackendError> {
        // Search items carry names only sometimes; the user cache fills the rest.
        let nameless = items
            .users
            .iter()
            .filter(|u| u.display_name.is_none())
            .map(|u| u.guid.clone());
        let anonymous = items.messages.iter().filter_map(|m| {
            let from = m.from.as_ref()?;
            from.guid
                .as_ref()
                .filter(|_| from.display_name.is_none())
                .cloned()
        });
        Users {
            client,
            cache: &self.users,
        }
        .load(nameless.chain(anonymous).collect())
        .await?;
        Ok(search_hits(
            items,
            me,
            &self.users.lock().unwrap(),
            &self.known.lock().unwrap(),
            limit,
        ))
    }

    /// Every chat push goes through here: the guard, then one log line without content.
    async fn push(&self, chat: &ChatId, request: WriteRequest) -> Result<Committed, BackendError> {
        let kind = request.kind();
        if let Err(error) = write_guard(self.write_only.as_ref(), chat) {
            tracing::warn!(kind, chat = %chat.0, "write blocked by BT_WRITE_ONLY_CHAT");
            return Err(error);
        }
        tracing::info!(kind, chat = %chat.0, "write");
        let (client, _) = self.client()?;
        client.push(request).await.map_err(backend_error)
    }
}

impl Backend for YandexBackend {
    async fn bootstrap(&self) -> Result<UserId, BackendError> {
        let identity = bootstrap(&self.config.registry, &self.session.cookies)
            .await
            .map_err(|e| match e {
                yandex_proto::bootstrap::BootstrapError::SessionRejected => {
                    BackendError::SessionExpired
                }
                other => BackendError::Network(other.to_string()),
            })?;
        let mut session = self.session.clone();
        session.identity = identity.clone();
        // A fresh connection per attempt: the engine only reconnects after the old one failed.
        let (client, mut events) =
            Client::start(&session, self.config.clone()).map_err(backend_error)?;
        wait_connected(&mut events, CONNECT_DEADLINE).await?;
        *self.inner.lock().unwrap() = Some(Connection {
            client,
            events: Some(events),
            me: identity.guid.clone(),
        });
        Ok(UserId(identity.xiva_user().to_owned()))
    }

    async fn own_status(&self) -> Result<OwnStatusRead, BackendError> {
        let (client, _) = self.client()?;
        let result = client.own_status().await;
        tracing::debug!(kind = "own_status", ok = result.is_ok(), "status read");
        let wire = result.map_err(backend_error)?;
        Ok(OwnStatusRead {
            server_time_micros: wire.server_time_micros,
            status: status_of(wire),
        })
    }

    async fn saved_statuses(&self) -> Result<Vec<SavedStatus>, BackendError> {
        let (client, _) = self.client()?;
        let result = client
            .buckets_raw(0)
            .await
            .and_then(|data| parse_saved_statuses(&data));
        let (count, skipped) = result
            .as_ref()
            .map_or((0, 0), |read| (read.statuses.len(), read.skipped));
        tracing::debug!(
            kind = "saved_statuses",
            ok = result.is_ok(),
            count,
            skipped,
            "status read"
        );
        Ok(result
            .map_err(backend_error)?
            .statuses
            .into_iter()
            .map(|wire| SavedStatus {
                availability: availability_of(wire.availability),
                notifications: notifications_of(wire.notifications),
                custom: custom_status_of(wire.custom),
            })
            .collect())
    }

    async fn edit_saved_statuses(&self, edit: &SavedStatusEdit) -> Result<(), WriteError> {
        status_guard(self.write_only.as_ref(), "set_bucket")?;
        let (client, _) = self.client().map_err(WriteError::Failed)?;
        let result = write_saved_statuses(&client, edit).await;
        tracing::info!(
            kind = "set_bucket",
            outcome = write_outcome(&result),
            "write"
        );
        result
    }

    async fn set_status(&self, change: StatusChange) -> Result<OwnStatus, WriteError> {
        status_guard(self.write_only.as_ref(), "set_status")?;
        let (client, _) = self.client().map_err(WriteError::Failed)?;
        let result = client
            .push(status_request(&change))
            .await
            .map_err(status_error)
            .and_then(|commit| {
                let info = commit.message.ok_or_else(|| {
                    WriteError::Unknown("сервер не подтвердил время изменения статуса".into())
                })?;
                Ok(OwnStatus {
                    change,
                    set_at: Some(info.timestamp_mcs),
                })
            });
        tracing::info!(
            kind = "set_status",
            outcome = write_outcome(&result),
            "write"
        );
        result
    }

    async fn change_chat(&self, chat: &ChatId, change: &ChatChange) -> Result<(), WriteError> {
        let kind = match change {
            ChatChange::Muted(_) => "chat_mute",
            ChatChange::Info { .. } => "chat_info",
            ChatChange::Leave => "chat_leave",
        };
        if let Err(error) = write_guard(self.write_only.as_ref(), chat) {
            tracing::warn!(kind, "write blocked by BT_WRITE_ONLY_CHAT");
            return Err(WriteError::Failed(error));
        }
        tracing::info!(kind, "write");
        let (client, _) = self.client().map_err(WriteError::Failed)?;
        let answer = match change {
            ChatChange::Muted(muted) => client.set_chat_muted(&chat.0, *muted).await.map(drop),
            // No difference from the server's current texts is no request, and a success.
            ChatChange::Info { title, description } => client
                .edit_chat_info(&chat.0, title.as_deref(), description.as_deref())
                .await
                .map(drop),
            ChatChange::Leave => client.leave_chat(&chat.0).await.map(drop),
        };
        answer.map_err(|error| match error {
            ManageError::NotSent(e) | ManageError::Rejected(e) => {
                WriteError::Failed(backend_error(e))
            }
            ManageError::Unknown(e) => WriteError::Unknown(e.to_string()),
        })
    }

    async fn chat_list(&self) -> Result<Vec<ChatSummary>, BackendError> {
        let (client, me) = self.client()?;
        let chats = client.chat_list().await.map_err(backend_error)?;
        let users = Users {
            client: &client,
            cache: &self.users,
        };
        let wanted = chats.iter().flat_map(|c| {
            c.partner_guid.iter().chain(
                c.last_message
                    .iter()
                    .filter_map(|m| m.from.as_ref()?.guid.as_ref()),
            )
        });
        users.load(wanted.cloned().collect()).await?;
        let summaries: Vec<ChatSummary> = {
            let users = self.users.lock().unwrap();
            chats.iter().map(|c| summary(c, &me, &users)).collect()
        };
        *self.known.lock().unwrap() = KnownChats::of(&summaries);
        Ok(summaries)
    }

    async fn history(
        &self,
        chat: &ChatId,
        before: Option<MessageTs>,
        _limit: usize,
    ) -> Result<HistoryChunk, BackendError> {
        let (client, me) = self.client()?;
        let page = client
            .history(&chat.0, before)
            .await
            .map_err(backend_error)?;
        Users {
            client: &client,
            cache: &self.users,
        }
        .load(authors(&page.messages))
        .await?;
        let users = self.users.lock().unwrap();
        Ok(HistoryChunk {
            chat: chat.clone(),
            messages: page
                .messages
                .iter()
                .map(|m| message(m, &me, &users))
                .collect(),
            reached_start: page.reached_start,
            replaces: None,
            payloads: own_payloads(&page.messages, &me),
        })
    }

    async fn fetch_media(&self, media: &MediaRef) -> Result<Vec<u8>, BackendError> {
        let target = fetch_target(media)?;
        let (client, _) = self.client()?;
        client.fetch_media(&target).await.map_err(backend_error)
    }

    async fn download(
        &self,
        media: &MediaRef,
        out: &mut (dyn Write + Send),
        progress: &(dyn Fn(u64, Option<u64>) + Send + Sync),
    ) -> Result<u64, BackendError> {
        let target = download_target(media)?;
        let (client, _) = self.client()?;
        client
            .download_media(&target, out, progress)
            .await
            .map_err(backend_error)
    }

    async fn subscribe(&self) -> Result<async_channel::Receiver<LiveEvent>, BackendError> {
        let (client, me, mut events) = {
            let mut inner = self.inner.lock().unwrap();
            let connection = inner
                .as_mut()
                .ok_or_else(|| BackendError::Protocol("not bootstrapped".into()))?;
            let events = connection
                .events
                .take()
                .ok_or_else(|| BackendError::Protocol("already subscribed".into()))?;
            (connection.client.clone(), connection.me.clone(), events)
        };
        let (tx, rx) = async_channel::unbounded();
        let users = self.users.clone();
        tokio::spawn(async move {
            // Bootstrap consumed the first `Connected`; every later one is a reconnect.
            let mut online = true;
            let follow = || follow_status(&client, std::slice::from_ref(&me));
            let subscription = follow();
            tokio::pin!(subscription);
            loop {
                let event = tokio::select! {
                    _ = tx.closed() => return,
                    _ = &mut subscription, if online => return,
                    event = events.recv() => match event {
                        Some(event) => event,
                        None => return,
                    },
                };
                let live = match event {
                    XivaEvent::Connected { .. } => {
                        subscription.set(follow());
                        online = true;
                        vec![LiveEvent::Reconnected]
                    }
                    XivaEvent::Disconnected { .. } => {
                        online = false;
                        vec![LiveEvent::Disconnected]
                    }
                    XivaEvent::Push(PushEvent::Presence { user, presence }) => {
                        vec![LiveEvent::PersonPresence {
                            user: UserId(user),
                            presence: presence_of(presence),
                        }]
                    }
                    XivaEvent::Push(PushEvent::UserStatus { guid, status, .. }) => {
                        if guid != me {
                            continue;
                        }
                        tracing::debug!(kind = "status_push", ok = true, "status routed");
                        vec![LiveEvent::OwnStatus(status_of(status))]
                    }
                    XivaEvent::SessionExpired => {
                        vec![LiveEvent::Failed(BackendError::SessionExpired)]
                    }
                    XivaEvent::Push(PushEvent::MessageUpserted(wire)) => {
                        match (Users {
                            client: &client,
                            cache: &users,
                        })
                        .load(authors(std::slice::from_ref(&wire)))
                        .await
                        {
                            Ok(()) => vec![upserted(&wire, &me, &users.lock().unwrap())],
                            Err(error) => vec![LiveEvent::Failed(error)],
                        }
                    }
                    XivaEvent::Push(PushEvent::MessageDeleted { chat, timestamp }) => {
                        vec![LiveEvent::MessageDeleted {
                            chat: ChatId(chat),
                            timestamp,
                        }]
                    }
                    XivaEvent::Push(PushEvent::ChatChanged { chat }) => {
                        match client.chat_list().await {
                            Ok(chats) => {
                                let users = users.lock().unwrap();
                                chats
                                    .iter()
                                    .filter(|c| c.id == chat)
                                    .map(|c| LiveEvent::ChatChanged(summary(c, &me, &users)))
                                    .collect()
                            }
                            Err(ProtoError::SessionExpired) => {
                                vec![LiveEvent::Failed(BackendError::SessionExpired)]
                            }
                            // A missed row update is repaired by the next chat-list fetch.
                            Err(_) => vec![],
                        }
                    }
                    XivaEvent::Push(PushEvent::PinChanged { chat, pinned, at }) => {
                        vec![pin_changed(chat, pinned, at)]
                    }
                    XivaEvent::Push(PushEvent::Typing {
                        chat,
                        user,
                        name,
                        timeout_secs,
                    }) => {
                        if name.is_none() {
                            if let Err(error) = (Users {
                                client: &client,
                                cache: &users,
                            })
                            .load(vec![user.clone()])
                            .await
                            {
                                if tx.send(LiveEvent::Failed(error)).await.is_err() {
                                    return;
                                }
                                continue;
                            }
                        }
                        typing_event(chat, user, name, timeout_secs, &me, &users.lock().unwrap())
                            .into_iter()
                            .collect()
                    }
                    XivaEvent::Push(PushEvent::Reaction {
                        chat,
                        timestamp,
                        actor,
                        action,
                        code,
                        reactions,
                    }) => {
                        vec![reactions_changed(
                            chat,
                            timestamp,
                            actor.as_deref(),
                            action,
                            code,
                            &reactions,
                            &me,
                        )]
                    }
                    XivaEvent::Push(PushEvent::Ignored { .. })
                    | XivaEvent::Connecting
                    | XivaEvent::Warning(_) => vec![],
                };
                for event in live {
                    if tx.send(event).await.is_err() {
                        return;
                    }
                }
            }
        });
        Ok(rx)
    }

    fn watch(&self, chat: Option<&ChatId>) {
        if let Some(connection) = self.inner.lock().unwrap().as_ref() {
            connection
                .client
                .watch_chats(chat.map(|c| c.0.clone()).into_iter().collect());
        }
    }

    async fn send_text(
        &self,
        chat: &ChatId,
        payload: &PayloadId,
        text: &str,
        reply_to: Option<&ReplyTarget>,
    ) -> Result<Option<SentMessage>, BackendError> {
        let request = send_request(chat, payload, text, reply_to);
        Ok(sent_message(self.push(chat, request).await?))
    }

    async fn edit(
        &self,
        chat: &ChatId,
        timestamp: MessageTs,
        text: &str,
        reply_to: Option<&ReplyTarget>,
        important: bool,
    ) -> Result<(), BackendError> {
        self.push(
            chat,
            edit_request(chat, timestamp, text, reply_to, important),
        )
        .await
        .map(drop)
    }

    async fn delete(&self, chat: &ChatId, timestamp: MessageTs) -> Result<(), BackendError> {
        self.push(
            chat,
            WriteRequest::Delete {
                chat: chat.0.clone(),
                timestamp,
            },
        )
        .await
        .map(drop)
    }

    async fn react(
        &self,
        chat: &ChatId,
        timestamp: MessageTs,
        target: Option<ReactionCode>,
    ) -> Result<(), BackendError> {
        self.push(chat, reaction_request(chat, timestamp, target))
            .await
            .map(drop)
    }

    async fn mark_seen(
        &self,
        chat: &ChatId,
        timestamp: MessageTs,
        seq: i64,
    ) -> Result<(), BackendError> {
        let committed = self.push(chat, seen_request(chat, timestamp, seq)).await?;
        note_seen_commit(&committed, chat, timestamp, seq);
        Ok(())
    }

    async fn typing(&self, chat: &ChatId) -> Result<(), BackendError> {
        self.push(
            chat,
            WriteRequest::Typing {
                chat: chat.0.clone(),
            },
        )
        .await
        .map(drop)
    }

    async fn search(&self, query: &str, limit: usize) -> Result<SearchHits, BackendError> {
        let (client, me) = self.client()?;
        let reply = client.search(query).await.map_err(backend_error)?;
        let items = reply.decoded;
        let hits = self.map_search(&client, &me, &items, limit).await?;
        // Counts only: the query and the hits' text stay out of the log above `trace`.
        tracing::debug!(
            chats = hits.chats.len(),
            people = hits.people.len(),
            messages = hits.messages.len(),
            skipped = items.skipped,
            "search mapped"
        );
        Ok(hits)
    }

    async fn search_in_chat(
        &self,
        chat: &ChatId,
        query: &str,
        limit: u32,
        important_only: bool,
    ) -> Result<InChatHits, BackendError> {
        let (client, me) = self.client()?;
        let reply = client
            .search_in_chat(&chat.0, query, limit, important_only)
            .await
            .map_err(backend_error)?;
        // The wire page can be full even if the parser dropped foreign or malformed rows.
        let full = reply.set.items.len() == limit as usize;
        let items = SearchItems {
            messages: reply.hits,
            ..SearchItems::default()
        };
        let hits = self
            .map_search(&client, &me, &items, limit as usize)
            .await?;
        Ok(InChatHits {
            hits: hits.messages,
            full,
        })
    }

    async fn media_messages(
        &self,
        chat: &ChatId,
        tab: MediaTab,
        before: Option<MessageTs>,
        limit: u32,
    ) -> Result<MediaChunk, BackendError> {
        let (client, me) = self.client()?;
        let kind = match tab {
            MediaTab::Files => WireMediaKind::File,
            MediaTab::Links => WireMediaKind::Link,
            MediaTab::Media => WireMediaKind::Media,
        };
        let page = client
            .media_messages(&chat.0, kind, before, limit)
            .await
            .map_err(backend_error)?;
        let anonymous = page.items.iter().filter_map(|item| {
            let from = match item {
                MediaItem::File(item) => item.from.as_ref()?,
                MediaItem::Link(item) => item.from.as_ref()?,
                MediaItem::Message(message) => message.from.as_ref()?,
            };
            let guid = from.guid.as_ref()?;
            (from.display_name.is_none() && guid != &me).then(|| guid.clone())
        });
        Users {
            client: &client,
            cache: &self.users,
        }
        .load(anonymous.collect())
        .await?;
        Ok(media_chunk(page, limit, &me, &self.users.lock().unwrap()))
    }

    async fn members(&self, chat: &ChatSummary) -> Result<ChatMembers, BackendError> {
        let (client, me) = self.client()?;
        if chat.kind == ChatKind::Private {
            return Ok(private_members(chat, &me));
        }
        let id = chat.id.0.as_str();
        let listed = list_members(|offset| {
            let client = &client;
            async move {
                client
                    .members(id, MEMBER_PAGE as u32, offset.as_deref())
                    .await
                    .map_err(members_error)
            }
        })
        .await?;
        // The member reply names almost everyone; the user cache fills only the rows it left blank.
        let nameless = listed
            .users
            .iter()
            .filter(|u| blank(u.display_name.as_deref()))
            .map(|u| u.guid.clone());
        Users {
            client: &client,
            cache: &self.users,
        }
        .load(nameless.collect())
        .await?;
        let users = {
            let cache = self.users.lock().unwrap();
            listed
                .users
                .iter()
                .map(|u| member(u, &me, &cache))
                .collect::<Vec<_>>()
        };
        // Counts only: no name, guid or chat id reaches the log.
        tracing::debug!(
            count = users.len(),
            partial = listed.partial,
            skipped = listed.skipped,
            "members mapped"
        );
        Ok(ChatMembers {
            chat: chat.id.clone(),
            users,
            partial: listed.partial,
        })
    }

    async fn profile(&self) -> Result<Profile, BackendError> {
        let (client, me) = self.client()?;
        let wire = client.whoami().await.map_err(backend_error)?;
        Ok(profile_of(wire, &me))
    }

    async fn subscribe_presence(&self, user: &UserId) -> Result<Presence, BackendError> {
        let (client, _) = self.client()?;
        client
            .subscribe_presence(&user.0)
            .await
            .map(presence_of)
            .map_err(backend_error)
    }

    async fn common_chats(&self, user: &UserId) -> Result<Vec<CommonChat>, BackendError> {
        let (client, _) = self.client()?;
        let rows = client.common_chats(&user.0).await.map_err(backend_error)?;
        Ok(rows
            .into_iter()
            .filter(|row| yandex_proto::wire::namespace_of(&row.chat) == Some(0))
            .map(|row| CommonChat {
                chat: ChatId(row.chat),
                title: row
                    .title
                    .filter(|name| !name.trim().is_empty())
                    .unwrap_or_else(|| "Без названия".into()),
                avatar: row.avatar.map(|id| MediaRef {
                    id,
                    kind: MediaKind::Avatar,
                }),
            })
            .collect())
    }

    async fn user_card(&self, user: &UserId) -> Result<Option<UserCard>, BackendError> {
        let (client, me) = self.client()?;
        // The card is not put into `users`: that map outlives it, and a card is memory-only.
        let wire = client.user_card(&user.0).await.map_err(backend_error)?;
        let card = wire.map(|wire| card_of(wire, &me));
        // The outcome and a count only: no guid, name or any other line reaches the log.
        tracing::debug!(
            found = card.is_some(),
            fields = card.as_ref().map_or(0, card_fields),
            "user card mapped"
        );
        Ok(card)
    }

    async fn reactors(
        &self,
        chat: &ChatId,
        timestamp: MessageTs,
        before: Option<MessageTs>,
        limit: usize,
    ) -> Result<ReactorsPage, BackendError> {
        let (client, me) = self.client()?;
        // The page size is the caller's: it goes to the server as received (saturating at the
        // wire's u32), not replaced by a protocol constant.
        let limit = u32::try_from(limit).unwrap_or(u32::MAX);
        let wire = client
            .reactors(&chat.0, timestamp, before, limit)
            .await
            .map_err(reactors_error)?;
        // The entries name almost everyone; the user cache fills only the rows they left blank.
        let nameless = wire
            .entries
            .iter()
            .filter(|e| blank(e.display_name.as_deref()))
            .map(|e| e.guid.clone());
        Users {
            client: &client,
            cache: &self.users,
        }
        .load(nameless.collect())
        .await?;
        let page = reactors_page(chat, timestamp, wire, &me, &self.users.lock().unwrap());
        // Counts only: no name, guid or chat id reaches the log.
        tracing::debug!(
            shown = page.reactors.len(),
            raw = page.raw,
            skipped = page.skipped,
            "reactors mapped"
        );
        Ok(page)
    }

    async fn create_private_chat(&self, user: &UserId) -> Result<Option<ChatId>, CreateError> {
        const KIND: &str = "create_private_chat";
        if let Err(error) = creation_guard(self.write_only.as_ref()) {
            tracing::warn!(kind = KIND, "creation blocked by BT_WRITE_ONLY_CHAT");
            return Err(CreateError::Failed(error));
        }
        let (client, _) = self.client().map_err(CreateError::Failed)?;
        // The kind and the outcome only: the person stays out of the log.
        tracing::info!(kind = KIND, "create");
        match client.create_private_chat(&user.0).await {
            Ok(created) => {
                tracing::info!(kind = KIND, named = created.is_some(), "created");
                Ok(created.map(ChatId))
            }
            Err(error) => Err(logged_creation_error(KIND, error)),
        }
    }

    async fn create_group_chat(
        &self,
        title: &str,
        users: &[UserId],
    ) -> Result<Option<ChatId>, CreateError> {
        const KIND: &str = "create_chat";
        if let Err(error) = creation_guard(self.write_only.as_ref()) {
            tracing::warn!(kind = KIND, "creation blocked by BT_WRITE_ONLY_CHAT");
            return Err(CreateError::Failed(error));
        }
        // The dialog never offers these; a caller that does is refused before anything is sent.
        group_request_check(title, users).map_err(CreateError::Failed)?;
        let (client, _) = self.client().map_err(CreateError::Failed)?;
        let guids: Vec<String> = users.iter().map(|u| u.0.clone()).collect();
        // The kind, the count and the outcome only: neither the title nor a person reaches the log.
        tracing::info!(kind = KIND, participants = guids.len(), "create");
        match client.create_chat(title, &guids).await {
            Ok(created) => {
                // A participant the server could not add does not fail the call: the group exists.
                tracing::info!(
                    kind = KIND,
                    named = created.chat.is_some(),
                    refused = ?created.refused,
                    "created"
                );
                Ok(created.chat.map(ChatId))
            }
            Err(error) => Err(logged_creation_error(KIND, error)),
        }
    }

    async fn create_channel(&self, title: &str) -> Result<Option<ChatId>, CreateError> {
        const KIND: &str = "create_chat";
        if let Err(error) = creation_guard(self.write_only.as_ref()) {
            tracing::warn!(kind = KIND, "creation blocked by BT_WRITE_ONLY_CHAT");
            return Err(CreateError::Failed(error));
        }
        // The dialog never offers these; a caller that does is refused before anything is sent.
        channel_request_check(title).map_err(CreateError::Failed)?;
        let (client, _) = self.client().map_err(CreateError::Failed)?;
        // The kind and the outcome only: the title stays out of the log.
        tracing::info!(kind = KIND, "create");
        match client.create_channel(title).await {
            Ok(created) => {
                tracing::info!(kind = KIND, named = created.chat.is_some(), "created");
                Ok(created.chat.map(ChatId))
            }
            Err(error) => Err(logged_creation_error(KIND, error)),
        }
    }

    async fn message_preview(
        &self,
        chat: &ChatId,
        timestamp: MessageTs,
    ) -> Result<Option<MessagePreview>, BackendError> {
        let (client, me) = self.client()?;
        // One row: the newest at or below `timestamp` (the bound is exclusive, hence + 1) is the
        // message when the server still has it.
        let page = client
            .history_page(&chat.0, Some(timestamp.saturating_add(1)), 1)
            .await
            .map_err(backend_error)?;
        let Some(found) = page.messages.into_iter().find(|m| m.timestamp == timestamp) else {
            return Ok(None);
        };
        Users {
            client: &client,
            cache: &self.users,
        }
        .load(authors(std::slice::from_ref(&found)))
        .await?;
        let users = self.users.lock().unwrap();
        Ok(Some(message_preview_of(&message(&found, &me, &users))))
    }

    async fn threads(&self) -> Result<ThreadList, BackendError> {
        let (client, me) = self.client()?;
        let (wire, skipped) = client.threads().await.map_err(backend_error)?;
        let mut listed = listed_threads(wire, skipped, &self.config.excluded_namespaces);
        let missing = threads_without_parent(&listed.rows);
        if !missing.is_empty() {
            // One read for every parent the list did not carry. A refused session ends the
            // read; any other failure leaves those rows without a parent and the list
            // incomplete (the next load asks again).
            match client.thread_parents(&missing).await {
                Ok((found, _)) => adopt_parents(&mut listed.rows, found),
                Err(ProtoError::SessionExpired) => return Err(BackendError::SessionExpired),
                Err(_) => {
                    listed.complete = false;
                    tracing::debug!(asked = missing.len(), "thread parents read failed");
                }
            }
        }
        let wanted: Vec<String> = (listed.rows.iter())
            .filter_map(|(row, _)| row.parent.as_ref()?.from.as_ref()?.guid.clone())
            .collect();
        Users {
            client: &client,
            cache: &self.users,
        }
        .load(wanted)
        .await?;
        let list = {
            let users = self.users.lock().unwrap();
            let known = self.known.lock().unwrap();
            thread_list(&listed, &me, &users, &known.titles)
        };
        tracing::debug!(
            rows = list.rows.len(),
            skipped,
            complete = list.complete,
            "threads"
        );
        Ok(list)
    }

    async fn follow_thread(&self, thread: &ThreadId, follow: bool) -> Result<(), BackendError> {
        let chat = ChatId(thread.0.clone());
        let kind = if follow {
            "thread_join"
        } else {
            "thread_leave"
        };
        if let Err(error) = write_guard(self.write_only.as_ref(), &chat) {
            tracing::warn!(kind, chat = %chat.0, "write blocked by BT_WRITE_ONLY_CHAT");
            return Err(error);
        }
        tracing::info!(kind, chat = %chat.0, "write");
        let (client, _) = self.client()?;
        let answer = if follow {
            client.join_thread(&thread.0).await
        } else {
            client.leave_thread(&thread.0).await
        };
        match answer {
            Ok(_) => Ok(()),
            Err(ManageError::NotSent(e) | ManageError::Rejected(e) | ManageError::Unknown(e)) => {
                Err(backend_error(e))
            }
        }
    }
}

/// The rows of a thread list answer that map to threads, and whether they are the whole list.
struct ListedThreads {
    rows: Vec<(WireThread, ThreadRef)>,
    complete: bool,
}

/// Keeps the rows with a thread id the model accepts whose parent chat is not in a hidden
/// namespace. Incomplete when the answer has [`THREAD_LIST_LIMIT`] entries or more (300 was the
/// size of every answer until one of 302, so it is no hard cap, but such a list is not known to
/// be whole and prunes nothing: stale rows of a deleted thread may stay), any entry was skipped by
/// the protocol layer, or a row had to be dropped for its id; a hidden-namespace row is no loss.
fn listed_threads(wire: Vec<WireThread>, skipped: usize, excluded: &[u32]) -> ListedThreads {
    let mut complete = skipped == 0 && wire.len() + skipped < THREAD_LIST_LIMIT;
    let mut rows = Vec::with_capacity(wire.len());
    for row in wire {
        let Some(parent) = parse_thread_id(&row.id) else {
            complete = false;
            continue;
        };
        let hidden = namespace_of(&parent.parent.0).is_some_and(|space| excluded.contains(&space));
        if !hidden {
            rows.push((row, parent));
        }
    }
    ListedThreads { rows, complete }
}

/// The ids of the rows whose list entry carried no parent message.
fn threads_without_parent(rows: &[(WireThread, ThreadRef)]) -> Vec<String> {
    (rows.iter())
        .filter(|(row, _)| row.parent.is_none())
        .map(|(row, _)| row.id.clone())
        .collect()
}

/// Gives each asked row the parent message of the lookup's answer for the same thread. The
/// thread state stays that of the list entry: the number of replies is never taken from an
/// answer whose shape is not observed live. A row the answer left out keeps no parent.
fn adopt_parents(rows: &mut [(WireThread, ThreadRef)], found: Vec<WireThread>) {
    let mut found: HashMap<String, WireMessage> = found
        .into_iter()
        .filter_map(|row| Some((row.id, row.parent?)))
        .collect();
    for (row, _) in rows.iter_mut().filter(|(row, _)| row.parent.is_none()) {
        row.parent = found.remove(&row.id);
    }
}

/// The title of a thread's parent chat when the chat list does not know the chat.
const UNTITLED_PARENT: &str = "Без названия";

/// The reply count is the larger of the entry's last number and the inline parent's thread
/// state; what the account has not seen is the difference, never below zero.
fn thread_list(
    listed: &ListedThreads,
    me: &str,
    users: &HashMap<String, WireUser>,
    titles: &HashMap<String, String>,
) -> ThreadList {
    let rows = (listed.rows.iter())
        .map(|(row, parent)| {
            let replies = row
                .parent_state
                .map_or(row.last_seq, |state| state.last_seq_no.max(row.last_seq));
            ThreadSummary {
                id: ThreadId(row.id.clone()),
                parent_chat: parent.parent.clone(),
                parent_chat_title: (titles.get(&parent.parent.0))
                    .map_or_else(|| UNTITLED_PARENT.to_owned(), Clone::clone),
                parent: row.parent.as_ref().map(|m| message(m, me, users)),
                replies: u32::try_from(replies.max(0)).unwrap_or(u32::MAX),
                unread: u32::try_from((replies - row.last_seen_seq).max(0)).unwrap_or(u32::MAX),
                last_ts: row.last_ts,
                last_seen_seq: row.last_seen_seq,
                muted: row.muted,
            }
        })
        .collect();
    ThreadList {
        rows,
        complete: listed.complete,
    }
}

/// A refused member list is not an error of the protocol but a fact about the account: say so
/// in words the panel can show, permanent because asking again cannot help.
fn members_error(error: ProtoError) -> BackendError {
    match error {
        ProtoError::Protocol(reason) if reason.contains(MEMBERS_REFUSED_CODE) => {
            BackendError::Rejected {
                reason: MEMBERS_UNAVAILABLE.into(),
                permanent: true,
            }
        }
        other => backend_error(other),
    }
}

/// A refused reactor list carries the server's reason (`ErrorInfo.Message`, e.g. "reactions are
/// anonymous" for a channel message) and the status code and name, as a permanent rejection the
/// list shows: «Сервер отказал: <reason> (status 4 ENTITY_NOT_FOUND)». A refusal without a reason
/// and every other failure keep the ordinary mapping.
fn reactors_error(error: ProtoError) -> BackendError {
    match error {
        ProtoError::Protocol(text) => match refusal_reason(&text) {
            Some(reason) => BackendError::Rejected {
                reason: format!(
                    "{REACTORS_REFUSED}: {reason} ({})",
                    without_refusal_reason(&text)
                ),
                permanent: true,
            },
            None => BackendError::Protocol(text),
        },
        other => backend_error(other),
    }
}

/// `NotSent` and `Rejected` mean nothing was created; `Unknown` means the chat may exist.
fn create_error(error: ManageError) -> CreateError {
    match error {
        ManageError::NotSent(e) | ManageError::Rejected(e) => CreateError::Failed(backend_error(e)),
        ManageError::Unknown(e) => CreateError::Unknown(e.to_string()),
    }
}

/// `create_error`, logging the kind and whether the chat may exist (never a person or a title).
fn logged_creation_error(kind: &str, error: ManageError) -> CreateError {
    let error = create_error(error);
    tracing::warn!(
        kind,
        unknown = matches!(error, CreateError::Unknown(_)),
        "creation did not succeed"
    );
    error
}

fn blank(text: Option<&str>) -> bool {
    text.is_none_or(|t| t.trim().is_empty())
}

/// Every member of a group or channel as far as the paging bound allows.
struct Listed {
    users: Vec<WireMember>,
    /// The bound was reached, or the server stopped advancing, with a full last page.
    partial: bool,
    /// Users the pages carried without a guid.
    skipped: usize,
}

/// Pages through `page(guid_offset)` until a page holds fewer than `MEMBER_PAGE` users: the
/// server sends no total and no "more" flag. A failing page fails the whole load, so a cut
/// list is never delivered as complete. A full page that adds nobody new (the server ignored
/// the offset) cannot be continued and counts as partial rather than looping.
async fn list_members<F, Fut>(mut page: F) -> Result<Listed, BackendError>
where
    F: FnMut(Option<String>) -> Fut,
    Fut: Future<Output = Result<WireMembers, BackendError>>,
{
    let mut listed = Listed {
        users: Vec::new(),
        partial: false,
        skipped: 0,
    };
    let mut seen = HashSet::new();
    let mut offset = None;
    for _ in 0..MEMBER_PAGE_BOUND {
        let reply = page(offset.take()).await?;
        listed.skipped += reply.skipped;
        let full = reply.users.len() + reply.skipped >= MEMBER_PAGE;
        let last = reply.users.last().map(|u| u.guid.clone());
        let before = listed.users.len();
        listed.users.extend(
            reply
                .users
                .into_iter()
                .filter(|u| seen.insert(u.guid.clone())),
        );
        if !full {
            return Ok(listed);
        }
        match last {
            Some(last) if listed.users.len() > before => offset = Some(last),
            _ => break,
        }
    }
    listed.partial = true;
    Ok(listed)
}

fn member(wire: &WireMember, me: &str, users: &HashMap<String, WireUser>) -> Member {
    let cached = users.get(&wire.guid);
    let name = wire
        .display_name
        .clone()
        .filter(|n| !blank(Some(n)))
        .or_else(|| cached?.display_name.clone());
    let avatar = wire.avatar_id.clone().or_else(|| cached?.avatar_id.clone());
    Member {
        user: UserId(wire.guid.clone()),
        name,
        avatar: avatar.map(|id| MediaRef {
            id,
            kind: MediaKind::Avatar,
        }),
        role: if wire.role == WireMemberRole::Admin {
            MemberRole::Admin
        } else {
            MemberRole::Member
        },
        me: wire.guid == me,
    }
}

/// The domain page of one `list_reactions` reply. `raw`, `skipped` and `oldest` pass through
/// from the wire untouched (the cursor must not depend on which entries could be shown);
/// `request` stays 0, the engine copies the caller's token in.
fn reactors_page(
    chat: &ChatId,
    timestamp: MessageTs,
    wire: WireReactors,
    me: &str,
    users: &HashMap<String, WireUser>,
) -> ReactorsPage {
    ReactorsPage {
        chat: chat.clone(),
        timestamp,
        request: 0,
        reactors: wire
            .entries
            .iter()
            .map(|e| reactor_row(e, me, users))
            .collect(),
        skipped: wire.skipped,
        raw: wire.raw,
        oldest: wire.oldest,
    }
}

/// The entry's own name (non-blank), else the cached user's, else none; the avatar the same way.
fn reactor_row(wire: &WireReactorEntry, me: &str, users: &HashMap<String, WireUser>) -> Reactor {
    let cached = users.get(&wire.guid);
    let name = wire
        .display_name
        .clone()
        .filter(|n| !blank(Some(n)))
        .or_else(|| cached?.display_name.clone().filter(|n| !blank(Some(n))));
    let avatar = wire.avatar_id.clone().or_else(|| cached?.avatar_id.clone());
    Reactor {
        user: UserId(wire.guid.clone()),
        name,
        avatar: avatar.map(|id| MediaRef {
            id,
            kind: MediaKind::Avatar,
        }),
        code: ReactionCode(wire.code),
        at: wire.timestamp,
        me: wire.guid == me,
    }
}

/// A private chat has no member list on the server: the partner is the chat row itself, with
/// the name and avatar the row carries. A row without a partner has nobody to show.
fn private_members(chat: &ChatSummary, me: &str) -> ChatMembers {
    let users = chat
        .partner
        .iter()
        .map(|partner| Member {
            user: partner.clone(),
            name: Some(chat.title.clone()),
            avatar: chat.avatar.clone(),
            role: MemberRole::Member,
            me: partner.0 == me,
        })
        .collect();
    ChatMembers {
        chat: chat.id.clone(),
        users,
        partial: false,
    }
}

/// `whoami` leaves the guid out only in odd replies; the session's own guid stands in.
fn profile_of(wire: WireProfile, me: &str) -> Profile {
    Profile {
        user: UserId(wire.guid.unwrap_or_else(|| me.to_owned())),
        name: wire.name,
        avatar: wire.avatar_id.map(|id| MediaRef {
            id,
            kind: MediaKind::Avatar,
        }),
        status_text: wire.status_text,
    }
}

/// One person's card; `me` is the session's own guid, which the server does not mark. Nothing is
/// derived: a line the record lacks stays `None`.
fn card_of(wire: WireUserCard, me: &str) -> UserCard {
    UserCard {
        me: wire.guid == me,
        user: UserId(wire.guid),
        name: wire.display_name,
        avatar: wire.avatar_id.map(|id| MediaRef {
            id,
            kind: MediaKind::Avatar,
        }),
        position: wire.position,
        department: wire.department,
        email: wire.email,
        nickname: wire.nickname,
        deleted: wire.deleted,
    }
}

/// How many of a card's lines are present, for the log.
fn card_fields(card: &UserCard) -> usize {
    [
        card.name.is_some(),
        card.avatar.is_some(),
        card.position.is_some(),
        card.department.is_some(),
        card.email.is_some(),
        card.nickname.is_some(),
    ]
    .into_iter()
    .filter(|present| *present)
    .count()
}

/// A fragment goes out as the `Quote` exactly as the user chose it; a whole-message reply names only
/// the original, so the server and the web client show a plain reply.
fn reply_ref(target: &ReplyTarget) -> ReplyRef {
    ReplyRef {
        timestamp: target.timestamp,
        quote: target.partial.then(|| target.text.clone()),
    }
}

fn send_request(
    chat: &ChatId,
    payload: &PayloadId,
    text: &str,
    reply_to: Option<&ReplyTarget>,
) -> WriteRequest {
    WriteRequest::SendText {
        chat: chat.0.clone(),
        payload_id: payload.0.clone(),
        text: text.to_owned(),
        reply: reply_to.map(reply_ref),
    }
}

/// An edit rewrites the whole message, so a reply repeats its target and an important message
/// its flag.
fn edit_request(
    chat: &ChatId,
    timestamp: MessageTs,
    text: &str,
    reply_to: Option<&ReplyTarget>,
    important: bool,
) -> WriteRequest {
    WriteRequest::Edit {
        chat: chat.0.clone(),
        timestamp,
        text: text.to_owned(),
        reply: reply_to.map(reply_ref),
        important,
    }
}

/// `None` removes the account's reaction; `Some` sets it (the server replaces the previous one).
fn reaction_request(
    chat: &ChatId,
    timestamp: MessageTs,
    target: Option<ReactionCode>,
) -> WriteRequest {
    let change = target.map_or(ReactionChange::Remove, |code| ReactionChange::Set(code.0));
    WriteRequest::Reaction {
        chat: chat.0.clone(),
        timestamp,
        change,
    }
}

/// The read report of one message: its own timestamp and sequence number, taken together.
fn seen_request(chat: &ChatId, timestamp: MessageTs, seq: i64) -> WriteRequest {
    WriteRequest::Seen {
        chat: chat.0.clone(),
        timestamp,
        seq_no: seq,
    }
}

/// Where the server stored the message of an accepted send, when its reply says so.
fn sent_message(committed: Committed) -> Option<SentMessage> {
    committed.message.map(|info| SentMessage {
        timestamp: info.timestamp_mcs,
        seq: info.seq_no,
    })
}

/// A `DUPLICATE` answer to a read report is a success, not a failure (measured: it is the reply to
/// a marker the server already holds, and to a timestamp-only one that moves nothing): it is
/// logged at `debug` with the chat and the two numbers of the report and nothing else. A
/// `FULLY_COMMITTED` answer logs nothing here.
fn note_seen_commit(committed: &Committed, chat: &ChatId, timestamp: MessageTs, seq: i64) {
    if committed.duplicate() {
        tracing::debug!(
            chat = %chat.0,
            timestamp,
            seq,
            "read marker answered DUPLICATE"
        );
    }
}

/// Resolves display names and avatars of users the wire left anonymous.
struct Users<'a> {
    client: &'a Client,
    cache: &'a Mutex<HashMap<String, WireUser>>,
}

impl Users<'_> {
    /// Names are cosmetic: a failed lookup leaves the fallbacks in place. Only session
    /// rejection is an error, because then nothing else will work either.
    async fn load(&self, guids: Vec<String>) -> Result<(), BackendError> {
        let guids = uncached_users(self.cache, guids);
        if guids.is_empty() {
            return Ok(());
        }
        absorb_users(self.cache, self.client.users(&guids).await)
    }
}

/// The guids of `guids` the cache does not know yet, sorted and without repeats.
fn uncached_users(cache: &Mutex<HashMap<String, WireUser>>, mut guids: Vec<String>) -> Vec<String> {
    {
        let cache = cache.lock().unwrap();
        guids.retain(|g| !cache.contains_key(g));
    }
    guids.sort();
    guids.dedup();
    guids
}

/// Files a lookup answer into the cache. Any failure but a rejected session leaves it as it was.
fn absorb_users(
    cache: &Mutex<HashMap<String, WireUser>>,
    found: Result<Vec<WireUser>, ProtoError>,
) -> Result<(), BackendError> {
    match found {
        Ok(found) => {
            cache
                .lock()
                .unwrap()
                .extend(found.into_iter().map(|u| (u.guid.clone(), u)));
            Ok(())
        }
        Err(ProtoError::SessionExpired) => Err(BackendError::SessionExpired),
        Err(_) => Ok(()),
    }
}

/// The chat list as the last `chat_list()` call returned it: what a search hit needs to point at
/// an existing chat. The search reply has no private-chat marker (private chats have no name),
/// so a person's chat can only come from here.
#[derive(Default)]
struct KnownChats {
    /// Partner guid to the private chat with that person.
    private: HashMap<String, ChatId>,
    /// Chat id to the title the list shows.
    titles: HashMap<String, String>,
}

impl KnownChats {
    /// Private chats by partner come from the summaries' `partner`, so the guid of a person's
    /// chat is derived once, in `summary()`.
    fn of(summaries: &[ChatSummary]) -> Self {
        let private = summaries
            .iter()
            .filter_map(|s| Some((s.partner.as_ref()?.0.clone(), s.id.clone())))
            .collect();
        let titles = summaries
            .iter()
            .map(|s| (s.id.0.clone(), s.title.clone()))
            .collect();
        Self { private, titles }
    }
}

/// Maps decoded search items to hits, at most `limit` per kind. A message hit has no chat title
/// on the wire: it comes from the loaded chat list, else from a chat hit of the same reply, else
/// it stays empty.
fn search_hits(
    items: &SearchItems,
    me: &str,
    users: &HashMap<String, WireUser>,
    known: &KnownChats,
    limit: usize,
) -> SearchHits {
    let avatar = |id: Option<String>| {
        id.map(|id| MediaRef {
            id,
            kind: MediaKind::Avatar,
        })
    };
    let chat_title = |id: &str| {
        let listed = known.titles.get(id);
        listed
            .or_else(|| items.chats.iter().find(|c| c.id == id)?.title.as_ref())
            .cloned()
    };
    SearchHits {
        chats: items
            .chats
            .iter()
            .take(limit)
            .map(|c| ChatHit {
                id: ChatId(c.id.clone()),
                kind: match c.kind {
                    WireChatKind::Private => ChatKind::Private,
                    WireChatKind::Group => ChatKind::Group,
                    WireChatKind::Channel => ChatKind::Channel,
                },
                title: c
                    .title
                    .clone()
                    .or_else(|| known.titles.get(&c.id).cloned())
                    .unwrap_or_else(|| "Без названия".into()),
                avatar: avatar(c.avatar_id.clone()),
            })
            .collect(),
        people: items
            .users
            .iter()
            .take(limit)
            .map(|u| {
                let cached = users.get(&u.guid);
                PersonHit {
                    user: UserId(u.guid.clone()),
                    name: u
                        .display_name
                        .clone()
                        .or_else(|| cached?.display_name.clone())
                        .unwrap_or_else(|| "Без названия".into()),
                    avatar: avatar(u.avatar_id.clone().or_else(|| cached?.avatar_id.clone())),
                    chat: known.private.get(&u.guid).cloned(),
                }
            })
            .collect(),
        messages: items
            .messages
            .iter()
            .take(limit)
            .map(|m| MessageHit {
                chat: ChatId(m.chat.clone()),
                chat_title: chat_title(&m.chat).unwrap_or_default(),
                timestamp: m.timestamp,
                author_name: list_author(m.from.as_ref(), me, users),
                text: body(&m.body).preview_text(),
            })
            .collect(),
    }
}

fn list_author(
    from: Option<&WireSender>,
    me: &str,
    users: &HashMap<String, WireUser>,
) -> Option<String> {
    if from.and_then(|sender| sender.guid.as_deref()) == Some(me) {
        Some("Вы".into())
    } else {
        sender_name(from, users)
    }
}

fn media_chunk(
    page: MediaPage,
    limit: u32,
    me: &str,
    users: &HashMap<String, WireUser>,
) -> MediaChunk {
    // Paging counts wire rows, including skipped ones, not the visible items.
    let next = page.next_pivot();
    let more = page.more(limit) && next.is_some();
    let items = page
        .items
        .into_iter()
        .filter_map(|item| match item {
            MediaItem::File(item) => Some(MediaListItem::File {
                timestamp: item.timestamp,
                author: list_author(item.from.as_ref(), me, users),
                media: MediaRef {
                    id: item.file.id,
                    kind: MediaKind::File,
                },
                name: item.file.name.unwrap_or_else(|| "Файл".into()),
                size: item.file.size.unwrap_or(0),
            }),
            MediaItem::Link(item) => {
                let mut address = item.address;
                const MAILTO: &str = "mailto:";
                if address
                    .get(..MAILTO.len())
                    .is_some_and(|prefix| prefix.eq_ignore_ascii_case(MAILTO))
                {
                    address.drain(..MAILTO.len());
                }
                Some(MediaListItem::Link {
                    timestamp: item.timestamp,
                    author: list_author(item.from.as_ref(), me, users),
                    address,
                    title: item.title,
                })
            }
            MediaItem::Message(message) => {
                let images = pictures_of(&message);
                (!images.is_empty()).then(|| MediaListItem::Picture {
                    timestamp: message.timestamp,
                    author: list_author(message.from.as_ref(), me, users),
                    pictures: images.iter().map(gallery_item).collect(),
                })
            }
        })
        .collect();
    MediaChunk { items, more, next }
}

fn authors(messages: &[WireMessage]) -> Vec<String> {
    messages
        .iter()
        .filter_map(|m| m.from.as_ref()?.guid.clone())
        .collect()
}

fn sender_name(from: Option<&WireSender>, users: &HashMap<String, WireUser>) -> Option<String> {
    let from = from?;
    from.display_name
        .clone()
        .or_else(|| users.get(from.guid.as_ref()?)?.display_name.clone())
}

fn sender_avatar(from: Option<&WireSender>, users: &HashMap<String, WireUser>) -> Option<MediaRef> {
    let from = from?;
    let id = from
        .avatar_id
        .clone()
        .or_else(|| users.get(from.guid.as_ref()?)?.avatar_id.clone())?;
    Some(MediaRef {
        id,
        kind: MediaKind::Avatar,
    })
}

pub(crate) fn summary(chat: &WireChat, me: &str, users: &HashMap<String, WireUser>) -> ChatSummary {
    let partner = chat.partner_guid.as_ref().and_then(|g| users.get(g));
    // A private chat is named by the registry's record of the partner (what the card, the member
    // lists and the authors show); the name the server put on the entry is the fallback. A chat
    // without a partner keeps the entry's name.
    let title = partner
        .and_then(|p| p.display_name.clone())
        .filter(|name| !blank(Some(name)))
        .or_else(|| chat.title.clone())
        .unwrap_or_else(|| "Без названия".into());
    let avatar = chat
        .avatar_id
        .clone()
        .or_else(|| partner.and_then(|p| p.avatar_id.clone()))
        .map(|id| MediaRef {
            id,
            kind: MediaKind::Avatar,
        });
    let last_message = chat
        .last_message
        .as_ref()
        .map(|m| message_preview_of(&message(m, me, users)));
    ChatSummary {
        id: ChatId(chat.id.clone()),
        kind: match chat.kind {
            WireChatKind::Private => ChatKind::Private,
            WireChatKind::Group => ChatKind::Group,
            WireChatKind::Channel => ChatKind::Channel,
        },
        title,
        avatar,
        last_message,
        unread: chat.unread,
        muted: chat.muted,
        pinned_rank: None,
        partner: chat.partner_guid.clone().map(UserId),
        // The preview of a pinned message is resolved by the engine, for the open chat only.
        pinned_message: chat.pinned.map(|timestamp| PinnedMessage {
            timestamp,
            preview: None,
        }),
        // Also without a pin: an unpin snapshot keeps its action time for arbitration.
        pin_action_ts: chat.pin_action_ts,
        description: chat.description.clone(),
        rights: chat
            .rights
            .map_or_else(ChatRights::default, |rights| ChatRights {
                edit: rights.change && chat.kind == WireChatKind::Group,
                leave: rights.leave && chat.kind != WireChatKind::Private,
            }), // Seen in groups only; what a personal meeting's address opens is not known.
        meeting: (chat.kind != WireChatKind::Private)
            .then(|| MeetingLink::parse(chat.meeting.as_deref()?))
            .flatten(),
    }
}

/// The one-line preview of a message as the chat row and the pinned bar show it.
fn message_preview_of(message: &Message) -> MessagePreview {
    MessagePreview {
        author: if message.outgoing {
            Some("Вы".into())
        } else {
            message.author_name.clone()
        },
        text: message.body.preview_text(),
        timestamp: message.timestamp,
    }
}

/// A `Pin` push as a live update; `at` is the server's timestamp of the action when it has one.
fn pin_changed(chat: String, pinned: Option<MessageTs>, at: Option<i64>) -> LiveEvent {
    LiveEvent::PinChanged {
        chat: ChatId(chat),
        pinned,
        at,
    }
}

/// The extensions (lower case) a file name may carry to be a video: the only ones whose copy is
/// handed to the system player (D8). Applied to the name here (the card's look) and to the
/// actual path in `Player::open_video` (the guarantee).
pub(crate) const VIDEO_EXTENSIONS: [&str; 2] = ["mp4", "mov"];

/// Whether the last extension of `name` is in [`VIDEO_EXTENSIONS`], case-insensitive. No
/// extension, or an extension of a double-extension name (`a.mp4.command`), is not a video.
pub(crate) fn is_video_name(name: &str) -> bool {
    std::path::Path::new(name)
        .extension()
        .and_then(std::ffi::OsStr::to_str)
        .is_some_and(|ext| {
            VIDEO_EXTENSIONS
                .iter()
                .any(|video| ext.eq_ignore_ascii_case(video))
        })
}

/// A `MiscFile` as a message body: a video when its name passes [`is_video_name`] (the hint, when
/// there is one, gives the size of the picture and the duration; a zero duration is `None`),
/// otherwise a file card, hint or not.
fn file_body(file: &WireFile, hint: Option<(u32, u32, u64)>) -> MessageBody {
    let media = MediaRef {
        id: file.id.clone(),
        kind: MediaKind::File,
    };
    let size = file.size.unwrap_or(0);
    match &file.name {
        Some(name) if is_video_name(name) => {
            let (width, height, duration) = hint.unwrap_or_default();
            MessageBody::Video {
                media,
                name: name.clone(),
                size,
                width,
                height,
                duration_ms: Some(duration).filter(|&ms| ms > 0),
            }
        }
        name => MessageBody::File {
            media,
            name: name.clone().unwrap_or_else(|| "Файл".into()),
            size,
        },
    }
}

fn call_outcome(reason: Option<i64>) -> CallOutcome {
    match reason {
        Some(0) => CallOutcome::Declined,
        Some(1) => CallOutcome::Canceled,
        Some(2 | 4 | 5) => CallOutcome::Completed,
        Some(3) => CallOutcome::Missed,
        _ => CallOutcome::Unknown,
    }
}

fn body(wire: &WireBody) -> MessageBody {
    match wire {
        WireBody::Text(text) => MessageBody::Text(text.clone()),
        WireBody::Image(image) => image_body(image, None),
        WireBody::Gallery { items, text } if items.is_empty() => {
            MessageBody::Text(text.clone().unwrap_or_default())
        }
        WireBody::Gallery { items, text } => MessageBody::Gallery {
            items: items.iter().map(gallery_item).collect(),
            caption: text.clone(),
        },
        WireBody::File(file) => file_body(file, None),
        WireBody::Video(video) => file_body(
            &video.file,
            Some((video.width, video.height, video.duration_ms)),
        ),
        WireBody::Voice {
            file,
            duration,
            waveform,
        } => MessageBody::Voice {
            media: MediaRef {
                id: file.id.clone(),
                kind: MediaKind::File,
            },
            // `Voice.Duration` is already milliseconds (R3).
            duration_ms: *duration,
            size: file.size.unwrap_or(0),
            name: file.name.clone(),
            waveform: waveform.clone(),
        },
        WireBody::Call(call) => MessageBody::Call(match call {
            WireCall::Personal {
                reason,
                video,
                duration_secs,
            } => CallEntry::Personal {
                outcome: call_outcome(*reason),
                video: *video,
                duration_secs: *duration_secs,
            },
            WireCall::GroupStarted => CallEntry::Group(GroupCall::Started),
            WireCall::GroupEnded => CallEntry::Group(GroupCall::Ended),
        }),
        WireBody::Sticker { .. } => MessageBody::Unsupported("Стикер".into()),
        WireBody::Poll { title } => MessageBody::Unsupported(format!("Опрос: {title}")),
        WireBody::System {
            text: Some(text), ..
        } => MessageBody::Text(text.clone()),
        WireBody::System { kind, text: None } => MessageBody::Unsupported(kind.clone()),
        WireBody::Deleted => MessageBody::Deleted,
        WireBody::Empty => MessageBody::Text(String::new()),
        WireBody::Other(kind) => MessageBody::Unsupported(kind.clone()),
    }
}

fn thumbnail_ref(image: &yandex_proto::wire::WireImage) -> MediaRef {
    MediaRef {
        id: image.file.id.clone(),
        kind: MediaKind::Thumbnail,
    }
}

fn gallery_item(image: &yandex_proto::wire::WireImage) -> GalleryItem {
    GalleryItem {
        media: thumbnail_ref(image),
        width: image.width,
        height: image.height,
        name: image.file.name.clone(),
    }
}

fn image_body(image: &yandex_proto::wire::WireImage, caption: Option<String>) -> MessageBody {
    MessageBody::Image {
        media: thumbnail_ref(image),
        width: image.width,
        height: image.height,
        caption,
        name: image.file.name.clone(),
    }
}

fn is_own(wire: &WireMessage, me: &str) -> bool {
    wire.from.as_ref().and_then(|f| f.guid.as_deref()) == Some(me)
}

/// `PayloadId`s of the account's own messages: a send that reached the server shows up here
/// even when its confirmation and echo were lost.
fn own_payloads(messages: &[WireMessage], me: &str) -> Vec<PayloadId> {
    messages
        .iter()
        .filter(|m| is_own(m, me))
        .filter_map(|m| m.payload_id.clone().map(PayloadId))
        .collect()
}

/// The account's reaction according to `RecentUserReactions`: the newest entry of the account.
/// The server truncates the list, so `None` means "not seen", not "none".
fn recent_own(reactions: &WireReactions, me: &str) -> Option<ReactionCode> {
    let own = reactions
        .recent
        .iter()
        .filter(|r| r.user.as_deref() == Some(me));
    own.max_by_key(|r| r.timestamp)
        .map(|r| ReactionCode(r.code))
}

fn reaction_counts(reactions: &WireReactions) -> Vec<ReactionCount> {
    reactions
        .counts
        .iter()
        .map(|c| ReactionCount {
            code: ReactionCode(c.code),
            count: c.count,
        })
        .collect()
}

/// Reaction state of a history row or push: counts and version one to one, `mine` from the
/// newest recent entry of the account.
fn message_reactions(wire: &WireReactions, me: &str) -> Reactions {
    Reactions {
        counts: reaction_counts(wire),
        mine: recent_own(wire, me),
        version: wire.version,
    }
}

/// A `Reaction` push as a live update. The actor tells the account's own reaction when it is the
/// account (`Remove` clears it, `Replace` sets the pushed type); otherwise the recent list may
/// still name it; otherwise the event does not say (`None`).
fn reactions_changed(
    chat: String,
    timestamp: MessageTs,
    actor: Option<&str>,
    action: Option<ReactionAction>,
    code: Option<i64>,
    reactions: &WireReactions,
    me: &str,
) -> LiveEvent {
    let from_actor = match (actor == Some(me), action, code) {
        (true, Some(ReactionAction::Remove), _) => Some(None),
        (true, Some(ReactionAction::Replace), Some(code)) => Some(Some(ReactionCode(code))),
        _ => None,
    };
    let mine = from_actor.or_else(|| recent_own(reactions, me).map(Some));
    let update = ReactionsUpdate {
        counts: reaction_counts(reactions),
        version: reactions.version,
        mine,
    };
    LiveEvent::ReactionsChanged {
        chat: ChatId(chat),
        timestamp,
        update,
    }
}

fn message(wire: &WireMessage, me: &str, users: &HashMap<String, WireUser>) -> Message {
    let from = wire.from.as_ref();
    let mut message = Message {
        chat: ChatId(wire.chat.clone()),
        timestamp: wire.timestamp,
        author: UserId(from.and_then(|f| f.guid.clone()).unwrap_or_default()),
        author_name: sender_name(from, users),
        author_avatar: sender_avatar(from, users),
        outgoing: is_own(wire, me),
        body: body(&wire.body),
        edited: wire.edited,
        reply_to: None,
        forwarded_from: None,
        delivery: Delivery::Sent,
        reactions: wire
            .reactions
            .as_ref()
            .map(|r| message_reactions(r, me))
            .unwrap_or_default(),
        important: wire.important,
        seq: wire.seq_no,
        thread: (wire.thread_state)
            .filter(|state| state.last_seq_no > 0)
            .map(|state| ThreadBrief {
                replies: u32::try_from(state.last_seq_no).unwrap_or(u32::MAX),
                last_ts: state.last_ts_mcs,
            }),
    };
    match &wire.relation {
        Relation::None => {}
        Relation::Reply {
            quote,
            reference,
            original,
        } => {
            let original_body = original.as_ref().map(|o| body(&o.body));
            // A forward with a comment parses as a reply to its original, which lives in another
            // chat. An edit would rebuild the reference with this chat's id, so such a quote gets
            // no target timestamp: it stays visible, and core refuses to edit the message.
            let mut source_chats = reference
                .iter()
                .filter_map(|r| r.chat.as_ref())
                .chain(original.iter().filter_map(|o| o.chat.as_ref()));
            let cross_chat = source_chats.any(|chat| *chat != wire.chat);
            let timestamp = reference
                .as_ref()
                .and_then(|r| r.timestamp)
                .or(original.as_ref().and_then(|o| o.timestamp));
            // No quote, an empty one or a blank one is a whole-message reply: the original's preview
            // is shown. Any other quote is shown as it came and is a fragment unless it is the
            // original (D9); a quote whose original is unknown stays a fragment so an edit repeats it.
            let (text, partial) = match quote.as_deref().filter(|q| !q.trim().is_empty()) {
                None => (
                    original_body
                        .as_ref()
                        .map(MessageBody::preview_text)
                        .unwrap_or_default(),
                    false,
                ),
                Some(quote) => (
                    quote.to_owned(),
                    original_body
                        .as_ref()
                        .is_none_or(|b| is_fragment(body_text(b).unwrap_or_default(), quote)),
                ),
            };
            message.reply_to = Some(ReplyQuote {
                author: original
                    .as_ref()
                    .and_then(|o| sender_name(o.from.as_ref(), users)),
                text,
                timestamp: timestamp.filter(|_| !cross_chat),
                partial,
            });
        }
        Relation::Forward { originals } => {
            if let Some(first) = originals.first() {
                message.forwarded_from = Some(
                    sender_name(first.from.as_ref(), users).unwrap_or_else(|| "Неизвестный".into()),
                );
                if wire.body == WireBody::Empty {
                    message.body = body(&first.body);
                }
            }
        }
    }
    message
}

/// An own message that is new and carries the sender's `PayloadId` is the echo of a send, from
/// this or another client. Edits keep the `PayloadId` but are plain updates, and so is everything
/// other people write.
fn upserted(wire: &WireMessage, me: &str, users: &HashMap<String, WireUser>) -> LiveEvent {
    let message = message(wire, me, users);
    match &wire.payload_id {
        Some(payload) if message.outgoing && !wire.edited => LiveEvent::Echo {
            payload: PayloadId(payload.clone()),
            message,
        },
        _ => LiveEvent::MessageUpserted(message),
    }
}

/// The user's own typing on another device is not shown to the user.
fn typing_event(
    chat: String,
    user: String,
    name: Option<String>,
    timeout_secs: Option<u32>,
    me: &str,
    users: &HashMap<String, WireUser>,
) -> Option<LiveEvent> {
    if user == me {
        return None;
    }
    let name = name.or_else(|| users.get(&user)?.display_name.clone());
    let timeout = timeout_secs
        .filter(|s| *s > 0)
        .map_or(TYPING_LIFETIME, |s| Duration::from_secs(s.into()));
    Some(LiveEvent::Typing {
        chat: ChatId(chat),
        user: UserId(user),
        name,
        timeout,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;
    use yandex_proto::frame::{IncomingFrame, RequestFrame};
    use yandex_proto::search::{WireSearchChat, WireSearchMessage, WireSearchUser};
    use yandex_proto::wire::{
        WireForwarded, WireReactionCount, WireReactor, WireRef, WireThreadState,
    };
    use yandex_proto::xiva::{ConnectError, Connector, Socket, SocketEvent, Target};

    fn wire(body: WireBody, relation: Relation, from: &str) -> WireMessage {
        WireMessage {
            chat: "0/0/a".into(),
            timestamp: 10,
            seq_no: None,
            version: None,
            payload_id: None,
            from: Some(WireSender {
                guid: Some(from.into()),
                display_name: None,
                avatar_id: None,
            }),
            body,
            edited: false,
            important: false,
            relation,
            reactions: None,
            thread_state: None,
            raw: serde_json::Value::Null,
        }
    }

    fn user(guid: &str, name: &str) -> (String, WireUser) {
        (
            guid.into(),
            WireUser {
                guid: guid.into(),
                display_name: Some(name.into()),
                avatar_id: Some(format!("av-{guid}")),
                uid: None,
            },
        )
    }

    /// The `yandexuid` cookie is what a push needs for its `LogData`.
    fn test_session() -> Session {
        Session {
            cookies: vec![yandex_proto::session::SessionCookie {
                name: "yandexuid".into(),
                value: "uid-test".into(),
                domain: ".yandex.ru".into(),
                path: "/".into(),
                expires_unix: None,
                secure: true,
                http_only: false,
            }],
            identity: yandex_proto::session::Identity {
                uid: None,
                guid: "me".into(),
                display_name: None,
            },
        }
    }

    #[test]
    fn write_only_chat_blocks_writes_to_every_other_chat() {
        let allowed = ChatId("self".into());
        assert_eq!(write_guard(Some(&allowed), &allowed), Ok(()));
        assert!(matches!(
            write_guard(Some(&allowed), &ChatId("0/0/other".into())),
            Err(BackendError::Rejected {
                permanent: true,
                ..
            })
        ));
        assert_eq!(write_guard(None, &ChatId("0/0/other".into())), Ok(()));
    }

    #[test]
    fn write_only_chat_must_name_a_chat_when_set() {
        assert_eq!(parse_write_only(None), Ok(None));
        assert_eq!(
            parse_write_only(Some("self".into())),
            Ok(Some(ChatId("self".into())))
        );
        assert!(parse_write_only(Some(" ".into())).is_err());
    }

    #[tokio::test]
    async fn a_blocked_write_never_reaches_the_connection() {
        let backend = YandexBackend::new(test_session(), Some(ChatId("self".into())));
        // Unbootstrapped: anything that got past the guard would fail with "not bootstrapped".
        assert!(matches!(
            backend.mark_seen(&ChatId("0/0/other".into()), 1, 2).await,
            Err(BackendError::Rejected {
                permanent: true,
                ..
            })
        ));
        assert!(matches!(
            backend.mark_seen(&ChatId("self".into()), 1, 2).await,
            Err(BackendError::Protocol(_))
        ));
    }

    #[tokio::test]
    async fn fetch_media_refuses_an_original_before_touching_the_connection() {
        let backend = YandexBackend::new(test_session(), None);
        // Unbootstrapped: only the kind check can produce a message about `download`.
        let file = MediaRef {
            id: "b/1".into(),
            kind: MediaKind::File,
        };
        let Err(BackendError::Protocol(message)) = backend.fetch_media(&file).await else {
            panic!("file must be refused")
        };
        assert!(message.contains("download"), "{message}");
        let mut sink = Vec::new();
        let thumb = MediaRef {
            id: "b/1".into(),
            kind: MediaKind::Thumbnail,
        };
        let Err(BackendError::Protocol(message)) =
            backend.download(&thumb, &mut sink, &|_, _| {}).await
        else {
            panic!("a thumbnail is not an original")
        };
        assert!(message.contains("originals"), "{message}");
        assert!(sink.is_empty());
    }

    #[test]
    fn maps_author_from_users_and_marks_own_messages() {
        let users = HashMap::from([user("u1", "Ann")]);
        let theirs = message(
            &wire(WireBody::Text("hi".into()), Relation::None, "u1"),
            "me",
            &users,
        );
        assert_eq!(
            (theirs.author_name.as_deref(), theirs.outgoing),
            (Some("Ann"), false)
        );
        assert_eq!(
            theirs.author_avatar,
            Some(MediaRef {
                id: "av-u1".into(),
                kind: MediaKind::Avatar
            })
        );
        assert!(
            message(
                &wire(WireBody::Text("x".into()), Relation::None, "me"),
                "me",
                &users
            )
            .outgoing
        );
    }

    #[test]
    fn the_message_carries_the_seq_of_its_wire_row() {
        let mut row = wire(WireBody::Text("hi".into()), Relation::None, "u1");
        row.timestamp = 41;
        row.seq_no = Some(7);
        let m = message(&row, "me", &HashMap::new());
        assert_eq!((m.timestamp, m.seq), (41, Some(7)));
        row.seq_no = None;
        assert_eq!(message(&row, "me", &HashMap::new()).seq, None);
    }

    #[test]
    fn the_message_carries_a_thread_only_when_its_wire_row_counts_replies() {
        let mut row = wire(WireBody::Text("hi".into()), Relation::None, "u1");
        let thread = |row: &WireMessage| message(row, "me", &HashMap::new()).thread;
        assert_eq!(thread(&row), None);
        for (last_seq_no, expected) in [
            (3, Some(3)),
            (0, None),
            (-1, None),
            (i64::MAX, Some(u32::MAX)),
        ] {
            row.thread_state = Some(WireThreadState {
                last_seq_no,
                last_ts_mcs: 77,
            });
            let expected = expected.map(|replies| ThreadBrief {
                replies,
                last_ts: 77,
            });
            assert_eq!(thread(&row), expected, "{last_seq_no}");
        }
    }

    #[test]
    fn mark_seen_puts_the_seq_and_the_timestamp_of_one_message_on_the_wire() {
        // The JSON of this request is pinned in `write.rs`; here: both numbers are the message's.
        assert_eq!(
            seen_request(&ChatId("0/0/a".into()), 41, 7),
            WriteRequest::Seen {
                chat: "0/0/a".into(),
                timestamp: 41,
                seq_no: 7
            }
        );
    }

    #[test]
    fn forward_without_comment_shows_the_original() {
        let users = HashMap::from([user("u2", "Bob")]);
        let original = WireForwarded {
            chat: None,
            timestamp: Some(5),
            from: Some(WireSender {
                guid: Some("u2".into()),
                display_name: None,
                avatar_id: None,
            }),
            body: WireBody::Text("orig".into()),
        };
        let m = message(
            &wire(
                WireBody::Empty,
                Relation::Forward {
                    originals: vec![original],
                },
                "u1",
            ),
            "me",
            &users,
        );
        assert_eq!(
            (m.forwarded_from.as_deref(), m.body),
            (Some("Bob"), MessageBody::Text("orig".into()))
        );
    }

    #[test]
    fn reply_prefers_quote_and_falls_back_to_original() {
        let users = HashMap::new();
        let original = WireForwarded {
            chat: None,
            timestamp: Some(5),
            from: None,
            body: WireBody::Text("orig".into()),
        };
        let quoted = Relation::Reply {
            quote: Some("q".into()),
            reference: None,
            original: Some(original.clone()),
        };
        assert_eq!(
            message(
                &wire(WireBody::Text("a".into()), quoted, "u1"),
                "me",
                &users
            )
            .reply_to
            .unwrap()
            .text,
            "q"
        );
        let plain = Relation::Reply {
            quote: None,
            reference: None,
            original: Some(original),
        };
        let reply = message(&wire(WireBody::Text("a".into()), plain, "u1"), "me", &users)
            .reply_to
            .unwrap();
        assert_eq!((reply.text.as_str(), reply.timestamp), ("orig", Some(5)));
    }

    /// The reply of `quote` to an original with `original_body` (`None`: the original is unknown).
    fn reply_of(quote: Option<&str>, original_body: Option<WireBody>) -> ReplyQuote {
        let relation = Relation::Reply {
            quote: quote.map(Into::into),
            reference: None,
            original: original_body.map(|body| WireForwarded {
                chat: None,
                timestamp: Some(5),
                from: None,
                body,
            }),
        };
        message(
            &wire(WireBody::Text("a".into()), relation, "u1"),
            "me",
            &HashMap::new(),
        )
        .reply_to
        .unwrap()
    }

    fn text_of(text: &str) -> Option<WireBody> {
        Some(WireBody::Text(text.into()))
    }

    fn long_text(chars: usize) -> String {
        (0..chars)
            .map(|i| char::from(b'a' + (i % 26) as u8))
            .collect()
    }

    fn target_of(reply: &ReplyQuote) -> ReplyTarget {
        ReplyTarget {
            timestamp: 5,
            author: reply.author.clone(),
            text: reply.text.clone(),
            partial: reply.partial,
        }
    }

    /// Neither an edit nor a send of this reply writes a style key.
    fn assert_no_quote_written(reply: &ReplyQuote) {
        let target = target_of(reply);
        let chat = ChatId("0/0/a".into());
        let WriteRequest::Edit { reply: edit, .. } =
            edit_request(&chat, 9, "new", Some(&target), false)
        else {
            panic!("not an edit")
        };
        assert_eq!(edit.unwrap().quote, None);
        let WriteRequest::SendText { reply: send, .. } =
            send_request(&chat, &PayloadId("p".into()), "new", Some(&target))
        else {
            panic!("not a send")
        };
        assert_eq!(send.unwrap().quote, None);
    }

    #[test]
    fn a_quote_equal_to_its_original_is_a_whole_message_reply() {
        let reply = reply_of(Some("plain text"), text_of("plain text"));
        assert_eq!((reply.text.as_str(), reply.partial), ("plain text", false));
        let whole = long_text(299);
        let reply = reply_of(Some(&whole), text_of(&whole));
        assert!(!reply.partial, "the whole 299-character original");
        assert_no_quote_written(&reply);
    }

    #[test]
    fn a_blank_quote_shows_the_original_and_is_whole() {
        for quote in [None, Some(""), Some("   "), Some("\n")] {
            let reply = reply_of(quote, text_of("orig"));
            assert_eq!(
                (reply.text.as_str(), reply.partial),
                ("orig", false),
                "{quote:?}"
            );
            assert_no_quote_written(&reply);
        }
    }

    #[test]
    fn a_fragment_quote_is_partial_and_keeps_its_text_as_received() {
        let original = long_text(300);
        let most: String = original.chars().take(250).collect();
        let fragments = [
            ("a middle word", "hello brave world", "brave"),
            ("a shorter beginning", "hello world", "hello"),
            ("a multi-line quote", "one\ntwo\nthree", "one\ntwo"),
            ("a padded quote", "hello world", "  world \n"),
            ("re-emitted marks", "**bold words**", "**words**"),
            ("250 of 300 characters", original.as_str(), most.as_str()),
        ];
        for (what, original, quote) in fragments {
            let reply = reply_of(Some(quote), text_of(original));
            assert_eq!(
                (reply.text.as_str(), reply.partial),
                (quote, true),
                "{what}"
            );
        }
    }

    #[test]
    fn an_old_200_cut_reply_is_whole() {
        let original = long_text(300);
        let cut: String = original.chars().take(200).collect();
        let reply = reply_of(Some(&cut), text_of(&original));
        assert!(!reply.partial);
        assert_eq!(reply.text, cut);
    }

    #[test]
    fn a_quote_of_a_gallery_is_judged_against_its_caption() {
        let gallery = |caption: &str| {
            let image = |id: &str| yandex_proto::wire::WireImage {
                file: WireFile {
                    id: id.into(),
                    name: None,
                    size: None,
                },
                width: 4,
                height: 3,
                animated: false,
            };
            Some(WireBody::Gallery {
                items: vec![image("b/1"), image("b/2")],
                text: Some(caption.into()),
            })
        };
        assert!(!reply_of(Some("caption"), gallery("caption")).partial);
        assert!(reply_of(Some("cap"), gallery("caption")).partial);
    }

    #[test]
    fn a_quote_with_a_deleted_or_missing_original_is_partial_and_an_edit_repeats_it() {
        for original in [None, Some(WireBody::Deleted), Some(WireBody::Empty)] {
            let reply = reply_of(Some("kept words"), original);
            assert!(reply.partial);
            let chat = ChatId("0/0/a".into());
            let WriteRequest::Edit { reply: edit, .. } =
                edit_request(&chat, 9, "new", Some(&target_of(&reply)), false)
            else {
                panic!("not an edit")
            };
            assert_eq!(edit.unwrap().quote.as_deref(), Some("kept words"));
        }
    }

    #[test]
    fn a_reply_with_no_quote_is_whole_and_writes_none() {
        let reply = reply_of(None, text_of("orig"));
        assert!(!reply.partial);
        assert_no_quote_written(&reply);
    }

    #[test]
    fn a_send_writes_a_quote_only_for_a_partial_target_and_never_cuts_it() {
        let chat = ChatId("0/0/a".into());
        let payload = PayloadId("p-1".into());
        let long_quote = long_text(300);
        let target = |partial: bool| ReplyTarget {
            timestamp: 7,
            author: None,
            text: long_quote.clone(),
            partial,
        };
        assert_eq!(
            send_request(&chat, &payload, "answer", Some(&target(false))),
            WriteRequest::SendText {
                chat: "0/0/a".into(),
                payload_id: "p-1".into(),
                text: "answer".into(),
                reply: Some(ReplyRef {
                    timestamp: 7,
                    quote: None
                }),
            }
        );
        assert_eq!(
            send_request(&chat, &payload, "answer", Some(&target(true))),
            WriteRequest::SendText {
                chat: "0/0/a".into(),
                payload_id: "p-1".into(),
                text: "answer".into(),
                reply: Some(ReplyRef {
                    timestamp: 7,
                    quote: Some(long_quote.clone())
                }),
            }
        );
    }

    #[test]
    fn an_edit_of_a_fragment_reply_repeats_the_quote_byte_for_byte() {
        let reply = reply_of(
            Some("\n  padded \r\nfragment "),
            text_of("a padded fragment"),
        );
        assert!(reply.partial);
        let chat = ChatId("0/0/a".into());
        let WriteRequest::Edit { reply: edit, .. } =
            edit_request(&chat, 9, "new", Some(&target_of(&reply)), false)
        else {
            panic!("not an edit")
        };
        assert_eq!(
            edit.unwrap().quote.as_deref(),
            Some("\n  padded \r\nfragment ")
        );
    }

    #[test]
    fn a_reply_keeps_its_timestamp_only_when_the_original_is_in_the_same_chat() {
        let users = HashMap::new();
        let reply = |reference_chat: Option<&str>, original_chat: Option<&str>| {
            let original = WireForwarded {
                chat: original_chat.map(Into::into),
                timestamp: Some(5),
                from: None,
                body: WireBody::Text("orig".into()),
            };
            let reference = WireRef {
                chat: reference_chat.map(Into::into),
                timestamp: Some(5),
            };
            let relation = Relation::Reply {
                quote: None,
                reference: Some(reference),
                original: Some(original),
            };
            message(
                &wire(WireBody::Text("comment".into()), relation, "me"),
                "me",
                &users,
            )
            .reply_to
            .unwrap()
        };
        let same = reply(Some("0/0/a"), Some("0/0/a"));
        assert_eq!((same.text.as_str(), same.timestamp), ("orig", Some(5)));
        // A forward with a comment parses as a reply whose original lives in another chat: the
        // quote stays visible, but an edit could not rebuild its reference, so it has no target.
        for (reference_chat, original_chat) in [
            (Some("0/0/other"), Some("0/0/other")),
            (Some("0/0/other"), None),
            (None, Some("0/0/other")),
        ] {
            let cross = reply(reference_chat, original_chat);
            assert_eq!(
                (cross.text.as_str(), cross.timestamp),
                ("orig", None),
                "{reference_chat:?} {original_chat:?}"
            );
        }
    }

    #[test]
    fn commit_refusals_become_rejections_that_keep_their_permanence() {
        let refusal = |status, name, permanent| {
            backend_error(ProtoError::Commit {
                status,
                name,
                permanent,
            })
        };
        assert_eq!(
            refusal(15, "NO_PERMISSION", true),
            BackendError::Rejected {
                reason: "NO_PERMISSION (15)".into(),
                permanent: true
            }
        );
        assert_eq!(
            refusal(18, "THROTTLED", false),
            BackendError::Rejected {
                reason: "THROTTLED (18)".into(),
                permanent: false
            }
        );
        assert_eq!(
            backend_error(ProtoError::SessionExpired),
            BackendError::SessionExpired
        );
        assert_eq!(backend_error(ProtoError::NotFound), BackendError::NotFound);
    }

    #[test]
    fn own_new_message_with_a_payload_id_is_an_echo_everything_else_an_upsert() {
        let users = HashMap::new();
        let mut own = wire(WireBody::Text("hi".into()), Relation::None, "me");
        own.payload_id = Some("p-1".into());
        let LiveEvent::Echo { payload, message } = upserted(&own, "me", &users) else {
            panic!("echo")
        };
        assert_eq!((payload, message.outgoing), (PayloadId("p-1".into()), true));

        // An edit keeps the payload id but changes an existing message.
        let mut edit = own.clone();
        edit.edited = true;
        assert!(matches!(
            upserted(&edit, "me", &users),
            LiveEvent::MessageUpserted(_)
        ));
        // A message without a payload id, and one from somebody else, are plain upserts.
        let mut bare = own.clone();
        bare.payload_id = None;
        assert!(matches!(
            upserted(&bare, "me", &users),
            LiveEvent::MessageUpserted(_)
        ));
        let mut theirs = wire(WireBody::Text("hi".into()), Relation::None, "u1");
        theirs.payload_id = Some("p-2".into());
        assert!(matches!(
            upserted(&theirs, "me", &users),
            LiveEvent::MessageUpserted(_)
        ));
    }

    #[test]
    fn edit_repeats_the_reply_target_and_the_flag_and_a_plain_edit_has_none() {
        let chat = ChatId("0/0/a".into());
        let target = ReplyTarget {
            timestamp: 7,
            author: Some("Ann".into()),
            text: "orig".into(),
            partial: true,
        };
        assert_eq!(
            edit_request(&chat, 9, "new", Some(&target), false),
            WriteRequest::Edit {
                chat: "0/0/a".into(),
                timestamp: 9,
                text: "new".into(),
                reply: Some(ReplyRef {
                    timestamp: 7,
                    quote: Some("orig".into())
                }),
                important: false,
            }
        );
        assert_eq!(
            edit_request(&chat, 9, "new", None, false),
            WriteRequest::Edit {
                chat: "0/0/a".into(),
                timestamp: 9,
                text: "new".into(),
                reply: None,
                important: false,
            }
        );
        assert_eq!(
            edit_request(&chat, 9, "new", None, true),
            WriteRequest::Edit {
                chat: "0/0/a".into(),
                timestamp: 9,
                text: "new".into(),
                reply: None,
                important: true,
            }
        );
    }

    #[test]
    fn a_send_reports_the_time_and_the_number_the_server_gave_the_message() {
        let committed = |message| Committed { status: 1, message };
        let info = write::MessageInfo {
            timestamp_mcs: 11,
            prev_timestamp_mcs: None,
            seq_no: Some(5),
            version: None,
        };
        assert_eq!(
            sent_message(committed(Some(info))),
            Some(SentMessage {
                timestamp: 11,
                seq: Some(5)
            })
        );
        assert_eq!(sent_message(committed(None)), None);
    }

    #[test]
    fn history_reports_the_payload_ids_of_own_messages_only() {
        let with_payload = |from: &str, payload: Option<&str>| {
            let mut m = wire(WireBody::Text("x".into()), Relation::None, from);
            m.payload_id = payload.map(Into::into);
            m
        };
        let messages = [
            with_payload("me", Some("p-1")),
            with_payload("u1", Some("p-2")),
            with_payload("me", None),
            with_payload("me", Some("p-3")),
        ];
        assert_eq!(
            own_payloads(&messages, "me"),
            [PayloadId("p-1".into()), PayloadId("p-3".into())]
        );
        assert!(own_payloads(&[], "me").is_empty());
    }

    #[test]
    fn typing_is_named_from_the_push_or_the_user_cache_and_never_shows_the_own_account() {
        let users = HashMap::from([user("u1", "Ann")]);
        let typing = |user: &str, name: Option<&str>, secs| {
            typing_event(
                "c".into(),
                user.into(),
                name.map(Into::into),
                secs,
                "me",
                &users,
            )
        };
        let Some(LiveEvent::Typing {
            chat,
            user,
            name,
            timeout,
        }) = typing("u1", None, None)
        else {
            panic!("typing")
        };
        assert_eq!(
            (chat, user, name.as_deref(), timeout),
            (
                ChatId("c".into()),
                UserId("u1".into()),
                Some("Ann"),
                TYPING_LIFETIME
            )
        );
        let Some(LiveEvent::Typing { name, .. }) = typing("u1", Some("Anna"), None) else {
            panic!("typing")
        };
        assert_eq!(name.as_deref(), Some("Anna"));
        let Some(LiveEvent::Typing { name, .. }) = typing("stranger", None, None) else {
            panic!("typing")
        };
        assert_eq!(name, None);
        // A stated timeout wins; a zero one means "not stated".
        let Some(LiveEvent::Typing { timeout, .. }) = typing("u1", None, Some(3)) else {
            panic!("typing")
        };
        assert_eq!(timeout, Duration::from_secs(3));
        let Some(LiveEvent::Typing { timeout, .. }) = typing("u1", None, Some(0)) else {
            panic!("typing")
        };
        assert_eq!(timeout, TYPING_LIFETIME);
        assert!(typing("me", None, None).is_none());
    }

    #[test]
    fn backend_error_maps_a_local_write_failure_to_storage() {
        assert_eq!(
            backend_error(ProtoError::Storage("storage full".into())),
            BackendError::Storage("storage full".into())
        );
        assert_eq!(backend_error(ProtoError::NotFound), BackendError::NotFound);
    }

    #[test]
    fn download_targets_an_original_or_a_playback_copy_and_fetch_refuses_both() {
        let media = |kind| MediaRef {
            id: "b/1".into(),
            kind,
        };
        assert_eq!(
            download_target(&media(MediaKind::File)),
            Ok(MediaTarget::Original {
                file_id: "b/1".into()
            })
        );
        assert_eq!(
            download_target(&media(MediaKind::Playback)),
            Ok(MediaTarget::Playback {
                file_id: "b/1".into()
            })
        );
        assert!(matches!(
            download_target(&media(MediaKind::Thumbnail)),
            Err(BackendError::Protocol(_))
        ));
        assert!(matches!(
            download_target(&media(MediaKind::Avatar)),
            Err(BackendError::Protocol(_))
        ));

        assert_eq!(
            fetch_target(&media(MediaKind::Thumbnail)),
            Ok(MediaTarget::Thumbnail {
                file_id: "b/1".into()
            })
        );
        assert_eq!(
            fetch_target(&media(MediaKind::Avatar)),
            Ok(MediaTarget::Avatar {
                id: "b/1".into(),
                size: AvatarSize::Small
            })
        );
        for kind in [MediaKind::File, MediaKind::Playback] {
            let Err(BackendError::Protocol(message)) = fetch_target(&media(kind)) else {
                panic!("{kind:?} must be refused")
            };
            assert!(message.contains("download"), "{message}");
        }
    }

    #[test]
    fn maps_media_and_unknown_bodies() {
        let file = WireFile {
            id: "b/1".into(),
            name: Some("a.pdf".into()),
            size: Some(42),
        };
        assert_eq!(
            body(&WireBody::File(file.clone())),
            MessageBody::File {
                media: MediaRef {
                    id: "b/1".into(),
                    kind: MediaKind::File
                },
                name: "a.pdf".into(),
                size: 42
            }
        );
        let image = yandex_proto::wire::WireImage {
            file,
            width: 4,
            height: 3,
            animated: false,
        };
        assert_eq!(
            body(&WireBody::Image(image)),
            MessageBody::Image {
                media: MediaRef {
                    id: "b/1".into(),
                    kind: MediaKind::Thumbnail
                },
                width: 4,
                height: 3,
                caption: None,
                name: Some("a.pdf".into()),
            }
        );
        assert_eq!(
            body(&WireBody::Other("Foo".into())),
            MessageBody::Unsupported("Foo".into())
        );
        assert_eq!(body(&WireBody::Deleted), MessageBody::Deleted);
    }

    /// A `MiscFile` named `name` without and with a `VideoPreview` hint (`width`, `height`,
    /// `duration_ms`), as the adapter maps it.
    fn misc_file(name: Option<&str>, hint: Option<(u32, u32, u64)>) -> MessageBody {
        let file = WireFile {
            id: "b/m".into(),
            name: name.map(Into::into),
            size: Some(7),
        };
        body(&match hint {
            None => WireBody::File(file),
            Some((width, height, duration_ms)) => WireBody::Video(yandex_proto::wire::WireVideo {
                file,
                width,
                height,
                duration_ms,
            }),
        })
    }

    fn video(name: &str, width: u32, height: u32, duration_ms: Option<u64>) -> MessageBody {
        MessageBody::Video {
            media: MediaRef {
                id: "b/m".into(),
                kind: MediaKind::File,
            },
            name: name.into(),
            size: 7,
            width,
            height,
            duration_ms,
        }
    }

    fn file_card(name: &str) -> MessageBody {
        MessageBody::File {
            media: MediaRef {
                id: "b/m".into(),
                kind: MediaKind::File,
            },
            name: name.into(),
            size: 7,
        }
    }

    #[test]
    fn a_whitelisted_extension_makes_a_video_with_or_without_the_hint() {
        for name in ["a.mp4", "a.mov", "a.MP4", "A.MoV", "my.clip.mp4"] {
            assert_eq!(
                misc_file(Some(name), None),
                video(name, 0, 0, None),
                "{name} without the hint"
            );
            assert_eq!(
                misc_file(Some(name), Some((640, 360, 42_000))),
                video(name, 640, 360, Some(42_000)),
                "{name} with the hint"
            );
        }
    }

    #[test]
    fn a_hint_with_a_zero_duration_has_no_duration() {
        assert_eq!(
            misc_file(Some("a.mp4"), Some((640, 360, 0))),
            video("a.mp4", 640, 360, None)
        );
    }

    #[test]
    fn any_other_name_stays_a_file_card_hint_or_not() {
        for name in [
            "clip",
            "x.app",
            "x.command",
            "a.mp4.command",
            "x.webm",
            "x.mkv",
            "x.m4v",
            "x.avi",
            "x.mp4 ",
            ".mp4",
            "mp4",
        ] {
            assert_eq!(misc_file(Some(name), None), file_card(name), "{name}");
            assert_eq!(
                misc_file(Some(name), Some((640, 360, 42_000))),
                file_card(name),
                "{name} with the hint"
            );
        }
    }

    #[test]
    fn a_missing_name_is_a_file_card_hint_or_not() {
        assert_eq!(misc_file(None, None), file_card("Файл"));
        assert_eq!(misc_file(None, Some((640, 360, 42_000))), file_card("Файл"));
    }

    #[test]
    fn the_whitelist_is_mp4_and_mov() {
        assert_eq!(VIDEO_EXTENSIONS, ["mp4", "mov"]);
        assert!(is_video_name("a.mp4") && is_video_name("a.MOV"));
        assert!(!is_video_name("") && !is_video_name("a.mp4.command"));
    }

    #[test]
    fn a_voice_message_keeps_its_original_ref_duration_size_name_and_waveform() {
        let voice = |name: Option<&str>, size, duration, waveform: Option<Vec<u8>>| {
            body(&WireBody::Voice {
                file: WireFile {
                    id: "b/v".into(),
                    name: name.map(Into::into),
                    size,
                },
                duration,
                waveform,
            })
        };
        assert_eq!(
            voice(Some("v.ogg"), Some(9), Some(12_345), Some(vec![0, 7, 15])),
            MessageBody::Voice {
                media: MediaRef {
                    id: "b/v".into(),
                    kind: MediaKind::File
                },
                duration_ms: Some(12_345),
                size: 9,
                name: Some("v.ogg".into()),
                waveform: Some(vec![0, 7, 15]),
            }
        );
        // Duration is milliseconds on the wire and in the body: no conversion.
        let MessageBody::Voice { duration_ms, .. } = voice(None, Some(1), Some(1_000), None) else {
            panic!("voice")
        };
        assert_eq!(duration_ms, Some(1_000));
        // No duration, no name, no size, no waveform: absent stays absent, size is 0.
        assert_eq!(
            voice(None, None, None, None),
            MessageBody::Voice {
                media: MediaRef {
                    id: "b/v".into(),
                    kind: MediaKind::File
                },
                duration_ms: None,
                size: 0,
                name: None,
                waveform: None,
            }
        );
    }

    #[test]
    fn a_wire_gallery_keeps_every_item_with_its_name_and_an_empty_one_is_text() {
        let wire_image = |id: &str, name: Option<&str>, width| yandex_proto::wire::WireImage {
            file: WireFile {
                id: id.into(),
                name: name.map(Into::into),
                size: None,
            },
            width,
            height: 3,
            animated: false,
        };
        let items = vec![
            wire_image("b/1", Some("a.jpg"), 4),
            wire_image("b/2", None, 5),
            wire_image("b/3", Some("c.png"), 6),
        ];
        let MessageBody::Gallery { items, caption } = body(&WireBody::Gallery {
            items,
            text: Some("отпуск".into()),
        }) else {
            panic!("gallery")
        };
        assert_eq!(caption.as_deref(), Some("отпуск"));
        let summary: Vec<_> = items
            .iter()
            .map(|i| {
                (
                    i.media.id.as_str(),
                    i.media.kind,
                    i.width,
                    i.name.as_deref(),
                )
            })
            .collect();
        assert_eq!(
            summary,
            [
                ("b/1", MediaKind::Thumbnail, 4, Some("a.jpg")),
                ("b/2", MediaKind::Thumbnail, 5, None),
                ("b/3", MediaKind::Thumbnail, 6, Some("c.png")),
            ]
        );
        assert_eq!(
            body(&WireBody::Gallery {
                items: Vec::new(),
                text: Some("t".into())
            }),
            MessageBody::Text("t".into())
        );
        assert_eq!(
            body(&WireBody::Gallery {
                items: Vec::new(),
                text: None
            }),
            MessageBody::Text(String::new())
        );
    }

    #[test]
    fn the_rights_of_a_chat_depend_on_its_kind() {
        let users = HashMap::new();
        let of = |kind, mask: Option<i64>| {
            let mut chat = wire_chat(kind, Some("t"), None);
            chat.rights = mask.map(yandex_proto::rights::Rights::from_mask);
            let rights = summary(&chat, "me", &users).rights;
            (rights.edit, rights.leave)
        };
        let both = Some(1 << 1 | 1 << 4);
        assert_eq!(of(WireChatKind::Group, both), (true, true));
        assert_eq!(of(WireChatKind::Channel, both), (false, true));
        assert_eq!(of(WireChatKind::Private, both), (false, false));
        assert_eq!(of(WireChatKind::Group, Some(1 << 1)), (false, true));
        assert_eq!(of(WireChatKind::Group, None), (false, false));
    }

    #[test]
    fn private_chat_takes_partner_name_and_avatar() {
        let users = HashMap::from([user("u1", "Ann")]);
        let chat = WireChat {
            id: "0/0/u1".into(),
            kind: WireChatKind::Private,
            title: None,
            avatar_id: None,
            partner_guid: Some("u1".into()),
            last_activity: Some(10),
            unread: 2,
            muted: true,
            last_message: Some(wire(WireBody::Text("hey".into()), Relation::None, "me")),
            pinned: None,
            pin_action_ts: None,
            rights: None,
            version: None,
            description: None,
            raw: serde_json::Value::Null,
            meeting: None,
        };
        let s = summary(&chat, "me", &users);
        assert_eq!((s.title.as_str(), s.unread, s.muted), ("Ann", 2, true));
        let preview = s.last_message.unwrap();
        assert_eq!(
            (preview.author.as_deref(), preview.text.as_str()),
            (Some("Вы"), "hey")
        );
    }

    #[test]
    fn call_outcomes_and_last_message_preview() {
        for (reason, outcome) in [
            (Some(0), CallOutcome::Declined),
            (Some(1), CallOutcome::Canceled),
            (Some(2), CallOutcome::Completed),
            (Some(3), CallOutcome::Missed),
            (Some(4), CallOutcome::Completed),
            (Some(5), CallOutcome::Completed),
            (Some(-1), CallOutcome::Unknown),
            (None, CallOutcome::Unknown),
        ] {
            let call = WireBody::Call(WireCall::Personal {
                reason,
                video: true,
                duration_secs: Some(312),
            });
            let entry = CallEntry::Personal {
                outcome,
                video: true,
                duration_secs: Some(312),
            };
            assert_eq!(body(&call), MessageBody::Call(entry));
            let mut chat = wire_chat(WireChatKind::Private, None, None);
            chat.last_message = Some(wire(call, Relation::None, "other"));
            assert_eq!(
                summary(&chat, "me", &HashMap::new())
                    .last_message
                    .unwrap()
                    .text,
                entry.text()
            );
        }
        for (wire, group) in [
            (WireCall::GroupStarted, GroupCall::Started),
            (WireCall::GroupEnded, GroupCall::Ended),
        ] {
            assert_eq!(
                body(&WireBody::Call(wire)),
                MessageBody::Call(CallEntry::Group(group))
            );
        }
    }

    fn wire_chat(kind: WireChatKind, title: Option<&str>, partner: Option<&str>) -> WireChat {
        WireChat {
            id: "0/0/u1_me".into(),
            kind,
            title: title.map(Into::into),
            avatar_id: None,
            partner_guid: partner.map(Into::into),
            last_activity: None,
            unread: 0,
            muted: false,
            last_message: None,
            pinned: None,
            pin_action_ts: None,
            rights: None,
            version: None,
            description: None,
            raw: serde_json::Value::Null,
            meeting: None,
        }
    }

    fn title_of(chat: &WireChat, users: &HashMap<String, WireUser>) -> String {
        summary(chat, "me", users).title
    }

    #[test]
    fn a_group_shows_a_meeting_with_a_usable_address_and_a_private_chat_shows_none() {
        let address = "https://telemost.360.yandex.ru/j/4711";
        for (kind, meeting, shown) in [
            (WireChatKind::Group, Some(address), true),
            (WireChatKind::Channel, Some(address), true),
            (WireChatKind::Private, Some(address), false),
            (
                WireChatKind::Group,
                Some("https://example.org/j/4711"),
                false,
            ),
            (WireChatKind::Group, None, false),
        ] {
            let mut chat = wire_chat(kind, Some("Team"), None);
            chat.meeting = meeting.map(Into::into);
            let link = summary(&chat, "me", &HashMap::new()).meeting;
            assert_eq!(link.is_some(), shown, "{:?} {meeting:?}", chat.kind);
        }
    }

    #[test]
    fn a_private_chat_is_named_by_the_registry_before_its_own_entry() {
        let chat = wire_chat(WireChatKind::Private, Some("Unknown"), Some("u1"));
        let users = HashMap::from([user("u1", "Иван Петров")]);
        assert_eq!(title_of(&chat, &users), "Иван Петров");
        // The avatar follows the same partner record.
        assert_eq!(
            summary(&chat, "me", &users).avatar.map(|a| a.id),
            Some("av-u1".to_owned())
        );
    }

    #[test]
    fn without_a_registry_record_the_entry_names_the_chat() {
        let chat = wire_chat(WireChatKind::Private, Some("Unknown"), Some("u1"));
        assert_eq!(title_of(&chat, &HashMap::new()), "Unknown");
        // A record of another person does not name this chat.
        assert_eq!(
            title_of(&chat, &HashMap::from([user("u2", "Другой")])),
            "Unknown"
        );
    }

    #[test]
    fn a_blank_registry_name_counts_as_absent() {
        let chat = wire_chat(WireChatKind::Private, Some("Unknown"), Some("u1"));
        for blank_name in ["", " ", " \t\n"] {
            let users = HashMap::from([user("u1", blank_name)]);
            assert_eq!(title_of(&chat, &users), "Unknown", "{blank_name:?}");
        }
        let nameless = WireUser {
            display_name: None,
            ..user("u1", "x").1
        };
        let users = HashMap::from([("u1".to_owned(), nameless)]);
        assert_eq!(title_of(&chat, &users), "Unknown");
        // And with nothing else to show, the last fallback.
        let untitled = wire_chat(WireChatKind::Private, None, Some("u1"));
        assert_eq!(
            title_of(&untitled, &HashMap::from([user("u1", "  ")])),
            "Без названия"
        );
    }

    #[test]
    fn a_private_chat_with_no_name_anywhere_is_untitled() {
        let chat = wire_chat(WireChatKind::Private, None, Some("u1"));
        assert_eq!(title_of(&chat, &HashMap::new()), "Без названия");
        assert_eq!(
            title_of(&chat, &HashMap::from([user("u2", "Другой")])),
            "Без названия"
        );
    }

    #[test]
    fn a_chat_without_a_partner_keeps_its_own_name_whatever_the_registry_holds() {
        let users = HashMap::from([user("u1", "Иван Петров")]);
        for kind in [WireChatKind::Group, WireChatKind::Channel] {
            let named = wire_chat(kind.clone(), Some("Команда"), None);
            assert_eq!(title_of(&named, &users), "Команда");
            let unnamed = wire_chat(kind, None, None);
            assert_eq!(title_of(&unnamed, &users), "Без названия");
        }
    }

    #[test]
    fn the_importance_flag_is_copied_from_the_wire_row() {
        let users = HashMap::new();
        let mapped = |important: bool, from: &str| {
            let mut row = wire(WireBody::Text("hi".into()), Relation::None, from);
            row.important = important;
            message(&row, "me", &users).important
        };
        assert!(mapped(true, "u1"));
        assert!(mapped(true, "me"));
        assert!(!mapped(false, "u1"));
        assert!(!mapped(false, "me"));

        // A deleted row keeps whatever the wire says; the view decides what to show.
        let mut deleted = wire(WireBody::Deleted, Relation::None, "u1");
        deleted.important = true;
        let deleted = message(&deleted, "me", &users);
        assert_eq!(
            (deleted.body, deleted.important),
            (MessageBody::Deleted, true)
        );

        // The live path maps the same field: an edit push carries the flag as well.
        let mut push = wire(WireBody::Text("hi".into()), Relation::None, "u1");
        push.important = true;
        let LiveEvent::MessageUpserted(pushed) = upserted(&push, "me", &users) else {
            panic!("upsert")
        };
        assert!(pushed.important);
    }

    /// Every wire body with the one-line text each surface must show for it. The strings are the
    /// ones the adapter produced before `MessageBody::preview_text` moved to core.
    fn preview_cases() -> Vec<(WireBody, &'static str)> {
        let file = |name: Option<&str>| WireFile {
            id: "b/1".into(),
            name: name.map(Into::into),
            size: Some(3),
        };
        let image = || yandex_proto::wire::WireImage {
            file: file(Some("a.jpg")),
            width: 4,
            height: 3,
            animated: false,
        };
        vec![
            (WireBody::Text("привет".into()), "привет"),
            (WireBody::Image(image()), "Фото"),
            (
                WireBody::Gallery {
                    items: vec![image(), image()],
                    text: None,
                },
                "Фото",
            ),
            (
                WireBody::Gallery {
                    items: vec![image()],
                    text: Some("отпуск".into()),
                },
                "отпуск",
            ),
            // An empty gallery is text, with its caption or without.
            (
                WireBody::Gallery {
                    items: Vec::new(),
                    text: Some("подпись".into()),
                },
                "подпись",
            ),
            (WireBody::File(file(Some("a.pdf"))), "a.pdf"),
            (WireBody::File(file(None)), "Файл"),
            (
                WireBody::Voice {
                    file: file(None),
                    duration: Some(2),
                    waveform: None,
                },
                "Голосовое сообщение",
            ),
            (
                WireBody::Sticker {
                    id: "s".into(),
                    set_id: None,
                },
                "[Стикер]",
            ),
            (WireBody::Poll { title: "Q".into() }, "[Опрос: Q]"),
            (
                WireBody::System {
                    kind: "ChatCreatedInfo".into(),
                    text: Some("Чат создан".into()),
                },
                "Чат создан",
            ),
            (
                WireBody::System {
                    kind: "ChatCreatedInfo".into(),
                    text: None,
                },
                "[ChatCreatedInfo]",
            ),
            (WireBody::Deleted, "Сообщение удалено"),
            (WireBody::Empty, ""),
            (WireBody::Other("Foo".into()), "[Foo]"),
        ]
    }

    #[test]
    fn the_chat_row_preview_text_is_unchanged() {
        for (wire_body, expected) in preview_cases() {
            let chat = WireChat {
                id: "0/0/a".into(),
                kind: WireChatKind::Group,
                title: Some("Team".into()),
                avatar_id: None,
                partner_guid: None,
                last_activity: Some(10),
                unread: 0,
                muted: false,
                last_message: Some(wire(wire_body.clone(), Relation::None, "u1")),
                pinned: None,
                pin_action_ts: None,
                rights: None,
                version: None,
                description: None,
                raw: serde_json::Value::Null,
                meeting: None,
            };
            let preview = summary(&chat, "me", &HashMap::new()).last_message.unwrap();
            assert_eq!(preview.text, expected, "{wire_body:?}");
        }
    }

    #[tokio::test]
    async fn in_chat_search_filters_only_on_request_and_counts_before_filtering() {
        use serde_json::json;

        assert_eq!(
            IN_CHAT_SEARCH_LIMIT,
            yandex_proto::request::IN_CHAT_SEARCH_LIMIT
        );
        let chat = ChatId("0/1/g".into());
        let mut items: Vec<_> = (1..=99)
            .map(|ts| {
                let row = server_row(
                    &chat.0,
                    ts,
                    "u1",
                    false,
                    json!({ "Text": { "MessageText": "hello" } }),
                );
                json!({ "data": row })
            })
            .collect();
        items[1] = json!({ "data": server_row(&chat.0, 2, "me", false, json!({
            "Image": { "FileInfo": { "Id2": "f1" }, "Width": 4, "Height": 3 }
        })) });
        let reply = |items: &[serde_json::Value]| {
            json!({ "status": "ok", "data": { "messages": {
                "items": items, "total": 100, "limit": 100, "page": 1, "pages": 1
            }}})
            .to_string()
        };
        let short = reply(&items);
        items.push(json!({ "data": server_row(
            "0/1/other", 100, "u1", false, json!({ "Text": { "MessageText": "foreign" } })
        ) }));
        let (config, seen) = registry_stub(vec![("200 OK", short), ("200 OK", reply(&items))]);
        let (backend, _) = backend_with_config(
            config,
            None,
            vec![],
            HashMap::from([user("u1", "Cached"), user("me", "My name")]),
        )
        .await;
        let plain = backend
            .search_in_chat(&chat, "hello", IN_CHAT_SEARCH_LIMIT, false)
            .await
            .unwrap();
        assert!(!plain.full);
        assert_eq!(plain.hits.len(), 99);
        assert_eq!(plain.hits[0].author_name.as_deref(), Some("Cached"));
        assert_eq!(plain.hits[0].text, "hello");
        assert_eq!(plain.hits[1].author_name.as_deref(), Some("Вы"));
        assert_eq!(plain.hits[1].text, "Фото");
        let important = backend
            .search_in_chat(&chat, "", IN_CHAT_SEARCH_LIMIT, true)
            .await
            .unwrap();
        assert!(important.full);
        assert_eq!(important.hits, plain.hits);
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 2);
        for request in seen.iter() {
            assert!(request.contains(r#""chat_id":"0/1/g""#));
            assert!(request.contains(r#""limit":100"#));
        }
        assert!(seen[0].contains(r#""query":"hello""#));
        assert!(!seen[0].contains("messages_filter"));
        assert!(seen[1].contains(r#""query":"""#));
        assert!(seen[1].contains(r#""messages_filter":{"is_important":true}"#));
    }

    #[tokio::test]
    async fn media_files_keep_download_handles_and_the_forwarding_sender_and_time() {
        assert_eq!(MEDIA_PAGE, yandex_proto::request::MEDIA_PAGE);
        let chat = ChatId("0/1/g".into());
        let mut forward = server_row(&chat.0, 500, "u1", false, json!({}));
        forward["ForwardedMessages"] = json!([{
            "Payload": {
                "ChatId": "0/1/source",
                "MiscFile": { "FileInfo": { "Id2": "b/doc", "Name": "a.pdf", "Size": 42 } }
            },
            "ServerMessageInfo": { "Timestamp": 10, "From": { "Guid": "me" } }
        }]);
        let video = server_row(
            &chat.0,
            300,
            "me",
            false,
            json!({ "MiscFile": {
                "FileInfo": { "Id2": "b/video", "Name": "clip.mp4" },
                "PreviewHint": { "VideoPreview": { "Width": 1, "Height": 1, "DurationMs": 5 } }
            } }),
        );
        let reply = json!({ "status": "ok", "data": {
            "messages": [
                { "ServerMessage": {
                    "ClientMessage": { "Plain": {
                        "ChatId": chat.0, "MiscFile": { "FileInfo": { "Id2": "b/plain" } }
                    }},
                    "ServerMessageInfo": { "Timestamp": 100 }
                }},
                { "ServerMessage": video },
                { "ServerMessage": forward }
            ],
            "info": { "has_prev": true }
        }});
        let (config, seen) = registry_stub(vec![("200 OK", reply.to_string())]);
        let cache = HashMap::from([user("u1", "Boris")]);
        let (backend, _) = backend_with_config(config, None, vec![], cache).await;
        let page = backend
            .media_messages(&chat, MediaTab::Files, Some(600), MEDIA_PAGE)
            .await
            .unwrap();
        assert_eq!((page.more, page.next), (true, Some(99)));
        let file = |id: &str| MediaRef {
            id: id.into(),
            kind: MediaKind::File,
        };
        assert_eq!(
            page.items,
            [
                MediaListItem::File {
                    timestamp: 500,
                    author: Some("Boris".into()),
                    media: file("b/doc"),
                    name: "a.pdf".into(),
                    size: 42,
                },
                MediaListItem::File {
                    timestamp: 300,
                    author: Some("Вы".into()),
                    media: file("b/video"),
                    name: "clip.mp4".into(),
                    size: 0,
                },
                MediaListItem::File {
                    timestamp: 100,
                    author: None,
                    media: file("b/plain"),
                    name: "Файл".into(),
                    size: 0,
                },
            ]
        );
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 1);
        assert!(seen[0].contains(r#""chat_id":"0/1/g""#));
        assert!(seen[0].contains(r#""types":["file"]"#));
        assert!(seen[0].contains(r#""prev":40"#));
        assert!(seen[0].contains(r#""pivot_id":600"#));
    }

    #[tokio::test]
    async fn media_pictures_group_galleries_and_keep_the_forwarding_sender_and_time() {
        let chat = ChatId("0/1/g".into());
        let image = |id: &str| {
            json!({ "Image": {
                "FileInfo": { "Id2": id, "Name": "photo.png" }, "Width": 640, "Height": 480
            } })
        };
        let mut forward = server_row(&chat.0, 500, "u1", false, json!({}));
        let mut original = image("b/original");
        original["ChatId"] = json!("0/1/source");
        forward["ForwardedMessages"] = json!([{
            "Payload": original,
            "ServerMessageInfo": { "Timestamp": 10, "From": { "Guid": "me" } }
        }]);
        let gallery = server_row(
            &chat.0,
            400,
            "me",
            false,
            json!({ "Gallery": { "Items": [image("b/3"), image("b/1"), image("b/2")] } }),
        );
        let video = server_row(
            &chat.0,
            200,
            "me",
            false,
            json!({ "MiscFile": {
                "FileInfo": { "Id2": "b/video", "Name": "clip.mp4" },
                "PreviewHint": { "VideoPreview": { "Width": 1, "Height": 1, "DurationMs": 5 } }
            } }),
        );
        let text = server_row(
            &chat.0,
            100,
            "me",
            false,
            json!({ "Text": { "MessageText": "no picture" } }),
        );
        let reply = json!({ "status": "ok", "data": {
            "messages": [
                { "ServerMessage": text }, { "ServerMessage": video },
                { "ServerMessage": gallery }, { "ServerMessage": forward }
            ],
            "metadata": [],
            "info": { "has_prev": true }
        }});
        let (config, seen) = registry_stub(vec![("200 OK", reply.to_string())]);
        let cache = HashMap::from([user("u1", "Boris")]);
        let (backend, _) = backend_with_config(config, None, vec![], cache).await;
        let page = backend
            .media_messages(&chat, MediaTab::Media, Some(600), MEDIA_PAGE)
            .await
            .unwrap();
        assert_eq!((page.more, page.next), (true, Some(99)));
        let picture = |id: &str| GalleryItem {
            media: MediaRef {
                id: id.into(),
                kind: MediaKind::Thumbnail,
            },
            width: 640,
            height: 480,
            name: Some("photo.png".into()),
        };
        assert_eq!(
            page.items,
            [
                MediaListItem::Picture {
                    timestamp: 500,
                    author: Some("Boris".into()),
                    pictures: vec![picture("b/original")],
                },
                MediaListItem::Picture {
                    timestamp: 400,
                    author: Some("Вы".into()),
                    pictures: vec![picture("b/3"), picture("b/1"), picture("b/2")],
                },
            ]
        );
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 1);
        assert!(seen[0].contains(r#""types":["image","gallery"]"#));
        assert!(seen[0].contains(r#""prev":40"#));
        assert!(seen[0].contains(r#""pivot_id":600"#));
    }

    #[tokio::test]
    async fn media_links_remove_only_a_leading_mailto_and_keep_each_title() {
        let chat = ChatId("0/1/g".into());
        let message = server_row(
            &chat.0,
            200,
            "u1",
            false,
            json!({ "Text": { "MessageText": "links" } }),
        );
        let reply = json!({ "status": "ok", "data": {
            "messages": [{ "ServerMessage": message }],
            "metadata": [{
                "links": ["MaIlTo:one@example.org", "https://example.org/mailto:two"],
                "preview": [{ "url": "MaIlTo:one@example.org", "title": "Email" }]
            }]
        }});
        let (config, seen) = registry_stub(vec![
            ("200 OK", reply.to_string()),
            ("200 OK", users_reply(json!([record("u1")]))),
        ]);
        let (backend, _) = backend_with_config(config, None, vec![], HashMap::new()).await;
        let page = backend
            .media_messages(&chat, MediaTab::Links, None, MEDIA_PAGE)
            .await
            .unwrap();
        assert_eq!(
            page.items,
            [
                MediaListItem::Link {
                    timestamp: 200,
                    author: Some("SENTINEL-NAME".into()),
                    address: "one@example.org".into(),
                    title: Some("Email".into()),
                },
                MediaListItem::Link {
                    timestamp: 200,
                    author: Some("SENTINEL-NAME".into()),
                    address: "https://example.org/mailto:two".into(),
                    title: None,
                },
            ]
        );
        let seen = seen.lock().unwrap();
        assert!(seen[0].contains(r#""types":["link"]"#));
        assert!(seen[0].contains(r#""prev":40"#));
    }

    #[tokio::test]
    async fn media_paging_uses_wire_rows_even_when_all_are_skipped_and_requires_a_cursor() {
        let chat = ChatId("0/1/g".into());
        let rows: Vec<_> = (100..140)
            .map(|ts| {
                let body = json!({ "Text": { "MessageText": "not a file" } });
                json!({ "ServerMessage": server_row(&chat.0, ts, "me", false, body) })
            })
            .collect();
        let reply = |data| {
            (
                "200 OK",
                json!({ "status": "ok", "data": data }).to_string(),
            )
        };
        let (config, _) = registry_stub(vec![
            reply(json!({ "messages": rows, "info": { "has_prev": false } })),
            reply(json!({ "messages": rows, "info": { "has_prev": true } })),
            reply(json!({ "messages": rows })),
            reply(json!({ "messages": [], "info": { "has_prev": true } })),
        ]);
        let (backend, _) = backend_with_config(config, None, vec![], HashMap::new()).await;
        let expected_pages = [
            (false, Some(99)),
            (true, Some(99)),
            (true, Some(99)),
            (false, None),
        ];
        for expected in expected_pages {
            let page = backend
                .media_messages(&chat, MediaTab::Files, None, MEDIA_PAGE)
                .await
                .unwrap();
            assert!(page.items.is_empty());
            assert_eq!((page.more, page.next), expected);
        }
    }

    #[tokio::test]
    async fn media_links_report_a_503_without_retrying() {
        let (config, seen) = registry_stub(vec![
            ("503 Service Unavailable", "unavailable".into()),
            ("200 OK", r#"{"status":"ok","data":{"messages":[]}}"#.into()),
        ]);
        let (backend, _) = backend_with_config(config, None, vec![], HashMap::new()).await;
        let chat = ChatId("0/1/g".into());
        let load = || backend.media_messages(&chat, MediaTab::Links, None, MEDIA_PAGE);
        assert!(load().await.is_err());
        assert_eq!(seen.lock().unwrap().len(), 1);
        assert!(load().await.unwrap().items.is_empty());
    }

    #[test]
    fn search_hit_text_is_unchanged() {
        let items = SearchItems {
            messages: preview_cases()
                .into_iter()
                .map(|(body, _)| WireSearchMessage {
                    body,
                    ..search_message("0/1/g", None, "")
                })
                .collect(),
            ..SearchItems::default()
        };
        let hits = search_hits(&items, "me", &HashMap::new(), &listed_chats(), 100);
        let texts: Vec<_> = hits.messages.iter().map(|m| m.text.as_str()).collect();
        let expected: Vec<_> = preview_cases().into_iter().map(|(_, text)| text).collect();
        assert_eq!(texts, expected);
    }

    #[test]
    fn the_reply_original_fallback_text_is_unchanged() {
        for (wire_body, expected) in preview_cases() {
            let relation = Relation::Reply {
                quote: None,
                reference: None,
                original: Some(WireForwarded {
                    chat: None,
                    timestamp: Some(5),
                    from: None,
                    body: wire_body.clone(),
                }),
            };
            let reply = message(
                &wire(WireBody::Text("a".into()), relation, "u1"),
                "me",
                &HashMap::new(),
            )
            .reply_to
            .unwrap();
            assert_eq!(reply.text, expected, "{wire_body:?}");
        }
    }

    fn search_message(
        chat: &str,
        from: Option<(&str, Option<&str>)>,
        text: &str,
    ) -> WireSearchMessage {
        WireSearchMessage {
            chat: chat.into(),
            timestamp: 7,
            from: from.map(|(guid, name)| WireSender {
                guid: Some(guid.into()),
                display_name: name.map(Into::into),
                avatar_id: None,
            }),
            body: WireBody::Text(text.into()),
        }
    }

    fn search_user(guid: &str, name: Option<&str>) -> WireSearchUser {
        WireSearchUser {
            guid: guid.into(),
            display_name: name.map(Into::into),
            avatar_id: None,
        }
    }

    fn search_chat(id: &str, kind: WireChatKind, title: Option<&str>) -> WireSearchChat {
        WireSearchChat {
            id: id.into(),
            kind,
            title: title.map(Into::into),
            avatar_id: Some("av".into()),
            members_count: None,
        }
    }

    fn listed_chats() -> KnownChats {
        KnownChats {
            private: HashMap::from([("u1".into(), ChatId("0/0/u1".into()))]),
            titles: HashMap::from([
                ("0/0/u1".into(), "Ann".into()),
                ("0/1/g".into(), "Team".into()),
            ]),
        }
    }

    #[test]
    fn search_maps_chats_people_and_messages() {
        let users = HashMap::from([user("u2", "Bob")]);
        let items = SearchItems {
            chats: vec![
                search_chat("0/1/g", WireChatKind::Group, Some("Team")),
                search_chat("1/2/c", WireChatKind::Channel, Some("News")),
                search_chat("0/1/h", WireChatKind::Group, None),
            ],
            users: vec![
                search_user("u1", Some("Ann")),
                search_user("u9", Some("Eve")),
            ],
            messages: vec![
                // Listed chat, author named by the wire.
                search_message("0/0/u1", Some(("u1", Some("Ann"))), "привет"),
                // Chat only in the reply's chat hits, author from the user cache.
                search_message("1/2/c", Some(("u2", None)), "news"),
                // Unknown chat and author; the own message is told by the account guid.
                search_message("0/9/x", None, "lost"),
                search_message("0/1/g", Some(("me", None)), "mine"),
            ],
            skipped: 0,
        };
        let hits = search_hits(&items, "me", &users, &listed_chats(), 10);

        let chats: Vec<_> = hits
            .chats
            .iter()
            .map(|c| (c.id.0.as_str(), c.kind, c.title.as_str()))
            .collect();
        assert_eq!(
            chats,
            [
                ("0/1/g", ChatKind::Group, "Team"),
                ("1/2/c", ChatKind::Channel, "News"),
                // A hit without a title takes none from a list that lacks it either.
                ("0/1/h", ChatKind::Group, "Без названия"),
            ]
        );
        assert_eq!(
            hits.chats[0].avatar,
            Some(MediaRef {
                id: "av".into(),
                kind: MediaKind::Avatar
            })
        );

        let messages: Vec<_> = hits
            .messages
            .iter()
            .map(|m| {
                (
                    m.chat.0.as_str(),
                    m.chat_title.as_str(),
                    m.author_name.as_deref(),
                    m.text.as_str(),
                )
            })
            .collect();
        assert_eq!(
            messages,
            [
                ("0/0/u1", "Ann", Some("Ann"), "привет"),
                ("1/2/c", "News", Some("Bob"), "news"),
                ("0/9/x", "", None, "lost"),
                ("0/1/g", "Team", Some("Вы"), "mine"),
            ]
        );
        assert_eq!(hits.messages[0].timestamp, 7);
    }

    #[test]
    fn a_person_opens_a_private_chat_only_when_the_chat_list_has_one() {
        let users = HashMap::from([user("u3", "Cat")]);
        let items = SearchItems {
            users: vec![
                search_user("u1", Some("Ann")),
                search_user("u9", Some("Eve")),
                search_user("u3", None),
            ],
            ..SearchItems::default()
        };
        let hits = search_hits(&items, "me", &users, &listed_chats(), 10);
        let people: Vec<_> = hits
            .people
            .iter()
            .map(|p| (p.user.0.as_str(), p.name.as_str(), p.chat.clone()))
            .collect();
        assert_eq!(
            people,
            [
                ("u1", "Ann", Some(ChatId("0/0/u1".into()))),
                ("u9", "Eve", None),
                ("u3", "Cat", None)
            ]
        );
        // The avatar of a nameless hit comes from the user cache too.
        assert_eq!(
            hits.people[2].avatar,
            Some(MediaRef {
                id: "av-u3".into(),
                kind: MediaKind::Avatar
            })
        );
        // Nothing but the map opens a private chat: the reply has no private chat hit.
        assert!(hits.chats.is_empty());
    }

    #[test]
    fn search_returns_at_most_limit_hits_per_kind() {
        let items = SearchItems {
            chats: (0..4)
                .map(|i| search_chat(&format!("0/1/{i}"), WireChatKind::Group, Some("t")))
                .collect(),
            users: (0..4)
                .map(|i| search_user(&format!("u{i}"), Some("n")))
                .collect(),
            messages: (0..4)
                .map(|i| search_message(&format!("0/1/{i}"), None, "m"))
                .collect(),
            skipped: 0,
        };
        let hits = search_hits(&items, "me", &HashMap::new(), &KnownChats::default(), 3);
        assert_eq!(
            (hits.chats.len(), hits.people.len(), hits.messages.len()),
            (3, 3, 3)
        );
    }

    #[test]
    fn the_chat_list_gives_private_chats_by_partner_and_titles_by_chat() {
        let chat = |id: &str, kind, partner: Option<&str>| WireChat {
            id: id.into(),
            kind,
            title: None,
            avatar_id: None,
            partner_guid: partner.map(Into::into),
            last_activity: None,
            unread: 0,
            muted: false,
            last_message: None,
            pinned: None,
            pin_action_ts: None,
            rights: None,
            version: None,
            description: None,
            raw: serde_json::Value::Null,
            meeting: None,
        };
        let users = HashMap::from([user("u1", "Ann")]);
        let chats = [
            chat("0/0/u1", WireChatKind::Private, Some("u1")),
            chat("0/1/g", WireChatKind::Group, None),
            // A private chat whose partner is unknown cannot be found by guid.
            chat("0/0/zz", WireChatKind::Private, None),
        ];
        let summaries: Vec<_> = chats.iter().map(|c| summary(c, "me", &users)).collect();
        let known = KnownChats::of(&summaries);
        assert_eq!(
            known.private,
            HashMap::from([("u1".to_owned(), ChatId("0/0/u1".into()))])
        );
        assert_eq!(known.titles.get("0/0/u1").map(String::as_str), Some("Ann"));
        assert_eq!(
            known.titles.get("0/1/g").map(String::as_str),
            Some("Без названия")
        );
    }

    #[test]
    fn search_errors_keep_their_kind() {
        assert_eq!(
            backend_error(ProtoError::Network("down".into())),
            BackendError::Network("down".into())
        );
        assert_eq!(
            backend_error(ProtoError::Protocol("search: no data".into())),
            BackendError::Protocol("search: no data".into())
        );
        assert_eq!(
            backend_error(ProtoError::SessionExpired),
            BackendError::SessionExpired
        );
    }

    #[tokio::test]
    async fn search_needs_a_connection() {
        let backend = YandexBackend::new(test_session(), None);
        assert!(matches!(
            backend.search("q", 10).await,
            Err(BackendError::Protocol(_))
        ));
    }

    #[tokio::test(start_paused = true)]
    async fn bootstrap_waits_for_a_delayed_handshake() {
        let (tx, mut events) = tokio::sync::mpsc::unbounded_channel();
        tx.send(XivaEvent::Connecting).unwrap();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(5)).await;
            tx.send(XivaEvent::Connected {
                subscription_id: "s".into(),
            })
            .unwrap();
        });
        assert_eq!(
            wait_connected(&mut events, Duration::from_secs(30)).await,
            Ok(())
        );
    }

    #[tokio::test(start_paused = true)]
    async fn bootstrap_fails_on_rejection_and_on_silence() {
        let (tx, mut events) = tokio::sync::mpsc::unbounded_channel();
        tx.send(XivaEvent::SessionExpired).unwrap();
        assert_eq!(
            wait_connected(&mut events, Duration::from_secs(30)).await,
            Err(BackendError::SessionExpired)
        );

        let (_tx, mut events) = tokio::sync::mpsc::unbounded_channel();
        assert!(matches!(
            wait_connected(&mut events, Duration::from_secs(30)).await,
            Err(BackendError::Network(_))
        ));
    }

    fn reactor(user: &str, code: i64, timestamp: i64) -> WireReactor {
        WireReactor {
            user: Some(user.into()),
            code,
            timestamp: Some(timestamp),
        }
    }

    fn wire_reactions(recent: Vec<WireReactor>) -> WireReactions {
        WireReactions {
            counts: vec![
                WireReactionCount {
                    code: 100101,
                    count: 2,
                },
                WireReactionCount { code: 7, count: 1 },
            ],
            version: Some(4),
            recent,
        }
    }

    fn code(value: i64) -> ReactionCode {
        ReactionCode(value)
    }

    fn update_of(event: LiveEvent) -> ReactionsUpdate {
        let LiveEvent::ReactionsChanged {
            chat,
            timestamp,
            update,
        } = event
        else {
            panic!("not a reaction event: {event:?}")
        };
        assert_eq!((chat, timestamp), (ChatId("0/0/a".into()), 10));
        update
    }

    fn pushed(
        actor: Option<&str>,
        action: Option<ReactionAction>,
        code: Option<i64>,
        recent: Vec<WireReactor>,
    ) -> ReactionsUpdate {
        update_of(reactions_changed(
            "0/0/a".into(),
            10,
            actor,
            action,
            code,
            &wire_reactions(recent),
            "me",
        ))
    }

    #[test]
    fn a_history_row_maps_counts_and_version_one_to_one() {
        let mut row = wire(WireBody::Text("hi".into()), Relation::None, "u1");
        row.reactions = Some(wire_reactions(Vec::new()));
        let reactions = message(&row, "me", &HashMap::new()).reactions;
        let counts = [
            ReactionCount {
                code: code(100101),
                count: 2,
            },
            ReactionCount {
                code: code(7),
                count: 1,
            },
        ];
        assert_eq!(
            (
                reactions.counts.as_slice(),
                reactions.version,
                reactions.mine
            ),
            (counts.as_slice(), Some(4), None)
        );
    }

    #[test]
    fn a_row_without_reactions_carries_none() {
        let row = wire(WireBody::Text("hi".into()), Relation::None, "u1");
        assert_eq!(
            message(&row, "me", &HashMap::new()).reactions,
            Reactions::default()
        );
    }

    #[test]
    fn mine_is_the_newest_recent_entry_of_the_account() {
        let mut row = wire(WireBody::Text("hi".into()), Relation::None, "u1");
        row.reactions = Some(wire_reactions(vec![
            reactor("me", 1, 5),
            reactor("u2", 9, 30),
            reactor("me", 2, 20),
            reactor("me", 3, 10),
        ]));
        assert_eq!(
            message(&row, "me", &HashMap::new()).reactions.mine,
            Some(code(2))
        );
        row.reactions = Some(wire_reactions(vec![reactor("u2", 9, 30)]));
        assert_eq!(message(&row, "me", &HashMap::new()).reactions.mine, None);
    }

    #[test]
    fn an_own_replace_names_the_pushed_type() {
        let update = pushed(
            Some("me"),
            Some(ReactionAction::Replace),
            Some(100101),
            Vec::new(),
        );
        assert_eq!(update.mine, Some(Some(code(100101))));
        let counts = [
            ReactionCount {
                code: code(100101),
                count: 2,
            },
            ReactionCount {
                code: code(7),
                count: 1,
            },
        ];
        assert_eq!(
            (update.counts.as_slice(), update.version),
            (counts.as_slice(), Some(4))
        );
    }

    #[test]
    fn an_own_remove_says_the_account_has_none_even_with_stale_recent_entries() {
        let update = pushed(
            Some("me"),
            Some(ReactionAction::Remove),
            None,
            vec![reactor("me", 7, 5)],
        );
        assert_eq!(update.mine, Some(None));
    }

    #[test]
    fn another_actor_with_the_account_in_recent_gives_its_newest_type() {
        let update = pushed(
            Some("u2"),
            Some(ReactionAction::Replace),
            Some(9),
            vec![reactor("me", 7, 5), reactor("me", 100101, 6)],
        );
        assert_eq!(update.mine, Some(Some(code(100101))));
    }

    #[test]
    fn another_actor_without_the_account_in_recent_leaves_mine_unknown() {
        assert_eq!(
            pushed(
                Some("u2"),
                Some(ReactionAction::Replace),
                Some(9),
                vec![reactor("u3", 7, 5)]
            )
            .mine,
            None
        );
        assert_eq!(
            pushed(Some("u2"), Some(ReactionAction::Remove), None, Vec::new()).mine,
            None
        );
        assert_eq!(pushed(None, None, None, Vec::new()).mine, None);
    }

    #[test]
    fn an_own_push_without_a_usable_action_falls_back_to_recent() {
        assert_eq!(
            pushed(
                Some("me"),
                Some(ReactionAction::Replace),
                None,
                vec![reactor("me", 7, 5)]
            )
            .mine,
            Some(Some(code(7)))
        );
        assert_eq!(
            pushed(
                Some("me"),
                Some(ReactionAction::Other(3)),
                Some(7),
                Vec::new()
            )
            .mine,
            None
        );
    }

    #[test]
    fn react_builds_the_set_and_remove_requests() {
        let chat = ChatId("0/0/a".into());
        assert_eq!(
            reaction_request(&chat, 10, Some(code(100101))),
            WriteRequest::Reaction {
                chat: "0/0/a".into(),
                timestamp: 10,
                change: ReactionChange::Set(100101)
            }
        );
        assert_eq!(
            reaction_request(&chat, 10, None),
            WriteRequest::Reaction {
                chat: "0/0/a".into(),
                timestamp: 10,
                change: ReactionChange::Remove
            }
        );
    }

    #[tokio::test]
    async fn a_reaction_to_another_chat_is_blocked_by_the_write_only_chat() {
        let backend = YandexBackend::new(test_session(), Some(ChatId("self".into())));
        assert!(matches!(
            backend
                .react(&ChatId("0/0/other".into()), 1, Some(code(1)))
                .await,
            Err(BackendError::Rejected {
                permanent: true,
                ..
            })
        ));
        assert!(matches!(
            backend.react(&ChatId("0/0/other".into()), 1, None).await,
            Err(BackendError::Rejected {
                permanent: true,
                ..
            })
        ));
        // Unbootstrapped: only a request that passed the guard reaches the connection check.
        assert!(matches!(
            backend
                .react(&ChatId("self".into()), 1, Some(code(1)))
                .await,
            Err(BackendError::Protocol(_))
        ));
    }

    fn wire_member(guid: &str, name: Option<&str>, role: WireMemberRole) -> WireMember {
        WireMember {
            guid: guid.into(),
            display_name: name.map(Into::into),
            avatar_id: None,
            role,
            deleted: false,
        }
    }

    fn members_page(from: usize, count: usize) -> WireMembers {
        let users = (from..from + count)
            .map(|i| wire_member(&format!("u{i}"), Some("n"), WireMemberRole::Member))
            .collect();
        WireMembers { users, skipped: 0 }
    }

    /// Runs `list_members` against scripted pages; returns the result and the offsets asked.
    async fn list_scripted(
        pages: Vec<Result<WireMembers, BackendError>>,
    ) -> (Result<Listed, BackendError>, Vec<Option<String>>) {
        let script = std::cell::RefCell::new(std::collections::VecDeque::from(pages));
        let offsets = std::cell::RefCell::new(Vec::new());
        let listed = list_members(|offset| {
            offsets.borrow_mut().push(offset);
            let reply = script
                .borrow_mut()
                .pop_front()
                .expect("no page left in the script");
            async move { reply }
        })
        .await;
        (listed, offsets.into_inner())
    }

    #[test]
    fn a_member_maps_role_name_avatar_and_the_me_flag() {
        let users = HashMap::from([user("u3", "Cached")]);
        let mut admin = wire_member("u1", Some("Ann"), WireMemberRole::Admin);
        admin.avatar_id = Some("av1".into());
        let ann = member(&admin, "me", &users);
        assert_eq!(
            ann,
            Member {
                user: UserId("u1".into()),
                name: Some("Ann".into()),
                avatar: Some(MediaRef {
                    id: "av1".into(),
                    kind: MediaKind::Avatar
                }),
                role: MemberRole::Admin,
                me: false,
            }
        );
        // Any role but "admin", including one this client does not know, is a plain member.
        for role in [
            WireMemberRole::Member,
            WireMemberRole::Other("subscriber".into()),
        ] {
            assert_eq!(
                member(&wire_member("u2", Some("Bob"), role), "me", &users).role,
                MemberRole::Member
            );
        }
        assert!(
            member(
                &wire_member("me", Some("Me"), WireMemberRole::Member),
                "me",
                &users
            )
            .me
        );
        // A row the member reply left blank takes the cached name and avatar; a blank name counts as none.
        let filled = member(
            &wire_member("u3", Some("  "), WireMemberRole::Member),
            "me",
            &users,
        );
        assert_eq!(filled.name.as_deref(), Some("Cached"));
        assert_eq!(
            filled.avatar,
            Some(MediaRef {
                id: "av-u3".into(),
                kind: MediaKind::Avatar
            })
        );
        assert_eq!(
            member(
                &wire_member("u9", None, WireMemberRole::Member),
                "me",
                &users
            )
            .name,
            None
        );
    }

    #[tokio::test]
    async fn a_short_first_page_is_the_whole_list() {
        let (listed, offsets) = list_scripted(vec![Ok(members_page(0, 49))]).await;
        let listed = listed.unwrap();
        assert_eq!((listed.users.len(), listed.partial), (49, false));
        assert_eq!(offsets, [None]);
    }

    #[tokio::test]
    async fn full_pages_continue_from_the_last_guid_until_a_short_one() {
        let (listed, offsets) = list_scripted(vec![
            Ok(members_page(0, 50)),
            Ok(members_page(50, 50)),
            Ok(members_page(100, 7)),
        ])
        .await;
        let listed = listed.unwrap();
        assert_eq!((listed.users.len(), listed.partial), (107, false));
        assert_eq!(
            offsets,
            [None, Some("u49".to_owned()), Some("u99".to_owned())]
        );
        assert_eq!(listed.users[0].guid, "u0");
        assert_eq!(listed.users[106].guid, "u106");
    }

    #[tokio::test]
    async fn an_empty_page_after_a_full_one_ends_the_list_as_complete() {
        let (listed, offsets) =
            list_scripted(vec![Ok(members_page(0, 50)), Ok(members_page(50, 0))]).await;
        let listed = listed.unwrap();
        assert_eq!((listed.users.len(), listed.partial), (50, false));
        assert_eq!(offsets.len(), 2);
    }

    #[tokio::test]
    async fn the_paging_bound_makes_the_list_partial() {
        let pages = (0..MEMBER_PAGE_BOUND + 5)
            .map(|i| Ok(members_page(i * 50, 50)))
            .collect();
        let (listed, offsets) = list_scripted(pages).await;
        let listed = listed.unwrap();
        assert_eq!(offsets.len(), 20, "at most 20 requests");
        assert_eq!((listed.users.len(), listed.partial), (1000, true));
    }

    #[tokio::test]
    async fn the_last_allowed_page_being_short_is_not_partial() {
        let mut pages: Vec<_> = (0..MEMBER_PAGE_BOUND - 1)
            .map(|i| Ok(members_page(i * 50, 50)))
            .collect();
        pages.push(Ok(members_page(950, 3)));
        let (listed, offsets) = list_scripted(pages).await;
        let listed = listed.unwrap();
        assert_eq!(
            (listed.users.len(), listed.partial, offsets.len()),
            (953, false, 20)
        );
    }

    #[tokio::test]
    async fn a_server_that_ignores_the_offset_does_not_loop_and_the_list_is_partial() {
        let (listed, offsets) =
            list_scripted(vec![Ok(members_page(0, 50)), Ok(members_page(0, 50))]).await;
        let listed = listed.unwrap();
        assert_eq!((listed.users.len(), listed.partial), (50, true));
        assert_eq!(offsets.len(), 2);
    }

    #[tokio::test]
    async fn a_failing_later_page_fails_the_whole_load() {
        let pages = vec![
            Ok(members_page(0, 50)),
            Err(BackendError::Network("down".into())),
        ];
        let (listed, _) = list_scripted(pages).await;
        assert!(matches!(listed, Err(BackendError::Network(_))));
    }

    #[tokio::test]
    async fn users_without_a_guid_count_toward_a_full_page() {
        let mut first = members_page(0, 49);
        first.skipped = 1;
        let (listed, offsets) = list_scripted(vec![Ok(first), Ok(members_page(49, 2))]).await;
        let listed = listed.unwrap();
        assert_eq!(
            (listed.users.len(), listed.skipped, listed.partial),
            (51, 1, false)
        );
        assert_eq!(offsets, [None, Some("u48".to_owned())]);
    }

    #[test]
    fn a_refused_member_list_is_a_permanent_rejection_in_words() {
        let refused = ProtoError::Protocol(
            "get_chat_members failed: no_permissions_for_this_chat_operation".into(),
        );
        assert_eq!(
            members_error(refused),
            BackendError::Rejected {
                reason: MEMBERS_UNAVAILABLE.into(),
                permanent: true
            }
        );
        // Anything else keeps the ordinary mapping.
        assert_eq!(
            members_error(ProtoError::SessionExpired),
            BackendError::SessionExpired
        );
        assert_eq!(
            members_error(ProtoError::Network("down".into())),
            BackendError::Network("down".into())
        );
        assert_eq!(
            members_error(ProtoError::Protocol(
                "get_chat_members failed: bad_request".into()
            )),
            BackendError::Protocol("get_chat_members failed: bad_request".into())
        );
    }

    fn private_row(partner: Option<&str>) -> ChatSummary {
        ChatSummary {
            id: ChatId("0/0/u1".into()),
            kind: ChatKind::Private,
            title: "Ann".into(),
            avatar: Some(MediaRef {
                id: "av".into(),
                kind: MediaKind::Avatar,
            }),
            last_message: None,
            unread: 0,
            muted: false,
            pinned_rank: None,
            partner: partner.map(|p| UserId(p.into())),
            pinned_message: None,
            pin_action_ts: None,
            description: None,
            rights: Default::default(),
            meeting: None,
        }
    }

    #[test]
    fn a_private_chat_is_one_row_from_the_chat_row() {
        let members = private_members(&private_row(Some("u1")), "me");
        assert_eq!(members.chat, ChatId("0/0/u1".into()));
        assert!(!members.partial);
        assert_eq!(
            members.users,
            [Member {
                user: UserId("u1".into()),
                name: Some("Ann".into()),
                avatar: Some(MediaRef {
                    id: "av".into(),
                    kind: MediaKind::Avatar
                }),
                role: MemberRole::Member,
                me: false,
            }]
        );
        assert!(private_members(&private_row(Some("me")), "me").users[0].me);
        assert!(private_members(&private_row(None), "me").users.is_empty());
    }

    #[test]
    fn the_summary_carries_the_partner_of_a_private_chat_only() {
        let chat = |kind, partner: Option<&str>| WireChat {
            id: "0/0/x".into(),
            kind,
            title: None,
            avatar_id: None,
            partner_guid: partner.map(Into::into),
            last_activity: None,
            unread: 0,
            muted: false,
            last_message: None,
            pinned: None,
            pin_action_ts: None,
            rights: None,
            version: None,
            description: None,
            raw: serde_json::Value::Null,
            meeting: None,
        };
        let users = HashMap::new();
        assert_eq!(
            summary(&chat(WireChatKind::Private, Some("u1")), "me", &users).partner,
            Some(UserId("u1".into()))
        );
        assert_eq!(
            summary(&chat(WireChatKind::Private, None), "me", &users).partner,
            None
        );
        assert_eq!(
            summary(&chat(WireChatKind::Group, None), "me", &users).partner,
            None
        );
    }

    #[test]
    fn the_summary_maps_the_pin_and_keeps_the_action_clock_without_a_pin() {
        let chat = |pinned, pin_action_ts| WireChat {
            id: "0/0/x".into(),
            kind: WireChatKind::Group,
            title: Some("G".into()),
            avatar_id: None,
            partner_guid: None,
            last_activity: None,
            unread: 0,
            muted: false,
            last_message: None,
            pinned,
            pin_action_ts,
            rights: None,
            version: None,
            description: None,
            raw: serde_json::Value::Null,
            meeting: None,
        };
        let users = HashMap::new();

        // The preview is never filled here: the engine resolves it for the open chat.
        let pinned = summary(&chat(Some(42), Some(900)), "me", &users);
        assert_eq!(
            pinned.pinned_message,
            Some(PinnedMessage {
                timestamp: 42,
                preview: None
            })
        );
        assert_eq!(pinned.pin_action_ts, Some(900));

        // An unpin snapshot has no pin and still carries its clock.
        let unpinned = summary(&chat(None, Some(950)), "me", &users);
        assert_eq!(
            (unpinned.pinned_message, unpinned.pin_action_ts),
            (None, Some(950))
        );

        let neither = summary(&chat(None, None), "me", &users);
        assert_eq!(
            (neither.pinned_message, neither.pin_action_ts),
            (None, None)
        );

        // A pin of a message does not touch the pin of the chat.
        assert_eq!(pinned.pinned_rank, None);
    }

    #[test]
    fn a_pin_push_is_a_live_pin_change_with_its_action_time() {
        assert_eq!(
            pin_changed("0/0/c".into(), Some(42), Some(900)),
            LiveEvent::PinChanged {
                chat: ChatId("0/0/c".into()),
                pinned: Some(42),
                at: Some(900)
            }
        );
        // An unpin names no message; a push without a server timestamp has no `at`.
        assert_eq!(
            pin_changed("0/0/c".into(), None, None),
            LiveEvent::PinChanged {
                chat: ChatId("0/0/c".into()),
                pinned: None,
                at: None
            }
        );
    }

    #[test]
    fn the_profile_takes_name_avatar_and_status_and_falls_back_to_the_session_guid() {
        let wire = WireProfile {
            guid: Some("g".into()),
            name: Some("Me Myself".into()),
            avatar_id: Some("av".into()),
            status_text: Some("busy".into()),
        };
        assert_eq!(
            profile_of(wire, "me"),
            Profile {
                user: UserId("g".into()),
                name: Some("Me Myself".into()),
                avatar: Some(MediaRef {
                    id: "av".into(),
                    kind: MediaKind::Avatar
                }),
                status_text: Some("busy".into()),
            }
        );
        let bare = WireProfile {
            guid: None,
            name: None,
            avatar_id: None,
            status_text: None,
        };
        assert_eq!(
            profile_of(bare, "me"),
            Profile {
                user: UserId("me".into()),
                name: None,
                avatar: None,
                status_text: None
            }
        );
    }

    #[test]
    fn each_manage_error_maps_to_failed_or_unknown() {
        assert_eq!(
            create_error(ManageError::NotSent(ProtoError::Network("no route".into()))),
            CreateError::Failed(BackendError::Network("no route".into()))
        );
        assert_eq!(
            create_error(ManageError::Rejected(ProtoError::Protocol(
                "create_private_chat failed: nope".into()
            ))),
            CreateError::Failed(BackendError::Protocol(
                "create_private_chat failed: nope".into()
            ))
        );
        assert_eq!(
            create_error(ManageError::Rejected(ProtoError::SessionExpired)),
            CreateError::Failed(BackendError::SessionExpired)
        );
        assert_eq!(
            create_error(ManageError::Unknown(ProtoError::Network(
                "timed out".into()
            ))),
            CreateError::Unknown("network error: timed out".into())
        );
    }

    #[test]
    fn write_only_chat_refuses_creation_whatever_the_chat() {
        assert_eq!(creation_guard(None), Ok(()));
        assert!(matches!(
            creation_guard(Some(&ChatId("self".into()))),
            Err(BackendError::Rejected {
                permanent: true,
                ..
            })
        ));
    }

    #[tokio::test]
    async fn a_guarded_creation_never_reaches_the_connection() {
        let user = UserId("u1".into());
        let guarded = YandexBackend::new(test_session(), Some(ChatId("self".into())));
        // Unbootstrapped: anything that got past the guard would fail with "not bootstrapped".
        assert!(matches!(
            guarded.create_private_chat(&user).await,
            Err(CreateError::Failed(BackendError::Rejected {
                permanent: true,
                ..
            }))
        ));
        let open = YandexBackend::new(test_session(), None);
        assert!(matches!(
            open.create_private_chat(&user).await,
            Err(CreateError::Failed(BackendError::Protocol(_)))
        ));
    }

    #[test]
    fn a_group_request_needs_a_title_within_the_limit_and_a_participant() {
        let who = [UserId("u1".into())];
        assert_eq!(group_request_check("Team", &who), Ok(()));
        assert_eq!(
            group_request_check(&"x".repeat(MAX_CHAT_TITLE), &who),
            Ok(())
        );
        for (title, users) in [
            ("", &who[..]),
            ("  \t", &who[..]),
            ("x".repeat(MAX_CHAT_TITLE + 1).leak(), &who[..]),
            ("Team", &[][..]),
        ] {
            assert!(
                matches!(
                    group_request_check(title, users),
                    Err(BackendError::Rejected {
                        permanent: true,
                        ..
                    })
                ),
                "{title:?} {users:?}"
            );
        }
    }

    #[tokio::test]
    async fn a_guarded_group_creation_never_reaches_the_connection() {
        let users = [UserId("u1".into())];
        let guarded = YandexBackend::new(test_session(), Some(ChatId("self".into())));
        // Unbootstrapped: anything that got past the guard would fail with "not bootstrapped".
        assert!(matches!(
            guarded.create_group_chat("Team", &users).await,
            Err(CreateError::Failed(BackendError::Rejected {
                permanent: true,
                ..
            }))
        ));
        let open = YandexBackend::new(test_session(), None);
        assert!(matches!(
            open.create_group_chat("Team", &users).await,
            Err(CreateError::Failed(BackendError::Protocol(_)))
        ));
        // An invalid request is refused before the connection is even looked at.
        assert!(matches!(
            open.create_group_chat(" ", &users).await,
            Err(CreateError::Failed(BackendError::Rejected {
                permanent: true,
                ..
            }))
        ));
    }

    #[test]
    fn a_channel_request_needs_a_title_within_the_limit() {
        assert_eq!(channel_request_check("News"), Ok(()));
        assert_eq!(channel_request_check(&"x".repeat(MAX_CHAT_TITLE)), Ok(()));
        for title in ["", "  \t", "x".repeat(MAX_CHAT_TITLE + 1).leak()] {
            assert!(
                matches!(
                    channel_request_check(title),
                    Err(BackendError::Rejected {
                        permanent: true,
                        ..
                    })
                ),
                "{title:?}"
            );
        }
    }

    /// The reply the one real creation got (`research-channel.md` R8), sanitised.
    const CHANNEL_REPLY: &str =
        include_str!("../../yandex-proto/tests/fixtures/live-create-channel.json");

    fn channel_reply() -> serde_json::Value {
        serde_json::from_str(CHANNEL_REPLY).unwrap()
    }

    fn channel_id() -> String {
        channel_reply()["data"]["chat_id"].as_str().unwrap().into()
    }

    fn csrf() -> (&'static str, String) {
        ("200 OK", r#"{"token":"t0k"}"#.into())
    }

    #[tokio::test]
    async fn a_guarded_channel_creation_sends_nothing_and_logs_the_kind_only() {
        let (sink, _guards) = capture_debug_log();
        // Two replies are ready: a request that got past the guard would be answered with success.
        let (config, seen) = registry_stub(vec![csrf(), ("200 OK", CHANNEL_REPLY.into())]);
        let (backend, _) = backend_with_config(
            config,
            Some(ChatId("self".into())),
            Vec::new(),
            HashMap::new(),
        )
        .await;
        assert_eq!(
            backend.create_channel("SENTINEL-TITLE").await,
            Err(CreateError::Failed(BackendError::Rejected {
                reason: "создание чатов запрещено BT_WRITE_ONLY_CHAT".into(),
                permanent: true,
            }))
        );
        assert!(seen.lock().unwrap().is_empty(), "no request of any kind");
        let logged = sink.text();
        assert!(
            logged.contains("create_chat") && logged.contains("creation blocked"),
            "{logged}"
        );
        assert!(!logged.contains("SENTINEL-TITLE"), "{logged}");
    }

    #[tokio::test]
    async fn an_unusable_channel_title_is_refused_before_anything_is_sent() {
        let (config, seen) = registry_stub(vec![csrf(), ("200 OK", CHANNEL_REPLY.into())]);
        let (backend, _) = backend_with_config(config, None, Vec::new(), HashMap::new()).await;
        for title in [" ", "x".repeat(MAX_CHAT_TITLE + 1).as_str()] {
            assert!(
                matches!(
                    backend.create_channel(title).await,
                    Err(CreateError::Failed(BackendError::Rejected {
                        permanent: true,
                        ..
                    }))
                ),
                "{title:?}"
            );
        }
        assert!(seen.lock().unwrap().is_empty(), "no request of any kind");
        // The check comes before the connection is looked at.
        let open = YandexBackend::new(test_session(), None);
        assert!(matches!(
            open.create_channel(" ").await,
            Err(CreateError::Failed(BackendError::Rejected {
                permanent: true,
                ..
            }))
        ));
        assert!(matches!(
            open.create_channel("News").await,
            Err(CreateError::Failed(BackendError::Protocol(_)))
        ));
    }

    #[tokio::test]
    async fn a_follow_change_is_sent_once_and_only_to_the_thread_the_guard_names() {
        let thread = ThreadId("100/0/p_1700000000000001".into());
        let named = Some(ChatId(thread.0.clone()));
        let (config, seen) = registry_stub(vec![
            csrf(),
            ("200 OK", r#"{"status":"ok","data":{}}"#.into()),
            csrf(),
            (
                "200 OK",
                r#"{"status":"error","data":{"code":"no_rights"}}"#.into(),
            ),
        ]);
        let (backend, _) = backend_with_config(config, named, Vec::new(), HashMap::new()).await;
        let other = ThreadId("100/0/p_1700000000000002".into());
        assert!(matches!(
            backend.follow_thread(&other, false).await,
            Err(BackendError::Rejected {
                permanent: true,
                ..
            })
        ));
        assert!(seen.lock().unwrap().is_empty(), "nothing is sent");
        assert_eq!(backend.follow_thread(&thread, false).await, Ok(()));
        assert!(backend.follow_thread(&thread, true).await.is_err());
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 4, "two token reads and two writes");
        assert!(seen[1].contains("leave_thread") && seen[3].contains("join_to_thread"));
    }

    #[tokio::test]
    async fn a_mute_is_one_read_and_one_write_and_only_for_the_chat_the_guard_names() {
        let chat = ChatId("0/0/g".into());
        let bucket = |version: u32| {
            json!({"status": "ok", "data": {"buckets": [
                {"bucket_name": "chat_mutings", "bucket_value": {}, "version": version}
            ]}})
            .to_string()
        };
        let conflict = r#"{"status":"error","data":{"code":"object_version_is_mismatch"}}"#;
        let (config, seen) = registry_stub(vec![
            ("200 OK", bucket(7)),
            csrf(),
            ("200 OK", bucket(8)),
            ("200 OK", bucket(8)),
            csrf(),
            ("409 Conflict", conflict.into()),
        ]);
        let named = Some(chat.clone());
        let (backend, _) = backend_with_config(config, named, Vec::new(), HashMap::new()).await;
        let mute = ChatChange::Muted(true);
        assert!(matches!(
            backend
                .change_chat(&ChatId("0/0/other".into()), &mute)
                .await,
            Err(WriteError::Failed(BackendError::Rejected {
                permanent: true,
                ..
            }))
        ));
        assert!(seen.lock().unwrap().is_empty(), "nothing is sent");
        assert_eq!(backend.change_chat(&chat, &mute).await, Ok(()));
        assert!(matches!(
            backend.change_chat(&chat, &mute).await,
            Err(WriteError::Failed(_))
        ));
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 6, "a refused write is not repeated");
        assert!(seen[2].contains("set_bucket") && seen[2].contains(r#""mute":true"#));
    }

    #[tokio::test]
    async fn a_channel_creation_sends_one_request_and_maps_each_reply() {
        let mut without_id = channel_reply();
        without_id["data"]
            .as_object_mut()
            .unwrap()
            .remove("chat_id");
        let (config, seen) = registry_stub(vec![
            csrf(),
            ("200 OK", CHANNEL_REPLY.into()),
            csrf(),
            ("200 OK", without_id.to_string()),
            csrf(),
            (
                "400 Bad Request",
                r#"{"status":"error","data":{"code":"validation_error"}}"#.into(),
            ),
            csrf(),
            ("503 Service Unavailable", "{}".into()),
            csrf(),
            ("drop", String::new()),
        ]);
        let (backend, sent) = backend_with_config(config, None, Vec::new(), HashMap::new()).await;

        assert_eq!(
            backend.create_channel("Test channel").await,
            Ok(Some(ChatId(channel_id())))
        );
        {
            let seen = seen.lock().unwrap();
            assert_eq!(seen.len(), 2, "one CSRF exchange and one creation");
            let request = seen[1].to_lowercase();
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
        assert_eq!(backend.create_channel("T").await, Ok(None));
        assert!(matches!(
            backend.create_channel("T").await,
            Err(CreateError::Failed(BackendError::Protocol(m))) if m.contains("validation_error")
        ));
        assert!(matches!(
            backend.create_channel("T").await,
            Err(CreateError::Unknown(_))
        ));
        assert!(matches!(
            backend.create_channel("T").await,
            Err(CreateError::Unknown(_))
        ));
        assert_eq!(seen.lock().unwrap().len(), 10, "five calls, never retried");
        assert!(
            sent.lock().unwrap().is_empty(),
            "nothing went over the socket"
        );
    }

    #[tokio::test]
    async fn the_log_of_a_channel_creation_holds_the_kind_and_the_outcome_and_no_title() {
        let (sink, _guards) = capture_debug_log();
        let (config, _) = registry_stub(vec![
            csrf(),
            ("200 OK", CHANNEL_REPLY.into()),
            csrf(),
            ("503 Service Unavailable", "SENTINEL-BODY".into()),
        ]);
        let (backend, _) = backend_with_config(config, None, Vec::new(), HashMap::new()).await;
        assert!(matches!(
            backend.create_channel("SENTINEL-TITLE").await,
            Ok(Some(_))
        ));
        assert!(matches!(
            backend.create_channel("SENTINEL-TITLE").await,
            Err(CreateError::Unknown(_))
        ));
        let logged = sink.text();
        let lines: Vec<&str> = logged
            .lines()
            .filter(|l| l.contains("create_chat"))
            .collect();
        assert!(
            lines.iter().any(|l| l.contains("create")),
            "the request is logged: {logged}"
        );
        assert!(
            lines.iter().any(|l| l.contains("named=true")),
            "the outcome is logged: {logged}"
        );
        assert!(
            lines.iter().any(|l| l.contains("unknown=true")),
            "the unknown outcome is logged: {logged}"
        );
        for sentinel in [
            "SENTINEL-TITLE",
            "SENTINEL-BODY",
            &channel_id(),
            "00000000-0000-4000-8000-0000000000e1",
        ] {
            assert!(
                !logged.contains(sentinel),
                "{sentinel} in the log: {logged}"
            );
        }
    }

    #[tokio::test]
    async fn the_id_of_a_created_channel_is_listed_as_a_channel() {
        let list = serde_json::json!({ "Chats": [{
            "ChatId": channel_id(),
            "ChatInfo": { "Name": "Test channel" },
        }] });
        let (backend, _) = backend_with_replies(None, vec![list], HashMap::new()).await;
        let chats = backend.chat_list().await.unwrap();
        assert_eq!(
            chats
                .iter()
                .map(|c| (c.id.0.as_str(), c.kind, c.title.as_str()))
                .collect::<Vec<_>>(),
            [(channel_id().as_str(), ChatKind::Channel, "Test channel")]
        );
    }

    #[tokio::test]
    async fn members_and_profile_need_a_connection() {
        let backend = YandexBackend::new(test_session(), None);
        assert!(matches!(
            backend.members(&private_row(Some("u1"))).await,
            Err(BackendError::Protocol(_))
        ));
        assert!(matches!(
            backend.profile().await,
            Err(BackendError::Protocol(_))
        ));
    }

    fn wire_entry(guid: &str, name: Option<&str>, code: i64, at: Option<i64>) -> WireReactorEntry {
        WireReactorEntry {
            guid: guid.into(),
            display_name: name.map(Into::into),
            avatar_id: None,
            code,
            timestamp: at,
        }
    }

    fn wire_page(
        entries: Vec<WireReactorEntry>,
        skipped: usize,
        oldest: Option<i64>,
    ) -> WireReactors {
        WireReactors {
            raw: entries.len() + skipped,
            entries,
            skipped,
            oldest,
        }
    }

    fn page_of(wire: WireReactors, users: &HashMap<String, WireUser>) -> ReactorsPage {
        reactors_page(&ChatId("0/0/c".into()), 111, wire, "me", users)
    }

    #[test]
    fn a_reactor_takes_its_name_from_the_entry_then_the_cache_then_none() {
        let users = HashMap::from([user("u2", "Cached"), user("u3", "  ")]);
        let page = page_of(
            wire_page(
                vec![
                    wire_entry("u1", Some("Own"), 1, Some(30)),
                    wire_entry("u2", None, 2, Some(20)),
                    wire_entry("u2", Some("   "), 2, Some(20)),
                    wire_entry("u9", None, 3, None),
                    // A blank name in the cache is no name either.
                    wire_entry("u3", None, 4, Some(10)),
                ],
                0,
                Some(10),
            ),
            &users,
        );
        let names: Vec<_> = page.reactors.iter().map(|r| r.name.as_deref()).collect();
        assert_eq!(
            names,
            [Some("Own"), Some("Cached"), Some("Cached"), None, None]
        );
    }

    #[test]
    fn a_reactor_takes_its_avatar_from_the_entry_then_the_cache() {
        let users = HashMap::from([user("u2", "Cached")]);
        let mut with_avatar = wire_entry("u2", Some("Own"), 1, None);
        with_avatar.avatar_id = Some("entry-av".into());
        let page = page_of(
            wire_page(
                vec![
                    with_avatar,
                    wire_entry("u2", None, 1, None),
                    wire_entry("u9", None, 1, None),
                ],
                0,
                None,
            ),
            &users,
        );
        let ids: Vec<_> = page
            .reactors
            .iter()
            .map(|r| r.avatar.as_ref().map(|a| a.id.as_str()))
            .collect();
        assert_eq!(ids, [Some("entry-av"), Some("av-u2"), None]);
        assert!(
            page.reactors
                .iter()
                .flat_map(|r| &r.avatar)
                .all(|a| a.kind == MediaKind::Avatar)
        );
    }

    #[test]
    fn a_reactor_carries_the_code_the_time_and_the_me_flag() {
        let page = page_of(
            wire_page(
                vec![
                    wire_entry("me", Some("Me"), 100101, Some(77)),
                    wire_entry("u1", Some("Ann"), 7, None),
                ],
                0,
                Some(77),
            ),
            &HashMap::new(),
        );
        assert_eq!(
            page.reactors,
            [
                Reactor {
                    user: UserId("me".into()),
                    name: Some("Me".into()),
                    avatar: None,
                    code: ReactionCode(100101),
                    at: Some(77),
                    me: true,
                },
                Reactor {
                    user: UserId("u1".into()),
                    name: Some("Ann".into()),
                    avatar: None,
                    code: ReactionCode(7),
                    at: None,
                    me: false,
                },
            ]
        );
    }

    #[test]
    fn raw_skipped_and_oldest_pass_through_from_the_wire() {
        // The oldest raw entry was dropped as malformed: its timestamp is still the page's oldest,
        // so the cursor does not move back to a newer entry.
        let wire = WireReactors {
            entries: vec![wire_entry("u1", Some("Ann"), 1, Some(50))],
            skipped: 2,
            raw: 3,
            oldest: Some(20),
        };
        let page = page_of(wire, &HashMap::new());
        assert_eq!(
            (page.reactors.len(), page.skipped, page.raw, page.oldest),
            (1, 2, 3, Some(20))
        );
        assert_eq!(page.chat, ChatId("0/0/c".into()));
        assert_eq!((page.timestamp, page.request), (111, 0));

        let empty = page_of(wire_page(Vec::new(), 0, None), &HashMap::new());
        assert_eq!(
            (empty.reactors.len(), empty.skipped, empty.raw, empty.oldest),
            (0, 0, 0, None)
        );
    }

    #[test]
    fn a_failed_user_lookup_keeps_the_fallbacks_and_an_expired_session_is_an_error() {
        let cache = Mutex::new(HashMap::from([user("known", "K")]));
        assert_eq!(
            uncached_users(
                &cache,
                vec!["b".into(), "known".into(), "a".into(), "b".into()]
            ),
            ["a", "b"]
        );
        for failure in [
            ProtoError::Network("no route".into()),
            ProtoError::Protocol("bad reply".into()),
            ProtoError::NotFound,
        ] {
            assert_eq!(absorb_users(&cache, Err(failure)), Ok(()));
        }
        assert_eq!(cache.lock().unwrap().len(), 1);
        assert_eq!(
            absorb_users(&cache, Err(ProtoError::SessionExpired)),
            Err(BackendError::SessionExpired)
        );
        assert_eq!(cache.lock().unwrap().len(), 1);
        let found = vec![user("a", "A").1];
        assert_eq!(absorb_users(&cache, Ok(found)), Ok(()));
        assert!(cache.lock().unwrap().contains_key("a"));
    }

    /// A socket that answers each request with the next scripted body (echoing its `RequestId`)
    /// and records the method and body it was asked for.
    struct ScriptedSocket {
        incoming: tokio::sync::mpsc::UnboundedReceiver<SocketEvent>,
        echo: tokio::sync::mpsc::UnboundedSender<SocketEvent>,
        sent: Arc<Mutex<Vec<(String, serde_json::Value)>>>,
        replies: std::collections::VecDeque<serde_json::Value>,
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
            let request_id = body["RequestId"].clone();
            self.sent.lock().unwrap().push((method.clone(), body));
            let mut reply = self.replies.pop_front().ok_or("no reply scripted")?;
            reply["RequestId"] = request_id;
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

    /// A backend wired to a socket that answers with `replies` in order; `cache` pre-fills the
    /// users cache so no name lookup leaves the process.
    async fn backend_with_replies(
        write_only: Option<ChatId>,
        replies: Vec<serde_json::Value>,
        cache: HashMap<String, WireUser>,
    ) -> (YandexBackend, Arc<Mutex<Vec<(String, serde_json::Value)>>>) {
        backend_with_config(ClientConfig::production(), write_only, replies, cache).await
    }

    async fn backend_with_config(
        config: ClientConfig,
        write_only: Option<ChatId>,
        replies: Vec<serde_json::Value>,
        cache: HashMap<String, WireUser>,
    ) -> (YandexBackend, Arc<Mutex<Vec<(String, serde_json::Value)>>>) {
        let (backend, sent, _) = scripted_backend(config, write_only, replies, cache).await;
        (backend, sent)
    }

    async fn scripted_backend(
        config: ClientConfig,
        write_only: Option<ChatId>,
        replies: Vec<serde_json::Value>,
        cache: HashMap<String, WireUser>,
    ) -> (
        YandexBackend,
        Arc<Mutex<Vec<(String, serde_json::Value)>>>,
        tokio::sync::mpsc::UnboundedSender<SocketEvent>,
    ) {
        let (echo, incoming) = tokio::sync::mpsc::unbounded_channel();
        echo.send(SocketEvent::Text(
            serde_json::json!({ "operation": "subscribed", "subscription-id": "s1" }).to_string(),
        ))
        .unwrap();
        let sent = Arc::new(Mutex::new(Vec::new()));
        let socket = ScriptedSocket {
            incoming,
            echo: echo.clone(),
            sent: sent.clone(),
            replies: replies.into(),
        };
        let backend = YandexBackend::new(test_session(), write_only);
        *backend.users.lock().unwrap() = cache;
        let (client, mut events) = Client::start_with(
            ScriptedConnector(Mutex::new(Some(socket))),
            &test_session(),
            config,
        )
        .unwrap();
        while !matches!(events.recv().await, Some(XivaEvent::Connected { .. })) {}
        *backend.inner.lock().unwrap() = Some(Connection {
            client,
            events: Some(events),
            me: "me".into(),
        });
        (backend, sent, echo)
    }

    fn status_capture() -> serde_json::Value {
        serde_json::from_str(include_str!(
            "../../yandex-proto/tests/fixtures/live-own-status.json"
        ))
        .unwrap()
    }

    fn custom_change() -> StatusChange {
        StatusChange {
            availability: Availability::Busy,
            notifications: Notifications::Disabled,
            duration: std::num::NonZeroU32::new(900),
            custom: Some(CustomStatus {
                text: "SENTINEL-TEXT".into(),
                emoji: "SENTINEL-EMOJI".into(),
            }),
        }
    }

    #[tokio::test]
    async fn saved_statuses_keep_server_order_and_mode_and_log_only_counts() {
        let (sink, _guards) = capture_debug_log();
        let reply = json!({"status": "ok", "data": {"buckets": [{
            "bucket_name": "custom_user_statuses",
            "bucket_value": {"statuses": [
                {"availability": 1, "notification_mode": 1,
                 "text": "SENTINEL-TEXT", "emoji": "SENTINEL-EMOJI"},
                {"availability": 8, "notification_mode": 0,
                 "text": "SENTINEL-BAD", "emoji": "x"},
                {"availability": 3, "notification_mode": 0,
                 "text": "SENTINEL-SECOND", "emoji": "y"}
            ]}
        }]}});
        let (config, seen) = registry_stub(vec![("200 OK", reply.to_string())]);
        let (backend, sent) = backend_with_config(config, None, Vec::new(), HashMap::new()).await;
        let saved = backend.saved_statuses().await.unwrap();
        assert_eq!(
            saved,
            [
                SavedStatus {
                    availability: Availability::Away,
                    notifications: Notifications::Disabled,
                    custom: custom_change().custom.unwrap(),
                },
                SavedStatus {
                    availability: Availability::DoNotDisturb,
                    notifications: Notifications::Enabled,
                    custom: CustomStatus {
                        text: "SENTINEL-SECOND".into(),
                        emoji: "y".into(),
                    },
                },
            ]
        );
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 1);
        assert!(seen[0].contains("get_buckets"));
        assert!(sent.lock().unwrap().is_empty());
        let log = sink.text();
        assert!(
            log.contains("saved_statuses") && log.contains("count=2"),
            "{log}"
        );
        assert!(
            log.contains("skipped=1") && !log.contains("SENTINEL"),
            "{log}"
        );
    }

    #[tokio::test]
    async fn a_saved_edit_is_written_only_on_top_of_the_list_it_was_made_on() {
        let (sink, _guards) = capture_debug_log();
        let bucket = |availability: u8, version: u32, extra: Option<&str>| {
            let mut entry = json!({"availability": availability, "notification_mode": 1,
                "text": "SENTINEL-TEXT", "emoji": "\u{2615}"});
            if let Some(key) = extra {
                entry[key] = json!(1);
            }
            let reply = json!({"status": "ok", "data": {"buckets": [{
                "bucket_name": "custom_user_statuses", "version": version,
                "bucket_value": {"statuses": [entry]}
            }]}});
            ("200 OK", reply.to_string())
        };
        let entry = |text: &str| SavedStatus {
            availability: Availability::Away,
            notifications: Notifications::Disabled,
            custom: CustomStatus {
                text: text.into(),
                emoji: "\u{2615}".into(),
            },
        };
        let before = vec![entry("SENTINEL-TEXT")];
        let edit = SavedStatusEdit {
            before: before.clone(),
            after: vec![entry("SENTINEL-NEW")],
        };
        let refused = |reason: &str| {
            Err(WriteError::Failed(BackendError::Rejected {
                reason: reason.into(),
                permanent: true,
            }))
        };
        let changed = || refused("Список статусов изменился, повторите");
        let conflict = r#"{"status":"error","data":{"code":"object_version_is_mismatch"}}"#;
        let (config, seen) = registry_stub(vec![
            bucket(1, 7, None),
            csrf(),
            ("200 OK", r#"{"status":"ok","data":{"buckets":[]}}"#.into()),
            // The same text and emoji with another availability is another list.
            bucket(2, 8, None),
            // A field the app does not know would be lost.
            bucket(1, 8, Some("new_field")),
            bucket(1, 8, None),
            csrf(),
            ("409 Conflict", conflict.into()),
        ]);
        let (backend, sent) = backend_with_config(config, None, Vec::new(), HashMap::new()).await;
        // Refused before any call: a sixth entry, a blank text, a text of 76 characters.
        for after in [
            vec![entry("a"); 6],
            vec![entry(" ")],
            vec![entry(&"я".repeat(76))],
        ] {
            let edit = SavedStatusEdit {
                before: before.clone(),
                after,
            };
            assert_eq!(
                backend.edit_saved_statuses(&edit).await,
                refused("Такой список статусов сохранить нельзя")
            );
        }
        assert!(seen.lock().unwrap().is_empty());
        assert_eq!(backend.edit_saved_statuses(&edit).await, Ok(()));
        assert_eq!(backend.edit_saved_statuses(&edit).await, changed());
        assert_eq!(
            backend.edit_saved_statuses(&edit).await,
            refused("Список статусов прочитан не полностью, поэтому он не изменён")
        );
        assert_eq!(backend.edit_saved_statuses(&edit).await, changed());
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 8, "no write is repeated");
        let writes: Vec<_> = seen.iter().filter(|r| r.contains("set_bucket")).collect();
        assert_eq!(writes.len(), 2);
        assert!(writes[0].contains("SENTINEL-NEW") && writes[0].contains(r#""version":7"#));
        assert!(sent.lock().unwrap().is_empty(), "no status change");
        let log = sink.text();
        assert!(
            log.contains("set_bucket") && !log.contains("SENTINEL"),
            "{log}"
        );
    }

    #[tokio::test]
    async fn a_guarded_saved_edit_sends_nothing() {
        let (config, seen) = registry_stub(Vec::new());
        let guard = Some(ChatId("0/0/g".into()));
        let (backend, sent) = backend_with_config(config, guard, Vec::new(), HashMap::new()).await;
        let edit = SavedStatusEdit {
            before: Vec::new(),
            after: Vec::new(),
        };
        assert!(matches!(
            backend.edit_saved_statuses(&edit).await,
            Err(WriteError::Failed(BackendError::Rejected {
                permanent: true,
                ..
            }))
        ));
        assert!(seen.lock().unwrap().is_empty() && sent.lock().unwrap().is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn guarded_status_sends_nothing_and_logs_no_content() {
        let (sink, _guards) = capture_debug_log();
        let (backend, sent) = backend_with_replies(
            Some(ChatId("SENTINEL-CHAT".into())),
            vec![status_capture()["set_reply"].take()],
            HashMap::new(),
        )
        .await;
        assert_eq!(
            backend.set_status(custom_change()).await,
            Err(WriteError::Failed(BackendError::Rejected {
                reason: "изменение статуса запрещено BT_WRITE_ONLY_CHAT".into(),
                permanent: true,
            }))
        );
        assert!(sent.lock().unwrap().is_empty());
        let log = sink.text();
        assert!(
            log.contains("set_status") && log.contains("blocked"),
            "{log}"
        );
        assert!(!log.contains("SENTINEL"), "{log}");
    }

    #[tokio::test(start_paused = true)]
    async fn status_ack_and_read_use_the_server_clocks_and_exact_frame() {
        let mut capture = status_capture();
        let (backend, sent) = backend_with_replies(
            None,
            vec![capture["set_reply"].take(), capture["whoami_away"].take()],
            HashMap::new(),
        )
        .await;
        let change = StatusChange::builtin(Availability::Away, std::num::NonZeroU32::new(1800));
        let status = backend.set_status(change.clone()).await.unwrap();
        assert_eq!(status.change, change);
        assert_eq!(status.set_at, Some(1_795_000_100_123_456));
        assert_eq!(
            backend.own_status().await.unwrap(),
            OwnStatusRead {
                status,
                server_time_micros: Some(1_795_000_144_052_697),
            }
        );
        let sent = sent.lock().unwrap();
        assert_eq!(sent.len(), 2);
        let (method, body) = &sent[0];
        assert_eq!(method, "push");
        assert!(body["RequestId"].is_string());
        assert_eq!(
            body,
            &json!({
                "RequestId": body["RequestId"],
                "ClientTransportId": {"XivaSubscriptionId": "s1"},
                "UserAgent": "chats-web/3.22.0",
                "ClientMessage": {
                    "LogData": {"YandexUid": "uid-test"},
                    "UserStatus": {"Availability": 1, "NotificationMode": 0, "Duration": 1800}
                },
                "Meta": {"Origin": 27},
                "ClientSupportedFeatures": 0
            })
        );
        assert_eq!(sent[1].0, "whoami");
    }

    #[tokio::test(start_paused = true)]
    async fn status_refusals_keep_permanence_and_uncertain_writes_are_never_retried() {
        let (backend, sent) = backend_with_replies(
            None,
            vec![
                json!({"Status": 15}),
                json!({"Status": 18}),
                json!({"Status": 9, "MessageInfo": {"TimestampMcs": 10}}),
                json!({"MessageInfo": {"TimestampMcs": 10}}),
                json!({"Status": 1, "MessageInfo": {}}),
                json!({"Status": 8}),
                // With no further reply scripted the socket drops the next send.
            ],
            HashMap::new(),
        )
        .await;
        for (reason, permanent) in [("NO_PERMISSION (15)", true), ("THROTTLED (18)", false)] {
            assert_eq!(
                backend.set_status(custom_change()).await,
                Err(WriteError::Failed(BackendError::Rejected {
                    reason: reason.into(),
                    permanent,
                }))
            );
        }
        for _ in 0..5 {
            assert!(matches!(
                backend.set_status(custom_change()).await,
                Err(WriteError::Unknown(_))
            ));
        }
        assert_eq!(sent.lock().unwrap().len(), 7);
    }

    /// Xiva push header: msgpack [1, "messenger", "event", 1], then the data marker.
    fn push_frame(body: &serde_json::Value) -> SocketEvent {
        let mut bytes = b"\x03\x94\x01\xa9messenger\xa5event\x01\x05".to_vec();
        bytes.extend_from_slice(&[0; 11]);
        serde_json::to_writer(&mut bytes, body).unwrap();
        SocketEvent::Binary(bytes)
    }

    fn status_push(guid: &str, at: i64, status: &serde_json::Value) -> SocketEvent {
        push_frame(&json!({
            "ServerMessageInfo": {"From": {"Guid": guid}, "Timestamp": at},
            "ClientMessage": {"UserStatus": status},
        }))
    }

    pub(crate) async fn heartbeat_event(guid: &str, at: i64) -> ClientEvent {
        let mut body: serde_json::Value = serde_json::from_str(include_str!(
            "../../yandex-proto/tests/fixtures/live-push-heartbeat.json"
        ))
        .unwrap();
        body["ServerMessageInfo"]["From"]["Guid"] = guid.into();
        body["ServerMessageInfo"]["Timestamp"] = at.into();
        let (backend, _, socket) = scripted_backend(
            ClientConfig::production(),
            None,
            vec![json!({})],
            HashMap::new(),
        )
        .await;
        let live = backend.subscribe().await.unwrap();
        socket.send(push_frame(&body)).unwrap();
        let event = tokio::time::timeout(Duration::from_secs(2), live.recv())
            .await
            .unwrap()
            .unwrap();
        let LiveEvent::PersonPresence { user, presence } = event else {
            panic!("expected the heartbeat in the adapter's live stream");
        };
        ClientEvent::presence_push(user, presence)
    }

    #[tokio::test]
    async fn card_presence_read_keeps_the_server_window_and_does_not_write() {
        let reply = json!({
            "CurrentTime": 110_000_000,
            "LastMessage": {
                "ServerMessageInfo": {"From": {"Guid": "other"}, "Timestamp": 100_000_000},
                "ClientMessage": {"Heartbeat": {"Type": 2, "OnlineUntil": 35}}
            }
        });
        let (backend, sent) = backend_with_replies(None, vec![reply], HashMap::new()).await;
        assert_eq!(
            backend
                .subscribe_presence(&UserId("other".into()))
                .await
                .unwrap(),
            Presence::Online {
                last_seen: 100_000_000,
                until: 135_000_000
            }
        );
        let sent = sent.lock().unwrap();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, "subscribe");
        assert_eq!(sent[0].1["ToGuid"], "other");
        assert_eq!(sent[0].1["MessageBodyType"], 2);
    }

    #[tokio::test(start_paused = true)]
    async fn only_own_status_is_routed_and_debug_logs_never_carry_the_content() {
        let (sink, _guards) = capture_debug_log();
        let status = json!({
            "Availability": 2, "NotificationMode": 1, "Duration": 900,
            "CustomStatus": {"Text": "SENTINEL-TEXT", "Emoji": "SENTINEL-EMOJI"}
        });
        let (backend, sent, socket) = scripted_backend(
            ClientConfig::production(),
            None,
            vec![
                json!({"Status": 1, "MessageInfo": {"TimestampMcs": 10}}),
                json!({"UserStatusInfo": {"UserStatus": status, "Timestamp": 10}}),
                json!({}),
            ],
            HashMap::new(),
        )
        .await;
        let expected = OwnStatus {
            change: custom_change(),
            set_at: Some(10),
        };
        assert_eq!(backend.set_status(custom_change()).await.unwrap(), expected);
        assert_eq!(backend.own_status().await.unwrap().status, expected);
        assert_eq!(
            sent.lock().unwrap()[0].1["ClientMessage"]["UserStatus"],
            status
        );
        let live = backend.subscribe().await.unwrap();
        socket.send(status_push("other", 9, &status)).unwrap();
        socket.send(status_push("me", 10, &status)).unwrap();
        assert_eq!(live.recv().await.unwrap(), LiveEvent::OwnStatus(expected));
        socket.send(status_push("me", 11, &json!({}))).unwrap();
        assert_eq!(
            live.recv().await.unwrap(),
            LiveEvent::OwnStatus(OwnStatus {
                change: StatusChange::builtin(Availability::Default, None),
                set_at: Some(11),
            })
        );
        let log = sink.text();
        for kind in ["set_status", "own_status", "status_push"] {
            assert!(
                log.lines().any(|l| l.contains(kind) && l.contains("ok")),
                "{log}"
            );
        }
        assert!(!log.contains("SENTINEL"), "{log}");
    }

    #[tokio::test(start_paused = true)]
    async fn status_subscription_is_own_only_renewed_and_restarted_on_connect() {
        let mut config = ClientConfig::production();
        config.xiva.first_ping_timeout = Duration::from_secs(120);
        let (backend, sent, socket) = scripted_backend(
            config,
            Some(ChatId("self".into())),
            vec![json!({}); 4],
            HashMap::new(),
        )
        .await;
        let live = backend.subscribe().await.unwrap();
        let check = |n: usize, id: &str| {
            let sent = sent.lock().unwrap();
            assert_eq!(sent.len(), n);
            let (method, body) = &sent[n - 1];
            assert_eq!(method, "subscribe");
            assert_eq!(body["ToGuids"], json!(["me"]));
            assert_eq!(body["MessageBodyTypes"], json!([26]));
            assert_eq!(body["ClientTransportId"]["XivaSubscriptionId"], id);
        };
        tokio::time::sleep(Duration::from_secs(29)).await;
        check(1, "s1");
        tokio::time::sleep(Duration::from_secs(2)).await;
        check(2, "s1");
        socket
            .send(SocketEvent::Text(
                json!({"operation": "subscribed", "subscription-id": "s2"}).to_string(),
            ))
            .unwrap();
        assert_eq!(live.recv().await.unwrap(), LiveEvent::Reconnected);
        tokio::time::sleep(Duration::from_millis(10)).await;
        check(3, "s2");
        tokio::time::sleep(Duration::from_secs(31)).await;
        check(4, "s2");
    }

    #[tokio::test(start_paused = true)]
    async fn reactors_pass_the_received_limit_and_cursor_to_the_server_and_map_the_page() {
        let reply = serde_json::json!({ "UserReactions": [
            { "Timestamp": 300, "Type": 100101,
              "UserInfo": { "Guid": "me", "DisplayName": "Me", "AvatarId": "av-me" } },
            { "Timestamp": 200, "Type": 7, "UserInfo": { "Guid": "u2" } },
            { "Timestamp": 100, "UserInfo": { "Guid": "u3", "DisplayName": "No type" } },
        ] });
        // BT_WRITE_ONLY_CHAT names another chat: a read is not a write and is not guarded.
        let (backend, sent) = backend_with_replies(
            Some(ChatId("self".into())),
            vec![reply.clone(), reply],
            HashMap::from([user("u2", "Cached")]),
        )
        .await;
        let chat = ChatId("0/0/other".into());

        let page = backend.reactors(&chat, 111, Some(500), 17).await.unwrap();
        assert_eq!(page.chat, chat);
        assert_eq!((page.timestamp, page.request), (111, 0));
        assert_eq!((page.raw, page.skipped, page.oldest), (3, 1, Some(100)));
        let who: Vec<_> = page
            .reactors
            .iter()
            .map(|r| (r.user.0.as_str(), r.name.as_deref(), r.me))
            .collect();
        assert_eq!(
            who,
            [("me", Some("Me"), true), ("u2", Some("Cached"), false)]
        );

        backend.reactors(&chat, 111, None, 5).await.unwrap();
        let sent = sent.lock().unwrap();
        let (method, body) = &sent[0];
        assert_eq!(method, "list_reactions");
        assert_eq!(
            (
                body["ChatId"].as_str(),
                body["Timestamp"].as_i64(),
                body["Limit"].as_u64(),
                body["MaxTimestamp"].as_i64()
            ),
            (Some("0/0/other"), Some(111), Some(17), Some(500))
        );
        let (_, body) = &sent[1];
        assert_eq!(body["Limit"].as_u64(), Some(5));
        assert!(body.get("MaxTimestamp").is_none(), "{body}");
    }

    #[tokio::test]
    async fn reactors_need_a_connection_and_the_write_guard_does_not_apply() {
        let guarded = YandexBackend::new(test_session(), Some(ChatId("self".into())));
        // Unbootstrapped: a guard refusal would be `Rejected`; a read reaches the connection check.
        assert!(matches!(
            guarded
                .reactors(&ChatId("0/0/other".into()), 1, None, 30)
                .await,
            Err(BackendError::Protocol(_))
        ));
    }

    fn history_reply(chat: &str, rows: Vec<serde_json::Value>) -> serde_json::Value {
        let rows: Vec<_> = rows
            .into_iter()
            .map(|row| serde_json::json!({ "ServerMessage": row }))
            .collect();
        serde_json::json!({ "Chats": [{ "ChatId": chat, "Messages": rows }] })
    }

    fn server_row(
        chat: &str,
        ts: i64,
        from: &str,
        deleted: bool,
        content: serde_json::Value,
    ) -> serde_json::Value {
        let mut plain = serde_json::json!({ "ChatId": chat });
        plain
            .as_object_mut()
            .unwrap()
            .extend(content.as_object().unwrap().clone());
        serde_json::json!({
            "ClientMessage": { "Plain": plain },
            "ServerMessageInfo": { "Timestamp": ts, "Deleted": deleted, "From": { "Guid": from } },
        })
    }

    #[tokio::test(start_paused = true)]
    async fn the_preview_of_a_message_is_one_history_read_and_names_the_author() {
        let chat = "0/0/c";
        let text = |ts, from, text| {
            server_row(
                chat,
                ts,
                from,
                false,
                serde_json::json!({ "Text": { "MessageText": text } }),
            )
        };
        let photo = server_row(
            chat,
            200,
            "u1",
            false,
            serde_json::json!({ "Image": { "FileInfo": { "Id2": "f1" }, "Width": 4, "Height": 3 } }),
        );
        let deleted = server_row(chat, 300, "u1", true, serde_json::json!({}));
        // The server answers a limit-1 read with the one row at or below the bound.
        let replies = vec![
            history_reply(chat, vec![text(100, "u1", "привет")]),
            history_reply(chat, vec![photo]),
            history_reply(chat, vec![deleted]),
            history_reply(chat, vec![text(400, "me", "мой текст")]),
        ];
        // BT_WRITE_ONLY_CHAT names another chat: a read is not a write and is not guarded.
        let (backend, sent) = backend_with_replies(
            Some(ChatId("self".into())),
            replies,
            HashMap::from([user("u1", "Ann"), user("me", "Me")]),
        )
        .await;
        let chat = ChatId(chat.into());
        let preview = |p: Option<MessagePreview>| {
            let p = p.unwrap();
            (p.author, p.text, p.timestamp)
        };

        assert_eq!(
            preview(backend.message_preview(&chat, 100).await.unwrap()),
            (Some("Ann".into()), "привет".into(), 100)
        );
        assert_eq!(
            preview(backend.message_preview(&chat, 200).await.unwrap()),
            (Some("Ann".into()), "Фото".into(), 200)
        );
        assert_eq!(
            preview(backend.message_preview(&chat, 300).await.unwrap()),
            (Some("Ann".into()), "Сообщение удалено".into(), 300)
        );
        assert_eq!(
            preview(backend.message_preview(&chat, 400).await.unwrap()),
            (Some("Вы".into()), "мой текст".into(), 400)
        );

        let sent = sent.lock().unwrap();
        let asked: Vec<_> = sent
            .iter()
            .map(|(method, body)| {
                (
                    method.as_str(),
                    body["ChatId"].as_str(),
                    body["MaxTimestamp"].as_i64(),
                    body["Limit"].as_u64(),
                )
            })
            .collect();
        assert_eq!(
            asked,
            [
                ("history", Some("0/0/c"), Some(101), Some(1)),
                ("history", Some("0/0/c"), Some(201), Some(1)),
                ("history", Some("0/0/c"), Some(301), Some(1)),
                ("history", Some("0/0/c"), Some(401), Some(1)),
            ]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_message_the_server_no_longer_returns_has_no_preview() {
        let chat = "0/0/c";
        let other = server_row(
            chat,
            50,
            "u1",
            false,
            serde_json::json!({ "Text": { "MessageText": "другое" } }),
        );
        let (backend, _) = backend_with_replies(
            None,
            vec![
                history_reply(chat, vec![other]),
                history_reply(chat, vec![]),
                serde_json::json!({ "Chats": [] }),
            ],
            HashMap::from([user("u1", "Ann")]),
        )
        .await;
        let chat = ChatId(chat.into());
        for _ in 0..3 {
            assert_eq!(backend.message_preview(&chat, 100).await, Ok(None));
        }
    }

    #[tokio::test]
    async fn a_preview_needs_a_connection() {
        let backend = YandexBackend::new(test_session(), None);
        assert!(matches!(
            backend.message_preview(&ChatId("0/0/c".into()), 1).await,
            Err(BackendError::Protocol(_))
        ));
    }

    /// The live channel refusal (2026-11-27): `Status` 4, `ErrorInfo.Message`, no `Details`.
    #[tokio::test(start_paused = true)]
    async fn a_refused_reactor_list_carries_the_servers_reason() {
        let refusal = |message: &str| serde_json::json!({ "ErrorInfo": { "Message": message, "WorkerId": 137 }, "Status": 4 });
        let (backend, _) = backend_with_replies(
            None,
            vec![
                refusal("reactions are anonymous"),
                serde_json::json!({ "Status": 4 }),
            ],
            HashMap::new(),
        )
        .await;
        let chat = ChatId("0/0/channel".into());

        assert_eq!(
            backend.reactors(&chat, 111, None, 30).await,
            Err(BackendError::Rejected {
                reason: "Сервер отказал: reactions are anonymous (status 4 ENTITY_NOT_FOUND)"
                    .into(),
                permanent: true
            })
        );
        // Without a reason the ordinary protocol failure stays.
        assert!(matches!(
            backend.reactors(&chat, 111, None, 30).await,
            Err(BackendError::Protocol(m)) if m == "status 4 ENTITY_NOT_FOUND"
        ));
    }

    #[test]
    fn only_a_refusal_with_a_reason_becomes_a_rejection_of_the_list() {
        assert_eq!(
            reactors_error(ProtoError::Protocol(
                "status 4 ENTITY_NOT_FOUND: message not found".into()
            )),
            BackendError::Rejected {
                reason: "Сервер отказал: message not found (status 4 ENTITY_NOT_FOUND)".into(),
                permanent: true
            }
        );
        assert_eq!(
            reactors_error(ProtoError::Protocol("UserReactions is not an array".into())),
            BackendError::Protocol("UserReactions is not an array".into())
        );
        assert_eq!(
            reactors_error(ProtoError::SessionExpired),
            BackendError::SessionExpired
        );
        assert_eq!(
            reactors_error(ProtoError::Network("down".into())),
            BackendError::Network("down".into())
        );
    }

    /// Collects what the tracing macros print at `debug` and above on this thread, until the
    /// returned guards drop.
    #[derive(Clone, Default)]
    struct LogSink(Arc<Mutex<Vec<u8>>>);

    impl std::io::Write for LogSink {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl tracing_subscriber::fmt::MakeWriter<'_> for LogSink {
        type Writer = Self;
        fn make_writer(&self) -> Self {
            self.clone()
        }
    }

    impl LogSink {
        fn text(&self) -> String {
            String::from_utf8_lossy(&self.0.lock().unwrap()).into_owned()
        }
    }

    fn capture_debug_log() -> (
        LogSink,
        (
            tracing::subscriber::DefaultGuard,
            tracing::dispatcher::Dispatch,
        ),
    ) {
        let sink = LogSink::default();
        let guard = tracing::subscriber::set_default(
            tracing_subscriber::fmt()
                .with_writer(sink.clone())
                .with_max_level(tracing::Level::DEBUG)
                .with_ansi(false)
                .finish(),
        );
        // With a single registered dispatcher tracing rebuilds callsite interest from the calling
        // thread's default, which `set_default` has not installed yet, so a callsite that another
        // test already hit stays disabled for this capture. A second registered dispatcher makes
        // it consider all of them.
        let second = tracing::Dispatch::new(tracing::subscriber::NoSubscriber::default());
        (sink, (guard, second))
    }

    /// A refusal's reason belongs to the reactor list alone: every other read fails with the
    /// status code and name, so the engine's `%error` log lines and the failure text carry no
    /// server text.
    #[tokio::test(start_paused = true)]
    async fn a_refusal_outside_the_reactor_list_carries_no_server_reason() {
        let (sink, _guards) = capture_debug_log();
        let refusal = || serde_json::json!({ "ErrorInfo": { "Message": "server-secret-reason", "WorkerId": 1 }, "Status": 4 });
        let (backend, _) =
            backend_with_replies(None, vec![refusal(), refusal()], HashMap::new()).await;

        let history = backend
            .history(&ChatId("0/0/c".into()), None, 30)
            .await
            .unwrap_err();
        let profile = backend.profile().await.unwrap_err();
        for error in [history, profile] {
            // What the engine's `tracing::warn!(%error, ..)` and the failure text print.
            assert_eq!(
                error.to_string(),
                "protocol error: status 4 ENTITY_NOT_FOUND"
            );
        }
        let logged = sink.text();
        assert!(logged.contains("ENTITY_NOT_FOUND"), "{logged}");
        assert!(!logged.contains("server-secret-reason"), "{logged}");
    }

    /// Runs one `mark_seen` against a socket that answers `reply`; returns its result and the log.
    async fn mark_seen_answered(reply: serde_json::Value) -> (Result<(), BackendError>, String) {
        let (sink, _guards) = capture_debug_log();
        let (backend, sent) = backend_with_replies(None, vec![reply], HashMap::new()).await;
        let result = backend.mark_seen(&ChatId("0/0/c".into()), 41, 7).await;
        assert_eq!(
            sent.lock().unwrap().len(),
            1,
            "exactly one request, no retry"
        );
        (result, sink.text())
    }

    #[tokio::test(start_paused = true)]
    async fn a_duplicate_answer_to_a_read_report_is_a_success_logged_once_at_debug() {
        let (result, logged) = mark_seen_answered(serde_json::json!({ "Status": 8 })).await;
        assert_eq!(result, Ok(()));
        let duplicates: Vec<_> = logged.lines().filter(|l| l.contains("DUPLICATE")).collect();
        assert_eq!(duplicates.len(), 1, "{logged}");
        let line = duplicates[0];
        assert!(line.contains("DEBUG"), "{line}");
        assert!(
            line.contains("chat=0/0/c") && line.contains("timestamp=41") && line.contains("seq=7"),
            "{line}"
        );
        assert!(
            !logged.contains("WARN") && !logged.contains("ERROR"),
            "{logged}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_committed_answer_to_a_read_report_is_a_success_with_no_duplicate_line() {
        let (result, logged) = mark_seen_answered(serde_json::json!({ "Status": 1 })).await;
        assert_eq!(result, Ok(()));
        assert!(!logged.contains("DUPLICATE"), "{logged}");
        assert!(
            !logged.contains("WARN") && !logged.contains("ERROR"),
            "{logged}"
        );
    }

    #[test]
    fn only_a_duplicate_commit_status_is_noted() {
        let (sink, _guards) = capture_debug_log();
        let chat = ChatId("0/0/c".into());
        for status in [1, 8] {
            note_seen_commit(
                &Committed {
                    status,
                    message: None,
                },
                &chat,
                41,
                7,
            );
        }
        let logged = sink.text();
        assert_eq!(logged.matches("DUPLICATE").count(), 1, "{logged}");
    }

    #[test]
    fn backend_error_drops_only_the_refusal_reason() {
        assert_eq!(
            backend_error(ProtoError::Protocol(
                "status 4 ENTITY_NOT_FOUND: secret".into()
            )),
            BackendError::Protocol("status 4 ENTITY_NOT_FOUND".into())
        );
        assert_eq!(
            backend_error(ProtoError::Protocol("status 4 ENTITY_NOT_FOUND".into())),
            BackendError::Protocol("status 4 ENTITY_NOT_FOUND".into())
        );
        assert_eq!(
            backend_error(ProtoError::Protocol("push url: a: b".into())),
            BackendError::Protocol("push url: a: b".into())
        );
    }

    // ---- user card (UC 3.1) ----

    const OWN: &str = "me";
    const OTHER: &str = "00000000-0000-4000-8000-0000000000a1";

    fn wire_card(guid: &str) -> WireUserCard {
        WireUserCard {
            guid: guid.into(),
            display_name: Some("<name>".into()),
            avatar_id: Some("av-1".into()),
            position: Some("<position>".into()),
            department: Some("<department>".into()),
            email: Some("<email>".into()),
            nickname: Some("<nickname>".into()),
            deleted: false,
        }
    }

    #[test]
    fn the_card_maps_every_line_and_the_avatar_is_an_avatar_ref() {
        let card = card_of(wire_card(OTHER), OWN);
        assert_eq!(
            card,
            UserCard {
                user: UserId(OTHER.into()),
                name: Some("<name>".into()),
                avatar: Some(MediaRef {
                    id: "av-1".into(),
                    kind: MediaKind::Avatar
                }),
                position: Some("<position>".into()),
                department: Some("<department>".into()),
                email: Some("<email>".into()),
                nickname: Some("<nickname>".into()),
                deleted: false,
                me: false,
            }
        );
        assert_eq!(card_fields(&card), 6);
    }

    #[test]
    fn only_the_own_guid_is_me_and_a_missing_line_stays_none() {
        assert!(card_of(wire_card(OWN), OWN).me);
        let sparse = card_of(
            WireUserCard {
                display_name: None,
                avatar_id: None,
                position: None,
                department: None,
                email: None,
                nickname: None,
                deleted: true,
                ..wire_card(OTHER)
            },
            OWN,
        );
        assert_eq!(
            sparse,
            UserCard {
                user: UserId(OTHER.into()),
                name: None,
                avatar: None,
                position: None,
                department: None,
                email: None,
                nickname: None,
                deleted: true,
                me: false,
            }
        );
        assert_eq!(card_fields(&sparse), 0);
    }

    /// Serves one plain-HTTP reply per request, in order; returns the registry config for it and
    /// the raw requests seen.
    fn registry_stub(
        replies: Vec<(&'static str, String)>,
    ) -> (ClientConfig, Arc<Mutex<Vec<String>>>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        std::thread::spawn(move || {
            for (status, body) in replies {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buf = vec![0u8; 16384];
                let n = stream.read(&mut buf).unwrap_or(0);
                log.lock()
                    .unwrap()
                    .push(String::from_utf8_lossy(&buf[..n]).into_owned());
                if status == "drop" {
                    // The request was read and the connection ends with no reply.
                    continue;
                }
                let response = format!(
                    "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(response.as_bytes());
            }
        });
        let mut config = ClientConfig::production();
        config.registry.api_url = format!("{base}/api/");
        config.registry.csrf_url = format!("{base}/csrf/");
        (config, seen)
    }

    fn users_reply(records: serde_json::Value) -> String {
        serde_json::json!({ "status": "ok", "data": { "users": records } }).to_string()
    }

    fn record(guid: &str) -> serde_json::Value {
        serde_json::json!({
            "guid": guid, "display_name": "SENTINEL-NAME", "avatar_id": "sentinel-avatar",
            "nickname": "SENTINEL-NICK",
            "employee_info": { "position": "SENTINEL-POSITION",
                               "department": { "name": "SENTINEL-DEPARTMENT" } },
            "contacts": [{ "type": "email", "value": "sentinel@example.invalid", "default": true }],
        })
    }

    #[tokio::test]
    async fn common_chats_keep_only_groups_in_server_order_and_never_write() {
        let mut fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../yandex-proto/tests/fixtures/synthetic-common-chats.json"
        ))
        .unwrap();
        let mut data = fixture["shared"].take();
        let rows = data["chats"].as_array_mut().unwrap();
        rows.insert(1, json!({"chat_id": "1/0/channel"}));
        rows.insert(2, json!({"chat_id": "other_me"}));
        rows.push(json!({"chat_id": "0/0/third", "name": "  "}));
        let reply = json!({"status": "ok", "data": data});
        let (config, seen) = registry_stub(vec![("200 OK", reply.to_string())]);
        let (backend, sent) = backend_with_config(config, None, Vec::new(), HashMap::new()).await;
        let items = backend.common_chats(&UserId(OTHER.into())).await.unwrap();
        assert_eq!(
            items,
            [
                CommonChat {
                    chat: ChatId("0/0/first".into()),
                    title: "Group A".into(),
                    avatar: Some(MediaRef {
                        id: "image".into(),
                        kind: MediaKind::Avatar
                    }),
                },
                CommonChat {
                    chat: ChatId("0/0/second".into()),
                    title: "Group B".into(),
                    avatar: None
                },
                CommonChat {
                    chat: ChatId("0/0/third".into()),
                    title: "Без названия".into(),
                    avatar: None
                },
            ]
        );
        assert!(sent.lock().unwrap().is_empty());
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 1);
        assert!(seen[0].contains("get_chats_info"));
        assert!(seen[0].contains(&format!(r#""common_with":"{OTHER}""#)));
    }

    #[tokio::test]
    async fn a_card_read_asks_for_that_person_alone_and_leaves_the_users_map_as_it_was() {
        let (config, seen) = registry_stub(vec![(
            "200 OK",
            users_reply(serde_json::json!([record(OTHER)])),
        )]);
        let cache = HashMap::from([user("a", "A")]);
        let (backend, sent) = backend_with_config(config, None, Vec::new(), cache.clone()).await;

        let card = backend
            .user_card(&UserId(OTHER.into()))
            .await
            .unwrap()
            .expect("a card");
        assert_eq!(card.user, UserId(OTHER.into()));
        assert_eq!(card.name.as_deref(), Some("SENTINEL-NAME"));
        assert_eq!(card.email.as_deref(), Some("sentinel@example.invalid"));
        assert!(!card.me);
        assert_eq!(
            *backend.users.lock().unwrap(),
            cache,
            "no card line enters the users map"
        );
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 1, "one request");
        assert!(
            seen[0].contains("get_users_data")
                && seen[0].contains(&format!(r#""guids":["{OTHER}"]"#)),
            "{}",
            seen[0]
        );
        assert!(
            sent.lock().unwrap().is_empty(),
            "nothing went over the socket"
        );
    }

    #[tokio::test]
    async fn the_own_guid_is_me_and_no_record_is_no_card() {
        let (config, _) = registry_stub(vec![
            ("200 OK", users_reply(serde_json::json!([record(OWN)]))),
            ("200 OK", users_reply(serde_json::json!([]))),
            ("404 Not Found", String::new()),
        ]);
        let (backend, _) = backend_with_config(config, None, Vec::new(), HashMap::new()).await;
        let own = backend.user_card(&UserId(OWN.into())).await.unwrap();
        assert!(own.is_some_and(|card| card.me));
        assert_eq!(backend.user_card(&UserId(OTHER.into())).await, Ok(None));
        assert_eq!(backend.user_card(&UserId(OTHER.into())).await, Ok(None));
    }

    #[tokio::test]
    async fn a_failed_card_read_is_an_error_mapped_like_the_other_reads() {
        let (config, _) = registry_stub(vec![
            ("401 Unauthorized", String::new()),
            ("500 Internal Server Error", "oops".into()),
        ]);
        let (backend, _) = backend_with_config(config, None, Vec::new(), HashMap::new()).await;
        let who = UserId(OTHER.into());
        assert_eq!(
            backend.user_card(&who).await,
            Err(BackendError::SessionExpired)
        );
        assert!(matches!(
            backend.user_card(&who).await,
            Err(BackendError::Protocol(_))
        ));
        let unbootstrapped = YandexBackend::new(test_session(), None);
        assert_eq!(
            unbootstrapped.user_card(&who).await,
            Err(BackendError::Protocol("not bootstrapped".into()))
        );
    }

    #[tokio::test]
    async fn a_card_read_logs_no_line_of_the_card_at_debug_and_above() {
        let (sink, _guards) = capture_debug_log();
        let (config, _) = registry_stub(vec![
            ("200 OK", users_reply(serde_json::json!([record(OTHER)]))),
            ("500 Internal Server Error", "SENTINEL-BODY".into()),
        ]);
        let (backend, _) = backend_with_config(config, None, Vec::new(), HashMap::new()).await;
        let who = UserId(OTHER.into());
        assert!(backend.user_card(&who).await.unwrap().is_some());
        assert!(backend.user_card(&who).await.is_err());
        let logged = sink.text();
        assert!(logged.contains("user card mapped"), "{logged}");
        for sentinel in [
            "SENTINEL-NAME",
            "SENTINEL-NICK",
            "SENTINEL-POSITION",
            "SENTINEL-DEPARTMENT",
            "SENTINEL-BODY",
            "sentinel@example.invalid",
            "sentinel-avatar",
            OTHER,
        ] {
            assert!(
                !logged.contains(sentinel),
                "{sentinel} in the log: {logged}"
            );
        }
    }

    /// The reply to the chat-list read: one private chat whose entry names the partner `entry_name`.
    fn private_list_reply(entry_name: &str) -> serde_json::Value {
        serde_json::json!({ "Chats": [{
            "ChatId": "0/0/u1_me",
            "PrivateChatInfo": {},
            "PartnerInfo": { "Guid": "u1", "DisplayName": entry_name },
        }] })
    }

    #[tokio::test]
    async fn the_chat_list_names_a_private_chat_by_the_registry_and_a_failed_lookup_by_the_entry() {
        let found = serde_json::json!([{ "guid": "u1", "display_name": "Иван Петров" }]);
        let (config, seen) = registry_stub(vec![("200 OK", users_reply(found))]);
        let (backend, sent) = backend_with_config(
            config,
            None,
            vec![private_list_reply("Unknown")],
            HashMap::new(),
        )
        .await;
        let chats = backend.chat_list().await.unwrap();
        assert_eq!(
            chats.iter().map(|c| c.title.as_str()).collect::<Vec<_>>(),
            ["Иван Петров"]
        );
        assert_eq!(sent.lock().unwrap().len(), 1, "one chat-list read");
        {
            let seen = seen.lock().unwrap();
            assert_eq!(seen.len(), 1, "one lookup, for the one partner");
            assert!(
                seen[0].contains("get_users_data") && seen[0].contains(r#""guids":["u1"]"#),
                "{}",
                seen[0]
            );
        }
        assert_eq!(
            backend
                .known
                .lock()
                .unwrap()
                .titles
                .get("0/0/u1_me")
                .map(String::as_str),
            Some("Иван Петров"),
            "a search hit shows the same name"
        );

        // The lookup fails: names are cosmetic, the chat keeps the name of its entry.
        let (config, _) = registry_stub(vec![("500 Internal Server Error", "oops".into())]);
        let (backend, _) = backend_with_config(
            config,
            None,
            vec![private_list_reply("Unknown")],
            HashMap::new(),
        )
        .await;
        let chats = backend.chat_list().await.unwrap();
        assert_eq!(
            chats.iter().map(|c| c.title.as_str()).collect::<Vec<_>>(),
            ["Unknown"]
        );
    }

    // ---- the thread list (THREADS 3.3) ----

    const THREAD_PARENT_CHAT: &str = "0/0/aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";

    /// The id of the thread of the message `tag` of `THREAD_PARENT_CHAT`.
    fn thread_chat(tag: i64) -> String {
        format!(
            "100/0/aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa_{}",
            1_784_000_000_001_000 + tag
        )
    }

    /// A list entry with only the counters.
    fn thread_entry(id: &str, last_seq: i64) -> serde_json::Value {
        serde_json::json!({
            "ChatId": id,
            "LastSeqNo": last_seq,
            "LastTsMcs": 1_784_000_000_002_000i64 + last_seq,
        })
    }

    /// The entry with the parent message inline, from `ann`, and its `ThreadState` when given.
    fn with_parent(
        mut entry: serde_json::Value,
        chat: &str,
        text: &str,
        state_seq: Option<i64>,
    ) -> serde_json::Value {
        let mut info = serde_json::json!({
            "From": { "Guid": "ann", "DisplayName": "Ann" },
            "Timestamp": 1_784_000_000_001_001i64,
            "SeqNo": 7,
        });
        if let Some(seq) = state_seq {
            info["ThreadState"] = serde_json::json!({ "LastSeqNo": seq, "LastTsMcs": 1 });
        }
        entry["ThreadParentMessage"] = serde_json::json!({
            "ClientMessage": { "Plain": { "ChatId": chat, "Text": { "MessageText": text } } },
            "ServerMessageInfo": info,
        });
        entry
    }

    fn threads_reply(entries: Vec<serde_json::Value>) -> serde_json::Value {
        serde_json::json!({ "Chats": entries })
    }

    /// A backend that knows the parent chat's title and answers with `replies`; `ann`, the
    /// author of every parent, is cached so that no name lookup leaves the process.
    async fn threads_backend(
        replies: Vec<serde_json::Value>,
    ) -> (YandexBackend, Arc<Mutex<Vec<(String, serde_json::Value)>>>) {
        let (backend, sent) =
            backend_with_replies(None, replies, HashMap::from([user("ann", "Ann")])).await;
        backend.known.lock().unwrap().titles =
            HashMap::from([(THREAD_PARENT_CHAT.into(), "Chat P".into())]);
        (backend, sent)
    }

    #[tokio::test(start_paused = true)]
    async fn a_thread_entry_maps_to_a_row_with_the_parent_chat_title_author_and_replies() {
        let mut entry = with_parent(
            thread_entry(&thread_chat(1), 2),
            THREAD_PARENT_CHAT,
            "the parent",
            Some(4),
        );
        entry["LastSeenByMeSeqNo"] = 1.into();
        entry["Muted"] = true.into();
        let (backend, sent) = threads_backend(vec![threads_reply(vec![entry])]).await;

        let list = backend.threads().await.unwrap();
        assert!(list.complete);
        assert_eq!(list.rows.len(), 1);
        let row = &list.rows[0];
        assert_eq!(row.id, ThreadId(thread_chat(1)));
        assert_eq!(row.parent_chat, ChatId(THREAD_PARENT_CHAT.into()));
        assert_eq!(row.parent_chat_title, "Chat P");
        let parent = row.parent.as_ref().expect("the inline parent is mapped");
        assert_eq!(parent.author_name.as_deref(), Some("Ann"));
        assert_eq!(parent.body, MessageBody::Text("the parent".into()));
        assert_eq!(parent.chat, ChatId(THREAD_PARENT_CHAT.into()));
        assert_eq!(
            (row.replies, row.unread, row.last_seen_seq, row.muted),
            (4, 3, 1, true)
        );
        assert_eq!(row.last_ts, 1_784_000_000_002_002);
        let sent = sent.lock().unwrap();
        assert_eq!(sent.len(), 1, "one read, no parent lookup");
        assert_eq!(sent[0].0, "history");
        assert_eq!(sent[0].1["Threads"], true);
    }

    #[tokio::test(start_paused = true)]
    async fn an_unknown_parent_chat_is_named_without_a_title_and_the_row_stays() {
        let entry = with_parent(
            thread_entry(&thread_chat(1), 2),
            THREAD_PARENT_CHAT,
            "p",
            None,
        );
        let (backend, _) = threads_backend(vec![threads_reply(vec![entry])]).await;
        backend.known.lock().unwrap().titles.clear();

        let list = backend.threads().await.unwrap();
        assert_eq!(list.rows.len(), 1);
        assert_eq!(list.rows[0].parent_chat_title, "Без названия");
        assert_eq!(list.rows[0].parent_chat, ChatId(THREAD_PARENT_CHAT.into()));
        assert!(list.complete, "an unknown parent chat is no failure");
    }

    #[tokio::test(start_paused = true)]
    async fn the_numbers_follow_the_entry_and_the_inline_parents_state() {
        let id = |tag| thread_chat(tag);
        let mut entries = vec![
            // The parent's number is the larger one.
            with_parent(thread_entry(&id(1), 3), THREAD_PARENT_CHAT, "p", Some(9)),
            // The entry's own number is the larger one.
            with_parent(thread_entry(&id(2), 5), THREAD_PARENT_CHAT, "p", Some(2)),
            // A parent without a state: the entry's number.
            with_parent(thread_entry(&id(3), 3), THREAD_PARENT_CHAT, "p", None),
            // A seen position above the number: nothing unread.
            with_parent(thread_entry(&id(4), 3), THREAD_PARENT_CHAT, "p", Some(3)),
            // Nothing seen, nothing about muting: every reply is unread, the thread is not muted.
            with_parent(thread_entry(&id(5), 2), THREAD_PARENT_CHAT, "p", None),
        ];
        for (entry, seen) in entries
            .iter_mut()
            .zip([Some(4), Some(1), Some(0), Some(8), None])
        {
            if let Some(seen) = seen {
                entry["LastSeenByMeSeqNo"] = seen.into();
            }
        }
        entries[2]["Muted"] = true.into();
        entries[3]["Muted"] = false.into();
        let (backend, _) = threads_backend(vec![threads_reply(entries)]).await;

        let list = backend.threads().await.unwrap();
        let numbers: Vec<_> = list
            .rows
            .iter()
            .map(|r| (r.replies, r.last_seen_seq, r.unread, r.muted))
            .collect();
        assert_eq!(
            numbers,
            [
                (9, 4, 5, false),
                (5, 1, 4, false),
                (3, 0, 3, true),
                (3, 8, 0, false),
                (2, 0, 2, false),
            ]
        );
    }

    /// `count` entries with their parent inline, the tags from 1.
    fn inline_entries(count: i64) -> Vec<serde_json::Value> {
        (1..=count)
            .map(|tag| {
                with_parent(
                    thread_entry(&thread_chat(tag), 2),
                    THREAD_PARENT_CHAT,
                    "p",
                    None,
                )
            })
            .collect()
    }

    #[tokio::test(start_paused = true)]
    async fn a_malformed_entry_leaves_the_other_rows_and_an_incomplete_list() {
        let mut entries = inline_entries(2);
        entries.push(serde_json::json!({ "LastSeqNo": 1, "LastTsMcs": 5 }));
        let (backend, _) = threads_backend(vec![threads_reply(entries)]).await;

        let list = backend.threads().await.unwrap();
        assert_eq!(list.rows.len(), 2);
        assert!(!list.complete);
    }

    #[tokio::test(start_paused = true)]
    async fn three_hundred_entries_or_more_are_not_known_to_be_the_whole_list() {
        // The live account answered 302 entries (THREADS 3.7): 300 is no hard cap, but a list of
        // that size is not known to be whole either, and a wrong prune deletes cached replies.
        let (backend, _) = threads_backend(vec![
            threads_reply(inline_entries(0)),
            threads_reply(inline_entries(299)),
            threads_reply(inline_entries(300)),
            threads_reply(inline_entries(301)),
            threads_reply(inline_entries(302)),
        ])
        .await;

        for (rows, complete) in [
            (0, true),
            (299, true),
            (300, false),
            (301, false),
            (302, false),
        ] {
            let list = backend.threads().await.unwrap();
            assert_eq!((list.rows.len(), list.complete), (rows, complete));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_skipped_entry_makes_the_list_incomplete() {
        let mut entries = inline_entries(299);
        entries.push(serde_json::json!({ "LastSeqNo": 1 }));
        let (backend, _) = threads_backend(vec![threads_reply(entries)]).await;

        let list = backend.threads().await.unwrap();
        assert_eq!((list.rows.len(), list.complete), (299, false));
    }

    #[tokio::test(start_paused = true)]
    async fn an_id_that_is_no_thread_id_drops_the_row_and_the_list_is_incomplete() {
        let mut entries = inline_entries(1);
        // A chat id, not a thread id, with every counter a row needs.
        entries.push(thread_entry(THREAD_PARENT_CHAT, 2));
        let (backend, sent) = threads_backend(vec![threads_reply(entries)]).await;

        let list = backend.threads().await.unwrap();
        assert_eq!(list.rows.len(), 1);
        assert_eq!(list.rows[0].id, ThreadId(thread_chat(1)));
        assert!(!list.complete);
        assert_eq!(
            sent.lock().unwrap().len(),
            1,
            "a dropped row is not looked up"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_failed_parent_lookup_keeps_the_rows_without_parents_and_the_list_is_incomplete() {
        // No second reply is scripted: the lookup fails.
        let entries = vec![thread_entry(&thread_chat(1), 2)];
        let (backend, sent) = threads_backend(vec![threads_reply(entries)]).await;

        let list = backend.threads().await.unwrap();
        assert_eq!(list.rows.len(), 1);
        assert_eq!(list.rows[0].parent, None);
        assert_eq!(list.rows[0].replies, 2);
        assert!(!list.complete);
        let sent = sent.lock().unwrap();
        assert_eq!(sent.len(), 2, "list read and one unanswered parent lookup");
        assert_eq!(sent[1].0, "history");
    }

    #[tokio::test(start_paused = true)]
    async fn a_hidden_parent_an_unknown_chat_and_a_missing_parent_are_no_incompleteness() {
        let hidden = "105/0/aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa_1784000000001009";
        let other_chat = "0/0/bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
        let entries = vec![
            with_parent(
                thread_entry(&thread_chat(1), 2),
                THREAD_PARENT_CHAT,
                "p",
                None,
            ),
            with_parent(
                thread_entry(hidden, 2),
                "5/0/aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
                "p",
                None,
            ),
            // The parent chat is not in the chat list.
            with_parent(
                thread_entry(
                    "100/0/bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb_1784000000001002",
                    2,
                ),
                other_chat,
                "p",
                None,
            ),
            // No parent on the entry, and the lookup returns none either.
            thread_entry(&thread_chat(3), 2),
        ];
        let (backend, _) =
            threads_backend(vec![threads_reply(entries), threads_reply(vec![])]).await;

        let list = backend.threads().await.unwrap();
        let ids: Vec<_> = list.rows.iter().map(|r| r.id.0.clone()).collect();
        assert_eq!(
            ids,
            [
                thread_chat(1),
                "100/0/bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb_1784000000001002".to_owned(),
                thread_chat(3),
            ],
            "the hidden-namespace thread is skipped"
        );
        assert_eq!(list.rows[1].parent_chat_title, "Без названия");
        assert_eq!(list.rows[2].parent, None);
        assert!(list.complete);
    }

    #[tokio::test(start_paused = true)]
    async fn rows_without_a_parent_are_looked_up_in_one_call_naming_exactly_those_ids() {
        let hidden = "105/0/aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa_1784000000001009";
        let entries = vec![
            with_parent(
                thread_entry(&thread_chat(1), 2),
                THREAD_PARENT_CHAT,
                "inline",
                None,
            ),
            thread_entry(&thread_chat(2), 4),
            thread_entry(&thread_chat(3), 6),
            // Neither a hidden-namespace row nor one with a refused id is asked for.
            thread_entry(hidden, 2),
            thread_entry(THREAD_PARENT_CHAT, 2),
        ];
        // The lookup answers for thread 2 only, with a thread state that the row does not take.
        let looked_up = with_parent(
            thread_entry(&thread_chat(2), 4),
            THREAD_PARENT_CHAT,
            "looked up",
            Some(99),
        );
        let (backend, sent) =
            threads_backend(vec![threads_reply(entries), threads_reply(vec![looked_up])]).await;

        let list = backend.threads().await.unwrap();
        {
            let sent = sent.lock().unwrap();
            assert_eq!(sent.len(), 2, "the list and one lookup");
            let (method, body) = &sent[1];
            assert_eq!(method, "history");
            assert_eq!(
                body["ChatIds"],
                serde_json::json!([thread_chat(2), thread_chat(3)])
            );
            assert_eq!(body["Threads"], true);
        }
        let parents: Vec<_> = list
            .rows
            .iter()
            .map(|r| r.parent.as_ref().map(|p| p.body.preview_text()))
            .collect();
        assert_eq!(
            parents,
            [
                Some("inline".to_owned()),
                Some("looked up".to_owned()),
                None
            ]
        );
        assert_eq!(
            list.rows[1].replies, 4,
            "the number counts the parent's state only when the entry carried the parent"
        );
    }

    /// The adapter of `threads_backend` behind a backend that answers nothing else, so that the
    /// real engine can run over it.
    struct OnlineAdapter {
        adapter: YandexBackend,
        live: Mutex<Option<async_channel::Sender<LiveEvent>>>,
    }

    fn unscripted<T>() -> Result<T, BackendError> {
        Err(BackendError::Protocol("not scripted".into()))
    }

    impl Backend for OnlineAdapter {
        async fn bootstrap(&self) -> Result<UserId, BackendError> {
            Ok(UserId("me".into()))
        }
        async fn chat_list(&self) -> Result<Vec<ChatSummary>, BackendError> {
            Ok(Vec::new())
        }
        async fn threads(&self) -> Result<ThreadList, BackendError> {
            self.adapter.threads().await
        }
        async fn follow_thread(&self, _: &ThreadId, _: bool) -> Result<(), BackendError> {
            unscripted()
        }
        async fn change_chat(&self, _: &ChatId, _: &ChatChange) -> Result<(), WriteError> {
            unscripted().map_err(WriteError::Failed)
        }
        async fn own_status(&self) -> Result<OwnStatusRead, BackendError> {
            unscripted()
        }
        async fn saved_statuses(&self) -> Result<Vec<SavedStatus>, BackendError> {
            unscripted()
        }
        async fn edit_saved_statuses(&self, _: &SavedStatusEdit) -> Result<(), WriteError> {
            unscripted().map_err(WriteError::Failed)
        }
        async fn set_status(&self, _: StatusChange) -> Result<OwnStatus, WriteError> {
            unscripted().map_err(WriteError::Failed)
        }
        async fn search_in_chat(
            &self,
            _: &ChatId,
            _: &str,
            _: u32,
            _: bool,
        ) -> Result<InChatHits, BackendError> {
            unscripted()
        }
        async fn media_messages(
            &self,
            _: &ChatId,
            _: MediaTab,
            _: Option<MessageTs>,
            _: u32,
        ) -> Result<MediaChunk, BackendError> {
            unscripted()
        }
        async fn history(
            &self,
            _: &ChatId,
            _: Option<MessageTs>,
            _: usize,
        ) -> Result<HistoryChunk, BackendError> {
            unscripted()
        }
        async fn fetch_media(&self, _: &MediaRef) -> Result<Vec<u8>, BackendError> {
            unscripted()
        }
        async fn download(
            &self,
            _: &MediaRef,
            _: &mut (dyn Write + Send),
            _: &(dyn Fn(u64, Option<u64>) + Send + Sync),
        ) -> Result<u64, BackendError> {
            unscripted()
        }
        async fn subscribe(&self) -> Result<async_channel::Receiver<LiveEvent>, BackendError> {
            let (sender, receiver) = async_channel::unbounded();
            *self.live.lock().unwrap() = Some(sender);
            Ok(receiver)
        }
        fn watch(&self, _: Option<&ChatId>) {}
        async fn send_text(
            &self,
            _: &ChatId,
            _: &PayloadId,
            _: &str,
            _: Option<&ReplyTarget>,
        ) -> Result<Option<SentMessage>, BackendError> {
            unscripted()
        }
        async fn edit(
            &self,
            _: &ChatId,
            _: MessageTs,
            _: &str,
            _: Option<&ReplyTarget>,
            _: bool,
        ) -> Result<(), BackendError> {
            unscripted()
        }
        async fn delete(&self, _: &ChatId, _: MessageTs) -> Result<(), BackendError> {
            unscripted()
        }
        async fn react(
            &self,
            _: &ChatId,
            _: MessageTs,
            _: Option<ReactionCode>,
        ) -> Result<(), BackendError> {
            unscripted()
        }
        async fn mark_seen(&self, _: &ChatId, _: MessageTs, _: i64) -> Result<(), BackendError> {
            unscripted()
        }
        async fn typing(&self, _: &ChatId) -> Result<(), BackendError> {
            unscripted()
        }
        async fn search(&self, _: &str, _: usize) -> Result<SearchHits, BackendError> {
            unscripted()
        }
        async fn members(&self, _: &ChatSummary) -> Result<ChatMembers, BackendError> {
            unscripted()
        }
        async fn profile(&self) -> Result<Profile, BackendError> {
            unscripted()
        }
        async fn user_card(&self, _: &UserId) -> Result<Option<UserCard>, BackendError> {
            unscripted()
        }
        async fn subscribe_presence(&self, _: &UserId) -> Result<Presence, BackendError> {
            unscripted()
        }
        async fn common_chats(&self, _: &UserId) -> Result<Vec<CommonChat>, BackendError> {
            unscripted()
        }
        async fn reactors(
            &self,
            _: &ChatId,
            _: MessageTs,
            _: Option<MessageTs>,
            _: usize,
        ) -> Result<ReactorsPage, BackendError> {
            unscripted()
        }
        async fn create_private_chat(&self, _: &UserId) -> Result<Option<ChatId>, CreateError> {
            Err(CreateError::Failed(BackendError::Protocol(
                "not scripted".into(),
            )))
        }
        async fn create_group_chat(
            &self,
            _: &str,
            _: &[UserId],
        ) -> Result<Option<ChatId>, CreateError> {
            Err(CreateError::Failed(BackendError::Protocol(
                "not scripted".into(),
            )))
        }
        async fn create_channel(&self, _: &str) -> Result<Option<ChatId>, CreateError> {
            Err(CreateError::Failed(BackendError::Protocol(
                "not scripted".into(),
            )))
        }
        async fn message_preview(
            &self,
            _: &ChatId,
            _: MessageTs,
        ) -> Result<Option<MessagePreview>, BackendError> {
            unscripted()
        }
    }

    /// The next thread list the engine emits.
    async fn next_threads(events: &async_channel::Receiver<ClientEvent>) -> Vec<ThreadSummary> {
        loop {
            let event = tokio::time::timeout(Duration::from_secs(30), events.recv())
                .await
                .expect("a thread list within 30 s")
                .expect("the engine is running");
            match event {
                ClientEvent::Threads(rows) => return rows,
                ClientEvent::ThreadsFailed => panic!("the list failed"),
                _ => {}
            }
        }
    }

    #[gpui::test]
    fn a_cached_thread_the_answer_did_not_return_stays_in_the_engines_list_and_in_the_store(
        cx: &mut gpui::TestAppContext,
    ) {
        use crate::store::ChatStore;
        use bt_chat_core::{ChatClient, ClientConfig as CoreConfig};
        use gpui::AppContext;

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let entry = |tag: i64| {
            with_parent(
                thread_entry(&thread_chat(tag), tag),
                THREAD_PARENT_CHAT,
                "p",
                None,
            )
        };
        let lists = rt.block_on(async {
            let (adapter, _) = threads_backend(vec![
                // Three threads, the whole list.
                threads_reply((1..=3).map(entry).collect()),
                // Thread 2 as a malformed entry in a successful answer.
                threads_reply(vec![
                    entry(1),
                    serde_json::json!({ "ChatId": thread_chat(2) }),
                ]),
                // 300 entries, none of them thread 2 or 3.
                threads_reply((101..=400).map(entry).collect()),
            ])
            .await;
            let config = CoreConfig::new(
                dir.path(),
                dir.path().join("session.json"),
                UserId("me".into()),
            );
            let client = ChatClient::spawn(
                OnlineAdapter {
                    adapter,
                    live: Mutex::new(None),
                },
                config,
            )
            .unwrap();
            let events = client.events();
            loop {
                let event = tokio::time::timeout(Duration::from_secs(30), events.recv())
                    .await
                    .expect("the engine goes online")
                    .expect("the engine is running");
                if matches!(event, ClientEvent::Connection(ConnectionState::Online)) {
                    break;
                }
            }
            let mut lists = Vec::new();
            client.send(Command::LoadThreads);
            lists.push(next_threads(&events).await);
            // The second load: the cache, then the answer with the malformed entry.
            client.send(Command::LoadThreads);
            lists.push(next_threads(&events).await);
            lists.push(next_threads(&events).await);
            // The third: the cache, then the answer of exactly 300 entries.
            client.send(Command::LoadThreads);
            lists.push(next_threads(&events).await);
            lists.push(next_threads(&events).await);
            lists
        });

        let numbers =
            |rows: &[ThreadSummary]| rows.iter().map(|r| r.id.0.clone()).collect::<Vec<_>>();
        let ids = |tags: &[i64]| tags.iter().map(|&t| thread_chat(t)).collect::<Vec<_>>();
        assert_eq!(numbers(&lists[0]), ids(&[3, 2, 1]), "newest reply first");
        let merged = &lists[2];
        assert_eq!(
            numbers(merged),
            ids(&[3, 2, 1]),
            "the thread of the malformed entry keeps its row"
        );
        let replies_of = |rows: &[ThreadSummary], tag: i64| {
            rows.iter()
                .find(|r| r.id.0 == thread_chat(tag))
                .map(|r| r.replies)
        };
        assert_eq!(replies_of(merged, 2), Some(2), "and its cached numbers");
        let big = &lists[4];
        assert_eq!(big.len(), 303);
        assert!(replies_of(big, 2).is_some() && replies_of(big, 3).is_some());

        // The store, fed the engine's events, holds what they hold.
        let (_events_tx, events_rx) = async_channel::unbounded();
        let (command_tx, _commands) = async_channel::unbounded();
        let store = cx.new(|cx| ChatStore::new(events_rx, command_tx, cx));
        let held = |cx: &mut gpui::TestAppContext| {
            store.read_with(cx, |s, _| {
                s.threads()
                    .rows
                    .iter()
                    .map(|r| r.id.0.clone())
                    .collect::<Vec<_>>()
            })
        };
        for (index, list) in lists.iter().enumerate() {
            store.update(cx, |s, cx| s.apply(ClientEvent::Threads(list.clone()), cx));
            if index == 2 {
                assert_eq!(held(cx), ids(&[3, 2, 1]));
            }
        }
        let held = held(cx);
        assert_eq!(held.len(), 303);
        assert!(held.contains(&thread_chat(2)) && held.contains(&thread_chat(3)));
    }
}
