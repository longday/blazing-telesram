//! What the app tells the user from outside its window: the Dock badge and the notification of an
//! incoming message.
//!
//! `Alerts` owns no UI. It reads the unread total of the store (`ChatStore::badge_count`: the unread
//! counters of the chats that are not muted, as the list shows them) and hands the label to the
//! `DockBadge` that the registered `AlertsFactory` makes, when its platform has one; and it turns the store's
//! `StoreEvent::Incoming` (the window state comes with the call, `Alerts::incoming`) into at most one
//! notification through the factory's `Notifier`, by the pure rules of `decide`. The only
//! implementations that touch a platform API are `dock.rs` and `notifier.rs`; tests use the scripted
//! fakes of this module. No factory registered means no alerts: the entity does nothing.
//! Nothing here is sent to the server: the badge and the notifications are computed from the store
//! alone, and no request is made because of them.
//! Nothing here logs a label, a chat title, an author or a message text.

use crate::store::{ChatStore, StoreEvent};
use bt_chat_core::model::{ChatId, ChatKind, ChatSummary, MessagePreview, MessageTs};
use gpui::{Context, Entity, EventEmitter, Global, Subscription, Window};
use raw_window_handle::RawWindowHandle;
use std::collections::{HashMap, HashSet};
use unicode_segmentation::UnicodeSegmentation;

/// The largest count the badge shows as a number; above it the label reads «999+».
const BADGE_MAX: u32 = 999;

/// The longest notification body, in grapheme clusters; a longer text is cut and ends in «…».
const BODY_MAX: usize = 140;

/// The body of a notification whose message has no text to show.
const EMPTY_BODY: &str = "Новое сообщение";

/// The badge on the app's icon, driven by `Alerts` from the UI thread.
pub trait DockBadge {
    /// Shows `label` on the icon; `None` removes the badge. `window` is the native handle of the
    /// window whose `Alerts` calls (`native_window`): the Windows taskbar button belongs to a
    /// window and cannot be reached without it; the Dock tile ignores it. `None` when the
    /// platform has no handle to give.
    fn set(&mut self, window: Option<RawWindowHandle>, label: Option<&str>);
}

/// One notification, as the platform shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notification {
    /// The chat it belongs to: the platform groups a chat's notifications and a click returns it.
    pub chat: ChatId,
    /// `"{chat}:{timestamp}"`: one per message.
    pub id: String,
    pub title: String,
    pub body: String,
}

/// What the user decided about notifications for this app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Permission {
    /// Not asked yet, or the answer has not arrived.
    Undetermined,
    Granted,
    Denied,
}

/// Shows notifications and reports their clicks; driven by `Alerts` from the UI thread.
pub trait Notifier {
    /// Asks the user once; the answer arrives through `permission()`.
    fn request_permission(&mut self);
    fn permission(&self) -> Permission;
    fn show(&mut self, notification: Notification);
    /// Removes every delivered notification of `chat`.
    fn withdraw(&mut self, chat: &ChatId);
    fn withdraw_all(&mut self);
    /// The chats of the notifications the user clicked; any thread may send.
    fn clicks(&self) -> async_channel::Receiver<ChatId>;
}

/// What the platform gives the app to alert the user with. Each part is optional and independent:
/// `badge` is `None` where the platform has no icon badge to drive, `notifier` when this process
/// cannot show notifications (not running from an application bundle, no notification service).
/// `Alerts` serves the parts that are present; the badge never depends on the notifier.
pub struct Platform {
    pub badge: Option<Box<dyn DockBadge>>,
    pub notifier: Option<Box<dyn Notifier>>,
}

/// Makes the `Platform` an `Alerts` uses. A gpui global: the app registers the real one, the test
/// harness a scripted fake; no global means "no alerts".
pub struct AlertsFactory(pub fn() -> Platform);

impl Global for AlertsFactory {}

/// The native handle of `window`, for a badge that is drawn on the window. Only Windows has one
/// (the taskbar button); elsewhere, and in the tests (whose windows have no native window and
/// panic when asked), it is `None`.
#[cfg(all(windows, not(test)))]
pub fn native_window(window: &Window) -> Option<RawWindowHandle> {
    use raw_window_handle::HasWindowHandle;
    // Not `window.window_handle()`: `Window` has a method of that name for its GPUI handle.
    HasWindowHandle::window_handle(window)
        .ok()
        .map(|handle| handle.as_raw())
}

#[cfg(not(all(windows, not(test))))]
pub fn native_window(_window: &Window) -> Option<RawWindowHandle> {
    None
}

/// The label of the badge for `total` unread messages: `None` at 0 (no badge), the number up to
/// 999, «999+» above.
pub fn badge_label(total: u32) -> Option<String> {
    match total {
        0 => None,
        1..=BADGE_MAX => Some(total.to_string()),
        _ => Some(format!("{BADGE_MAX}+")),
    }
}

/// The notification of `preview`, a message of the chat `chat` (design D5): the chat's title; the
/// text with every run of whitespace, line breaks included, collapsed to one space, trimmed, cut
/// to 140 grapheme clusters («…» appended when cut) and «Новое сообщение» when nothing is left;
/// in a group or channel prefixed with `"{author}: "` when the author is known.
fn notification_for(chat: &ChatSummary, preview: &MessagePreview) -> Notification {
    let text = preview
        .text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let mut body = match text.grapheme_indices(true).nth(BODY_MAX) {
        _ if text.is_empty() => EMPTY_BODY.to_owned(),
        Some((cut, _)) => format!("{}…", &text[..cut]),
        None => text,
    };
    if let Some(author) = preview.author.as_deref()
        && !matches!(chat.kind, ChatKind::Private)
    {
        body = format!("{author}: {body}");
    }
    Notification {
        chat: chat.id.clone(),
        id: format!("{}:{}", chat.id.0, preview.timestamp),
        title: chat.title.clone(),
        body,
    }
}

/// Why a notification is not shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Skip {
    Muted,
    /// The row already says everything is read: it was read in another client.
    AlreadyRead,
    /// The window is key and the chat is open: the user is looking at it.
    OpenChat,
    /// Refused, not answered yet, or no notifier in this process.
    Denied,
    /// Not newer than the last notification of the chat.
    Duplicate,
}

