//! Xiva push WebSocket: connection actor with reconnect/backoff, request/reply over the
//! socket (`history`, `subscribe`), operation frames (`subscribed`, `ping`) and push decoding.
//! The socket is abstracted by [`Connector`]/[`Socket`] so tests run on a fake.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use serde_json::Value as Json;
use tokio::sync::{mpsc, oneshot};
use tokio::time::Instant;
use tracing::{debug, info, trace, warn};

use crate::error::ProtoError;
use crate::frame::{IncomingFrame, RequestFrame};
use crate::net::{millis, redact_url};
use crate::request::{ReadRequest, Route, SocketContext};
use crate::session::{SessionCookie, cookie_header};
use crate::wire::{PushEvent, check_status, decode_push, without_refusal_reason};
use crate::write::{Committed, WriteRequest, parse_commit};

/// Most key paths a push's log line names; the rest is summed up as `...`.
const SHAPE_PATHS: usize = 40;
/// How deep into a push's objects its key paths go (`ServerMessageInfo.From.Guid` is 3).
const SHAPE_DEPTH: usize = 4;

/// The key paths of a push body for the log, space-separated and sorted: names only, never a
/// value (an array is a leaf), so a push kind the client does not decode yet can be recognised by
/// its keys without its content reaching the log. A key that could be an id prints as `<key>`.
fn push_shape(body: &Json) -> String {
    fn walk(value: &Json, prefix: &str, depth: usize, paths: &mut BTreeSet<String>) {
        let Json::Object(map) = value else { return };
        for (key, child) in map {
            if paths.len() > SHAPE_PATHS {
                return;
            }
            let key = if is_field_name(key) { key } else { "<key>" };
            let path = if prefix.is_empty() {
                key.to_owned()
            } else {
                format!("{prefix}.{key}")
            };
            paths.insert(path.clone());
            if depth < SHAPE_DEPTH {
                walk(child, &path, depth + 1, paths);
            }
        }
    }
    let mut paths = BTreeSet::new();
    walk(body, "", 1, &mut paths);
    let mut text = paths
        .iter()
        .take(SHAPE_PATHS)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(" ");
    if paths.len() > SHAPE_PATHS {
        text.push_str(" ...");
    }
    text
}

/// Whether a JSON key is a plain field name (an ASCII letter, then letters, digits and `_`, at
/// most 48 characters, no run of 16 hex digits) rather than something that may be an id.
fn is_field_name(key: &str) -> bool {
    let mut hex_run = 0;
    key.len() <= 48
        && key.starts_with(|c: char| c.is_ascii_alphabetic())
        && key.chars().all(|c| {
            hex_run = if c.is_ascii_hexdigit() {
                hex_run + 1
            } else {
                0
            };
            (c.is_ascii_alphanumeric() || c == '_') && hex_run < 16
        })
}

const TOPICS: &str = "version5*common+version5*main";
/// Chat and status subscriptions live 60 s; refresh at half that.
pub const SUBSCRIBE_REFRESH: Duration = Duration::from_secs(30);
/// Close reasons that mean the cookie session is dead (research §14.5).
const AUTH_CLOSE_REASONS: [&str; 3] = ["cookie auth failed", "no credentials", "bad sign"];

/// An error as the log shows it: a refused status keeps its code and name but not the server's
/// reason, and an overload keeps its class but not the server's `Details` (the caller's error
/// keeps both).
fn logged_error(error: &ProtoError) -> String {
    match error {
        ProtoError::Protocol(text) => {
            ProtoError::Protocol(without_refusal_reason(text).into()).to_string()
        }
        ProtoError::Network(text) => {
            ProtoError::Network(without_overload_details(text).into()).to_string()
        }
        other => other.to_string(),
    }
}

/// The text of an overloaded status (`server overloaded: <Details>`) without the server's
/// `Details`, for logs and for the probe's output; any other text is returned unchanged.
pub fn without_overload_details(text: &str) -> &str {
    const HEAD: &str = "server overloaded";
    match text.strip_prefix(HEAD) {
        Some(rest) if rest.starts_with(": ") => HEAD,
        _ => text,
    }
}

#[derive(Clone, Debug)]
pub struct XivaConfig {
    pub base_url: String,
    pub service: String,
    /// First reconnect delay: the web client's `reconnectInterval`.
    pub backoff_base: Duration,
    pub backoff_max: Duration,
    pub request_timeout: Duration,
    /// Deadline for the first server `ping` after open, then 1.3 x its interval.
    pub first_ping_timeout: Duration,
}

impl XivaConfig {
    pub fn production() -> Self {
        Self {
            base_url: "wss://push.yandex.ru/v2/subscribe/websocket".into(),
            service: "messenger-prod".into(),
            backoff_base: Duration::from_secs(11),
            backoff_max: Duration::from_secs(176),
            request_timeout: Duration::from_secs(30),
            first_ping_timeout: Duration::from_secs(15),
        }
    }
}

/// What a connector needs to open one connection. `Debug` hides the cookie.
#[derive(Clone)]
pub struct Target {
    pub url: String,
    pub cookie: String,
    pub origin: String,
}

impl fmt::Debug for Target {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Target")
            .field("url", &self.url)
            .field("cookie", &"<redacted>")
            .finish()
    }
}

#[derive(Debug)]
pub enum ConnectError {
    /// The handshake was refused with 401/403.
    Unauthorized,
    Failed(String),
}

#[derive(Debug)]
pub enum SocketEvent {
    Binary(Vec<u8>),
    Text(String),
    Closed { code: Option<u16>, reason: String },
    Error(String),
}

pub trait Socket: Send + 'static {
    fn send(&mut self, frame: Vec<u8>) -> impl Future<Output = Result<(), String>> + Send;
    /// Must be cancel-safe: it is raced against commands and timers.
    fn recv(&mut self) -> impl Future<Output = SocketEvent> + Send;
    fn close(&mut self) -> impl Future<Output = ()> + Send;
}

pub trait Connector: Send + Sync + 'static {
    type Socket: Socket;
    fn connect(
        &self,
        target: &Target,
    ) -> impl Future<Output = Result<Self::Socket, ConnectError>> + Send;
}

#[derive(Debug, Clone, PartialEq)]
pub enum XivaEvent {
    Connecting,
    /// The `subscribed` operation frame arrived: pushes will flow.
    Connected {
        subscription_id: String,
    },
    Disconnected {
        reason: String,
        retry_in: Duration,
    },
    /// Cookies were rejected; the actor stops reconnecting.
    SessionExpired,
    Push(PushEvent),
    /// Something undecodable or refused that did not break the connection.
    Warning(String),
}

type Reply = oneshot::Sender<Result<Json, ProtoError>>;

enum Command {
    Request { request: ReadRequest, reply: Reply },
    Push { request: WriteRequest, reply: Reply },
    Watch(Vec<String>),
}

#[derive(Clone)]
pub struct XivaHandle {
    commands: mpsc::UnboundedSender<Command>,
}

pub type XivaEvents = mpsc::UnboundedReceiver<XivaEvent>;

impl XivaHandle {
    /// Spawns the connection actor on the current Tokio runtime. It stops when every handle
    /// is dropped.
    pub fn spawn<C: Connector>(
        connector: C,
        config: XivaConfig,
        user: String,
        cookies: Vec<SessionCookie>,
    ) -> (Self, XivaEvents) {
        let (commands, command_rx) = mpsc::unbounded_channel();
        let (event_tx, events) = mpsc::unbounded_channel();
        let handle = Self { commands };
        let connector = Arc::new(connector);
        tokio::spawn(
            Actor {
                connector,
                config,
                user,
                cookies,
                rx: command_rx,
                events: event_tx,
                watched: Vec::new(),
            }
            .run(),
        );
        (handle, events)
    }

    /// Replaces the set of chats subscribed for live events; re-sent after every reconnect.
    pub fn watch_chats(&self, chats: Vec<String>) {
        let _ = self.commands.send(Command::Watch(chats));
    }

    /// Socket requests only. Fails fast while offline; callers retry after `Connected`.
    pub(crate) async fn request(&self, request: ReadRequest) -> Result<Json, ProtoError> {
        let (reply, rx) = oneshot::channel();
        self.commands
            .send(Command::Request { request, reply })
            .map_err(|_| ProtoError::Network("connection task stopped".into()))?;
        rx.await
            .map_err(|_| ProtoError::Network("connection task stopped".into()))?
    }

    /// Sends one write and returns its commit outcome. A write issued on a connected socket
    /// that has not yet received `subscribed` waits for it and then carries that connection's
    /// subscription id; it fails when the connection ends first or after the request timeout.
    /// Fails fast while offline; the caller retries after `XivaEvent::Connected`.
    pub async fn push(&self, request: WriteRequest) -> Result<Committed, ProtoError> {
        parse_commit(&self.push_raw(request).await?)
    }

    /// `push` without reading the acknowledgement: its body as the server sent it, whatever its
    /// `Status`, for a caller that classifies it itself. The same waits and failures as `push`.
    pub async fn push_raw(&self, request: WriteRequest) -> Result<Json, ProtoError> {
        let (reply, rx) = oneshot::channel();
        self.commands
            .send(Command::Push { request, reply })
            .map_err(|_| ProtoError::Network("connection task stopped".into()))?;
        rx.await
            .map_err(|_| ProtoError::Network("connection task stopped".into()))?
    }

    pub async fn chat_list(
        &self,
        excluded: &[u32],
    ) -> Result<Vec<crate::wire::WireChat>, ProtoError> {
        crate::wire::parse_chat_list(&self.request(ReadRequest::ChatList).await?, excluded)
    }

    pub async fn history(
        &self,
        chat: &str,
        before: Option<i64>,
        limit: u32,
    ) -> Result<crate::wire::WireHistory, ProtoError> {
        let request = ReadRequest::History {
            chat: chat.to_owned(),
            before,
            limit,
        };
        crate::wire::parse_history(&self.request(request).await?, chat, limit)
    }
}