impl Skip {
    /// For the log: a fixed word, never content.
    fn reason(self) -> &'static str {
        match self {
            Self::Muted => "muted",
            Self::AlreadyRead => "already read",
            Self::OpenChat => "open chat",
            Self::Denied => "denied",
            Self::Duplicate => "duplicate",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Decision {
    Show,
    Skip(Skip),
}

/// Whether the arrival `preview` in `chat` is shown (design D6); the first rule that applies
/// decides: muted; already read (`unread` is 0); the key window with this chat open; the
/// permission is not granted (`None`: no notifier; `Undetermined` queues nothing); not newer than
/// `notified`, the newest timestamp already notified for the chat; otherwise shown.
fn decide(
    chat: &ChatSummary,
    preview: &MessagePreview,
    window_key: bool,
    open: Option<&ChatId>,
    permission: Option<Permission>,
    notified: Option<MessageTs>,
) -> Decision {
    if chat.muted {
        Decision::Skip(Skip::Muted)
    } else if chat.unread == 0 {
        Decision::Skip(Skip::AlreadyRead)
    } else if window_key && open == Some(&chat.id) {
        Decision::Skip(Skip::OpenChat)
    } else if permission != Some(Permission::Granted) {
        Decision::Skip(Skip::Denied)
    } else if notified.is_some_and(|newest| preview.timestamp <= newest) {
        Decision::Skip(Skip::Duplicate)
    } else {
        Decision::Show
    }
}

/// What `Alerts` asks of the window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AlertsEvent {
    /// The user clicked a notification of this chat.
    Open(ChatId),
}

/// An arrival in a chat the list did not know yet, with the window state it came with.
struct Pending {
    preview: MessagePreview,
    window_key: bool,
    open: Option<ChatId>,
}

pub struct Alerts {
    store: Entity<ChatStore>,
    /// `None` when no factory is registered.
    platform: Option<Platform>,
    /// The native window the badge is drawn on, as `Desktop` gave it.
    window: Option<RawWindowHandle>,
    /// The label last handed to the badge.
    label: Option<String>,
    /// The chats with a notification of ours in the notification centre.
    delivered: HashSet<ChatId>,
    /// The newest timestamp notified per chat.
    notified: HashMap<ChatId, MessageTs>,
    /// At most one arrival per chat that the list does not know yet, completed by the `Chats` that
    /// brings its row.
    pending: HashMap<ChatId, Pending>,
    _subscription: Option<Subscription>,
}

impl EventEmitter<AlertsEvent> for Alerts {}

impl Alerts {
    pub fn new(
        store: Entity<ChatStore>,
        window: Option<RawWindowHandle>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut platform = cx
            .try_global::<AlertsFactory>()
            .map(|factory| (factory.0)());
        let mut subscription = None;
        if let Some(platform) = platform.as_mut() {
            subscription = Some(cx.subscribe(&store, |this, _, event: &StoreEvent, cx| {
                this.store_event(event, cx)
            }));
            if let Some(notifier) = platform.notifier.as_mut() {
                // Once, now that the window opened (design D9); the answer is read back later.
                notifier.request_permission();
                let clicks = notifier.clicks();
                cx.spawn(async move |this, cx| {
                    while let Ok(chat) = clicks.recv().await {
                        if this
                            .update(cx, |_, cx| cx.emit(AlertsEvent::Open(chat)))
                            .is_err()
                        {
                            break;
                        }
                    }
                })
                .detach();
            }
        }
        let mut this = Self {
            store,
            platform,
            window,
            label: None,
            delivered: HashSet::new(),
            notified: HashMap::new(),
            pending: HashMap::new(),
            _subscription: subscription,
        };
        this.sync_badge(cx);
        this
    }

    fn store_event(&mut self, event: &StoreEvent, cx: &mut Context<Self>) {
        match event {
            // A push, a read here or elsewhere and a reload.
            StoreEvent::Chats => {
                self.sync_badge(cx);
                self.complete_pending(cx);
                self.withdraw_read(cx);
            }
            // The store forgets its chats at sign-out, expiry and an account switch.
            StoreEvent::Session | StoreEvent::Account => {
                self.sync_badge(cx);
                self.pending.clear();
                self.delivered.clear();
                self.notified.clear();
                if let Some(notifier) = self.notifier() {
                    notifier.withdraw_all();
                }
            }
            // A disconnect or a reconnect: what was waiting for its row is stale.
            StoreEvent::Connection => self.pending.clear(),
            _ => {}
        }
    }

    fn notifier(&mut self) -> Option<&mut Box<dyn Notifier>> {
        self.platform.as_mut()?.notifier.as_mut()
    }

    /// Hands the badge the label of the store's total, only when it differs from the last one.
    /// A platform without a badge never reads the total.
    fn sync_badge(&mut self, cx: &Context<Self>) {
        let Some(badge) = self.platform.as_mut().and_then(|p| p.badge.as_mut()) else {
            return;
        };
        let label = badge_label(self.store.read(cx).badge_count());
        if label != self.label {
            badge.set(self.window, label.as_deref());
            self.label = label;
        }
    }

    /// A message of someone else arrived live in `chat`. `window_key` is whether the window is
    /// the key one, `open` the chat it shows; `Desktop` passes both because `Alerts` holds no
    /// window. A chat the list does not know yet waits for its row.
    pub fn incoming(
        &mut self,
        chat: ChatId,
        preview: MessagePreview,
        window_key: bool,
        open: Option<ChatId>,
        cx: &mut Context<Self>,
    ) {
        if self.platform.is_none() {
            return;
        }
        let row = self.store.read(cx).chat(&chat).cloned();
        match row {
            Some(row) => {
                self.pending.remove(&chat);
                self.consider(&row, &preview, window_key, open.as_ref());
            }
            None => {
                self.pending.insert(
                    chat,
                    Pending {
                        preview,
                        window_key,
                        open,
                    },
                );
            }
        }
    }

    /// Shows the arrival unless a rule of `decide` forbids it.
    fn consider(
        &mut self,
        chat: &ChatSummary,
        preview: &MessagePreview,
        window_key: bool,
        open: Option<&ChatId>,
    ) {
        let newest = self.notified.get(&chat.id).copied();
        let Some(notifier) = self.notifier() else {
            let decision = decide(chat, preview, window_key, open, None, newest);
            if let Decision::Skip(skip) = decision {
                tracing::debug!("notification skipped ({})", skip.reason());
            }
            return;
        };
        match decide(
            chat,
            preview,
            window_key,
            open,
            Some(notifier.permission()),
            newest,
        ) {
            Decision::Skip(skip) => tracing::debug!("notification skipped ({})", skip.reason()),
            Decision::Show => {
                notifier.show(notification_for(chat, preview));
                tracing::debug!("notification shown");
                self.notified.insert(chat.id.clone(), preview.timestamp);
                self.delivered.insert(chat.id.clone());
            }
        }
    }

    /// Completes the arrivals whose chat the list knows now.
    fn complete_pending(&mut self, cx: &Context<Self>) {
        if self.pending.is_empty() {
            return;
        }
        let store = self.store.read(cx);
        let ready: Vec<ChatSummary> = self
            .pending
            .keys()
            .filter_map(|chat| store.chat(chat).cloned())
            .collect();
        for row in ready {
            if let Some(pending) = self.pending.remove(&row.id) {
                self.consider(
                    &row,
                    &pending.preview,
                    pending.window_key,
                    pending.open.as_ref(),
                );
            }
        }
    }

    /// Retires the notifications of the chats that were read or left the list (design D8).
    fn withdraw_read(&mut self, cx: &Context<Self>) {
        if self.delivered.is_empty() {
            return;
        }
        let store = self.store.read(cx);
        let read: Vec<ChatId> = self
            .delivered
            .iter()
            .filter(|chat| store.chat(chat).is_none_or(|row| row.unread == 0))
            .cloned()
            .collect();
        for chat in read {
            self.delivered.remove(&chat);
            if let Some(notifier) = self.notifier() {
                notifier.withdraw(&chat);
            }
        }
    }
}

impl Drop for Alerts {
    /// The badge and the notifications never outlive the window that owns this entity.
    fn drop(&mut self) {
        let window = self.window;
        if let Some(platform) = self.platform.as_mut() {
            if let Some(badge) = platform.badge.as_mut() {
                badge.set(window, None);
            }
            if let Some(notifier) = platform.notifier.as_mut() {
                notifier.withdraw_all();
            }
        }
    }
}

/// A scripted `DockBadge` and `Notifier` for tests: the factory is a plain `fn`, so the log lives
/// in a thread-local (a gpui test runs on one thread) and `Fake` is the handle to it.
#[cfg(test)]
pub(crate) mod fake {
    use super::*;
    use gpui::App;
    use std::cell::RefCell;

    /// What the fake notifier was asked, in order.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum NotifierCall {
        RequestPermission,
        Show(Notification),
        Withdraw(ChatId),
        WithdrawAll,
    }

    struct Script {
        calls: Vec<Option<String>>,
        /// The window handle that came with each `set` of `calls`.
        handles: Vec<Option<RawWindowHandle>>,
        notifier_calls: Vec<NotifierCall>,
        created: usize,
        /// Whether the factory makes a notifier.
        with_notifier: bool,
        /// Whether the factory makes a badge.
        with_badge: bool,
        permission: Permission,
        clicks: Option<async_channel::Sender<ChatId>>,
    }

    impl Default for Script {
        fn default() -> Self {
            Self {
                calls: Vec::new(),
                handles: Vec::new(),
                notifier_calls: Vec::new(),
                created: 0,
                with_notifier: false,
                with_badge: true,
                permission: Permission::Granted,
                clicks: None,
            }
        }
    }

    thread_local! {
        static SCRIPT: RefCell<Script> = RefCell::new(Script::default());
    }

    fn script<R>(f: impl FnOnce(&mut Script) -> R) -> R {
        SCRIPT.with(|s| f(&mut s.borrow_mut()))
    }

    /// The handle to the log of this thread's fakes.
    pub struct Fake;

    /// Resets the log: nothing was called, nothing was made, the permission is granted.
    pub fn reset() -> Fake {
        script(|s| *s = Script::default());
        Fake
    }

    /// Registers the fakes as the app's alerts factory: a badge and a notifier.
    pub fn install(cx: &mut App) {
        install_parts(cx, true, true);
    }

    /// Registers the fakes with no notifier: a process that cannot show notifications.
    pub fn install_without_notifier(cx: &mut App) {
        install_parts(cx, true, false);
    }

    /// Registers the fakes with the given parts of the platform made.
    pub fn install_parts(cx: &mut App, badge: bool, notifier: bool) {
        script(|s| {
            s.with_badge = badge;
            s.with_notifier = notifier;
        });
        set_factory(cx);
    }

    fn set_factory(cx: &mut App) {
        cx.set_global(AlertsFactory(|| {
            script(|s| s.created += 1);
            let notifier = script(|s| {
                s.with_notifier.then(|| {
                    let (tx, rx) = async_channel::unbounded();
                    s.clicks = Some(tx);
                    Box::new(ScriptedNotifier { clicks: rx }) as Box<dyn Notifier>
                })
            });
            Platform {
                badge: script(|s| s.with_badge).then(|| Box::new(Badge) as Box<dyn DockBadge>),
                notifier,
            }
        }));
    }

    impl Fake {
        /// The labels handed over by `set` since the last take, in order (`None`: the badge removed).
        pub fn take_calls(&self) -> Vec<Option<String>> {
            script(|s| std::mem::take(&mut s.calls))
        }

        /// The window handles that came with the calls since the last take, in order.
        pub fn take_handles(&self) -> Vec<Option<RawWindowHandle>> {
            script(|s| std::mem::take(&mut s.handles))
        }

        /// What the notifier was asked since the last take, in order.
        pub fn take_notifier_calls(&self) -> Vec<NotifierCall> {
            script(|s| std::mem::take(&mut s.notifier_calls))
        }

        /// How many platforms the factory made.
        pub fn created(&self) -> usize {
            script(|s| s.created)
        }

        /// The permission `Notifier::permission` answers from now on.
        pub fn set_permission(&self, permission: Permission) {
            script(|s| s.permission = permission);
        }