/// `service=messenger-prod%3Aversion5*common%2Bversion5*main&session=..&client=web_main&user=..`;
/// a literal `+` in `service` makes the server close with 4400, so the query is form-encoded.
pub fn build_url(config: &XivaConfig, session: &str, user: &str) -> Result<String, ProtoError> {
    let service = format!("{}:{TOPICS}", config.service);
    reqwest::Url::parse_with_params(
        &config.base_url,
        [
            ("service", service.as_str()),
            ("session", session),
            ("client", "web_main"),
            ("user", user),
        ],
    )
    .map(String::from)
    .map_err(|e| ProtoError::Protocol(format!("invalid push url: {e}")))
}

fn session_id() -> String {
    let hex = uuid::Uuid::new_v4().simple().to_string();
    (0..4)
        .map(|i| &hex[i * 4..i * 4 + 4])
        .collect::<Vec<_>>()
        .join("-")
}

fn request_id() -> String {
    let hex = uuid::Uuid::new_v4().simple().to_string();
    format!(
        "{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..24]
    )
}

/// Idle deadline after a ping advertising `interval_secs`. A missing, non-positive,
/// non-finite or absurd interval falls back to the 60 s default instead of panicking.
fn ping_deadline(interval_secs: Option<f64>) -> Duration {
    let secs = interval_secs
        .filter(|s| s.is_finite() && *s > 0.0 && *s <= 3600.0)
        .unwrap_or(60.0);
    Duration::from_secs_f64(secs * 1.3)
}

fn transport_name(code: u64) -> &'static str {
    match code {
        1 => "PROTOCOL_ERROR",
        2 => "BACKEND_CALL_ERROR",
        3 => "INTERNAL_ERROR",
        4 => "CORRUPTED_DATA_HEADER",
        5 => "BACKEND_NOT_FOUND",
        6 => "SERVICE_UNAVAILABLE",
        7 => "TOO_MANY_REQUESTS",
        8 => "FRAME_TOO_LARGE",
        _ => "unknown",
    }
}

fn transport_error(code: u64) -> ProtoError {
    let name = transport_name(code);
    if matches!(code, 3 | 6 | 7) {
        ProtoError::Network(format!("transport error {code} {name}"))
    } else {
        ProtoError::Protocol(format!("transport error {code} {name}"))
    }
}

/// Kind name of a push for the log. Never the content and never the chat id: ids hold account
/// guids (a private chat is `<guid>_<guid>`), which the log must not carry at any level.
fn push_kind(event: &PushEvent) -> &'static str {
    match event {
        PushEvent::MessageUpserted(_) => "MessageUpserted",
        PushEvent::MessageDeleted { .. } => "MessageDeleted",
        PushEvent::ChatChanged { .. } => "ChatChanged",
        PushEvent::PinChanged { .. } => "PinChanged",
        PushEvent::Typing { .. } => "Typing",
        PushEvent::Reaction { .. } => "Reaction",
        PushEvent::UserStatus { .. } => "UserStatus",
        PushEvent::Presence { .. } => "Presence",
        PushEvent::Ignored { .. } => "Ignored",
    }
}

struct Pending {
    request_id: String,
    reply: Option<Reply>,
    deadline: Instant,
    sent: Instant,
    /// The subscribe round this request belongs to.
    round: Option<u64>,
    /// A `push`: its reply carries a commit status, not an application status.
    write: bool,
}

/// A request ready to go on the wire, with the caller's reply channel.
struct Outgoing {
    frame: RequestFrame,
    request_id: String,
    reply: Reply,
    write: bool,
}

/// A `push` that arrived before the connection's `subscribed` frame: its envelope needs the
/// subscription id, so it waits for it (or for the deadline, or for the connection to end).
struct Held {
    request: WriteRequest,
    reply: Reply,
    deadline: Instant,
}

/// Outcome counts of one subscribe round. The server answers every chat separately and
/// refuses some under load, so the round is summed up in one line instead of per chat.
#[derive(Default)]
struct Round {
    chats: usize,
    ok: usize,
    failed: BTreeMap<String, usize>,
}

impl Round {
    fn refused(&self) -> usize {
        self.failed.values().sum()
    }

    fn unanswered(&self) -> usize {
        self.chats.saturating_sub(self.ok + self.refused())
    }

    fn report(&self) {
        let (chats, ok, refused, unanswered) =
            (self.chats, self.ok, self.refused(), self.unanswered());
        if refused == 0 && unanswered == 0 {
            debug!(chats, ok, "subscribe round");
        } else {
            let errors = self
                .failed
                .iter()
                .map(|(name, n)| format!("{name}={n}"))
                .collect::<Vec<_>>()
                .join(", ");
            warn!(chats, ok, refused, unanswered, %errors, "subscribe round");
        }
    }
}

#[derive(Default)]
struct Rounds {
    next: u64,
    open: HashMap<u64, Round>,
}

impl Rounds {
    fn start(&mut self) -> u64 {
        self.next += 1;
        self.open.insert(self.next, Round::default());
        self.next
    }

    fn sent(&mut self, id: u64) {
        if let Some(round) = self.open.get_mut(&id) {
            round.chats += 1;
        }
    }

    /// Counts one answer (or timeout) and reports the round once every chat has one.
    fn record(&mut self, id: u64, outcome: Result<(), &str>) {
        let Some(round) = self.open.get_mut(&id) else {
            return;
        };
        match outcome {
            Ok(()) => round.ok += 1,
            Err(name) => *round.failed.entry(name.to_owned()).or_default() += 1,
        }
        if round.unanswered() == 0 {
            round.report();
            self.open.remove(&id);
        }
    }

    /// Reports rounds still waiting for answers when the connection ends.
    fn flush(&mut self) {
        for round in self.open.values().filter(|r| r.chats > 0) {
            round.report();
        }
        self.open.clear();
    }
}

enum End {
    Expired,
    Dropped(String),
    Stopped,
}

struct Actor<C: Connector> {
    connector: Arc<C>,
    config: XivaConfig,
    user: String,
    cookies: Vec<SessionCookie>,
    rx: mpsc::UnboundedReceiver<Command>,
    events: mpsc::UnboundedSender<XivaEvent>,
    watched: Vec<String>,
}

impl<C: Connector> Actor<C> {
    fn emit(&self, event: XivaEvent) {
        let _ = self.events.send(event);
    }

    /// Reports something undecodable or refused: to the log and to the event consumer.
    fn warning(&self, message: String) {
        warn!("{message}");
        self.emit(XivaEvent::Warning(message));
    }

    fn backoff(&self, failures: u32) -> Duration {
        self.config
            .backoff_base
            .saturating_mul(1u32 << failures.min(10))
            .min(self.config.backoff_max)
    }

    /// `LogData.YandexUid` of a push: the `yandexuid` cookie.
    fn yandex_uid(&self) -> Option<&str> {
        self.cookies
            .iter()
            .find(|c| c.name == "yandexuid")
            .map(|c| c.value.as_str())
    }

    /// Offline handling of a command; `false` when every handle is gone.
    fn offline(&mut self, command: Option<Command>) -> bool {
        match command {
            None => return false,
            Some(Command::Request { reply, .. } | Command::Push { reply, .. }) => {
                let _ = reply.send(Err(ProtoError::Network("not connected".into())));
            }
            Some(Command::Watch(chats)) => self.watched = chats,
        }
        true
    }

    async fn run(mut self) {
        let mut failures = 0u32;
        loop {
            self.emit(XivaEvent::Connecting);
            let target = match self.target() {
                Ok(t) => t,
                Err(e) => {
                    self.warning(e.to_string());
                    return;
                }
            };
            info!(url = %redact_url(&target.url), "connecting");
            let connector = Arc::clone(&self.connector);
            let connect = connector.connect(&target);
            tokio::pin!(connect);
            let result = loop {
                tokio::select! {
                    r = &mut connect => break r,
                    command = self.rx.recv() => if !self.offline(command) { return },
                }
            };
            let reason = match result {
                Err(ConnectError::Unauthorized) => return self.expired().await,
                Err(ConnectError::Failed(reason)) => reason,
                Ok(mut socket) => {
                    let (end, established) = self.session(&mut socket).await;
                    socket.close().await;
                    if established {
                        failures = 0;
                    }
                    match end {
                        End::Expired => return self.expired().await,
                        End::Stopped => return,
                        End::Dropped(reason) => reason,
                    }
                }
            };
            let retry_in = self.backoff(failures);
            failures += 1;
            info!(%reason, retry_in_secs = retry_in.as_secs(), "disconnected");
            self.emit(XivaEvent::Disconnected { reason, retry_in });
            let wake = tokio::time::sleep(retry_in);
            tokio::pin!(wake);
            loop {
                tokio::select! {
                    () = &mut wake => break,
                    command = self.rx.recv() => if !self.offline(command) { return },
                }
            }
        }
    }

    fn target(&self) -> Result<Target, ProtoError> {
        let url = build_url(&self.config, &session_id(), &self.user)?;
        let host = crate::net::host_of(&url)?;
        Ok(Target {
            cookie: cookie_header(&self.cookies, &host),
            origin: "https://yandex.ru".into(),
            url,
        })
    }

    /// Stays alive answering `SessionExpired` until the handles are dropped.
    async fn expired(mut self) {
        info!("session expired; not reconnecting");
        self.emit(XivaEvent::SessionExpired);
        while let Some(command) = self.rx.recv().await {
            if let Command::Request { reply, .. } | Command::Push { reply, .. } = command {
                let _ = reply.send(Err(ProtoError::SessionExpired));
            }
        }
    }