        /// The user clicks a notification of `chat`.
        pub fn click(&self, chat: &str) {
            let sender = script(|s| s.clicks.clone()).expect("a notifier was made");
            sender.try_send(ChatId(chat.into())).unwrap();
        }
    }

    struct Badge;

    impl DockBadge for Badge {
        fn set(&mut self, window: Option<RawWindowHandle>, label: Option<&str>) {
            script(|s| {
                s.calls.push(label.map(str::to_owned));
                s.handles.push(window);
            });
        }
    }

    struct ScriptedNotifier {
        clicks: async_channel::Receiver<ChatId>,
    }

    impl Notifier for ScriptedNotifier {
        fn request_permission(&mut self) {
            script(|s| s.notifier_calls.push(NotifierCall::RequestPermission));
        }

        fn permission(&self) -> Permission {
            script(|s| s.permission)
        }

        fn show(&mut self, notification: Notification) {
            script(|s| s.notifier_calls.push(NotifierCall::Show(notification)));
        }

        fn withdraw(&mut self, chat: &ChatId) {
            script(|s| s.notifier_calls.push(NotifierCall::Withdraw(chat.clone())));
        }

        fn withdraw_all(&mut self) {
            script(|s| s.notifier_calls.push(NotifierCall::WithdrawAll));
        }