    /// Returns how the connection ended and whether `subscribed` was seen.
    async fn session<S: Socket>(&mut self, socket: &mut S) -> (End, bool) {
        let mut next_req = 1u64;
        let mut pending: HashMap<u64, Pending> = HashMap::new();
        let mut rounds = Rounds::default();
        let mut subscription: Option<String> = None;
        let mut held: VecDeque<Held> = VecDeque::new();
        let mut idle = Instant::now() + self.config.first_ping_timeout;
        let mut refresh: Option<Instant> = None;
        let mut established = false;

        let end = loop {
            let wake = pending
                .values()
                .map(|p| p.deadline)
                .chain(held.iter().map(|h| h.deadline))
                .chain([idle])
                .chain(refresh)
                .min()
                .unwrap_or(idle);
            tokio::select! {
                event = socket.recv() => match event {
                    SocketEvent::Text(text) => {
                        trace!(frame = %text, "operation frame");
                        let op: Json = serde_json::from_str(&text).unwrap_or(Json::Null);
                        match op.get("operation").and_then(Json::as_str) {
                            Some("ping") => {
                                idle = Instant::now() + ping_deadline(op.get("server-interval-sec").and_then(Json::as_f64));
                            }
                            Some("subscribed") => match op.get("subscription-id").and_then(Json::as_str) {
                                Some(id) if !id.is_empty() => {
                                    subscription = Some(id.to_owned());
                                    established = true;
                                    // The id is the key of the live push channel: only the TRACE frame dump carries it.
                                    info!("subscribed");
                                    self.emit(XivaEvent::Connected { subscription_id: id.to_owned() });
                                    if let Err(e) = self.subscribe_all(socket, &mut next_req, &mut pending, &mut rounds, subscription.as_deref()).await {
                                        break End::Dropped(e);
                                    }
                                    refresh = (!self.watched.is_empty()).then(|| Instant::now() + SUBSCRIBE_REFRESH);
                                    if let Err(e) = self.flush_held(socket, &mut next_req, &mut pending, &mut held, id).await {
                                        break End::Dropped(e);
                                    }
                                }
                                _ => self.warning("subscribed frame without subscription-id".into()),
                            },
                            // The server revoked the subscription; a bad session shows on reconnect.
                            Some("unsubscribe") => break End::Dropped("server unsubscribed".into()),
                            _ => {}
                        }
                    }
                    SocketEvent::Binary(bytes) => match IncomingFrame::decode(&bytes) {
                        Err(e) => self.warning(format!("undecodable frame: {e}")),
                        Ok(frame) => {
                            // Bodies as JSON, so `jq` and fixtures can use them.
                            match &frame {
                                IncomingFrame::Push { event, body, .. } => trace!(event = %event, body = %body, "push frame"),
                                IncomingFrame::Reply { req_id, method, body, .. } => {
                                    trace!(req_id, method = %method, body = %body, "reply frame");
                                }
                                IncomingFrame::ProxyStatus { req_id, error_code } => trace!(req_id, error_code, "proxy status frame"),
                            }
                            if self.on_frame(frame, &mut pending, &mut rounds) {
                                break End::Expired;
                            }
                        }
                    },
                    SocketEvent::Closed { code, reason } => {
                        let lower = reason.to_lowercase();
                        if AUTH_CLOSE_REASONS.iter().any(|r| lower.contains(r)) {
                            break End::Expired;
                        }
                        let code = code.map(|c| format!("{c} ")).unwrap_or_default();
                        break End::Dropped(format!("closed: {code}{reason}").trim().to_owned());
                    }
                    SocketEvent::Error(e) => break End::Dropped(e),
                },
                command = self.rx.recv() => match command {
                    None => break End::Stopped,
                    Some(Command::Watch(chats)) => {
                        // Callers re-send the list after a reconnect, which already resubscribed it.
                        if chats == self.watched {
                            continue;
                        }
                        self.watched = chats;
                        if let Err(e) = self.subscribe_all(socket, &mut next_req, &mut pending, &mut rounds, subscription.as_deref()).await {
                            break End::Dropped(e);
                        }
                        refresh = (!self.watched.is_empty() && subscription.is_some()).then(|| Instant::now() + SUBSCRIBE_REFRESH);
                    }
                    Some(Command::Request { request, reply }) => {
                        if !matches!(request.route(), Route::Socket) {
                            let _ = reply.send(Err(ProtoError::Protocol("not a socket request".into())));
                            continue;
                        }
                        let request_id = request_id();
                        let ctx = SocketContext { req_id: next_req, request_id: &request_id, subscription_id: subscription.as_deref() };
                        let Some(frame) = request.socket_frame(&ctx) else {
                            let _ = reply.send(Err(ProtoError::Network("not subscribed yet".into())));
                            continue;
                        };
                        if let Err(e) = self.dispatch(socket, &mut next_req, &mut pending, Outgoing { frame, request_id, reply, write: false }).await {
                            break End::Dropped(e);
                        }
                    }
                    Some(Command::Push { request, reply }) => match subscription.as_deref() {
                        None => held.push_back(Held { request, reply, deadline: Instant::now() + self.config.request_timeout }),
                        Some(id) => {
                            if let Err(e) = self.push_frame(socket, &mut next_req, &mut pending, id, request, reply).await {
                                break End::Dropped(e);
                            }
                        }
                    },
                },
                () = tokio::time::sleep_until(wake) => {
                    let now = Instant::now();
                    if now >= idle {
                        break End::Dropped("no server ping in time".into());
                    }
                    // One timeout for every held push, so the oldest is always first.
                    while held.front().is_some_and(|h| now >= h.deadline) {
                        if let Some(h) = held.pop_front() {
                            let _ = h.reply.send(Err(ProtoError::Network("request timed out".into())));
                        }
                    }
                    let expired: Vec<u64> = pending.iter().filter(|(_, p)| now >= p.deadline).map(|(k, _)| *k).collect();
                    for key in expired {
                        let Some(p) = pending.remove(&key) else { continue };
                        let elapsed_ms = millis(p.sent.elapsed());
                        match (p.reply, p.round) {
                            (Some(reply), _) => {
                                debug!(req_id = key, elapsed_ms, "socket request timed out");
                                let _ = reply.send(Err(ProtoError::Network("request timed out".into())));
                            }
                            (None, Some(round)) => rounds.record(round, Err("timed out")),
                            (None, None) => {}
                        }
                    }
                    if refresh.is_some_and(|t| now >= t) {
                        if let Err(e) = self.subscribe_all(socket, &mut next_req, &mut pending, &mut rounds, subscription.as_deref()).await {
                            break End::Dropped(e);
                        }
                        refresh = Some(now + SUBSCRIBE_REFRESH);
                    }
                }
            }
        };
        rounds.flush();

        let failure = match &end {
            End::Dropped(reason) => ProtoError::Network(format!("connection lost: {reason}")),
            End::Expired => ProtoError::SessionExpired,
            End::Stopped => ProtoError::Network("stopped".into()),
        };
        for (_, p) in pending {
            if let Some(reply) = p.reply {
                let _ = reply.send(Err(failure.clone()));
            }
        }
        for h in held {
            let _ = h.reply.send(Err(failure.clone()));
        }
        (end, established)
    }

    /// Returns true when a reply says the session is rejected: nothing on this socket can work then.
    fn on_frame(
        &self,
        frame: IncomingFrame,
        pending: &mut HashMap<u64, Pending>,
        rounds: &mut Rounds,
    ) -> bool {
        match frame {
            IncomingFrame::Reply {
                req_id,
                method,
                body,
                ..
            } => {
                let Some(p) = pending.remove(&req_id) else {
                    self.warning(format!("reply {req_id} without a request"));
                    return false;
                };
                let mismatch = body
                    .get("RequestId")
                    .and_then(Json::as_str)
                    .is_some_and(|r| r != p.request_id);
                let result = if mismatch {
                    Err(ProtoError::Protocol(
                        "RequestId of the reply does not match".into(),
                    ))
                } else if p.write {
                    Ok(body)
                } else {
                    check_status(&body).map(|()| body)
                };
                let rejected = matches!(result, Err(ProtoError::SessionExpired));
                let elapsed_ms = millis(p.sent.elapsed());
                // The server's reason stays with the caller's error, not in the log.
                let logged = result.as_ref().err().map(logged_error);
                let error = logged.as_deref();
                // Subscribe replies are per chat; their round is logged once.
                if p.reply.is_some() {
                    debug!(req_id, method = %method, ok = error.is_none(), elapsed_ms, error, "socket reply");
                } else {
                    trace!(req_id, method = %method, ok = error.is_none(), elapsed_ms, error, "socket reply");
                }
                if let Some(round) = p.round {
                    rounds.record(round, error.map_or(Ok(()), Err));
                }
                match p.reply {
                    Some(reply) => {
                        let _ = reply.send(result);
                    }
                    // A rejected session is reported as `SessionExpired` once the socket ends.
                    None if rejected => {}
                    None => {
                        if let Err(e) = result {
                            self.warning(format!("subscribe refused: {}", logged_error(&e)));
                        }
                    }
                }
                rejected
            }
            IncomingFrame::ProxyStatus { req_id, error_code } => {
                if let Some(p) = pending.remove(&req_id) {
                    let elapsed_ms = millis(p.sent.elapsed());
                    debug!(req_id, error_code, elapsed_ms, "socket transport error");
                    if let Some(round) = p.round {
                        rounds.record(round, Err(transport_name(error_code)));
                    }
                    if let Some(reply) = p.reply {
                        let _ = reply.send(Err(transport_error(error_code)));
                    }
                }
                false
            }
            IncomingFrame::Push { body, .. } => {
                match decode_push(&body) {
                    Ok(PushEvent::Ignored { kind }) => {
                        // The kind is a `ClientMessage` key the server chose: an id-shaped one
                        // is not logged, like any other key of the push.
                        let kind = if is_field_name(&kind) { &kind } else { "<key>" };
                        debug!(kind, keys = %push_shape(&body), "push ignored");
                    }
                    Ok(event) => {
                        debug!(kind = push_kind(&event), "push");
                        self.emit(XivaEvent::Push(event));
                    }
                    Err(e) => self.warning(format!("undecodable push: {e}")),
                }
                false
            }
        }
    }

    /// Sends `subscribe` for every watched chat; the answers are summed up per round.
    async fn subscribe_all<S: Socket>(
        &self,
        socket: &mut S,
        next_req: &mut u64,
        pending: &mut HashMap<u64, Pending>,
        rounds: &mut Rounds,
        subscription: Option<&str>,
    ) -> Result<(), String> {
        if subscription.is_none() || self.watched.is_empty() {
            return Ok(());
        }
        let round = rounds.start();
        for chat in &self.watched {
            let id = request_id();
            let ctx = SocketContext {
                req_id: *next_req,
                request_id: &id,
                subscription_id: subscription,
            };
            let Some(frame) =
                (ReadRequest::SubscribeChat { chat: chat.clone() }).socket_frame(&ctx)
            else {
                continue;
            };
            socket.send(frame.encode()).await?;
            rounds.sent(round);
            let now = Instant::now();
            pending.insert(
                *next_req,
                Pending {
                    request_id: id,
                    reply: None,
                    deadline: now + self.config.request_timeout,
                    sent: now,
                    round: Some(round),
                    write: false,
                },
            );
            *next_req += 1;
        }
        Ok(())
    }

    /// Sends the frame and registers its reply. A send error is answered to the caller and
    /// returned, which ends the connection.
    async fn dispatch<S: Socket>(
        &self,
        socket: &mut S,
        next_req: &mut u64,
        pending: &mut HashMap<u64, Pending>,
        out: Outgoing,
    ) -> Result<(), String> {
        let Outgoing {
            frame,
            request_id,
            reply,
            write,
        } = out;
        if let Err(e) = socket.send(frame.encode()).await {
            let _ = reply.send(Err(ProtoError::Network(e.clone())));
            return Err(e);
        }
        debug!(method = %frame.method, req_id = *next_req, "socket request");
        let now = Instant::now();
        pending.insert(
            *next_req,
            Pending {
                request_id,
                reply: Some(reply),
                deadline: now + self.config.request_timeout,
                sent: now,
                round: None,
                write,
            },
        );
        *next_req += 1;
        Ok(())
    }

    /// Builds the push frame for the connection's subscription and sends it.
    async fn push_frame<S: Socket>(
        &self,
        socket: &mut S,
        next_req: &mut u64,
        pending: &mut HashMap<u64, Pending>,
        subscription: &str,
        request: WriteRequest,
        reply: Reply,
    ) -> Result<(), String> {
        let Some(uid) = self.yandex_uid() else {
            let _ = reply.send(Err(ProtoError::Protocol(
                "the session has no yandexuid cookie".into(),
            )));
            return Ok(());
        };
        let request_id = request_id();
        let ctx = SocketContext {
            req_id: *next_req,
            request_id: &request_id,
            subscription_id: Some(subscription),
        };
        let Some(frame) = request.socket_frame(&ctx, uid) else {
            let _ = reply.send(Err(ProtoError::Network("not subscribed yet".into())));
            return Ok(());
        };
        self.dispatch(
            socket,
            next_req,
            pending,
            Outgoing {
                frame,
                request_id,
                reply,
                write: true,
            },
        )
        .await
    }