        fn clicks(&self) -> async_channel::Receiver<ChatId> {
            self.clicks.clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fake::{self, Fake, NotifierCall};
    use super::*;
    use async_channel::Sender;
    use bt_chat_core::model::{ChatId, ChatKind, ChatSummary, ClientEvent, ConnectionState};
    use gpui::{AppContext, TestAppContext};
    use std::cell::RefCell;
    use std::rc::Rc;

    #[test]
    fn labels() {
        assert_eq!(badge_label(0), None);
        assert_eq!(badge_label(1), Some("1".into()));
        assert_eq!(badge_label(999), Some("999".into()));
        assert_eq!(badge_label(1000), Some("999+".into()));
        assert_eq!(badge_label(u32::MAX), Some("999+".into()));
    }

    fn row(tag: &str, unread: u32, muted: bool) -> ChatSummary {
        ChatSummary {
            id: ChatId(tag.into()),
            kind: ChatKind::Private,
            title: format!("chat {tag}"),
            avatar: None,
            last_message: None,
            unread,
            muted,
            pinned_rank: None,
            partner: None,
            pinned_message: None,
            pin_action_ts: None,
            description: None,
            rights: Default::default(),
            meeting: None,
        }
    }

    fn some(label: &str) -> Option<String> {
        Some(label.into())
    }

    fn preview(author: Option<&str>, text: &str, timestamp: MessageTs) -> MessagePreview {
        MessagePreview {
            author: author.map(str::to_owned),
            text: text.into(),
            timestamp,
        }
    }

    // -- notification_for ---------------------------------------------------------------------

    fn group(title: &str) -> ChatSummary {
        ChatSummary {
            kind: ChatKind::Group,
            title: title.into(),
            ..row("g", 1, false)
        }
    }

    fn body(chat: &ChatSummary, text: &str) -> String {
        notification_for(chat, &preview(None, text, 1)).body
    }

    #[test]
    fn a_private_notification_carries_the_title_the_text_and_the_id() {
        let chat = row("a", 1, false);
        let n = notification_for(&chat, &preview(Some("Аня"), "привет", 42));
        assert_eq!(
            n,
            Notification {
                chat: ChatId("a".into()),
                id: "a:42".into(),
                title: "chat a".into(),
                // The author of a private chat is the chat's title: no prefix.
                body: "привет".into(),
            }
        );
    }

    #[test]
    fn a_group_notification_prefixes_the_author_when_known() {
        let chat = group("Команда");
        let n = notification_for(&chat, &preview(Some("Аня"), "привет", 1));
        assert_eq!(
            (n.title.as_str(), n.body.as_str()),
            ("Команда", "Аня: привет")
        );
        assert_eq!(body(&chat, "привет"), "привет");

        let channel = ChatSummary {
            kind: ChatKind::Channel,
            ..group("Новости")
        };
        let n = notification_for(&channel, &preview(Some("Редакция"), "итоги", 1));
        assert_eq!(n.body, "Редакция: итоги");
    }

    #[test]
    fn whitespace_and_line_breaks_collapse_to_one_space() {
        let chat = row("a", 1, false);
        assert_eq!(body(&chat, "  один\n\nдва \t три\r\n"), "один два три");
        assert_eq!(body(&chat, "a\u{a0}\u{a0}b"), "a b");
    }

    #[test]
    fn the_body_is_cut_at_140_graphemes() {
        let chat = row("a", 1, false);
        let text = |n: usize| "я".repeat(n);
        assert_eq!(body(&chat, &text(139)), text(139));
        assert_eq!(body(&chat, &text(140)), text(140));
        assert_eq!(body(&chat, &text(141)), format!("{}…", text(140)));
        // The prefix is not counted in the cut.
        let g = group("g");
        let n = notification_for(&g, &preview(Some("Аня"), &text(140), 1));
        assert_eq!(n.body, format!("Аня: {}", text(140)));
    }

    #[test]
    fn a_cluster_is_never_cut_through() {
        let chat = row("a", 1, false);
        // 139 letters, then one cluster of two scalars, then one more letter: 141 graphemes.
        let combining = format!("{}e\u{301}b", "a".repeat(139));
        assert_eq!(
            body(&chat, &combining),
            format!("{}e\u{301}…", "a".repeat(139))
        );
        let family = format!("{}👨\u{200d}👩\u{200d}👧b", "a".repeat(139));
        assert_eq!(
            body(&chat, &family),
            format!("{}👨\u{200d}👩\u{200d}👧…", "a".repeat(139))
        );
    }

    #[test]
    fn an_empty_text_reads_new_message() {
        let chat = row("a", 1, false);
        assert_eq!(body(&chat, ""), "Новое сообщение");
        assert_eq!(body(&chat, " \n\t "), "Новое сообщение");
        let g = group("g");
        let n = notification_for(&g, &preview(Some("Аня"), "  ", 1));
        assert_eq!(n.body, "Аня: Новое сообщение");
    }

    #[test]
    fn the_texts_of_other_bodies_pass_through() {
        let chat = row("a", 1, false);
        assert_eq!(body(&chat, "report.pdf"), "report.pdf");
        assert_eq!(body(&chat, "Голосовое сообщение"), "Голосовое сообщение");
        assert_eq!(body(&chat, "Фото"), "Фото");
    }

    // -- decide -------------------------------------------------------------------------------

    #[test]
    fn decide_is_a_table_in_the_order_of_the_rules() {
        let open = ChatId("a".into());
        let elsewhere = ChatId("b".into());
        let new = preview(None, "x", 10);
        let granted = Some(Permission::Granted);
        let show = Decision::Show;
        let skip = Decision::Skip;
        let unread = row("a", 2, false);
        let muted = row("a", 2, true);
        let read = row("a", 0, false);

        // (chat, window key, open chat, permission, newest notified, expected)
        let cases = [
            (&unread, false, Some(&open), granted, None, show),
            (&unread, false, None, granted, None, show),
            (&unread, true, Some(&elsewhere), granted, None, show),
            (&unread, true, None, granted, None, show),
            (
                &unread,
                true,
                Some(&open),
                granted,
                None,
                skip(Skip::OpenChat),
            ),
            (&muted, false, None, granted, None, skip(Skip::Muted)),
            // Muted before read, read before the open chat.
            (
                &row("a", 0, true),
                true,
                Some(&open),
                granted,
                None,
                skip(Skip::Muted),
            ),
            (&read, false, None, granted, None, skip(Skip::AlreadyRead)),
            (
                &read,
                true,
                Some(&open),
                granted,
                None,
                skip(Skip::AlreadyRead),
            ),
            // The open chat before the permission.
            (&unread, true, Some(&open), None, None, skip(Skip::OpenChat)),
            (
                &unread,
                false,
                None,
                Some(Permission::Denied),
                None,
                skip(Skip::Denied),
            ),
            (
                &unread,
                false,
                None,
                Some(Permission::Undetermined),
                None,
                skip(Skip::Denied),
            ),
            (&unread, false, None, None, None, skip(Skip::Denied)),
            // Denied before the duplicate.
            (&unread, false, None, None, Some(10), skip(Skip::Denied)),
            (
                &unread,
                false,
                None,
                granted,
                Some(10),
                skip(Skip::Duplicate),
            ),
            (
                &unread,
                false,
                None,
                granted,
                Some(11),
                skip(Skip::Duplicate),
            ),
            (&unread, false, None, granted, Some(9), show),
        ];
        for (chat, key, open, permission, notified, expected) in cases {
            assert_eq!(
                decide(chat, &new, key, open, permission, notified),
                expected,
                "unread={} muted={} key={key} open={open:?} {permission:?} {notified:?}",
                chat.unread,
                chat.muted,
            );
        }
    }

    #[test]
    fn a_skip_has_a_fixed_word_for_the_log() {
        let words: Vec<_> = [
            Skip::Muted,
            Skip::AlreadyRead,
            Skip::OpenChat,
            Skip::Denied,
            Skip::Duplicate,
        ]
        .map(Skip::reason)
        .into();
        assert_eq!(
            words,
            ["muted", "already read", "open chat", "denied", "duplicate"]
        );
    }

    // -- the entity: badge --------------------------------------------------------------------

    struct Rig {
        store: Entity<ChatStore>,
        fake: Fake,
        alerts: Entity<Alerts>,
        events: Rc<RefCell<Vec<AlertsEvent>>>,
        _client: Sender<ClientEvent>,
        _subscription: Subscription,
    }

    impl Rig {
        fn new(cx: &mut TestAppContext) -> Self {
            let fake = fake::reset();
            cx.update(fake::install);
            Self::build(cx, fake)
        }

        /// A rig whose factory makes no notifier.
        fn without_notifier(cx: &mut TestAppContext) -> Self {
            let fake = fake::reset();
            cx.update(fake::install_without_notifier);
            Self::build(cx, fake)
        }

        /// A rig with no factory registered.
        fn inert(cx: &mut TestAppContext) -> Self {
            Self::build(cx, fake::reset())
        }

        /// A rig whose factory makes the given parts of the platform.
        fn with_parts(cx: &mut TestAppContext, badge: bool, notifier: bool) -> Self {
            let fake = fake::reset();
            cx.update(|cx| fake::install_parts(cx, badge, notifier));
            Self::build(cx, fake)
        }

        /// The label `Alerts` last handed to the badge.
        fn label(&self, cx: &mut TestAppContext) -> Option<String> {
            self.alerts.read_with(cx, |alerts, _| alerts.label.clone())
        }

        fn build(cx: &mut TestAppContext, fake: Fake) -> Self {
            let (client, event_rx) = async_channel::unbounded();
            let (command_tx, _commands) = async_channel::unbounded();
            let store = cx.new(|cx| ChatStore::new(event_rx, command_tx, cx));
            let alerts = cx.new(|cx| Alerts::new(store.clone(), None, cx));
            let events = Rc::new(RefCell::new(Vec::new()));
            let log = events.clone();
            let subscription = cx.update(|cx| {
                cx.subscribe(&alerts, move |_, event: &AlertsEvent, _| {
                    log.borrow_mut().push(event.clone())
                })
            });
            Self {
                store,
                fake,
                alerts,
                events,
                _client: client,
                _subscription: subscription,
            }
        }

        fn apply(&self, cx: &mut TestAppContext, event: ClientEvent) {
            self.store.update(cx, |s, cx| s.apply(event, cx));
        }

        fn list(&self, cx: &mut TestAppContext, rows: Vec<ChatSummary>) {
            self.apply(cx, ClientEvent::ChatsReplaced(rows));
        }

        /// The store's `Incoming` as `Desktop` forwards it.
        fn incoming(
            &self,
            cx: &mut TestAppContext,
            chat: &str,
            preview: MessagePreview,
            window_key: bool,
            open: Option<&str>,
        ) {
            let open = open.map(|c| ChatId(c.into()));
            self.alerts.update(cx, |a, cx| {
                a.incoming(ChatId(chat.into()), preview, window_key, open, cx)
            });
        }

        fn opened(&self) -> Vec<AlertsEvent> {
            std::mem::take(&mut *self.events.borrow_mut())
        }
    }

    #[gpui::test]
    fn a_first_list_sets_the_label_of_the_unmuted_total(cx: &mut TestAppContext) {
        let rig = Rig::new(cx);
        assert_eq!(rig.fake.created(), 1);
        assert_eq!(rig.fake.take_calls(), [], "an empty store sets nothing");

        rig.list(
            cx,
            vec![row("a", 3, false), row("b", 4, false), row("m", 120, true)],
        );
        assert_eq!(rig.fake.take_calls(), [some("7")]);
    }

    #[gpui::test]
    fn an_equal_total_does_not_call_again(cx: &mut TestAppContext) {
        let rig = Rig::new(cx);
        rig.list(cx, vec![row("a", 3, false), row("b", 4, false)]);
        assert_eq!(rig.fake.take_calls(), [some("7")]);

        // The same list again, a row that changes nothing, a split of the same total.
        rig.list(cx, vec![row("a", 3, false), row("b", 4, false)]);
        rig.apply(cx, ClientEvent::ChatUpdated(row("a", 3, false)));
        rig.list(cx, vec![row("a", 5, false), row("b", 2, false)]);
        assert_eq!(rig.fake.take_calls(), []);
    }

    #[gpui::test]
    fn a_change_of_the_total_calls_once_and_a_read_clears(cx: &mut TestAppContext) {
        let rig = Rig::new(cx);
        rig.list(cx, vec![row("a", 2, false), row("b", 0, false)]);
        rig.apply(cx, ClientEvent::ChatUpdated(row("b", 1, false)));
        assert_eq!(rig.fake.take_calls(), [some("2"), some("3")]);

        // Read elsewhere: lowers.
        rig.apply(cx, ClientEvent::ChatUpdated(row("a", 0, false)));
        assert_eq!(rig.fake.take_calls(), [some("1")]);

        rig.apply(cx, ClientEvent::ChatUpdated(row("b", 0, false)));
        assert_eq!(rig.fake.take_calls(), [None]);
    }

    #[gpui::test]
    fn a_muted_arrival_does_not_call(cx: &mut TestAppContext) {
        let rig = Rig::new(cx);
        rig.list(cx, vec![row("a", 2, false), row("m", 0, true)]);
        assert_eq!(rig.fake.take_calls(), [some("2")]);

        rig.apply(cx, ClientEvent::ChatUpdated(row("m", 1, true)));
        assert_eq!(rig.fake.take_calls(), []);
    }

    #[gpui::test]
    fn a_large_total_reads_999_plus(cx: &mut TestAppContext) {
        let rig = Rig::new(cx);
        rig.list(cx, vec![row("a", 1000, false), row("b", 500, false)]);
        assert_eq!(rig.fake.take_calls(), [some("999+")]);
        // Still above the cap: the label is the same.
        rig.apply(cx, ClientEvent::ChatUpdated(row("b", 700, false)));
        assert_eq!(rig.fake.take_calls(), []);
    }

    #[gpui::test]
    fn sign_out_and_account_switch_clear_the_badge(cx: &mut TestAppContext) {
        let rig = Rig::new(cx);
        rig.list(cx, vec![row("a", 7, false)]);
        rig.apply(cx, ClientEvent::SignedOut);
        assert_eq!(rig.fake.take_calls(), [some("7"), None]);

        rig.list(cx, vec![row("a", 7, false)]);
        rig.apply(cx, ClientEvent::AccountSwitched);
        assert_eq!(rig.fake.take_calls(), [some("7"), None]);
    }

    #[gpui::test]
    fn dropping_the_entity_clears_the_badge_and_the_notifications(cx: &mut TestAppContext) {
        let Rig {
            store,
            fake,
            alerts,
            _client,
            ..
        } = Rig::new(cx);
        store.update(cx, |s, cx| {
            s.apply(ClientEvent::ChatsReplaced(vec![row("a", 7, false)]), cx)
        });
        assert_eq!(fake.take_calls(), [some("7")]);
        fake.take_notifier_calls();

        drop(alerts);
        cx.update(|_| {});
        assert_eq!(fake.take_calls(), [None]);
        assert_eq!(fake.take_notifier_calls(), [NotifierCall::WithdrawAll]);

        // The store lives on and no longer reaches the badge.
        store.update(cx, |s, cx| {
            s.apply(ClientEvent::ChatsReplaced(vec![row("a", 9, false)]), cx)
        });
        assert_eq!(fake.take_calls(), []);
    }

    #[gpui::test]
    fn a_store_that_already_holds_chats_sets_the_label_at_creation(cx: &mut TestAppContext) {
        let rig = Rig::new(cx);
        rig.list(cx, vec![row("a", 4, false)]);
        rig.fake.take_calls();

        let store = rig.store.clone();
        let _second = cx.new(|cx| Alerts::new(store, None, cx));
        assert_eq!(rig.fake.take_calls(), [some("4")]);
        assert_eq!(rig.fake.created(), 2);
    }

    #[gpui::test]
    fn the_window_handle_the_alerts_got_reaches_every_call_of_the_badge(cx: &mut TestAppContext) {
        use raw_window_handle::Win32WindowHandle;
        let rig = Rig::new(cx);
        rig.list(cx, vec![row("a", 4, false)]);
        rig.fake.take_calls();
        rig.fake.take_handles();

        let handle = RawWindowHandle::Win32(Win32WindowHandle::new(
            std::num::NonZeroIsize::new(7).unwrap(),
        ));
        let store = rig.store.clone();
        let second = cx.new(|cx| Alerts::new(store, Some(handle), cx));
        assert_eq!(rig.fake.take_calls(), [some("4")]);
        assert_eq!(rig.fake.take_handles(), [Some(handle)]);

        drop(second);
        cx.update(|_| {});
        assert_eq!(rig.fake.take_calls(), [None]);
        assert_eq!(rig.fake.take_handles(), [Some(handle)]);
    }

    #[gpui::test]
    fn no_factory_means_no_call_and_no_panic(cx: &mut TestAppContext) {
        let rig = Rig::inert(cx);
        rig.list(cx, vec![row("a", 7, false)]);
        rig.incoming(cx, "a", preview(None, "x", 1), false, None);
        rig.apply(cx, ClientEvent::SignedOut);
        assert_eq!(rig.fake.created(), 0);
        assert_eq!(rig.fake.take_calls(), []);
        assert_eq!(rig.fake.take_notifier_calls(), []);

        let Rig { alerts, fake, .. } = rig;
        drop(alerts);
        cx.update(|_| {});
        assert_eq!(fake.take_calls(), []);
    }

    #[gpui::test]
    fn no_badge_means_no_label_and_notifications_still_show(cx: &mut TestAppContext) {
        let rig = Rig::with_parts(cx, false, true);
        assert_eq!(rig.fake.created(), 1);
        rig.fake.take_notifier_calls();
        rig.list(cx, vec![row("a", 3, false)]);
        rig.incoming(cx, "a", preview(None, "привет", 1), false, None);
        assert_eq!(
            shown(&rig)
                .iter()
                .map(|n| n.body.as_str())
                .collect::<Vec<_>>(),
            ["привет"],
            "the notification does not need the badge"
        );
        rig.apply(cx, ClientEvent::ChatUpdated(row("a", 9, false)));
        // The unread total was never turned into a label, and nothing reached a badge.
        assert_eq!(rig.label(cx), None);
        assert_eq!(rig.fake.take_calls(), []);

        rig.apply(cx, ClientEvent::SignedOut);
        assert_eq!(rig.fake.take_notifier_calls(), [NotifierCall::WithdrawAll]);
        let Rig { alerts, fake, .. } = rig;
        drop(alerts);
        cx.update(|_| {});
        assert_eq!(fake.take_calls(), [], "dropping sets no label either");
        assert_eq!(fake.take_notifier_calls(), [NotifierCall::WithdrawAll]);
    }

    #[gpui::test]
    fn no_notifier_still_moves_the_badge(cx: &mut TestAppContext) {
        let rig = Rig::with_parts(cx, true, false);
        rig.list(cx, vec![row("a", 3, false)]);
        rig.incoming(cx, "a", preview(None, "x", 1), false, None);
        rig.apply(cx, ClientEvent::ChatUpdated(row("a", 5, false)));
        assert_eq!(rig.fake.take_calls(), [some("3"), some("5")]);
        assert_eq!(rig.fake.take_notifier_calls(), []);
        let Rig { alerts, fake, .. } = rig;
        drop(alerts);
        cx.update(|_| {});
        assert_eq!(fake.take_calls(), [None]);
    }

    #[gpui::test]
    fn a_platform_with_neither_part_is_inert(cx: &mut TestAppContext) {
        let rig = Rig::with_parts(cx, false, false);
        assert_eq!(rig.fake.created(), 1, "the factory still made a platform");
        rig.list(cx, vec![row("a", 7, false)]);
        rig.incoming(cx, "a", preview(None, "x", 1), false, None);
        rig.apply(cx, ClientEvent::SignedOut);
        assert_eq!(rig.label(cx), None);
        assert_eq!(rig.fake.take_calls(), []);
        assert_eq!(rig.fake.take_notifier_calls(), []);

        let Rig { alerts, fake, .. } = rig;
        drop(alerts);
        cx.update(|_| {});
        assert_eq!(fake.take_calls(), []);
        assert_eq!(fake.take_notifier_calls(), []);
    }

    // -- the entity: notifications ------------------------------------------------------------

    fn shown(rig: &Rig) -> Vec<Notification> {
        rig.fake
            .take_notifier_calls()
            .into_iter()
            .filter_map(|call| match call {
                NotifierCall::Show(n) => Some(n),
                _ => None,
            })
            .collect()
    }

    #[gpui::test]
    fn permission_is_asked_once_when_the_entity_is_made(cx: &mut TestAppContext) {
        let rig = Rig::new(cx);
        assert_eq!(
            rig.fake.take_notifier_calls(),
            [NotifierCall::RequestPermission]
        );
        rig.list(cx, vec![row("a", 1, false)]);
        rig.incoming(cx, "a", preview(None, "x", 2), false, None);
        rig.apply(cx, ClientEvent::SignedOut);
        assert!(
            !rig.fake
                .take_notifier_calls()
                .contains(&NotifierCall::RequestPermission)
        );
    }

    #[gpui::test]
    fn an_arrival_shows_once_for_a_notified_timestamp(cx: &mut TestAppContext) {
        let rig = Rig::new(cx);
        rig.fake.take_notifier_calls();
        rig.list(cx, vec![row("a", 1, false)]);
        let message = preview(None, "привет", 7);
        rig.incoming(cx, "a", message.clone(), false, None);
        rig.incoming(cx, "a", message, false, None);
        // An older one is a duplicate too.
        rig.incoming(cx, "a", preview(None, "старое", 5), false, None);
        assert_eq!(
            shown(&rig),
            [Notification {
                chat: ChatId("a".into()),
                id: "a:7".into(),
                title: "chat a".into(),
                body: "привет".into(),
            }]
        );
        // A newer one shows.
        rig.incoming(cx, "a", preview(None, "ещё", 8), false, None);
        assert_eq!(shown(&rig).len(), 1);
    }

    #[gpui::test]
    fn the_window_state_decides_through_the_open_chat_rule(cx: &mut TestAppContext) {
        let rig = Rig::new(cx);
        rig.fake.take_notifier_calls();
        rig.list(cx, vec![row("a", 1, false), row("b", 1, false)]);
        rig.incoming(cx, "a", preview(None, "x", 1), true, Some("a"));
        assert_eq!(shown(&rig), [], "key window, open chat");
        rig.incoming(cx, "a", preview(None, "x", 2), false, Some("a"));
        assert_eq!(shown(&rig).len(), 1, "open chat, window not key");
        rig.incoming(cx, "b", preview(None, "x", 3), true, Some("a"));
        assert_eq!(shown(&rig).len(), 1, "key window, another chat");
    }

    #[gpui::test]
    fn denied_undetermined_and_an_absent_notifier_show_nothing(cx: &mut TestAppContext) {
        let rig = Rig::new(cx);
        rig.fake.take_notifier_calls();
        rig.list(cx, vec![row("a", 1, false)]);
        rig.fake.set_permission(Permission::Denied);
        rig.incoming(cx, "a", preview(None, "x", 1), false, None);
        rig.fake.set_permission(Permission::Undetermined);
        rig.incoming(cx, "a", preview(None, "x", 2), false, None);
        assert_eq!(shown(&rig), []);
        // A refused arrival is not remembered as notified: granted later, the next one shows.
        rig.fake.set_permission(Permission::Granted);
        rig.incoming(cx, "a", preview(None, "x", 3), false, None);
        assert_eq!(shown(&rig).len(), 1);

        let rig = Rig::without_notifier(cx);
        rig.list(cx, vec![row("a", 1, false)]);
        rig.incoming(cx, "a", preview(None, "x", 1), false, None);
        assert_eq!(rig.fake.take_notifier_calls(), []);
        assert_eq!(rig.fake.take_calls(), [some("1")], "the badge still moves");
    }

    #[gpui::test]
    fn a_read_withdraws_the_notification_of_the_chat_only(cx: &mut TestAppContext) {
        let rig = Rig::new(cx);
        rig.list(cx, vec![row("a", 1, false), row("b", 1, false)]);
        rig.incoming(cx, "a", preview(None, "x", 1), false, None);
        rig.incoming(cx, "b", preview(None, "x", 1), false, None);
        rig.fake.take_notifier_calls();

        // A counter that stays above zero retires nothing.
        rig.apply(cx, ClientEvent::ChatUpdated(row("a", 2, false)));
        assert_eq!(rig.fake.take_notifier_calls(), []);

        rig.apply(cx, ClientEvent::ChatUpdated(row("a", 0, false)));
        assert_eq!(
            rig.fake.take_notifier_calls(),
            [NotifierCall::Withdraw(ChatId("a".into()))]
        );
        // Once: the chat is forgotten.
        rig.apply(cx, ClientEvent::ChatUpdated(row("a", 0, false)));
        assert_eq!(rig.fake.take_notifier_calls(), []);

        // A chat that left the list is retired too.
        rig.list(cx, vec![row("a", 0, false)]);
        assert_eq!(
            rig.fake.take_notifier_calls(),
            [NotifierCall::Withdraw(ChatId("b".into()))]
        );
    }

    #[gpui::test]
    fn sign_out_and_an_account_switch_withdraw_everything_and_forget(cx: &mut TestAppContext) {
        let rig = Rig::new(cx);
        rig.list(cx, vec![row("a", 1, false)]);
        rig.incoming(cx, "a", preview(None, "x", 9), false, None);
        rig.fake.take_notifier_calls();
        rig.apply(cx, ClientEvent::SignedOut);
        assert_eq!(rig.fake.take_notifier_calls(), [NotifierCall::WithdrawAll]);

        // The newest timestamps are forgotten with the account.
        rig.list(cx, vec![row("a", 1, false)]);
        rig.incoming(cx, "a", preview(None, "x", 9), false, None);
        assert_eq!(shown(&rig).len(), 1);
        rig.apply(cx, ClientEvent::AccountSwitched);
        assert_eq!(rig.fake.take_notifier_calls(), [NotifierCall::WithdrawAll]);
    }

    #[gpui::test]
    fn a_click_arrives_as_an_open_event(cx: &mut TestAppContext) {
        let rig = Rig::new(cx);
        rig.fake.click("a");
        rig.fake.click("b");
        cx.run_until_parked();
        assert_eq!(
            rig.opened(),
            [
                AlertsEvent::Open(ChatId("a".into())),
                AlertsEvent::Open(ChatId("b".into()))
            ]
        );
    }

    #[gpui::test]
    fn an_arrival_in_an_unknown_chat_is_completed_by_the_row(cx: &mut TestAppContext) {
        let rig = Rig::new(cx);
        rig.fake.take_notifier_calls();
        rig.incoming(cx, "n", preview(None, "первое", 4), false, None);
        assert_eq!(shown(&rig), [], "no row yet");

        // A row that is not the awaited chat's changes nothing.
        rig.apply(cx, ClientEvent::ChatUpdated(row("x", 1, false)));
        assert_eq!(shown(&rig), []);

        rig.apply(cx, ClientEvent::ChatUpdated(row("n", 1, false)));
        let calls = shown(&rig);
        assert_eq!(calls.len(), 1);
        assert_eq!(
            (calls[0].id.as_str(), calls[0].body.as_str()),
            ("n:4", "первое")
        );

        // Completed once.
        rig.apply(cx, ClientEvent::ChatUpdated(row("n", 2, false)));
        assert_eq!(shown(&rig), []);
    }

    #[gpui::test]
    fn a_connection_event_drops_the_waiting_arrival(cx: &mut TestAppContext) {
        let rig = Rig::new(cx);
        rig.fake.take_notifier_calls();
        rig.incoming(cx, "n", preview(None, "первое", 4), false, None);
        rig.apply(cx, ClientEvent::Connection(ConnectionState::Offline));
        rig.apply(cx, ClientEvent::ChatUpdated(row("n", 1, false)));
        assert_eq!(shown(&rig), []);
    }

    #[gpui::test]
    fn a_waiting_arrival_follows_the_policy_with_the_window_it_came_with(cx: &mut TestAppContext) {
        let rig = Rig::new(cx);
        rig.fake.take_notifier_calls();
        rig.incoming(cx, "n", preview(None, "первое", 4), true, Some("n"));
        rig.apply(cx, ClientEvent::ChatUpdated(row("n", 1, false)));
        assert_eq!(shown(&rig), [], "the window was key on that chat");

        rig.incoming(cx, "m", preview(None, "x", 5), false, None);
        rig.apply(cx, ClientEvent::ChatUpdated(row("m", 0, false)));
        assert_eq!(shown(&rig), [], "the row says read");
    }

    #[gpui::test]
    fn an_arrival_in_a_muted_chat_shows_nothing(cx: &mut TestAppContext) {
        let rig = Rig::new(cx);
        rig.fake.take_notifier_calls();
        rig.list(cx, vec![row("m", 1, true)]);
        rig.incoming(cx, "m", preview(None, "x", 1), false, None);
        assert_eq!(shown(&rig), []);
    }
}