    /// Sends the pushes that waited for `subscribed`, in the order they were issued. Those not
    /// yet sent when a send fails stay in `held` and are failed with the connection.
    async fn flush_held<S: Socket>(
        &self,
        socket: &mut S,
        next_req: &mut u64,
        pending: &mut HashMap<u64, Pending>,
        held: &mut VecDeque<Held>,
        subscription: &str,
    ) -> Result<(), String> {
        while let Some(Held { request, reply, .. }) = held.pop_front() {
            self.push_frame(socket, next_req, pending, subscription, request, reply)
                .await?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};

    use rmpv::Value;
    use serde_json::json;
    use tokio::task::yield_now;

    use crate::test_log::Capture;

    use super::*;

    struct FakeSocket {
        incoming: mpsc::UnboundedReceiver<SocketEvent>,
        sent: mpsc::UnboundedSender<Vec<u8>>,
    }

    impl Socket for FakeSocket {
        async fn send(&mut self, frame: Vec<u8>) -> Result<(), String> {
            self.sent.send(frame).map_err(|e| e.to_string())
        }
        async fn recv(&mut self) -> SocketEvent {
            self.incoming.recv().await.unwrap_or(SocketEvent::Closed {
                code: None,
                reason: "eof".into(),
            })
        }
        async fn close(&mut self) {}
    }

    /// Server side of one fake connection.
    struct Server {
        push: mpsc::UnboundedSender<SocketEvent>,
        sent: mpsc::UnboundedReceiver<Vec<u8>>,
    }

    impl Server {
        fn text(&self, v: Json) {
            self.push.send(SocketEvent::Text(v.to_string())).unwrap();
        }
        fn subscribed(&self, id: &str) {
            self.text(json!({ "operation": "subscribed", "subscription-id": id }));
        }
        fn close(&self, reason: &str) {
            self.push
                .send(SocketEvent::Closed {
                    code: Some(1000),
                    reason: reason.into(),
                })
                .unwrap();
        }
        async fn next_request(&mut self) -> (u64, String, Json) {
            let bytes = self.sent.recv().await.unwrap();
            match IncomingFrame::decode(&bytes).unwrap() {
                IncomingFrame::Reply {
                    req_id,
                    method,
                    body,
                    ..
                } => (req_id, method, body),
                other => panic!("{other:?}"),
            }
        }
        fn reply(&self, req_id: u64, method: &str, mut body: Json) {
            let header = rmpv::Value::Array(vec![
                Value::from(0u64),
                Value::from(req_id),
                Value::from(method),
            ]);
            let mut frame = vec![0x01];
            rmpv::encode::write_value(&mut frame, &header).unwrap();
            frame.push(0x05);
            frame.extend_from_slice(&[0; 11]);
            if body.is_null() {
                body = json!({});
            }
            frame.extend_from_slice(body.to_string().as_bytes());
            self.push.send(SocketEvent::Binary(frame)).unwrap();
        }
        fn push_frame(&self, body: Json) {
            let header = Value::Array(vec![
                Value::from(1u64),
                Value::from("messenger"),
                Value::from("event"),
                Value::from(1u64),
            ]);
            let mut frame = vec![0x03];
            rmpv::encode::write_value(&mut frame, &header).unwrap();
            frame.push(0x05);
            frame.extend_from_slice(&[0; 11]);
            frame.extend_from_slice(body.to_string().as_bytes());
            self.push.send(SocketEvent::Binary(frame)).unwrap();
        }
        fn proxy_status(&self, req_id: u64, error_code: u64) {
            let header = Value::Array(vec![Value::from(req_id), Value::from(error_code)]);
            let mut frame = vec![0x02];
            rmpv::encode::write_value(&mut frame, &header).unwrap();
            self.push.send(SocketEvent::Binary(frame)).unwrap();
        }
    }

    #[derive(Clone, Default)]
    struct FakeConnector {
        script: Arc<Mutex<VecDeque<Result<FakeSocket, ConnectError>>>>,
        targets: Arc<Mutex<Vec<Target>>>,
    }

    impl FakeConnector {
        fn accept(&self) -> Server {
            let (push, incoming) = mpsc::unbounded_channel();
            let (sent_tx, sent) = mpsc::unbounded_channel();
            self.script.lock().unwrap().push_back(Ok(FakeSocket {
                incoming,
                sent: sent_tx,
            }));
            Server { push, sent }
        }
        fn refuse(&self, e: ConnectError) {
            self.script.lock().unwrap().push_back(Err(e));
        }
    }

    impl Connector for FakeConnector {
        type Socket = FakeSocket;
        async fn connect(&self, target: &Target) -> Result<FakeSocket, ConnectError> {
            self.targets.lock().unwrap().push(target.clone());
            self.script
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or(Err(ConnectError::Failed("script exhausted".into())))
        }
    }

    fn cookie() -> SessionCookie {
        SessionCookie {
            name: "Session_id".into(),
            value: "secret".into(),
            domain: ".yandex.ru".into(),
            path: "/".into(),
            expires_unix: None,
            secure: true,
            http_only: true,
        }
    }

    fn start(connector: &FakeConnector) -> (XivaHandle, XivaEvents) {
        XivaHandle::spawn(
            connector.clone(),
            XivaConfig::production(),
            "4001".into(),
            vec![cookie()],
        )
    }

    async fn next(events: &mut XivaEvents) -> XivaEvent {
        events.recv().await.expect("event")
    }

    #[test]
    fn url_encodes_the_service_like_the_web_client() {
        let url = build_url(&XivaConfig::production(), "aaaa-bbbb-cccc-dddd", "4001").unwrap();
        assert_eq!(
            url,
            "wss://push.yandex.ru/v2/subscribe/websocket?service=messenger-prod%3Aversion5*common%2Bversion5*main&session=aaaa-bbbb-cccc-dddd&client=web_main&user=4001"
        );
        let id = session_id();
        assert_eq!(id.len(), 19);
        assert_eq!(id.matches('-').count(), 3);
    }

    #[tokio::test(start_paused = true)]
    async fn connects_with_cookie_and_reports_subscription() {
        let connector = FakeConnector::default();
        let server = connector.accept();
        let (_handle, mut events) = start(&connector);
        assert_eq!(next(&mut events).await, XivaEvent::Connecting);
        server.subscribed("abc123");
        assert_eq!(
            next(&mut events).await,
            XivaEvent::Connected {
                subscription_id: "abc123".into()
            }
        );
        let target = connector.targets.lock().unwrap()[0].clone();
        assert_eq!(target.cookie, "Session_id=secret");
        assert!(target.url.contains("user=4001"));
        assert!(!format!("{target:?}").contains("secret"));
    }

    #[tokio::test(start_paused = true)]
    async fn requests_are_correlated_by_req_id_and_request_id() {
        let connector = FakeConnector::default();
        let mut server = connector.accept();
        let (handle, mut events) = start(&connector);
        next(&mut events).await;
        let h = handle.clone();
        let task = tokio::spawn(async move { h.history("c", Some(99), 50).await });
        let (req_id, method, body) = server.next_request().await;
        assert_eq!((req_id, method.as_str()), (1, "history"));
        assert_eq!(
            (
                body["ChatId"].as_str(),
                body["MaxTimestamp"].as_i64(),
                body["Limit"].as_u64()
            ),
            (Some("c"), Some(99), Some(50))
        );
        let reply = json!({ "RequestId": body["RequestId"], "Chats": [{
            "ChatId": "c",
            "Messages": [{ "ServerMessage": { "ClientMessage": { "Plain": { "ChatId": "c", "Text": { "MessageText": "x" } } }, "ServerMessageInfo": { "Timestamp": 5 } } }]
        }] });
        server.reply(req_id, "history", reply);
        let page = task.await.unwrap().unwrap();
        assert_eq!(page.messages.len(), 1);
        assert!(page.reached_start);

        // A reply carrying a foreign RequestId is rejected.
        let h = handle.clone();
        let task = tokio::spawn(async move { h.chat_list(&[]).await });
        let (req_id, _, _) = server.next_request().await;
        assert_eq!(req_id, 2);
        server.reply(req_id, "history", json!({ "RequestId": "other" }));
        assert!(matches!(task.await.unwrap(), Err(ProtoError::Protocol(_))));
    }

    #[tokio::test(start_paused = true)]
    async fn rejected_reply_fails_the_request_and_expires_the_session() {
        let connector = FakeConnector::default();
        let mut server = connector.accept();
        let (handle, mut events) = start(&connector);
        next(&mut events).await;
        let h = handle.clone();
        let task = tokio::spawn(async move { h.chat_list(&[]).await });
        let (req_id, _, _) = server.next_request().await;
        server.reply(req_id, "history", json!({ "Status": 6 }));
        assert_eq!(task.await.unwrap(), Err(ProtoError::SessionExpired));
        assert_eq!(next(&mut events).await, XivaEvent::SessionExpired);
        assert_eq!(connector.targets.lock().unwrap().len(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn unanswered_request_times_out() {
        let connector = FakeConnector::default();
        let mut server = connector.accept();
        let (handle, mut events) = start(&connector);
        next(&mut events).await;
        // No reply at all: the request times out while pings keep the connection alive.
        let h = handle.clone();
        let task = tokio::spawn(async move { h.chat_list(&[]).await });
        server.next_request().await;
        server.text(json!({ "operation": "ping", "server-interval-sec": 60 }));
        assert!(
            matches!(task.await.unwrap(), Err(ProtoError::Network(m)) if m.contains("timed out"))
        );
    }

    #[tokio::test(start_paused = true)]
    async fn pushes_become_events_and_ignored_ones_are_dropped() {
        let connector = FakeConnector::default();
        let server = connector.accept();
        let (_handle, mut events) = start(&connector);
        next(&mut events).await;
        server.push_frame(json!({ "ClientMessage": { "Typing": { "ChatId": "c" } } }));
        server.push_frame(json!({ "ClientMessage": { "Plain": { "ChatId": "c" } }, "ServerMessageInfo": { "Timestamp": 5, "Deleted": true } }));
        server.push_frame(json!({ "nonsense": true }));
        assert_eq!(
            next(&mut events).await,
            XivaEvent::Push(PushEvent::MessageDeleted {
                chat: "c".into(),
                timestamp: 5
            })
        );
        assert!(matches!(next(&mut events).await, XivaEvent::Warning(_)));
    }

    #[tokio::test(start_paused = true)]
    async fn reconnects_with_backoff_from_11s_and_resets_after_subscribed() {
        let connector = FakeConnector::default();
        let first = connector.accept();
        let (_handle, mut events) = start(&connector);
        next(&mut events).await;
        first.close("going away");
        let XivaEvent::Disconnected { retry_in, reason } = next(&mut events).await else {
            panic!()
        };
        assert_eq!(retry_in, Duration::from_secs(11));
        assert!(reason.contains("going away"));

        // The second connection never gets `subscribed`: the delay doubles.
        let second = connector.accept();
        assert_eq!(next(&mut events).await, XivaEvent::Connecting);
        second.close("again");
        let XivaEvent::Disconnected { retry_in, .. } = next(&mut events).await else {
            panic!()
        };
        assert_eq!(retry_in, Duration::from_secs(22));

        // A failed connect keeps doubling; a connection that subscribed resets the counter.
        connector.refuse(ConnectError::Failed("dns".into()));
        assert_eq!(next(&mut events).await, XivaEvent::Connecting);
        let XivaEvent::Disconnected { retry_in, .. } = next(&mut events).await else {
            panic!()
        };
        assert_eq!(retry_in, Duration::from_secs(44));
        let third = connector.accept();
        assert_eq!(next(&mut events).await, XivaEvent::Connecting);
        third.subscribed("s3");
        assert!(matches!(
            next(&mut events).await,
            XivaEvent::Connected { .. }
        ));
        third.close("bye");
        let XivaEvent::Disconnected { retry_in, .. } = next(&mut events).await else {
            panic!()
        };
        assert_eq!(retry_in, Duration::from_secs(11));
        assert_eq!(connector.targets.lock().unwrap().len(), 4);
    }

    #[test]
    fn ping_interval_is_bounded() {
        assert_eq!(ping_deadline(Some(10.0)), Duration::from_secs(13));
        for bad in [
            None,
            Some(-1.0),
            Some(0.0),
            Some(1e308),
            Some(f64::NAN),
            Some(f64::INFINITY),
        ] {
            assert_eq!(ping_deadline(bad), Duration::from_secs(78), "{bad:?}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn hostile_ping_intervals_do_not_kill_the_actor() {
        let connector = FakeConnector::default();
        let mut server = connector.accept();
        let (handle, mut events) = start(&connector);
        next(&mut events).await;
        server.text(json!({ "operation": "ping", "server-interval-sec": -1 }));
        server.text(json!({ "operation": "ping", "server-interval-sec": 1e308 }));
        let h = handle.clone();
        let task = tokio::spawn(async move { h.chat_list(&[]).await });
        let (req_id, _, body) = server.next_request().await;
        server.reply(req_id, "history", json!({ "RequestId": body["RequestId"] }));
        assert_eq!(task.await.unwrap().unwrap().len(), 0);
    }

    #[tokio::test(start_paused = true)]
    async fn silent_connection_is_dropped_by_the_ping_watchdog() {
        let connector = FakeConnector::default();
        let _server = connector.accept();
        let (_handle, mut events) = start(&connector);
        next(&mut events).await;
        let XivaEvent::Disconnected { reason, .. } = next(&mut events).await else {
            panic!()
        };
        assert!(reason.contains("ping"));
    }

    #[tokio::test(start_paused = true)]
    async fn offline_requests_fail_fast_and_pending_ones_fail_on_drop() {
        let connector = FakeConnector::default();
        let mut server = connector.accept();
        let (handle, mut events) = start(&connector);
        next(&mut events).await;
        let h = handle.clone();
        let task = tokio::spawn(async move { h.chat_list(&[]).await });
        server.next_request().await;
        server.close("net");
        assert!(
            matches!(task.await.unwrap(), Err(ProtoError::Network(m)) if m.contains("connection lost"))
        );
        assert!(matches!(
            next(&mut events).await,
            XivaEvent::Disconnected { .. }
        ));
        yield_now().await;
        assert_eq!(
            handle.chat_list(&[]).await,
            Err(ProtoError::Network("not connected".into()))
        );
    }

    #[tokio::test(start_paused = true)]
    async fn handshake_rejection_expires_the_session_and_stops_reconnecting() {
        let connector = FakeConnector::default();
        connector.refuse(ConnectError::Unauthorized);
        let (handle, mut events) = start(&connector);
        assert_eq!(next(&mut events).await, XivaEvent::Connecting);
        assert_eq!(next(&mut events).await, XivaEvent::SessionExpired);
        assert_eq!(handle.chat_list(&[]).await, Err(ProtoError::SessionExpired));
        assert_eq!(connector.targets.lock().unwrap().len(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn auth_close_reason_expires_the_session() {
        let connector = FakeConnector::default();
        let mut server = connector.accept();
        let (handle, mut events) = start(&connector);
        next(&mut events).await;
        let h = handle.clone();
        let task = tokio::spawn(async move { h.chat_list(&[]).await });
        server.next_request().await;
        server.close("Cookie auth failed");
        assert_eq!(task.await.unwrap(), Err(ProtoError::SessionExpired));
        assert_eq!(next(&mut events).await, XivaEvent::SessionExpired);
        assert_eq!(connector.targets.lock().unwrap().len(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn watched_chats_are_subscribed_after_every_connect() {
        let connector = FakeConnector::default();
        let mut first = connector.accept();
        let (handle, mut events) = start(&connector);
        next(&mut events).await;
        handle.watch_chats(vec!["c1".into(), "c2".into()]);
        yield_now().await;
        first.subscribed("sub1");
        next(&mut events).await;
        for chat in ["c1", "c2"] {
            let (_, method, body) = first.next_request().await;
            assert_eq!(method, "subscribe");
            assert_eq!(body["ChatId"], chat);
            assert_eq!(body["ClientTransportId"]["XivaSubscriptionId"], "sub1");
        }
        first.close("x");
        let mut second = connector.accept();
        while !matches!(next(&mut events).await, XivaEvent::Connecting) {}
        second.subscribed("sub2");
        for chat in ["c1", "c2"] {
            let (_, _, body) = second.next_request().await;
            assert_eq!(body["ChatId"], chat);
            assert_eq!(body["ClientTransportId"]["XivaSubscriptionId"], "sub2");
        }
        // The engine re-sends the open chats on `Connected`: no second round.
        handle.watch_chats(vec!["c1".into(), "c2".into()]);
        let h = handle.clone();
        tokio::spawn(async move { h.chat_list(&[]).await });
        let (_, method, _) = second.next_request().await;
        assert_eq!(method, "history");
    }

    /// `bt-probe listen --watch <thread>`: a thread is watched by its own id, and a reply in it
    /// arrives as a message of that id.
    #[tokio::test(start_paused = true)]
    async fn a_watched_thread_is_subscribed_by_its_id_and_its_replies_arrive() {
        let thread = "100/0/c_1784000000001001";
        let connector = FakeConnector::default();
        let mut server = connector.accept();
        let (handle, mut events) = start(&connector);
        next(&mut events).await;
        handle.watch_chats(vec![thread.into()]);
        yield_now().await;
        server.subscribed("sub1");
        next(&mut events).await;
        let (_, method, body) = server.next_request().await;
        assert_eq!(
            (method.as_str(), &body["ChatId"]),
            ("subscribe", &json!(thread))
        );
        server.push_frame(json!({
            "ClientMessage": { "Plain": { "ChatId": thread, "Text": { "MessageText": "x" } } },
            "ServerMessageInfo": { "Timestamp": 5 }
        }));
        let XivaEvent::Push(PushEvent::MessageUpserted(reply)) = next(&mut events).await else {
            panic!()
        };
        assert_eq!((reply.chat.as_str(), reply.timestamp), (thread, 5));
    }

    #[tokio::test(start_paused = true)]
    async fn rejected_subscription_expires_the_session() {
        let connector = FakeConnector::default();
        let mut server = connector.accept();
        let (handle, mut events) = start(&connector);
        next(&mut events).await;
        handle.watch_chats(vec!["c1".into()]);
        yield_now().await;
        server.subscribed("sub1");
        next(&mut events).await;
        let (req_id, _, _) = server.next_request().await;
        server.reply(req_id, "subscribe", json!({ "Status": 6 }));
        assert_eq!(next(&mut events).await, XivaEvent::SessionExpired);
        assert_eq!(handle.chat_list(&[]).await, Err(ProtoError::SessionExpired));
        assert_eq!(connector.targets.lock().unwrap().len(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn trace_level_shows_operation_frames() {
        let capture = Capture::default();
        let _guard = capture.install();
        let connector = FakeConnector::default();
        let server = connector.accept();
        let (_handle, mut events) = start(&connector);
        next(&mut events).await;
        server.subscribed("s-1");
        assert!(matches!(
            next(&mut events).await,
            XivaEvent::Connected { .. }
        ));
        let text = capture.text();
        assert!(
            text.contains("operation frame") && text.contains("subscription-id"),
            "{text}"
        );
        assert!(
            text.contains("subscribed") && text.contains("s-1"),
            "{text}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn the_subscription_id_is_never_logged_below_trace() {
        let capture = Capture::default();
        let _guard = capture.install_at(tracing::Level::DEBUG);
        let connector = FakeConnector::default();
        let server = connector.accept();
        let (_handle, mut events) = start(&connector);
        next(&mut events).await;
        server.subscribed("SUBID-SECRET-4711");
        assert!(matches!(
            next(&mut events).await,
            XivaEvent::Connected { .. }
        ));
        let text = capture.text();
        assert!(text.contains("subscribed"), "{text}");
        capture.assert_absent(&["SUBID-SECRET-4711", "subscription_id"]);
    }

    #[tokio::test(start_paused = true)]
    async fn debug_level_logs_push_kind_without_message_text() {
        let capture = Capture::default();
        let _guard = capture.install_at(tracing::Level::DEBUG);
        let connector = FakeConnector::default();
        let server = connector.accept();
        let (_handle, mut events) = start(&connector);
        next(&mut events).await;
        server.push_frame(json!({
            "ClientMessage": { "Plain": { "ChatId": "chat-9", "Text": { "MessageText": "TOPSECRET-TEXT" } } },
            "ServerMessageInfo": { "Timestamp": 5 }
        }));
        assert!(matches!(
            next(&mut events).await,
            XivaEvent::Push(PushEvent::MessageUpserted(_))
        ));
        let text = capture.text();
        assert!(text.contains("MessageUpserted"), "{text}");
        capture.assert_absent(&["TOPSECRET-TEXT", "chat-9", "operation frame"]);
    }

    #[tokio::test(start_paused = true)]
    async fn debug_level_logs_no_chat_id_of_any_push_kind() {
        const GUID: &str = "c9a71201-70b5-992e-61f2-b27e2d3fc8fb";
        let capture = Capture::default();
        let _guard = capture.install_at(tracing::Level::DEBUG);
        let connector = FakeConnector::default();
        let server = connector.accept();
        let (_handle, mut events) = start(&connector);
        next(&mut events).await;
        let chat = format!("{GUID}_00000004-0000-4000-8000-000000000004");
        server.push_frame(json!({
            "ClientMessage": { "Reaction": { "ChatId": chat, "Timestamp": 5, "Action": 2, "Type": 9 } },
            "Reactions": [{ "Type": 9, "Count": 1 }],
            "ReactionsVersion": 2,
            "ServerMessageInfo": { "Timestamp": 5 }
        }));
        assert!(matches!(
            next(&mut events).await,
            XivaEvent::Push(PushEvent::Reaction { .. })
        ));
        server.push_frame(json!({ "ClientMessage": { "Plain": { "ChatId": chat } }, "ServerMessageInfo": { "Timestamp": 6, "Deleted": true } }));
        assert!(matches!(
            next(&mut events).await,
            XivaEvent::Push(PushEvent::MessageDeleted { .. })
        ));
        let text = capture.text();
        assert!(
            text.contains("Reaction") && text.contains("MessageDeleted"),
            "{text}"
        );
        capture.assert_absent(&[GUID, "00000004-0000-4000-8000-000000000004"]);
    }

    #[tokio::test(start_paused = true)]
    async fn debug_level_logs_the_pin_kind_without_chat_or_timestamps() {
        const GUID: &str = "c9a71201-70b5-992e-61f2-b27e2d3fc8fb";
        let capture = Capture::default();
        let _guard = capture.install_at(tracing::Level::DEBUG);
        let connector = FakeConnector::default();
        let server = connector.accept();
        let (_handle, mut events) = start(&connector);
        next(&mut events).await;
        let chat = format!("{GUID}_00000004-0000-4000-8000-000000000004");
        server.push_frame(json!({
            "ClientMessage": { "Pin": { "ChatId": chat, "Timestamp": 1795070677887127_i64 } },
            "ServerMessageInfo": { "Timestamp": 1795172185683559_i64 }
        }));
        assert!(matches!(
            next(&mut events).await,
            XivaEvent::Push(PushEvent::PinChanged { .. })
        ));
        let text = capture.text();
        assert!(text.contains("PinChanged"), "{text}");
        capture.assert_absent(&[
            GUID,
            "00000004-0000-4000-8000-000000000004",
            "1795070677887127",
            "1795172185683559",
        ]);
    }

    #[tokio::test(start_paused = true)]
    async fn presence_push_is_forwarded_and_only_its_kind_is_logged() {
        let capture = Capture::default();
        let _guard = capture.install_at(tracing::Level::DEBUG);
        let connector = FakeConnector::default();
        let server = connector.accept();
        let (_handle, mut events) = start(&connector);
        next(&mut events).await;
        let body = serde_json::from_str(include_str!("../tests/fixtures/live-push-heartbeat.json"))
            .unwrap();
        server.push_frame(body);
        assert_eq!(
            next(&mut events).await,
            XivaEvent::Push(PushEvent::Presence {
                user: "00000001-0000-4000-8000-000000000001".into(),
                presence: crate::presence::WirePresence::Online {
                    last_seen: 1_795_172_228_977_025,
                    until: 1_795_172_288_977_025,
                },
            })
        );
        let text = capture.text();
        assert!(text.contains("Presence"), "{text}");
        capture.assert_absent(&[
            "00000001-0000-4000-8000-000000000001",
            "1795172228977025",
            "1795172288977025",
            "Heartbeat",
            "push ignored",
        ]);
    }

    /// An undecoded push is dropped, and its debug line names the kind and the key paths of the
    /// push (what a probe needs to see which keys a new kind carries) and never a value.
    #[tokio::test(start_paused = true)]
    async fn debug_level_logs_the_key_paths_of_an_ignored_push_and_none_of_its_values() {
        const GUID: &str = "c9a71201-70b5-992e-61f2-b27e2d3fc8fb";
        let capture = Capture::default();
        let _guard = capture.install_at(tracing::Level::DEBUG);
        let connector = FakeConnector::default();
        let server = connector.accept();
        let (_handle, mut events) = start(&connector);
        next(&mut events).await;
        server.push_frame(json!({
            "ClientMessage": { "Heartbeat": { "Type": 2, "OnlineUntil": 4711 } },
            "ServerMessageInfo": { "From": { "Guid": GUID }, "Timestamp": "not-a-time" }
        }));
        // Frames are handled in order: the next event proves the ignored push was handled.
        server.push_frame(json!({
            "ClientMessage": { "Plain": { "ChatId": "chat-9", "Text": { "MessageText": "t" } } },
            "ServerMessageInfo": { "Timestamp": 5 }
        }));
        assert!(matches!(
            next(&mut events).await,
            XivaEvent::Push(PushEvent::MessageUpserted(_))
        ));
        let text = capture.text();
        assert!(text.contains("push ignored"), "{text}");
        for path in [
            "Heartbeat",
            "ClientMessage.Heartbeat.OnlineUntil",
            "ClientMessage.Heartbeat.Type",
            "ServerMessageInfo.From.Guid",
            "ServerMessageInfo.Timestamp",
        ] {
            assert!(text.contains(path), "{path}\n{text}");
        }
        capture.assert_absent(&[GUID, "4711", "not-a-time"]);
    }

    #[tokio::test(start_paused = true)]
    async fn an_id_shaped_push_kind_is_not_logged() {
        const KEY: &str = "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0";
        let capture = Capture::default();
        let _guard = capture.install_at(tracing::Level::DEBUG);
        let connector = FakeConnector::default();
        let server = connector.accept();
        let (_handle, mut events) = start(&connector);
        next(&mut events).await;
        server.push_frame(json!({
            "ClientMessage": { KEY: { "Type": 1 } },
            "ServerMessageInfo": { "Timestamp": 5 }
        }));
        server.push_frame(json!({
            "ClientMessage": { "Plain": { "ChatId": "chat-9", "Text": { "MessageText": "t" } } },
            "ServerMessageInfo": { "Timestamp": 5 }
        }));
        assert!(matches!(
            next(&mut events).await,
            XivaEvent::Push(PushEvent::MessageUpserted(_))
        ));
        let text = capture.text();
        assert!(
            text.contains("push ignored") && text.contains("<key>"),
            "{text}"
        );
        capture.assert_absent(&[KEY]);
    }

    #[test]
    fn the_key_paths_of_a_push_hide_keys_that_could_be_ids_and_stay_bounded() {
        let shape = push_shape(&json!({
            "ClientMessage": {
                "State": {
                    "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0": { "Deep": { "Deeper": { "Deepest": 1 } } },
                    "abcdef0123456789abcdef0123456789": 1,
                    "Counts": [1, 2],
                },
            },
        }));
        assert_eq!(
            shape,
            "ClientMessage ClientMessage.State ClientMessage.State.<key> \
             ClientMessage.State.<key>.Deep ClientMessage.State.Counts"
        );
        let many: serde_json::Map<String, serde_json::Value> =
            (0..200).map(|i| (format!("Key{i}"), json!(i))).collect();
        let shape = push_shape(&serde_json::Value::Object(many));
        assert!(shape.split(' ').count() <= 41, "{shape}");
        assert!(shape.ends_with("..."), "{shape}");
        assert_eq!(push_shape(&json!(7)), "");
    }

    #[tokio::test(start_paused = true)]
    async fn subscribe_round_is_summed_up_in_one_line() {
        let capture = Capture::default();
        let _guard = capture.install_at(tracing::Level::DEBUG);
        let connector = FakeConnector::default();
        let mut server = connector.accept();
        let (handle, mut events) = start(&connector);
        next(&mut events).await;
        handle.watch_chats(vec!["c1".into(), "c2".into(), "c3".into()]);
        yield_now().await;
        server.subscribed("sub1");
        next(&mut events).await;
        let (first, _, _) = server.next_request().await;
        let (second, _, _) = server.next_request().await;
        let (third, _, _) = server.next_request().await;
        server.reply(first, "subscribe", json!({}));
        server.proxy_status(second, 7);
        server.proxy_status(third, 7);
        // The actor handles frames in order: once this reply is back the round is over.
        let h = handle.clone();
        let task = tokio::spawn(async move { h.chat_list(&[]).await });
        let (req_id, _, body) = server.next_request().await;
        server.reply(req_id, "history", json!({ "RequestId": body["RequestId"] }));
        task.await.unwrap().unwrap();
        let rounds: Vec<String> = capture
            .text()
            .lines()
            .filter(|l| l.contains("subscribe round"))
            .map(str::to_owned)
            .collect();
        assert_eq!(rounds.len(), 1, "{rounds:?}");
        let line = &rounds[0];
        assert!(
            line.contains("WARN")
                && line.contains("chats=3")
                && line.contains("ok=1")
                && line.contains("refused=2"),
            "{line}"
        );
        assert!(line.contains("TOO_MANY_REQUESTS=2"), "{line}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_fully_accepted_subscribe_round_is_a_debug_line() {
        let capture = Capture::default();
        let _guard = capture.install_at(tracing::Level::DEBUG);
        let connector = FakeConnector::default();
        let mut server = connector.accept();
        let (handle, mut events) = start(&connector);
        next(&mut events).await;
        handle.watch_chats(vec!["c1".into(), "c2".into()]);
        yield_now().await;
        server.subscribed("sub1");
        next(&mut events).await;
        for _ in 0..2 {
            let (req_id, _, _) = server.next_request().await;
            server.reply(req_id, "subscribe", json!({}));
        }
        let h = handle.clone();
        let task = tokio::spawn(async move { h.chat_list(&[]).await });
        let (req_id, _, body) = server.next_request().await;
        server.reply(req_id, "history", json!({ "RequestId": body["RequestId"] }));
        task.await.unwrap().unwrap();
        let text = capture.text();
        let round = text
            .lines()
            .find(|l| l.contains("subscribe round"))
            .expect("round line");
        assert!(
            round.contains("DEBUG") && round.contains("chats=2") && round.contains("ok=2"),
            "{round}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_refusals_reason_reaches_the_caller_but_not_the_log() {
        let capture = Capture::default();
        let _guard = capture.install_at(tracing::Level::DEBUG);
        let connector = FakeConnector::default();
        let mut server = connector.accept();
        let (handle, mut events) = start(&connector);
        next(&mut events).await;
        server.subscribed("sub-1");
        next(&mut events).await;
        let mut errors = Vec::new();
        for (status, reason) in [(4, "reason-of-refusal"), (5, "reason-of-overload")] {
            let h = handle.clone();
            let task = tokio::spawn(async move { h.history("c1", None, 10).await });
            let (req_id, _, body) = server.next_request().await;
            server.reply(
                req_id,
                "history",
                json!({
                    "RequestId": body["RequestId"],
                    "Status": status,
                    "ErrorInfo": { "Message": reason, "WorkerId": 1 }
                }),
            );
            errors.push(task.await.unwrap().unwrap_err().to_string());
        }
        assert!(
            errors[0].contains("ENTITY_NOT_FOUND: reason-of-refusal"),
            "{errors:?}"
        );
        assert!(errors[1].contains("server overloaded"), "{errors:?}");
        assert!(!errors[1].contains("reason-of-overload"), "{errors:?}");

        let text = capture.text();
        assert!(text.contains("ENTITY_NOT_FOUND"), "{text}");
        assert!(text.contains("server overloaded"), "{text}");
        capture.assert_absent(&["reason-of-refusal", "reason-of-overload"]);
    }

    #[tokio::test(start_paused = true)]
    async fn an_overloads_details_are_not_logged_at_debug() {
        let capture = Capture::default();
        let _guard = capture.install_at(tracing::Level::DEBUG);
        let connector = FakeConnector::default();
        let mut server = connector.accept();
        let (handle, mut events) = start(&connector);
        next(&mut events).await;
        server.subscribed("sub-1");
        next(&mut events).await;
        let h = handle.clone();
        let task = tokio::spawn(async move { h.history("c1", None, 10).await });
        let (req_id, _, body) = server.next_request().await;
        server.reply(
            req_id,
            "history",
            json!({ "RequestId": body["RequestId"], "Status": 5, "Details": "details-of-overload" }),
        );
        let error = task.await.unwrap().unwrap_err().to_string();
        assert!(error.contains("server overloaded"), "{error}");

        let text = capture.text();
        assert!(text.contains("server overloaded"), "{text}");
        capture.assert_absent(&["details-of-overload"]);
    }

    #[test]
    fn only_the_details_of_an_overload_text_are_dropped() {
        assert_eq!(
            without_overload_details("server overloaded: busy"),
            "server overloaded"
        );
        assert_eq!(
            without_overload_details("server overloaded"),
            "server overloaded"
        );
        for text in ["offline", "server overloadedx: y", "status 4 NAME: reason"] {
            assert_eq!(without_overload_details(text), text);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn log_never_contains_cookie_or_url_query_values() {
        let capture = Capture::default();
        let _guard = capture.install();
        let connector = FakeConnector::default();
        let mut server = connector.accept();
        let cookie = SessionCookie {
            value: "c00kie-VALUE".into(),
            ..cookie()
        };
        let (handle, mut events) = XivaHandle::spawn(
            connector.clone(),
            XivaConfig::production(),
            "user-q-7f3a".into(),
            vec![cookie],
        );
        next(&mut events).await;
        server.subscribed("sub-1");
        next(&mut events).await;
        let h = handle.clone();
        let task = tokio::spawn(async move { h.history("c1", None, 10).await });
        let (req_id, _, body) = server.next_request().await;
        server.reply(req_id, "history", json!({ "RequestId": body["RequestId"] }));
        assert!(task.await.unwrap().is_ok());
        server.push_frame(json!({ "ClientMessage": { "Typing": { "ChatId": "c1" } } }));
        server.close("bye");
        let XivaEvent::Disconnected { .. } = next(&mut events).await else {
            panic!()
        };

        let target = connector.targets.lock().unwrap()[0].clone();
        let session = target
            .url
            .split("session=")
            .nth(1)
            .and_then(|s| s.split('&').next())
            .unwrap()
            .to_owned();
        let text = capture.text();
        for needle in [
            "connecting",
            "push.yandex.ru/v2/subscribe/websocket",
            "socket request",
            "socket reply",
            "disconnected",
        ] {
            assert!(text.contains(needle), "{needle}: {text}");
        }
        capture.assert_absent(&[
            "c00kie-VALUE",
            "user-q-7f3a",
            &session,
            "?service",
            "client=web_main",
        ]);
    }

    fn cookies_with_uid() -> Vec<SessionCookie> {
        vec![
            cookie(),
            SessionCookie {
                name: "yandexuid".into(),
                value: "uid-77".into(),
                ..cookie()
            },
        ]
    }

    fn start_with_uid(connector: &FakeConnector) -> (XivaHandle, XivaEvents) {
        XivaHandle::spawn(
            connector.clone(),
            XivaConfig::production(),
            "4001".into(),
            cookies_with_uid(),
        )
    }

    async fn connected(server: &Server, events: &mut XivaEvents, subscription_id: &str) {
        server.subscribed(subscription_id);
        while !matches!(next(events).await, XivaEvent::Connected { .. }) {}
    }

    fn typing(chat: &str) -> WriteRequest {
        WriteRequest::Typing { chat: chat.into() }
    }

    #[tokio::test(start_paused = true)]
    async fn push_carries_the_subscription_id_and_uid_and_parses_the_commit() {
        let connector = FakeConnector::default();
        let mut server = connector.accept();
        let (handle, mut events) = start_with_uid(&connector);
        connected(&server, &mut events, "sub-1").await;
        let h = handle.clone();
        let task = tokio::spawn(async move {
            h.push(WriteRequest::SendText {
                chat: "c".into(),
                payload_id: "p-1".into(),
                text: "hi".into(),
                reply: None,
            })
            .await
        });
        let (req_id, method, body) = server.next_request().await;
        assert_eq!((req_id, method.as_str()), (1, "push"));
        assert_eq!(body["ClientTransportId"]["XivaSubscriptionId"], "sub-1");
        assert_eq!(body["ClientMessage"]["LogData"]["YandexUid"], "uid-77");
        assert_eq!(body["ClientMessage"]["Plain"]["PayloadId"], "p-1");
        assert_eq!(
            (
                body["Meta"]["Origin"].as_u64(),
                body["ClientSupportedFeatures"].as_u64()
            ),
            (Some(27), Some(0))
        );
        // Status 1 is success for a push; the read path would call it an internal error.
        server.reply(req_id, "push", json!({
            "RequestId": body["RequestId"],
            "Status": 1,
            "MessageInfo": { "TimestampMcs": 1_795_444_073_973_086_i64, "PrevTimestampMcs": 5, "SeqNo": 6, "Version": 1 },
        }));
        let committed = task.await.unwrap().unwrap();
        assert_eq!(committed.status, 1);
        assert_eq!(
            committed.message.unwrap().timestamp_mcs,
            1_795_444_073_973_086
        );
    }

    #[tokio::test(start_paused = true)]
    async fn push_refusals_are_commit_errors_and_do_not_end_the_session() {
        let connector = FakeConnector::default();
        let mut server = connector.accept();
        let (handle, mut events) = start_with_uid(&connector);
        connected(&server, &mut events, "sub-1").await;
        let h = handle.clone();
        let task = tokio::spawn(async move { h.push(typing("c")).await });
        let (req_id, _, body) = server.next_request().await;
        server.reply(
            req_id,
            "push",
            json!({ "RequestId": body["RequestId"], "Status": 15 }),
        );
        assert_eq!(
            task.await.unwrap(),
            Err(ProtoError::Commit {
                status: 15,
                name: "NO_PERMISSION",
                permanent: true
            })
        );

        // Status 6 is FOREIGN_PARTITION here, not the read path's UNAUTHORIZED: the socket stays up.
        let h = handle.clone();
        let task = tokio::spawn(async move { h.push(typing("c")).await });
        let (req_id, _, body) = server.next_request().await;
        server.reply(
            req_id,
            "push",
            json!({ "RequestId": body["RequestId"], "Status": 6 }),
        );
        assert_eq!(
            task.await.unwrap(),
            Err(ProtoError::Commit {
                status: 6,
                name: "FOREIGN_PARTITION",
                permanent: false
            })
        );

        let h = handle.clone();
        let task = tokio::spawn(async move { h.push(typing("c")).await });
        let (req_id, _, _) = server.next_request().await;
        server.reply(req_id, "push", json!({ "RequestId": "other", "Status": 1 }));
        assert!(matches!(task.await.unwrap(), Err(ProtoError::Protocol(_))));

        let h = handle.clone();
        let task = tokio::spawn(async move { h.push(typing("c")).await });
        let (req_id, _, _) = server.next_request().await;
        server.proxy_status(req_id, 7);
        assert!(matches!(task.await.unwrap(), Err(ProtoError::Network(_))));
    }

    /// `push` refuses an absent `Status` and `9`, which the web client takes for success;
    /// `push_raw` hands the body over as the server sent it for the caller to classify.
    #[tokio::test(start_paused = true)]
    async fn push_raw_returns_the_ack_whatever_its_status() {
        let connector = FakeConnector::default();
        let mut server = connector.accept();
        let (handle, mut events) = start_with_uid(&connector);
        connected(&server, &mut events, "sub-1").await;
        for ack in [
            json!({}),
            json!({ "Status": 9 }),
            json!({ "Status": 15 }),
            json!({ "Status": 1, "MessageInfo": { "TimestampMcs": 5 } }),
        ] {
            let h = handle.clone();
            let task = tokio::spawn(async move { h.push_raw(typing("c")).await });
            let (req_id, method, body) = server.next_request().await;
            assert_eq!(method, "push");
            let mut reply = ack.clone();
            reply["RequestId"] = body["RequestId"].clone();
            server.reply(req_id, "push", reply.clone());
            assert_eq!(task.await.unwrap(), Ok(reply), "{ack}");
        }

        let h = handle.clone();
        let task = tokio::spawn(async move { h.push_raw(typing("c")).await });
        let (req_id, _, _) = server.next_request().await;
        server.proxy_status(req_id, 7);
        assert!(matches!(task.await.unwrap(), Err(ProtoError::Network(_))));
    }

    /// Runs the tasks the test just spawned until they block.
    async fn settle() {
        for _ in 0..5 {
            yield_now().await;
        }
    }

    #[tokio::test(start_paused = true)]
    async fn push_before_subscribed_waits_and_uses_that_subscription_id() {
        let connector = FakeConnector::default();
        let mut server = connector.accept();
        let (handle, mut events) = start_with_uid(&connector);
        assert_eq!(next(&mut events).await, XivaEvent::Connecting);
        settle().await;
        // Connected at the socket level, but no `subscribed` frame yet: two writes wait, in order.
        let tasks: Vec<_> = ["a", "b"]
            .into_iter()
            .map(|chat| {
                let h = handle.clone();
                tokio::spawn(async move { h.push(typing(chat)).await })
            })
            .collect();
        settle().await;
        assert!(tasks.iter().all(|t| !t.is_finished()));

        server.subscribed("sub-1");
        assert!(matches!(
            next(&mut events).await,
            XivaEvent::Connected { .. }
        ));
        for (chat, task) in ["a", "b"].into_iter().zip(tasks) {
            let (req_id, method, body) = server.next_request().await;
            assert_eq!(method, "push");
            assert_eq!(body["ClientTransportId"]["XivaSubscriptionId"], "sub-1");
            assert_eq!(body["ClientMessage"]["Typing"]["ChatId"], chat);
            server.reply(
                req_id,
                "push",
                json!({ "RequestId": body["RequestId"], "Status": 1 }),
            );
            assert!(task.await.unwrap().is_ok());
        }
    }

    #[tokio::test(start_paused = true)]
    async fn push_fails_when_the_connection_ends_before_subscribed_and_while_offline() {
        let connector = FakeConnector::default();
        let server = connector.accept();
        let (handle, mut events) = start_with_uid(&connector);
        assert_eq!(next(&mut events).await, XivaEvent::Connecting);
        settle().await;
        let h = handle.clone();
        let task = tokio::spawn(async move { h.push(typing("c")).await });
        settle().await;
        server.close("net");
        assert!(
            matches!(task.await.unwrap(), Err(ProtoError::Network(reason)) if reason.starts_with("connection lost"))
        );
        assert!(matches!(
            next(&mut events).await,
            XivaEvent::Disconnected { .. }
        ));
        settle().await;
        assert_eq!(
            handle.push(typing("c")).await,
            Err(ProtoError::Network("not connected".into()))
        );
    }

    #[tokio::test(start_paused = true)]
    async fn push_waiting_for_subscribed_times_out() {
        let connector = FakeConnector::default();
        let server = connector.accept();
        let (handle, mut events) = start_with_uid(&connector);
        assert_eq!(next(&mut events).await, XivaEvent::Connecting);
        // Pings keep the connection alive; `subscribed` never comes.
        server.text(json!({ "operation": "ping", "server-interval-sec": 60 }));
        settle().await;
        assert_eq!(
            handle.push(typing("c")).await,
            Err(ProtoError::Network("request timed out".into()))
        );
    }

    #[tokio::test(start_paused = true)]
    async fn push_after_a_reconnect_uses_the_new_subscription_id() {
        let connector = FakeConnector::default();
        let first = connector.accept();
        let (handle, mut events) = start_with_uid(&connector);
        connected(&first, &mut events, "sub-1").await;
        first.close("net");
        let mut second = connector.accept();
        while !matches!(next(&mut events).await, XivaEvent::Connecting) {}
        connected(&second, &mut events, "sub-2").await;
        let h = handle.clone();
        let task = tokio::spawn(async move { h.push(typing("c")).await });
        let (req_id, method, body) = second.next_request().await;
        // The per-connection counter restarted with the new connection.
        assert_eq!((req_id, method.as_str()), (1, "push"));
        assert_eq!(body["ClientTransportId"]["XivaSubscriptionId"], "sub-2");
        second.reply(
            req_id,
            "push",
            json!({ "RequestId": body["RequestId"], "Status": 1 }),
        );
        assert!(task.await.unwrap().is_ok());
    }

    #[tokio::test(start_paused = true)]
    async fn push_needs_the_yandexuid_cookie() {
        let connector = FakeConnector::default();
        let server = connector.accept();
        let (handle, mut events) = start(&connector);
        connected(&server, &mut events, "sub-1").await;
        assert!(
            matches!(handle.push(typing("c")).await, Err(ProtoError::Protocol(m)) if m.contains("yandexuid"))
        );
    }

    #[tokio::test(start_paused = true)]
    async fn push_on_an_expired_session_reports_it() {
        let connector = FakeConnector::default();
        connector.refuse(ConnectError::Unauthorized);
        let (handle, mut events) = start_with_uid(&connector);
        assert_eq!(next(&mut events).await, XivaEvent::Connecting);
        assert_eq!(next(&mut events).await, XivaEvent::SessionExpired);
        assert_eq!(
            handle.push(typing("c")).await,
            Err(ProtoError::SessionExpired)
        );
    }
}
