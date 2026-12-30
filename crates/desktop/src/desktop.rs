//! Root view: chat list on the left, timeline and composer on the right.

mod composer;
mod selecting;

use crate::alerts::{Alerts, AlertsEvent, native_window};
use crate::chat_dialog::{ChatDialog, ChatSettings};
use crate::format::{Clock, chat_time, log_time, one_line};
use crate::info_panel::{self, InfoView};
use crate::input::{InputEvent, TextInput};
use crate::keys::{CURRENT, Family};
use crate::logging::{LogBuffer, LogLine};
use crate::new_chat::{self, Candidate, Mode, NewChat};
use crate::player::Player;
use crate::popover::Placed;
use crate::profile;
use crate::reactors;
use crate::search_results::{self, SearchView, StatusLine};
use crate::status_form::{StatusDialog, StatusForm};
use crate::store::{
    ChatFilter, ChatStore, CreationState, MembersState, ProfileState, SEARCH_DEBOUNCE,
    SEARCH_MIN_CHARS, SearchStatus, SessionState, StoreEvent, TimelineChange, UserCardSeed,
    UserCardState, next_local_midnight_secs, status_title,
};
use crate::theme::*;
use crate::threads;
use crate::timeline::{self, RowBounds, RowContext, TextLayouts};
use crate::user_card;
use crate::viewer::{self, Viewer};
use crate::widgets::{Ellipsis, avatar, button};
use bt_chat_core::model::{
    Availability, ChangeOutcome, ChatChange, ChatId, ChatKind, ChatSummary, ConnectionState,
    Delivery, GalleryItem, Message, MessageBody, MessagePreview, MessageTs, SavedStatusEdit,
    SearchFailure, StatusChange, ThreadFilter, ThreadId, UserId, is_thread_id,
};
use composer::{Compose, MessageMenu, Toast};
use gpui::{prelude::*, *};
pub(crate) use selecting::PickState;
use std::borrow::Cow;
use std::cell::Cell;
use std::num::NonZeroU32;
use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;
use unicode_segmentation::UnicodeSegmentation;
use yandex_proto::wire::SAVED_STATUS_LIMIT;

actions!(
    bt,
    [
        Search,
        Quit,
        ToggleLog,
        Dismiss,
        ViewerPrev,
        ViewerNext,
        CopySelection,
        SelectAllText
    ]
);

/// How often an open log view looks for new records.
const LOG_POLL: Duration = Duration::from_millis(250);

const ROW_HEIGHT: f32 = 64.;
const SIDEBAR_WIDTH: f32 = 340.;

const FILTERS: [(&str, &str, ChatFilter); 5] = [
    ("filter-all", "Все", ChatFilter::All),
    ("filter-private", "Личные", ChatFilter::Private),
    ("filter-groups", "Группы", ChatFilter::Groups),
    ("filter-channels", "Каналы", ChatFilter::Channels),
    ("filter-unread", "Непрочитанные", ChatFilter::Unread),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccountMenu {
    Closed,
    Open,
    ConfirmSignOut,
    /// The status menu, optionally with the duration panel for the chosen row.
    Status(Option<StatusChoice>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusChoice {
    Builtin(Availability),
    Saved(usize),
}

#[derive(Clone, Copy)]
enum StatusDuration {
    Seconds(u32),
    Midnight,
    Indefinite,
}

impl StatusDuration {
    fn seconds(self, clock: Clock) -> Option<NonZeroU32> {
        match self {
            Self::Seconds(seconds) => NonZeroU32::new(seconds),
            Self::Midnight => NonZeroU32::new(next_local_midnight_secs(clock)),
            Self::Indefinite => None,
        }
    }
}

struct OpenTimeline {
    chat: ChatId,
    list: ListState,
    rows: RowBounds,
}

/// Where the reactor list is drawn. Which list is open and what it holds is the store's
/// (`ChatStore::reactors`); this is only the place the entry that opened it was chosen.
struct ReactorsPopover {
    chat: ChatId,
    timestamp: MessageTs,
    position: Point<Pixels>,
}

struct LogView {
    lines: Vec<LogLine>,
    generation: u64,
    scroll: UniformListScrollHandle,
    _poll: Task<()>,
}

#[derive(Clone, Copy)]
enum SearchScope {
    Global,
    Chat,
}

/// The search field as the server search sees it: which text was last looked at and the debounce state.
#[derive(Default)]
struct SearchInput {
    /// The field content the generation counts changes of.
    seen: SharedString,
    /// Bumped on every change of the content; a debounce timer acts only if it still holds its own value.
    generation: u64,
    /// The generation whose query was handled (sent, cancelled or refused); behind `generation` while a timer runs.
    settled: u64,
    timer: Option<Task<()>>,
}

/// What the server search is asked for: the trimmed field text, if it has at least `SEARCH_MIN_CHARS` characters.
fn search_query(content: &str) -> Option<&str> {
    let query = content.trim();
    (query.chars().count() >= SEARCH_MIN_CHARS).then_some(query)
}

pub struct Desktop {
    pub(crate) store: Entity<ChatStore>,
    pub(crate) player: Entity<Player>,
    /// The Dock badge and the notifications follow the store while the window lives and are cleared
    /// when it is dropped; a click on a notification comes back as its `AlertsEvent::Open`.
    alerts: Entity<Alerts>,
    clock: Clock,
    pub(crate) search: Entity<TextInput>,
    search_input: SearchInput,
    pub(crate) chat_search: Entity<TextInput>,
    chat_search_input: SearchInput,
    pub(crate) filter: ChatFilter,
    /// Whether the sidebar shows the thread list in place of the filter pills and the chat list.
    threads_mode: bool,
    /// The filter of the thread list; `filter` stays as it was while the thread list is shown.
    thread_filter: ThreadFilter,
    open: Option<OpenTimeline>,
    /// The chat whose info panel is open; always the open chat, or `None`.
    info: Option<ChatId>,
    /// Which view of the panel is open; `Root` whenever the panel opens, closes or the chat changes.
    info_view: InfoView,
    /// Whether the read-only profile modal is open.
    profile: bool,
    /// Whether the user card modal is open; the card itself is the store's.
    user_card: bool,
    /// The new chat dialog, when open.
    new_chat: Option<NewChat>,
    /// The dialog the info panel opened over a chat.
    chat_dialog: Option<ChatDialog>,
    /// The form of a saved status or the question before one is removed.
    status_dialog: Option<StatusDialog>,
    pub(crate) menu: AccountMenu,
    compose: Compose,
    /// The text selection of the open chat (D2) and the drag in progress.
    picking: Entity<PickState>,
    /// The text layouts painted in the latest frame (D3), for mapping the pointer of a drag to a caret.
    texts: TextLayouts,
    /// Where the timeline of the open chat was last drawn: the area the reactors popover stays in.
    timeline_area: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// Where the pointer of the drag in progress was last seen, for the autoscroll timer.
    drag_pointer: Option<Point<Pixels>>,
    /// The autoscroll timer; dropped when the drag ends.
    autoscroll: Option<Task<()>>,
    message_menu: Option<MessageMenu>,
    reactors_popover: Option<ReactorsPopover>,
    /// The messages the open delete dialog asks about, in timeline order; empty when it is closed. One
    /// entry for the menu's «Удалить», the marked messages for the bar's.
    pub(crate) delete_pending: Vec<(ChatId, MessageTs)>,
    toast: Option<Toast>,
    viewer: Option<Viewer>,
    viewer_from_media: bool,
    log: Option<LogView>,
    /// Whether a blocking overlay covered the chat when focus was last placed.
    covered: bool,
    /// Focused when nothing else is, so window shortcuts resolve in this view's key context.
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl Desktop {
    pub fn new(
        store: Entity<ChatStore>,
        clock: Clock,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| TextInput::single_line("Поиск", cx));
        let chat_search = cx.new(|cx| TextInput::single_line("Поиск", cx));
        let compose = Compose::new(cx);
        let player = cx.new(|cx| Player::new(store.clone(), cx));
        let native = native_window(window);
        let alerts = cx.new(|cx| Alerts::new(store.clone(), native, cx));
        let subscriptions = vec![
            cx.observe(&search, |this, _, cx| {
                this.search_changed(SearchScope::Global, cx);
                cx.notify();
            }),
            cx.observe(&chat_search, |this, _, cx| {
                this.search_changed(SearchScope::Chat, cx);
                cx.notify();
            }),
            cx.observe(&compose.input, |_, _, cx| cx.notify()),
            cx.subscribe_in(
                &compose.input,
                window,
                |this, _, event: &InputEvent, _, cx| this.composer_event(*event, cx),
            ),
            cx.observe(&player, |_, _, cx| cx.notify()),
            // The decorations and the window controls arrive from the compositor after the first
            // frame (`window_chrome`): draw again when they do.
            cx.observe_window_appearance(window, |_, _, cx| cx.notify()),
            cx.observe_in(&store, window, |this, _, window, cx| {
                let before = this.open.as_ref().map(|o| o.chat.clone());
                this.sync_open(window, cx);
                if this.open.as_ref().map(|o| &o.chat) != before.as_ref() {
                    this.player.update(cx, |player, cx| player.stop(cx));
                    this.clear_selection(cx);
                    this.texts.borrow_mut().clear();
                }
                this.sync_viewer(cx);
                this.sync_info(cx);
                this.sync_profile(cx);
                this.sync_user_card(cx);
                this.sync_new_chat(cx);
                this.sync_chat_dialog(cx);
                if this.store.read(cx).session() != SessionState::Active {
                    this.status_dialog = None;
                }
                this.sync_reactors(cx);
                cx.notify();
            }),
            cx.subscribe_in(
                &store,
                window,
                |this, _, event: &StoreEvent, window, cx| match event {
                    StoreEvent::Timeline { chat, change } => {
                        this.apply_timeline_change(chat, change, cx);
                        this.stop_gone_voice(chat, change, cx);
                    }
                    StoreEvent::Drafts => this.restore_late_draft(cx),
                    StoreEvent::Account => {
                        this.status_dialog = None;
                        this.discard_composer(cx);
                        this.clear_selection(cx);
                    }
                    StoreEvent::Connection => {
                        // A saved row index belongs only to the current connection's list.
                        if matches!(this.menu, AccountMenu::Status(Some(StatusChoice::Saved(_))))
                            && this.store.read(cx).saved_statuses().is_empty()
                        {
                            this.menu = AccountMenu::Status(None);
                        }
                        this.resume_search(cx);
                        this.resume_reads(cx);
                    }
                    StoreEvent::ActionFailed { reason, .. } => this.show_toast(reason.clone(), cx),
                    StoreEvent::ThreadFollowed { follow, accepted } => {
                        this.show_toast(threads::follow_notice(*follow, *accepted).into(), cx)
                    }
                    StoreEvent::ChatChanged {
                        chat,
                        change,
                        outcome,
                    } => this.chat_changed(chat, change, outcome, cx),
                    StoreEvent::SavedStatusesEdited(outcome) => this.status_edited(outcome, cx),
                    StoreEvent::SendRefused { draft, reason } => {
                        this.send_refused(draft.clone(), reason.clone(), cx)
                    }
                    StoreEvent::ChatCreated { chat, .. } => {
                        this.new_chat_created(chat.is_none(), cx)
                    }
                    StoreEvent::Incoming { chat, preview } => {
                        // `Alerts` holds no window: the state it needs comes with the call.
                        // The conversation on screen: a thread hides the chat the store still holds as selected.
                        let store = this.store.read(cx);
                        let open = match store.selected_thread() {
                            Some(_) => None,
                            None => store.selected().cloned(),
                        };
                        let key = window.is_window_active();
                        this.alerts.update(cx, |alerts, cx| {
                            alerts.incoming(chat.clone(), preview.clone(), key, open, cx)
                        });
                    }
                    _ => {}
                },
            ),
            cx.subscribe_in(
                &alerts,
                window,
                |this, _, event: &AlertsEvent, window, cx| match event {
                    AlertsEvent::Open(chat) => this.open_from_notification(chat, window, cx),
                },
            ),
            // Whether the window is active decides if the visible messages count as read.
            cx.observe_window_activation(window, |_, _, cx| cx.notify()),
        ];
        // Keystrokes with nothing focused would skip this view's key context.
        let focus = cx.focus_handle();
        window.focus(&focus);
        let picking = cx.new(|_| PickState::default());
        Self {
            store,
            clock,
            search,
            search_input: SearchInput::default(),
            chat_search,
            chat_search_input: SearchInput::default(),
            filter: ChatFilter::All,
            threads_mode: false,
            thread_filter: ThreadFilter::All,
            open: None,
            info: None,
            info_view: InfoView::Root,
            profile: false,
            user_card: false,
            new_chat: None,
            chat_dialog: None,
            status_dialog: None,
            menu: AccountMenu::Closed,
            compose,
            picking,
            texts: Default::default(),
            timeline_area: Default::default(),
            drag_pointer: None,
            autoscroll: None,
            message_menu: None,
            reactors_popover: None,
            delete_pending: Vec::new(),
            toast: None,
            viewer: None,
            viewer_from_media: false,
            log: None,
            covered: false,
            focus,
            player,
            alerts,
            _subscriptions: subscriptions,
        }
    }

    /// True while the log view or a modal dialog covers the chat: the composer ignores input and no
    /// message counts as read until it is gone.
    pub(crate) fn blocked(&self, cx: &App) -> bool {
        self.blocked_apart_from_delete(cx) || !self.delete_pending.is_empty()
    }

    /// `blocked` without the delete dialog, which message mode survives.
    fn blocked_apart_from_delete(&self, cx: &App) -> bool {
        self.log.is_some()
            || self.viewer.is_some()
            || self.menu == AccountMenu::ConfirmSignOut
            || self.profile
            || self.user_card
            || self.new_chat.is_some()
            || self.chat_dialog.is_some()
            || self.status_dialog.is_some()
            || self.store.read(cx).session() != SessionState::Active
    }

    /// Move focus out of a hidden search field or composer.
    fn place_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let covered = self.blocked(cx);
        self.covered = covered;
        if !covered && self.open.is_some() && !self.in_mode(cx) {
            window.focus(&self.compose.input.focus_handle(cx));
        } else if let Some(dialog) = self.new_chat.as_ref() {
            window.focus(&dialog.first_field().focus_handle(cx));
        } else if let Some(ChatDialog::Settings(settings)) = &self.chat_dialog {
            window.focus(&settings.title.focus_handle(cx));
        } else if let Some(StatusDialog::Form(form)) = &self.status_dialog {
            window.focus(&form.text.focus_handle(cx));
        } else {
            window.focus(&self.focus);
        }
        cx.notify();
    }

    /// Restore focus in the window event that leaves search. Mouse-down can already have
    /// moved focus away from the field; Escape can instead dismiss an overlay above it.
    pub(crate) fn info_action(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        action: impl FnOnce(&mut Self, &mut Context<Self>),
    ) {
        let before = self.info_view;
        action(self, cx);
        if before == InfoView::Search
            && self.info_view != InfoView::Search
            && !self.search.focus_handle(cx).is_focused(window)
        {
            self.place_focus(window, cx);
        }
    }

    /// Opens the chat info panel for the open chat (it asks for the member list) or closes it. Opening is
    /// ignored while something covers the chat or no chat is open.
    pub(crate) fn toggle_info(&mut self, cx: &mut Context<Self>) {
        if self.info.is_some() {
            self.close_info(cx);
            return;
        }
        let Some(chat) = self.open.as_ref().map(|o| o.chat.clone()) else {
            return;
        };
        if self.blocked(cx) {
            return;
        }
        self.show_info(chat, InfoView::Root, cx);
    }

    fn show_info(&mut self, chat: ChatId, view: InfoView, cx: &mut Context<Self>) {
        if self.info.is_none() {
            self.info = Some(chat.clone());
            self.store
                .update(cx, |store, cx| store.load_members(chat, cx));
        }
        self.set_info_view(view, cx);
    }

    /// A content row on the user card targets the person's chat, not necessarily the open one.
    pub(crate) fn open_chat_panel_at(
        &mut self,
        chat: ChatId,
        view: InfoView,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_user_card(cx);
        self.select(chat.clone(), cx);
        // Let the store observer switch the timeline and dismiss the previous chat's panel first.
        cx.defer_in(window, move |this, _, cx| {
            if this.open.as_ref().is_some_and(|open| open.chat == chat) && !this.blocked(cx) {
                this.show_info(chat, view, cx);
            }
        });
    }

    pub(crate) fn close_info(&mut self, cx: &mut Context<Self>) {
        if self.info.take().is_some() {
            self.set_info_view(InfoView::Root, cx);
        }
    }

    pub(crate) fn open_chat_settings(&mut self, chat: &ChatId, cx: &mut Context<Self>) {
        let entry = self.store.read(cx).chat(chat).cloned();
        if let Some(entry) = entry.filter(|entry| entry.rights.edit) {
            let settings = ChatSettings::new(&entry, cx);
            self.open_chat_dialog(ChatDialog::Settings(settings), cx);
        }
    }

    pub(crate) fn ask_to_leave(&mut self, chat: ChatId, cx: &mut Context<Self>) {
        self.open_chat_dialog(ChatDialog::Leave(chat), cx);
    }

    fn open_chat_dialog(&mut self, dialog: ChatDialog, cx: &mut Context<Self>) {
        if self.blocked(cx) {
            return;
        }
        // The popups are drawn above the dialog; they must not outlive the cover's start.
        self.menu = AccountMenu::Closed;
        self.message_menu = None;
        self.close_reactors(cx);
        self.chat_dialog = Some(dialog);
        cx.notify();
    }

    pub(crate) fn close_chat_dialog(&mut self, cx: &mut Context<Self>) {
        self.chat_dialog = None;
        cx.notify();
    }

    /// "Сохранить": the only call that changes the texts of a chat.
    pub(crate) fn save_chat_settings(&mut self, cx: &mut Context<Self>) {
        let Some(ChatDialog::Settings(settings)) = &mut self.chat_dialog else {
            return;
        };
        if let Some(change) = settings.change(cx) {
            settings.notice = None;
            let chat = settings.chat.clone();
            self.store
                .update(cx, |store, cx| store.change_chat(chat, change, cx));
        }
    }

    /// The confirming button of the leave question: the only call that leaves a chat.
    pub(crate) fn confirm_leave(&mut self, cx: &mut Context<Self>) {
        if let Some(ChatDialog::Leave(chat)) = self.chat_dialog.take() {
            self.store.update(cx, |store, cx| {
                store.change_chat(chat, ChatChange::Leave, cx)
            });
            cx.notify();
        }
    }

    fn chat_changed(
        &mut self,
        chat: &ChatId,
        change: &ChatChange,
        outcome: &ChangeOutcome,
        cx: &mut Context<Self>,
    ) {
        let notice = info_panel::change_notice(change, outcome);
        if matches!(change, ChatChange::Info { .. })
            && let Some(ChatDialog::Settings(settings)) = &mut self.chat_dialog
            && settings.chat == *chat
        {
            settings.notice = notice;
            if settings.notice.is_none() {
                self.chat_dialog = None;
            }
            return cx.notify();
        }
        match notice {
            Some(notice) => self.show_toast(notice, cx),
            None if *change == ChatChange::Leave => self.forget_draft(chat, cx),
            None => {}
        }
    }

    /// The status menu's "Создать статус" (`None`) and "Изменить".
    fn open_status_form(&mut self, index: Option<usize>, cx: &mut Context<Self>) {
        let before = self.store.read(cx).saved_statuses().to_vec();
        if index.is_none_or(|index| index < before.len()) {
            let form = StatusForm::new(before, index, cx);
            self.open_status_dialog(StatusDialog::Form(form), cx);
        }
    }

    fn ask_to_remove_status(&mut self, index: usize, cx: &mut Context<Self>) {
        let before = self.store.read(cx).saved_statuses().to_vec();
        if index < before.len() {
            self.open_status_dialog(StatusDialog::Remove { before, index }, cx);
        }
    }

    fn open_status_dialog(&mut self, dialog: StatusDialog, cx: &mut Context<Self>) {
        if !self.blocked(cx) {
            self.menu = AccountMenu::Closed;
            self.message_menu = None;
            self.close_reactors(cx);
            self.status_dialog = Some(dialog);
            cx.notify();
        }
    }

    pub(crate) fn close_status_dialog(&mut self, cx: &mut Context<Self>) {
        self.status_dialog = None;
        cx.notify();
    }

    pub(crate) fn edit_status_form(
        &mut self,
        cx: &mut Context<Self>,
        edit: impl FnOnce(&mut StatusForm),
    ) {
        if let Some(StatusDialog::Form(form)) = &mut self.status_dialog {
            edit(form);
            cx.notify();
        }
    }

    pub(crate) fn save_status_form(&mut self, cx: &mut Context<Self>) {
        let Some(StatusDialog::Form(form)) = &mut self.status_dialog else {
            return;
        };
        if let Some(entry) = form.entry(cx)
            && let Some(edit) = form.edit(entry.clone())
        {
            form.notice = None;
            let sent = (self.store).update(cx, |store, cx| store.edit_saved_statuses(edit, cx));
            form.saving = sent.then_some(entry);
        }
    }

    /// The confirming button of the removal: the only call that removes a saved status.
    pub(crate) fn confirm_status_removal(&mut self, cx: &mut Context<Self>) {
        if let Some(StatusDialog::Remove { before, index }) = self.status_dialog.take() {
            let mut after = before.clone();
            after.remove(index);
            let edit = SavedStatusEdit { before, after };
            self.store
                .update(cx, |store, cx| store.edit_saved_statuses(edit, cx));
            cx.notify();
        }
    }

    fn status_edited(&mut self, outcome: &ChangeOutcome, cx: &mut Context<Self>) {
        let notice = match outcome {
            ChangeOutcome::Accepted => None,
            ChangeOutcome::Refused(reason) => Some(format!("Список статусов не изменён. {reason}")),
            ChangeOutcome::Unknown => {
                Some("Результат неизвестен: список статусов мог измениться".to_owned())
            }
        };
        let store = self.store.read(cx);
        if let Some(StatusDialog::Form(form)) = &mut self.status_dialog
            && let Some(sent) = form.saving.take()
        {
            let saved = store.saved_statuses();
            if notice.is_some() {
                // Without a connection there is no list to compare with: the form waits for the next save.
                if !store.can_edit_saved() || saved == form.before {
                    form.notice = notice;
                    return cx.notify();
                }
                self.status_dialog = None;
            } else {
                // The entry is where it was put, unless the list has moved on since the write. Then it is
                // looked for by what it is, which must not find an equal one that was there before.
                let own = form.index.unwrap_or(form.before.len());
                let index = Some(own)
                    .filter(|own| saved.get(*own) == Some(&sent))
                    .or_else(|| {
                        let index = saved.iter().position(|entry| *entry == sent)?;
                        (!form.before.contains(&sent)).then_some(index)
                    });
                if form.entry(cx).as_ref() != Some(&sent) {
                    // Edited while the save was running: the form goes on with the saved entry, or as a
                    // new one when that is gone already.
                    form.before = saved.to_vec();
                    form.index = index;
                    form.notice = index.is_none().then(|| {
                        let next = if form.full() {
                            "места для нового нет"
                        } else {
                            "статус станет новым"
                        };
                        format!("Список статусов изменился: {next}")
                    });
                    return cx.notify();
                }
                // A new status goes on to its duration.
                if let Some(index) = index.filter(|_| form.index.is_none()) {
                    self.menu = AccountMenu::Status(Some(StatusChoice::Saved(index)));
                }
                self.status_dialog = None;
            }
            cx.notify();
        }
        if let Some(notice) = notice {
            self.show_toast(notice, cx);
        }
    }

    /// A dialog belongs to the open chat, as the panel that opened it, and to an active session.
    fn sync_chat_dialog(&mut self, cx: &App) {
        let active = self.store.read(cx).session() == SessionState::Active;
        let open = self.open.as_ref().map(|o| &o.chat).filter(|_| active);
        if (self.chat_dialog.as_ref()).is_some_and(|dialog| Some(dialog.chat()) != open) {
            self.chat_dialog = None;
        }
    }

    #[cfg(test)]
    pub(crate) fn status_dialog(&self) -> Option<&StatusDialog> {
        self.status_dialog.as_ref()
    }

    #[cfg(test)]
    pub(crate) fn chat_dialog(&self) -> Option<&ChatDialog> {
        self.chat_dialog.as_ref()
    }

    /// Whether a thread is the open conversation.
    pub(crate) fn thread_open(&self) -> bool {
        self.open.as_ref().is_some_and(|o| is_thread_id(&o.chat.0))
    }

    /// The open thread's parent chat and parent message, when they are known (`ChatStore::thread_parent`). The
    /// parent is no row of the thread's timeline, so everything that looks a message up asks here too.
    pub(crate) fn thread_parent(&self, cx: &App) -> Option<(ChatId, Message)> {
        let store = self.store.read(cx);
        let (chat, message) = store.thread_parent()?;
        Some((chat, message.clone()))
    }

    /// Whether `chat` is the open conversation or, in a thread, the chat of its parent message.
    fn shows(&self, chat: &ChatId, cx: &App) -> bool {
        self.open.as_ref().map(|o| &o.chat) == Some(chat)
            || self
                .thread_parent(cx)
                .is_some_and(|(parent_chat, _)| parent_chat == *chat)
    }

    /// The «Треды» entry: the sidebar shows the thread list and the core is asked for it (from its cache
    /// first, then from the server when it can).
    pub(crate) fn open_threads(&mut self, cx: &mut Context<Self>) {
        self.threads_mode = true;
        self.store.update(cx, |store, cx| store.load_threads(cx));
        cx.notify();
    }

    /// The back control of the thread list: the filter pills and the chat list are shown again, as they
    /// were, and an open thread is closed with the list it was opened from (the chat that was open
    /// comes back, as with the thread's own close control).
    pub(crate) fn close_threads(&mut self, cx: &mut Context<Self>) {
        if self.threads_mode {
            self.threads_mode = false;
            self.close_thread(cx);
            // The server search that was held back while the list was shown goes out now.
            self.run_search(cx);
            cx.notify();
        }
    }

    pub(crate) fn toggle_thread_filter(&mut self, cx: &mut Context<Self>) {
        self.thread_filter = match self.thread_filter {
            ThreadFilter::All => ThreadFilter::Unread,
            ThreadFilter::Unread => ThreadFilter::All,
        };
        cx.notify();
    }

    /// The retry of a failed thread list.
    pub(crate) fn retry_threads(&mut self, cx: &mut Context<Self>) {
        self.store.update(cx, |store, cx| store.load_threads(cx));
    }

    /// A row of the thread list or the reply count of a message: opens the thread in the chat pane; ignored while something covers the chat.
    pub(crate) fn open_thread(&mut self, thread: ThreadId, cx: &mut Context<Self>) {
        if self.blocked(cx) {
            return;
        }
        self.store
            .update(cx, |store, cx| store.select_thread(thread, cx));
    }

    /// The close control of the thread view: the chat that was open comes back, if there was one.
    pub(crate) fn close_thread(&mut self, cx: &mut Context<Self>) {
        self.store.update(cx, |store, cx| store.close_thread(cx));
    }

    pub(crate) fn set_info_view(&mut self, view: InfoView, cx: &mut Context<Self>) {
        if self.info_view != view {
            if self.info_view == InfoView::Search {
                // Dropping the task cancels the debounce even if the view is reopened immediately.
                self.chat_search_input = SearchInput::default();
                self.chat_search
                    .update(cx, |field, cx| field.set_text("", cx));
            }
            if matches!(self.info_view, InfoView::Search | InfoView::Important) {
                self.store
                    .update(cx, |store, cx| store.close_in_chat_search(cx));
            }
            if matches!(self.info_view, InfoView::Media(_)) && !matches!(view, InfoView::Media(_)) {
                if self.viewer_from_media {
                    self.close_viewer(cx);
                }
                self.store.update(cx, |store, cx| store.close_media(cx));
            }
            self.info_view = view;
            match view {
                InfoView::Important => self.run_chat_search(cx),
                InfoView::Media(tab) => {
                    if let Some(chat) = self.info_chat() {
                        self.store
                            .update(cx, |store, cx| store.open_media_tab(&chat, tab, cx));
                    }
                }
                _ => {}
            }
        }
        cx.notify();
    }

    /// The retry of a failed member load; the store ignores it while a load is running.
    pub(crate) fn reload_info(&mut self, cx: &mut Context<Self>) {
        let Some(chat) = self.info_chat() else { return };
        self.store
            .update(cx, |store, cx| store.load_members(chat, cx));
    }

    /// The chat whose panel is open, if it is still the open chat.
    pub(crate) fn info_chat(&self) -> Option<ChatId> {
        self.info
            .clone()
            .filter(|chat| self.open.as_ref().is_some_and(|o| &o.chat == chat))
    }

    /// The panel belongs to one chat: it closes when another chat (or none) is open.
    fn sync_info(&mut self, cx: &mut Context<Self>) {
        if self.info_chat().is_none() {
            self.close_info(cx);
        }
    }

    #[cfg(test)]
    pub(crate) fn info_is_open(&self) -> bool {
        self.info.is_some()
    }

    #[cfg(test)]
    pub(crate) fn info_view(&self) -> InfoView {
        self.info_view
    }

    #[cfg(test)]
    pub(crate) fn reactors_popover_is_open(&self) -> bool {
        self.reactors_popover.is_some()
    }

    /// Opens the list of the people who reacted to `(chat, timestamp)` as a popover at `position`
    /// (where the message menu was) and asks the store for its first page. Ignored for a chat that
    /// is not the open one and while something covers the chat. Closes the message menu.
    pub(crate) fn open_reactors(
        &mut self,
        chat: ChatId,
        timestamp: MessageTs,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        if !self.shows(&chat, cx) || self.blocked(cx) {
            return;
        }
        self.message_menu = None;
        self.reactors_popover = Some(ReactorsPopover {
            chat: chat.clone(),
            timestamp,
            position,
        });
        self.store
            .update(cx, |store, cx| store.open_reactors(chat, timestamp, cx));
        cx.notify();
    }

    /// Closes the popover and drops the store's list; an answer still on the way is dropped there.
    pub(crate) fn close_reactors(&mut self, cx: &mut Context<Self>) {
        if self.reactors_popover.take().is_some() {
            self.store.update(cx, |store, cx| store.close_reactors(cx));
            cx.notify();
        }
    }

    /// The popover shows the store's open list of the open chat and nothing else: it closes when the
    /// list is gone (sign-out), is another one, the chat changed, or something covers the chat.
    fn sync_reactors(&mut self, cx: &mut Context<Self>) {
        let Some(popover) = self.reactors_popover.as_ref() else {
            return;
        };
        let live = self
            .store
            .read(cx)
            .reactors()
            .is_some_and(|v| v.chat == popover.chat && v.timestamp == popover.timestamp)
            && self.shows(&popover.chat, cx)
            && !self.blocked(cx);
        if !live {
            self.close_reactors(cx);
        }
    }

    /// The list surface at the popover's anchor; a click outside it closes it. «Показать ещё» and
    /// every «Повторить» go to the store, which decides what (if anything) to send.
    fn reactors_view(&self, cx: &mut Context<Self>) -> Option<Div> {
        let popover = self.reactors_popover.as_ref()?;
        let close = cx.listener(|this, _: &MouseDownEvent, _, cx| this.close_reactors(cx));
        let store = self.store.read(cx);
        let view = store
            .reactors()
            .filter(|v| v.chat == popover.chat && v.timestamp == popover.timestamp)?;
        let (more, retry) = (self.store.clone(), self.store.clone());
        let list = reactors::render(
            view,
            store,
            self.clock,
            reactors::max_height(self.timeline_area.get()),
            move |cx| more.update(cx, |store, cx| store.load_more_reactors(cx)),
            move |cx| retry.update(cx, |store, cx| store.retry_reactors(cx)),
        );
        Some(
            div()
                .absolute()
                .size_full()
                .occlude()
                .on_any_mouse_down(close)
                .child(Placed::new(
                    popover.position,
                    self.timeline_area.clone(),
                    div()
                        .debug_selector(|| "reactors-popover".into())
                        .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
                        .child(list),
                )),
        )
    }

    /// Opens the profile modal from the account menu; it always asks for the profile again, so nothing
    /// from an earlier open is shown as current. Ignored while something else covers the chat.
    pub(crate) fn open_profile(&mut self, cx: &mut Context<Self>) {
        self.menu = AccountMenu::Closed;
        if self.blocked(cx) {
            cx.notify();
            return;
        }
        // The message menu is drawn above the modal; it must not outlive the cover's start.
        self.message_menu = None;
        self.close_reactors(cx);
        self.profile = true;
        self.store.update(cx, |store, cx| store.load_profile(cx));
        cx.notify();
    }

    pub(crate) fn close_profile(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.profile) {
            cx.notify();
        }
    }

    /// The retry of a failed profile load; the store ignores it while a load is running.
    pub(crate) fn reload_profile(&mut self, cx: &mut Context<Self>) {
        if self.profile {
            self.store.update(cx, |store, cx| store.load_profile(cx));
        }
    }

    /// The modal has nothing to show once the session is no longer active (the session dialogs take over).
    fn sync_profile(&mut self, cx: &App) {
        if self.store.read(cx).session() != SessionState::Active {
            self.profile = false;
        }
    }

    /// Opens the card of `seed.user` as a modal over the chat; the store sends the one read. Ignored
    /// while something else covers the chat (a card already open included).
    pub(crate) fn open_user_card(&mut self, seed: UserCardSeed, cx: &mut Context<Self>) {
        self.menu = AccountMenu::Closed;
        if self.blocked(cx) {
            cx.notify();
            return;
        }
        // The message menu and the list are drawn above the modal; they must not outlive the
        // cover's start.
        self.message_menu = None;
        self.close_reactors(cx);
        self.user_card = true;
        self.store
            .update(cx, |store, cx| store.open_user_card(seed, cx));
        cx.notify();
    }

    pub(crate) fn close_user_card(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.user_card) {
            self.store.update(cx, |store, cx| store.close_user_card(cx));
            cx.notify();
        }
    }

    /// The retry of a card that did not load: the store reads again with a new token.
    pub(crate) fn reload_user_card(&mut self, cx: &mut Context<Self>) {
        if self.user_card {
            self.store
                .update(cx, |store, cx| store.reload_user_card(cx));
        }
    }

    /// The modal has nothing to show once the session is no longer active or the store dropped the
    /// card (an account switch).
    fn sync_user_card(&mut self, cx: &mut Context<Self>) {
        if !self.user_card {
            return;
        }
        let store = self.store.read(cx);
        if store.session() != SessionState::Active || store.user_card_state().is_none() {
            self.close_user_card(cx);
        }
    }

    pub(crate) fn open_common_chat(
        &mut self,
        generation: u64,
        index: usize,
        cx: &mut Context<Self>,
    ) {
        let store = self.store.read(cx);
        if !self.user_card || store.user_card_state().map(|v| v.generation) != Some(generation) {
            return;
        }
        let Some(item) = store.common_chats().get(index) else {
            return;
        };
        if store.chat(&item.chat).is_some() {
            let chat = item.chat.clone();
            self.close_user_card(cx);
            self.select(chat, cx);
        }
    }

    /// «Написать» on the card: the card closes, then the write flow starts with the person as the
    /// card knows them (the loaded name and avatar, else the seed's, else «Без имени»).
    pub(crate) fn write_to_person(&mut self, cx: &mut Context<Self>) {
        let Some(view) = self.store.read(cx).user_card_state().cloned() else {
            return;
        };
        let (name, avatar) = match view.state {
            UserCardState::Ready(card) => (
                card.name.or(view.seed.name),
                card.avatar.or(view.seed.avatar),
            ),
            _ => (view.seed.name, view.seed.avatar),
        };
        self.close_user_card(cx);
        self.open_new_chat(
            Mode::Private,
            Some(Candidate {
                user: view.seed.user,
                name: name.unwrap_or_else(|| "Без имени".into()),
                avatar,
            }),
            cx,
        );
    }

    /// «Копировать почту»: the loaded card's address goes to the clipboard.
    pub(crate) fn copy_user_card_email(&mut self, cx: &mut Context<Self>) {
        let email = match self.store.read(cx).user_card_state().map(|v| &v.state) {
            Some(UserCardState::Ready(card)) => card.email.clone(),
            _ => None,
        };
        if let Some(email) = email {
            cx.write_to_clipboard(ClipboardItem::new_string(email));
        }
    }

    /// «Копировать ID»: the guid of the person, which is not shown anywhere.
    pub(crate) fn copy_user_card_id(&mut self, cx: &mut Context<Self>) {
        let guid = self
            .store
            .read(cx)
            .user_card_state()
            .map(|v| v.seed.user.0.clone());
        if let Some(guid) = guid {
            cx.write_to_clipboard(ClipboardItem::new_string(guid));
        }
    }

    /// The creation entries of the menu ("Новый чат", "Новая группа", "Новый канал") work only while the
    /// client is online.
    fn new_chat_available(&self, cx: &App) -> bool {
        self.store.read(cx).connection() == ConnectionState::Online
    }

    /// A creation entry of the menu was pressed: the menu closes and the dialog opens in the entry's
    /// variant. Checked again here, so a press in the frame of a connection drop does nothing.
    fn choose_creation_entry(&mut self, mode: Mode, cx: &mut Context<Self>) {
        if self.new_chat_available(cx) {
            self.open_new_chat(mode, None, cx);
        }
    }

    /// Opens the new chat dialog in the variant `mode`; it keeps that variant for its whole life. `person` is
    /// the one «Написать» (a member row or a user card) passes for a private chat, already chosen: the person
    /// is passed in, so one who is in none of the dialog's lists is not lost. A person who already has a
    /// private chat with the account gets that chat opened instead; the current user is ignored. A group
    /// starts empty and takes no person. Ignored while something else covers the chat. The dialog needs the
    /// own guid to leave the current user out, so it asks for the profile (a read) unless one is loaded; a
    /// channel offers no people and reads nothing.
    pub(crate) fn open_new_chat(
        &mut self,
        mode: Mode,
        person: Option<Candidate>,
        cx: &mut Context<Self>,
    ) {
        self.menu = AccountMenu::Closed;
        if self.blocked(cx) || self.new_chat.is_some() {
            cx.notify();
            return;
        }
        let person = person.filter(|_| mode == Mode::Private);
        if let Some(chat) = person
            .as_ref()
            .and_then(|p| new_chat::existing_chat(self.store.read(cx), &p.user))
        {
            self.select(chat, cx);
            return;
        }
        if person
            .as_ref()
            .is_some_and(|p| new_chat::is_current_user(self.store.read(cx), &p.user))
        {
            cx.notify();
            return;
        }
        // The message menu is drawn above the dialog; it must not outlive the cover's start.
        self.message_menu = None;
        self.close_reactors(cx);
        self.store.update(cx, |store, cx| {
            store.dismiss_creation(cx);
            if mode != Mode::Channel
                && !matches!(store.profile_state(), Some(ProfileState::Ready(_)))
            {
                store.load_profile(cx);
            }
        });
        let mut dialog = NewChat::new(mode, cx);
        dialog.chosen = person;
        self.new_chat = Some(dialog);
        cx.notify();
    }

    fn creation_in_flight(&self, cx: &App) -> bool {
        self.store.read(cx).creation_state() == Some(&CreationState::InFlight)
    }

    /// "Отмена" and Escape. A creation in flight cannot be recalled, so the dialog stays until its
    /// outcome is shown.
    pub(crate) fn close_new_chat(&mut self, cx: &mut Context<Self>) {
        if self.new_chat.is_none() || self.creation_in_flight(cx) {
            return;
        }
        self.new_chat = None;
        self.store
            .update(cx, |store, cx| store.dismiss_creation(cx));
        cx.notify();
    }

    /// Closes the dialog and opens the chat that already exists.
    fn open_existing_chat(&mut self, chat: ChatId, cx: &mut Context<Self>) {
        self.new_chat = None;
        self.store
            .update(cx, |store, cx| store.dismiss_creation(cx));
        self.select(chat, cx);
        cx.notify();
    }

    /// The user picked a person. In a private chat someone who has a private chat with the account opens
    /// that chat, anyone else becomes the chosen participant (a failure from the earlier choice is
    /// forgotten). In a group the person is added to the participants or, when already in, taken out; no
    /// chat is opened.
    pub(crate) fn choose_person(&mut self, user: UserId, cx: &mut Context<Self>) {
        if self.new_chat.is_none() || self.creation_in_flight(cx) {
            return;
        }
        let group = self.new_chat_is_group();
        if !group && let Some(chat) = new_chat::existing_chat(self.store.read(cx), &user) {
            self.open_existing_chat(chat, cx);
            return;
        }
        let people = new_chat::candidates(self.store.read(cx), self.info_chat().as_ref());
        let Some(person) = people.into_iter().find(|c| c.user == user) else {
            return;
        };
        if let Some(dialog) = self.new_chat.as_mut() {
            if group {
                dialog.toggle_member(person);
            } else {
                dialog.chosen = Some(person);
            }
        }
        self.store
            .update(cx, |store, cx| store.dismiss_creation(cx));
        cx.notify();
    }

    /// "✕" on a participant of the group. Locked while a creation is in flight, like every choice.
    pub(crate) fn remove_member(&mut self, user: UserId, cx: &mut Context<Self>) {
        if self.creation_in_flight(cx) {
            return;
        }
        let Some(dialog) = self.new_chat.as_mut().filter(|d| d.mode == Mode::Group) else {
            return;
        };
        dialog.members.retain(|m| m.user != user);
        self.store
            .update(cx, |store, cx| store.dismiss_creation(cx));
        cx.notify();
    }

    /// "Создать": the only call that creates a chat. A private chat with the person that appeared meanwhile
    /// is opened instead; a group is always created, with the trimmed title and the participants in the order
    /// they were picked; a channel with the trimmed title alone. While a creation is in flight nothing is
    /// sent again.
    pub(crate) fn confirm_new_chat(&mut self, cx: &mut Context<Self>) {
        if self.creation_in_flight(cx) {
            return;
        }
        let Some(dialog) = self.new_chat.as_ref() else {
            return;
        };
        if dialog.mode == Mode::Channel {
            let title = dialog.title.read(cx).content.to_string();
            if !new_chat::title_ok(&title) {
                return;
            }
            self.store.update(cx, |store, cx| {
                store.create_channel(title.trim().to_owned(), cx)
            });
            return;
        }
        if dialog.mode == Mode::Group {
            let title = dialog.title.read(cx).content.to_string();
            if !new_chat::title_ok(&title) || dialog.members.is_empty() {
                return;
            }
            let users: Vec<UserId> = dialog.members.iter().map(|m| m.user.clone()).collect();
            self.store.update(cx, |store, cx| {
                store.create_group_chat(title.trim().to_owned(), users, cx)
            });
            return;
        }
        let Some(user) = dialog.chosen.as_ref().map(|c| c.user.clone()) else {
            return;
        };
        if let Some(chat) = new_chat::existing_chat(self.store.read(cx), &user) {
            self.open_existing_chat(chat, cx);
            return;
        }
        self.store
            .update(cx, |store, cx| store.create_private_chat(user, cx));
    }

    /// A creation ended in a chat (the store selects it): the dialog is done. A chat the answer and the
    /// refreshed list do not name cannot be opened; the user is told it will show up in the list (a channel
    /// by that word).
    fn new_chat_created(&mut self, unopened: bool, cx: &mut Context<Self>) {
        let Some(dialog) = self.new_chat.take() else {
            return;
        };
        if unopened {
            let toast = match dialog.mode {
                Mode::Channel => "Канал создан, он появится в списке",
                Mode::Private | Mode::Group => "Чат создан, он появится в списке",
            };
            self.show_toast(toast.into(), cx);
        }
        cx.notify();
    }

    /// The dialog has nothing to show once the session is no longer active (the session dialogs take over).
    fn sync_new_chat(&mut self, cx: &App) {
        if self.store.read(cx).session() != SessionState::Active {
            self.new_chat = None;
        }
    }

    /// The person chosen in the open private dialog.
    #[cfg(test)]
    pub(crate) fn new_chat_choice(&self) -> Option<&new_chat::Candidate> {
        self.new_chat.as_ref()?.chosen.as_ref()
    }

    /// Whether the open dialog is the group variant.
    pub(crate) fn new_chat_is_group(&self) -> bool {
        self.new_chat
            .as_ref()
            .is_some_and(|d| d.mode == Mode::Group)
    }

    /// The variant of the open dialog.
    #[cfg(test)]
    pub(crate) fn new_chat_mode(&self) -> Option<Mode> {
        self.new_chat.as_ref().map(|d| d.mode)
    }

    /// Whether `user` is selected in the open dialog's current variant.
    pub(crate) fn new_chat_selected(&self, user: &UserId) -> bool {
        self.new_chat.as_ref().is_some_and(|d| d.is_selected(user))
    }

    #[cfg(test)]
    pub(crate) fn new_chat_members(&self) -> Vec<String> {
        self.new_chat
            .as_ref()
            .map(|d| d.members.iter().map(|m| m.user.0.clone()).collect())
            .unwrap_or_default()
    }

    #[cfg(test)]
    pub(crate) fn new_chat_title(&self, cx: &App) -> Option<String> {
        Some(self.new_chat.as_ref()?.title.read(cx).content.to_string())
    }

    #[cfg(test)]
    pub(crate) fn new_chat_set_title(&self, text: &str, cx: &mut App) {
        if let Some(dialog) = &self.new_chat {
            dialog.title.update(cx, |t, cx| t.set_text(text, cx));
        }
    }

    #[cfg(test)]
    pub(crate) fn new_chat_is_open(&self) -> bool {
        self.new_chat.is_some()
    }

    #[cfg(test)]
    pub(crate) fn new_chat_query(&self, cx: &App) -> Option<String> {
        Some(self.new_chat.as_ref()?.search.read(cx).content.to_string())
    }

    #[cfg(test)]
    pub(crate) fn profile_is_open(&self) -> bool {
        self.profile
    }

    #[cfg(test)]
    pub(crate) fn user_card_is_open(&self) -> bool {
        self.user_card
    }

    pub(crate) fn select(&mut self, chat: ChatId, cx: &mut Context<Self>) {
        self.store.update(cx, |store, cx| store.select(chat, cx));
    }

    /// A click on a notification (design D7): the ordinary open of the chat when the list holds it
    /// (its one `OpenChat` is the only request a click causes), then the window to the front.
    fn open_from_notification(
        &mut self,
        chat: &ChatId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.store.read(cx).chat(chat).is_some() {
            self.select(chat.clone(), cx);
        }
        window.activate_window();
        cx.activate(true);
    }

    /// Reacts to a change of the search field: a short or empty query cancels the server search at once,
    /// a longer one is sent after `SEARCH_DEBOUNCE` without further changes.
    fn search_changed(&mut self, scope: SearchScope, cx: &mut Context<Self>) {
        let (field, input) = match scope {
            SearchScope::Global => (&self.search, &mut self.search_input),
            SearchScope::Chat => (&self.chat_search, &mut self.chat_search_input),
        };
        let content = &field.read(cx).content;
        if *content == input.seen {
            return;
        }
        input.seen = content.clone();
        input.generation += 1;
        let generation = input.generation;
        let Some(query) = search_query(&input.seen) else {
            input.settled = generation;
            input.timer = None;
            self.store.update(cx, |store, cx| match scope {
                SearchScope::Global => store.cancel_search(cx),
                SearchScope::Chat => store.close_in_chat_search(cx),
            });
            return;
        };
        // A reply still on its way answers the old text: it must not show up before the new request is sent.
        self.store.update(cx, |store, _| match scope {
            SearchScope::Global => store.supersede_search(query),
            SearchScope::Chat => store.supersede_in_chat_search(query),
        });
        input.timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SEARCH_DEBOUNCE).await;
            this.update(cx, |this, cx| {
                let input = match scope {
                    SearchScope::Global => &mut this.search_input,
                    SearchScope::Chat => &mut this.chat_search_input,
                };
                if input.generation == generation {
                    input.settled = generation;
                    match scope {
                        SearchScope::Global => this.run_search(cx),
                        SearchScope::Chat => this.run_chat_search(cx),
                    }
                }
            })
            .ok();
        }));
    }

    /// Also used by the retry control. A pending edit owns its debounce, even across reconnects.
    pub(crate) fn run_chat_search(&mut self, cx: &mut Context<Self>) {
        let input = &self.chat_search_input;
        let (query, important) = match self.info_view {
            InfoView::Important => ("", true),
            InfoView::Search if input.settled == input.generation => {
                let Some(query) = search_query(&input.seen) else {
                    return;
                };
                (query, false)
            }
            _ => return,
        };
        let Some(chat) = self.info_chat() else { return };
        if self.store.read(cx).in_chat_search_state().is_some_and(|s| {
            s.chat == chat
                && s.important == important
                && s.query == query
                && !matches!(s.status, SearchStatus::Failed(_))
        }) {
            return;
        }
        self.store.update(cx, |store, cx| {
            store.search_in_chat(chat, query.to_owned(), important, cx)
        });
    }

    /// Sends the current field text to the server unless it is too short, the connection is down or that
    /// query is already answered or in flight. While offline nothing is sent; any search state is dropped.
    fn run_search(&mut self, cx: &mut Context<Self>) {
        // Server search is not shown in the thread list, so nothing is sent while it is: neither the
        // pause's request nor a retry after a reconnect.
        if self.threads_mode {
            return;
        }
        let content = self.search_input.seen.clone();
        let Some(query) = search_query(&content) else {
            return;
        };
        let store = self.store.read(cx);
        if store.connection() == ConnectionState::Offline {
            self.store.update(cx, |store, cx| store.cancel_search(cx));
            return;
        }
        let current = store.search_state().is_some_and(|state| {
            state.query == query && !matches!(state.status, SearchStatus::Failed(_))
        });
        if !current {
            self.store
                .update(cx, |store, cx| store.search(query.to_string(), cx));
        }
    }

    /// The connection came back: an open panel or profile whose data was withheld as offline (or whose
    /// load was refused offline) asks again, so nothing from before the drop is shown as current. A load
    /// still out is not asked twice: the store drops its answer and reads once more (`finish_members`).
    fn resume_reads(&mut self, cx: &mut Context<Self>) {
        let store = self.store.read(cx);
        if store.connection() != ConnectionState::Online {
            return;
        }
        let members = self.info_chat().filter(|chat| {
            matches!(
                store.members_state(chat),
                Some(MembersState::Ready(_) | MembersState::Failed { offline: true, .. })
            )
        });
        let profile = self.profile
            && matches!(
                store.profile_state(),
                Some(ProfileState::Ready(_) | ProfileState::Failed { offline: true, .. })
            );
        let card = self.user_card
            && matches!(
                store.user_card_state().map(|v| &v.state),
                Some(
                    UserCardState::Loading
                        | UserCardState::Ready(_)
                        | UserCardState::Failed { offline: true, .. }
                )
            );
        if store
            .in_chat_search_state()
            .is_some_and(|state| state.status == SearchStatus::Failed(SearchFailure::Offline))
        {
            self.run_chat_search(cx);
        }
        if let Some(chat) = members {
            self.store
                .update(cx, |store, cx| store.load_members(chat, cx));
        }
        if profile {
            self.store.update(cx, |store, cx| store.load_profile(cx));
        }
        if card {
            self.store
                .update(cx, |store, cx| store.reload_user_card(cx));
        }
    }

    /// The connection changed: a query that was refused or failed (typically for lack of a connection) is
    /// sent again, unless a debounce timer is still about to send the field text.
    fn resume_search(&mut self, cx: &mut Context<Self>) {
        if self.search_input.settled != self.search_input.generation {
            return;
        }
        let store = self.store.read(cx);
        if store
            .search_state()
            .is_none_or(|state| matches!(state.status, SearchStatus::Failed(_)))
        {
            self.run_search(cx);
        }
    }

    /// What lists below the local rows: the offline notice while offline, else the stored search state.
    /// `None` when there is nothing to show (short query, no search yet, nothing to say).
    fn search_view(&self, local: &[ChatId], cx: &App) -> Option<SearchView> {
        search_query(&self.search.read(cx).content)?;
        let store = self.store.read(cx);
        let view = if store.connection() == ConnectionState::Offline {
            SearchView {
                status: Some(StatusLine::Offline),
                sections: Vec::new(),
            }
        } else {
            search_results::view(store.search_state()?, local, self.clock)
        };
        (view.status.is_some() || !view.sections.is_empty()).then_some(view)
    }

    /// What the sidebar lists below the local rows right now.
    #[cfg(test)]
    pub(crate) fn search_listing(&self, cx: &App) -> Option<SearchView> {
        let query = self.search.read(cx).content.to_string();
        let local: Vec<ChatId> = self
            .store
            .read(cx)
            .visible_chats(&query, self.filter)
            .into_iter()
            .map(|c| c.id.clone())
            .collect();
        self.search_view(&local, cx)
    }

    /// Opens the viewer on picture `index` of the message `ts` in the open chat `chat`. Ignored while
    /// something else covers the chat, when the message is not loaded or has no such picture.
    pub(crate) fn open_viewer(
        &mut self,
        chat: ChatId,
        ts: MessageTs,
        index: usize,
        cx: &mut Context<Self>,
    ) {
        let in_open_chat = self.open.as_ref().is_some_and(|o| o.chat == chat);
        if !in_open_chat || self.blocked(cx) {
            return;
        }
        let items = self.gallery_of(&chat, ts, cx);
        if index >= items.len() {
            return;
        }
        self.store.update(cx, |store, _| store.want_gallery(&items));
        self.message_menu = None;
        self.close_reactors(cx);
        self.viewer = Some(Viewer { chat, ts, index });
        cx.notify();
    }

    pub(crate) fn open_media_viewer(
        &mut self,
        chat: ChatId,
        ts: MessageTs,
        cx: &mut Context<Self>,
    ) {
        if self.viewer.is_none() {
            self.open_viewer(chat, ts, 0, cx);
            self.viewer_from_media = self.viewer.is_some();
        }
    }

    pub(crate) fn close_viewer(&mut self, cx: &mut Context<Self>) {
        if self.viewer.take().is_some() {
            self.viewer_from_media = false;
            cx.notify();
        }
    }

    /// Moves to the previous (negative) or next picture; the ends do not wrap.
    pub(crate) fn step_viewer(&mut self, delta: isize, cx: &mut Context<Self>) {
        let Some((chat, ts, index)) = self
            .viewer
            .as_ref()
            .map(|v| (v.chat.clone(), v.ts, v.index))
        else {
            return;
        };
        let items = self.gallery_of(&chat, ts, cx);
        let next = viewer::step(index, items.len(), delta);
        if next != index {
            self.store.update(cx, |store, _| store.want_gallery(&items));
            if let Some(viewer) = self.viewer.as_mut() {
                viewer.index = next;
            }
            cx.notify();
        }
    }

    /// The pictures of the loaded message `ts`; empty when the message is gone or holds none.
    fn gallery_of(&self, chat: &ChatId, ts: MessageTs, cx: &App) -> Vec<GalleryItem> {
        let store = self.store.read(cx);
        if let Some(timeline) = store.timeline(chat)
            && let Ok(ix) = timeline.messages.binary_search_by_key(&ts, |m| m.timestamp)
        {
            if timeline.messages[ix].body == MessageBody::Deleted {
                return Vec::new();
            }
            let items = timeline.messages[ix].body.gallery_items();
            if !items.is_empty() {
                return items;
            }
        }
        if is_thread_id(&chat.0)
            && self.open.as_ref().is_some_and(|o| o.chat == *chat)
            && let Some((_, parent)) = self.thread_parent(cx)
            && parent.timestamp == ts
        {
            return parent.body.gallery_items();
        }
        store.media_pictures(chat, ts).unwrap_or_default().to_vec()
    }

    /// Keeps the viewer on something that still exists: it closes when its message was deleted or lost
    /// its pictures, or the chat changed, and steps back when the message has fewer pictures than before.
    fn sync_viewer(&mut self, cx: &mut Context<Self>) {
        let Some(viewer) = self.viewer.as_ref() else {
            return;
        };
        if self.viewer_from_media && !matches!(self.info_view, InfoView::Media(_)) {
            self.close_viewer(cx);
            return;
        }
        let (chat, ts, index) = (viewer.chat.clone(), viewer.ts, viewer.index);
        let len = self.gallery_of(&chat, ts, cx).len();
        let in_open_chat = self.open.as_ref().is_some_and(|o| o.chat == chat);
        if len == 0 || !in_open_chat {
            self.close_viewer(cx);
        } else if let Some(viewer) = self.viewer.as_mut() {
            viewer.index = index.min(len - 1);
        }
    }

    fn viewer_view(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let viewer = self.viewer.as_ref()?;
        let items = self.gallery_of(&viewer.chat, viewer.ts, cx);
        let size = window.viewport_size();
        let frame = viewer::frame(
            viewer,
            &items,
            self.store.read(cx),
            (f32::from(size.width), f32::from(size.height)),
        )?;
        Some(viewer::render(frame, cx))
    }

    #[cfg(test)]
    pub(crate) fn viewer_at(&self) -> Option<(MessageTs, usize)> {
        self.viewer.as_ref().map(|v| (v.ts, v.index))
    }

    pub(crate) fn confirm_sign_out(&mut self, cx: &mut Context<Self>) {
        self.menu = AccountMenu::Closed;
        self.store.update(cx, |store, _| store.sign_out());
        cx.notify();
    }

    pub(crate) fn toggle_log(&mut self, cx: &mut Context<Self>) {
        self.log = match self.log.take() {
            Some(_) => None,
            None => {
                // The message menu is drawn above the log; it must not outlive the cover's start.
                self.message_menu = None;
                self.close_reactors(cx);
                let poll = cx.spawn(async move |this, cx| {
                    loop {
                        cx.background_executor().timer(LOG_POLL).await;
                        if this.update(cx, |this, cx| this.refresh_log(cx)).is_err() {
                            break;
                        }
                    }
                });
                let mut view = LogView {
                    lines: Vec::new(),
                    generation: u64::MAX,
                    scroll: UniformListScrollHandle::new(),
                    _poll: poll,
                };
                Self::load_log(&mut view, cx);
                Some(view)
            }
        };
        cx.notify();
    }

    fn refresh_log(&mut self, cx: &mut Context<Self>) {
        let Some(view) = self.log.as_mut() else {
            return;
        };
        if Self::load_log(view, cx) {
            cx.notify();
        }
    }

    /// Takes a new snapshot when records were added and keeps the newest in view.
    fn load_log(view: &mut LogView, cx: &mut Context<Self>) -> bool {
        let buffer = cx.default_global::<LogBuffer>().clone();
        let generation = buffer.generation();
        if generation == view.generation {
            return false;
        }
        view.generation = generation;
        view.lines = buffer.snapshot();
        if let Some(last) = view.lines.len().checked_sub(1) {
            view.scroll.scroll_to_item(last, ScrollStrategy::Bottom);
        }
        true
    }

    pub(crate) fn log_text(&self) -> Option<String> {
        let view = self.log.as_ref()?;
        Some(
            view.lines
                .iter()
                .map(|line| log_line(line, self.clock) + "\n")
                .collect(),
        )
    }

    #[cfg(test)]
    pub(crate) fn list_state(&self) -> Option<&ListState> {
        self.open.as_ref().map(|o| &o.list)
    }

    /// Keeps the list element's item count in step with the store's timeline.
    fn apply_timeline_change(
        &mut self,
        chat: &ChatId,
        change: &TimelineChange,
        cx: &mut Context<Self>,
    ) {
        let Some(open) = self.open.as_mut().filter(|o| &o.chat == chat) else {
            return;
        };
        let len = self
            .store
            .read(cx)
            .timeline(chat)
            .map_or(0, |t| t.messages.len());
        // A message the user just sent stays in view even when they had scrolled up.
        let follow = matches!(change, TimelineChange::Delta { appended, .. } if *appended > 0)
            && self
                .store
                .read(cx)
                .timeline(chat)
                .and_then(|t| t.messages.last())
                .is_some_and(|m| matches!(m.delivery, Delivery::Pending(_)));
        let list = &open.list;
        match change {
            TimelineChange::Reset => list.reset(len),
            TimelineChange::Status => {}
            TimelineChange::Removed { at } => {
                list.splice(*at..*at + 1, 0);
                // The neighbours of the gap may gain or lose their author line or date separator.
                if *at > 0 {
                    list.splice(*at - 1..*at, 1);
                }
                if *at < list.item_count() {
                    list.splice(*at..*at + 1, 1);
                }
            }
            TimelineChange::Delta {
                prepended,
                appended,
                touched,
            } => {
                let before = list.item_count();
                let anchor = list.logical_scroll_top();
                if *prepended > 0 {
                    list.splice(0..0, *prepended);
                    if before > 0 {
                        // The old first message may lose its author line or date separator.
                        list.splice(*prepended..*prepended + 1, 1);
                    }
                }
                for &i in touched {
                    list.splice(i..i + 1, 1);
                }
                if *appended > 0 {
                    let end = list.item_count();
                    list.splice(end..end, *appended);
                    if before > 0 {
                        // The old last message may now continue a group.
                        let last = before + prepended - 1;
                        list.splice(last..last + 1, 1);
                    }
                }
                if *prepended > 0 {
                    list.scroll_to(ListOffset {
                        item_ix: anchor.item_ix + prepended,
                        offset_in_item: anchor.offset_in_item,
                    });
                }
            }
        }
        if list.item_count() != len {
            list.reset(len);
        }
        if follow {
            list.scroll_to(ListOffset {
                item_ix: list.item_count(),
                offset_in_item: px(0.),
            });
        }
        cx.notify();
    }

    /// The sound never outlives its bubble: stops the player when the message it plays is no longer
    /// in the timeline of `chat` (nor the parent of the open thread) or has turned into the deleted placeholder.
    fn stop_gone_voice(&mut self, chat: &ChatId, change: &TimelineChange, cx: &mut Context<Self>) {
        if matches!(change, TimelineChange::Status) {
            return;
        }
        let Some(key) = self.player.read(cx).active().cloned() else {
            return;
        };
        // The parent above an open thread plays under the thread's id but lives in its own chat.
        let parent = self
            .thread_parent(cx)
            .filter(|_| self.open.as_ref().is_some_and(|o| o.chat == key.chat));
        if &key.chat != chat && parent.as_ref().is_none_or(|(home, _)| home != chat) {
            return;
        }
        if parent.is_some_and(|(_, m)| {
            m.timestamp == key.timestamp && !matches!(m.body, MessageBody::Deleted)
        }) {
            return;
        }
        let present = self.store.read(cx).timeline(&key.chat).is_some_and(|t| {
            t.messages
                .binary_search_by_key(&key.timestamp, |m| m.timestamp)
                .is_ok_and(|i| !matches!(t.messages[i].body, MessageBody::Deleted))
        });
        if !present {
            self.player.update(cx, |player, cx| player.stop(cx));
        }
    }

    /// Click on the pinned-message bar: scrolls the open chat to the pinned message when it is
    /// loaded, and does nothing otherwise (no request, no loading state, no error).
    pub(crate) fn scroll_to_pinned(&mut self, cx: &mut Context<Self>) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let store = self.store.read(cx);
        let Some(timestamp) = store
            .chat(&open.chat)
            .and_then(|c| c.pinned_message.as_ref())
            .map(|p| p.timestamp)
        else {
            return;
        };
        let Some(ix) = store
            .timeline(&open.chat)
            .and_then(|t| t.messages.iter().position(|m| m.timestamp == timestamp))
        else {
            return;
        };
        open.list.scroll_to(ListOffset {
            item_ix: ix,
            offset_in_item: px(0.),
        });
        cx.notify();
    }

    fn status_row(&self, cx: &mut Context<Self>) -> Div {
        let store = self.store.read(cx);
        let view = store.status_view();
        let pill = div()
            .id("status-pill")
            .debug_selector(|| "status-pill".into())
            .max_w_full()
            .h(px(26.))
            .px(px(10.))
            .rounded_full()
            .bg(rgb(FIELD))
            .flex()
            .items_center()
            .gap(px(6.))
            .text_size(px(13.))
            .cursor_pointer()
            .hover(|s| s.bg(rgb(ROW_HOVER)))
            .when_some(view.dot, |d, availability| {
                let color = match availability {
                    Availability::Default => 0x50b47b,
                    Availability::Away => LOG_WARN,
                    Availability::Busy => ACCENT,
                    Availability::DoNotDisturb => DANGER,
                };
                d.child(div().flex_none().size(px(8.)).rounded_full().bg(rgb(color)))
            })
            .child(div().flex_none().child(view.title))
            .when(view.notifications_off, |d| {
                d.child(
                    div()
                        .debug_selector(|| "status-muted".into())
                        .flex_none()
                        .child("🔕"),
                )
            })
            .when_some(view.emoji, |d, emoji| {
                d.child(
                    div()
                        .debug_selector(|| "status-emoji".into())
                        .flex_none()
                        .child(emoji.to_owned()),
                )
            })
            .when_some(view.text, |d, text| {
                d.child(
                    div()
                        .debug_selector(|| "status-text".into())
                        .min_w_0()
                        .ellipsis(one_line(text)),
                )
            })
            .when(view.pending, |d| {
                d.child(
                    div()
                        .debug_selector(|| "status-pending".into())
                        .flex_none()
                        .text_color(rgb(ACCENT))
                        .child("Отправка…"),
                )
            })
            .on_click(cx.listener(|this, _, _, cx| {
                this.menu = match this.menu {
                    AccountMenu::Status(_) => AccountMenu::Closed,
                    _ => AccountMenu::Status(None),
                };
                cx.notify();
            }));
        div()
            .flex_none()
            .px(px(8.))
            .pb(px(6.))
            .child(div().flex().child(pill))
            .when_some(store.status_error(), |d, error| {
                d.child(
                    div()
                        .debug_selector(|| "status-error".into())
                        .text_color(rgb(LOG_ERROR))
                        .text_size(px(13.))
                        .child(error.to_owned()),
                )
            })
    }

    fn choose_status(
        &mut self,
        choice: StatusChoice,
        duration: StatusDuration,
        cx: &mut Context<Self>,
    ) {
        let duration = duration.seconds(self.clock);
        let change = match choice {
            StatusChoice::Builtin(availability) => StatusChange::builtin(availability, duration),
            StatusChoice::Saved(index) => {
                let Some(saved) = self.store.read(cx).saved_statuses().get(index) else {
                    return;
                };
                StatusChange {
                    availability: saved.availability,
                    notifications: saved.notifications,
                    custom: Some(saved.custom.clone()),
                    duration,
                }
            }
        };
        if self.store.update(cx, |s, cx| s.set_status(change, cx)) {
            self.menu = AccountMenu::Closed;
            cx.notify();
        }
    }

    fn status_menu(&self, cx: &mut Context<Self>) -> Option<Div> {
        let AccountMenu::Status(selected) = self.menu else {
            return None;
        };
        let store = self.store.read(cx);
        let enabled = store.connection() == ConnectionState::Online
            && store.session() == SessionState::Active
            && !store.status_view().pending;
        let mut panel = div()
            .debug_selector(|| "status-menu".into())
            .absolute()
            .top(px(0.))
            .left(px(8.))
            .w(px(176.))
            .occlude()
            .rounded(px(10.))
            .bg(rgb(FIELD))
            .p(px(6.));
        let status_entry = |id: SharedString, choice: StatusChoice, label: Div| {
            let immediate = choice == StatusChoice::Builtin(Availability::Default);
            let entry = menu_entry(id.clone(), label, enabled)
                .flex()
                .items_center()
                .justify_between()
                .when(!immediate, |d| d.child("›"))
                .when(selected == Some(choice), |d| d.bg(rgb(ROW_SELECTED)))
                .when(enabled, |d| {
                    d.on_click(cx.listener(move |this, _, _, cx| {
                        if immediate {
                            this.choose_status(choice, StatusDuration::Indefinite, cx);
                        } else if this.store.read(cx).connection() == ConnectionState::Online {
                            this.menu = AccountMenu::Status(Some(choice));
                            cx.notify();
                        }
                    }))
                });
            let mut row = div()
                .relative()
                .when(!enabled, |d| {
                    d.debug_selector(move || format!("{id}-disabled"))
                })
                .child(entry);
            if selected == Some(choice) {
                row = row.child(self.status_durations(choice, enabled, cx));
            }
            row
        };
        for (id, availability) in [
            ("status-menu-default", Availability::Default),
            ("status-menu-away", Availability::Away),
            ("status-menu-busy", Availability::Busy),
            ("status-menu-dnd", Availability::DoNotDisturb),
        ] {
            panel = panel.child(status_entry(
                id.into(),
                StatusChoice::Builtin(availability),
                div().child(status_title(availability)),
            ));
        }
        if !store.saved_statuses().is_empty() {
            panel = panel.child(
                div()
                    .debug_selector(|| "status-menu-separator".into())
                    .h(px(1.))
                    .mx(px(8.))
                    .my(px(6.))
                    .bg(rgb(DIVIDER)),
            );
        }
        for (index, saved) in store.saved_statuses().iter().enumerate() {
            let label = format!("{} {}", saved.custom.emoji, saved.custom.text);
            panel = panel.child(status_entry(
                format!("status-menu-saved-{index}").into(),
                StatusChoice::Saved(index),
                div().min_w_0().flex_1().ellipsis(label),
            ));
        }
        let free = store.can_edit_saved();
        if store.saved_statuses().len() < SAVED_STATUS_LIMIT {
            panel = panel.child(
                menu_entry("status-menu-create", "Создать статус", free).when(free, |d| {
                    d.on_click(cx.listener(|this, _, _, cx| this.open_status_form(None, cx)))
                }),
            );
        }
        Some(panel)
    }

    fn status_durations(&self, choice: StatusChoice, enabled: bool, cx: &Context<Self>) -> Div {
        let mut panel = div()
            .absolute()
            .left(px(174.))
            // Saved choices follow all four built-ins. Open upwards to fit a short window.
            .when_else(
                matches!(choice, StatusChoice::Saved(_)),
                |d| d.bottom(px(-6.)),
                |d| d.top(px(-6.)),
            )
            .w(px(144.))
            .occlude()
            .rounded(px(10.))
            .bg(rgb(FIELD))
            .p(px(6.));
        for (id, label, duration) in [
            (
                "status-duration-30m",
                "На 30 минут",
                StatusDuration::Seconds(1800),
            ),
            (
                "status-duration-1h",
                "На 1 час",
                StatusDuration::Seconds(3600),
            ),
            (
                "status-duration-4h",
                "На 4 часа",
                StatusDuration::Seconds(14400),
            ),
            (
                "status-duration-midnight",
                "До конца дня",
                StatusDuration::Midnight,
            ),
            (
                "status-duration-none",
                "Пока не сменю",
                StatusDuration::Indefinite,
            ),
        ] {
            panel = panel.child(menu_entry(id, label, enabled).when(enabled, |d| {
                d.on_click(cx.listener(move |this, _, _, cx| {
                    this.choose_status(choice, duration, cx);
                }))
            }));
        }
        if let StatusChoice::Saved(index) = choice {
            let free = self.store.read(cx).can_edit_saved();
            panel =
                panel
                    .child(div().h(px(1.)).mx(px(8.)).my(px(6.)).bg(rgb(DIVIDER)))
                    .child(
                        menu_entry("status-saved-edit", "Изменить", free).when(free, |d| {
                            d.on_click(cx.listener(move |this, _, _, cx| {
                                this.open_status_form(Some(index), cx)
                            }))
                        }),
                    )
                    .child(
                        menu_entry("status-saved-remove", "Удалить", free).when(free, |d| {
                            d.on_click(cx.listener(move |this, _, _, cx| {
                                this.ask_to_remove_status(index, cx)
                            }))
                        }),
                    );
        }
        panel
    }

    fn sidebar(&mut self, cx: &mut Context<Self>) -> Div {
        let query = self.search.read(cx).content.to_string();
        let store = self.store.read(cx);
        let rows: Vec<ChatId> = store
            .visible_chats(&query, self.filter)
            .into_iter()
            .map(|c| c.id.clone())
            .collect();
        let empty = if !store.chats_loaded() {
            Some("Загрузка чатов…")
        } else if store.chat_count() == 0 {
            Some("Чатов пока нет")
        } else if rows.is_empty() {
            Some("Ничего не найдено")
        } else {
            None
        };
        let connection = store.connection();
        let threads_unread = store.threads().unread_total();
        let count = rows.len();
        let results = if self.threads_mode {
            None
        } else {
            self.search_view(&rows, cx)
                .map(|view| search_results::render(&view, &self.store, cx))
        };
        let threads_mode = self.threads_mode;
        let threads_list = threads_mode
            .then(|| threads::list(&self.store, &query, self.thread_filter, self.clock, cx));
        let threads_top = if threads_mode {
            threads::list_header(self.thread_filter, cx).into_any_element()
        } else {
            threads::entry(threads_unread, cx).into_any_element()
        };

        div()
            .w(px(SIDEBAR_WIDTH))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .bg(rgb(PANEL))
            .border_r_1()
            .border_color(rgb(DIVIDER))
            .when_some(connection_text(connection), |d, text| {
                d.child(
                    div()
                        .debug_selector(|| "connection-indicator".into())
                        .flex_none()
                        .px(px(16.))
                        .py(px(5.))
                        .bg(rgb(WARNING))
                        .text_size(px(13.))
                        .child(text),
                )
            })
            // The panel is anchored to this body, which starts below the connection banner: the banner moves
            // the header down, and the panel moves with it instead of covering «≡».
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex_none()
                            .p(px(8.))
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                div()
                                    .id("menu-button")
                                    .debug_selector(|| "menu-button".into())
                                    .size(px(40.))
                                    .flex_none()
                                    .rounded_full()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(20.))
                                    .text_color(rgb(MUTED))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(rgb(ROW_HOVER)))
                                    .child("≡")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.menu = match this.menu {
                                            AccountMenu::Open => AccountMenu::Closed,
                                            _ => AccountMenu::Open,
                                        };
                                        cx.notify();
                                    })),
                            )
                            .child(
                                div()
                                    .debug_selector(|| "search".into())
                                    .flex_1()
                                    .min_w_0()
                                    .px(px(12.))
                                    .py(px(7.))
                                    .rounded(px(20.))
                                    .bg(rgb(FIELD))
                                    .key_context("Search")
                                    .child(self.search.clone()),
                            )
                            .child(
                                div()
                                    .id("log-button")
                                    .debug_selector(|| "log-button".into())
                                    .size(px(40.))
                                    .flex_none()
                                    .rounded_full()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(16.))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(rgb(ROW_HOVER)))
                                    .child("🐞")
                                    .on_click(cx.listener(|this, _, _, cx| this.toggle_log(cx))),
                            ),
                    )
                    .child(self.status_row(cx))
                    // Anchor the popup to the bottom of the status row. The search field's
                    // line height can make the header taller than its two fixed-size buttons.
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_h_0()
                            .flex()
                            .flex_col()
                            .child(threads_top)
                            .when(!threads_mode, |d| {
                                d.child(
                                    div()
                                        .flex_none()
                                        .px(px(8.))
                                        .pb(px(6.))
                                        .flex()
                                        .flex_wrap()
                                        .gap(px(4.))
                                        .children(FILTERS.into_iter().map(
                                            |(id, label, filter)| {
                                                let active = self.filter == filter;
                                                div()
                                                    .id(id)
                                                    .debug_selector(move || id.to_string())
                                                    .px(px(10.))
                                                    .py(px(4.))
                                                    .rounded_full()
                                                    .text_size(px(13.))
                                                    .cursor_pointer()
                                                    .when(active, |d| {
                                                        d.bg(rgb(ROW_SELECTED)).text_color(rgb(INK))
                                                    })
                                                    .when(!active, |d| {
                                                        d.text_color(rgb(MUTED))
                                                            .hover(|s| s.bg(rgb(ROW_HOVER)))
                                                    })
                                                    .child(label)
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.filter = filter;
                                                        cx.notify();
                                                    }))
                                            },
                                        )),
                                )
                            })
                            .child(match (threads_list, results, empty) {
                                // Server results below the local rows: one scrolling column, the rows themselves unchanged.
                                (Some(list), _, _) => list,
                                (None, Some(results), empty) => {
                                    let local = match empty {
                                        Some(text) => div()
                                            .debug_selector(|| "chat-list-empty".into())
                                            .flex()
                                            .justify_center()
                                            .py(px(12.))
                                            .text_color(rgb(MUTED))
                                            .child(text),
                                        None => div()
                                            .debug_selector(|| "chat-list".into())
                                            .flex()
                                            .flex_col()
                                            .children(rows.iter().map(|id| self.chat_row(id, cx))),
                                    };
                                    div()
                                        .id("search-scroll")
                                        .debug_selector(|| "search-scroll".into())
                                        .flex_1()
                                        .min_h_0()
                                        .overflow_y_scroll()
                                        .child(local)
                                        .child(
                                            div()
                                                .border_t_1()
                                                .border_color(rgb(DIVIDER))
                                                .child(results),
                                        )
                                        .into_any_element()
                                }
                                (None, None, Some(text)) => div()
                                    .debug_selector(|| "chat-list-empty".into())
                                    .flex_1()
                                    .flex()
                                    .justify_center()
                                    .pt(px(40.))
                                    .text_color(rgb(MUTED))
                                    .child(text)
                                    .into_any_element(),
                                (None, None, None) => div()
                                    .debug_selector(|| "chat-list".into())
                                    .flex_1()
                                    .min_h_0()
                                    .child(
                                        uniform_list(
                                            "chat-list",
                                            count,
                                            cx.processor(
                                                move |this, range: Range<usize>, _, cx| {
                                                    range
                                                        .filter_map(|ix| rows.get(ix))
                                                        .map(|id| this.chat_row(id, cx))
                                                        .collect::<Vec<_>>()
                                                },
                                            ),
                                        )
                                        .size_full(),
                                    )
                                    .into_any_element(),
                            })
                            .children(self.status_menu(cx)),
                    )
                    .when(self.menu == AccountMenu::Open, |d| {
                        let online = connection == ConnectionState::Online;
                        d.child(
                            div()
                                .absolute()
                                .top(px(52.))
                                .left(px(8.))
                                .w(px(220.))
                                .occlude()
                                .p(px(6.))
                                .rounded(px(10.))
                                .bg(rgb(FIELD))
                                .child(menu_entry("menu-new-chat", "Новый чат", online).when(
                                    online,
                                    |entry| {
                                        entry.on_click(cx.listener(|this, _, _, cx| {
                                            this.choose_creation_entry(Mode::Private, cx)
                                        }))
                                    },
                                ))
                                .child(menu_entry("menu-new-group", "Новая группа", online).when(
                                    online,
                                    |entry| {
                                        entry.on_click(cx.listener(|this, _, _, cx| {
                                            this.choose_creation_entry(Mode::Group, cx)
                                        }))
                                    },
                                ))
                                .child(menu_entry("menu-new-channel", "Новый канал", online).when(
                                    online,
                                    |entry| {
                                        entry.on_click(cx.listener(|this, _, _, cx| {
                                            this.choose_creation_entry(Mode::Channel, cx)
                                        }))
                                    },
                                ))
                                .child(
                                    div()
                                        .debug_selector(|| "menu-separator".into())
                                        .h(px(1.))
                                        .mx(px(8.))
                                        .my(px(6.))
                                        .bg(rgb(DIVIDER)),
                                )
                                .child(
                                    button("menu-profile", "Профиль")
                                        .debug_selector(|| "menu-profile".into())
                                        .on_click(
                                            cx.listener(|this, _, _, cx| this.open_profile(cx)),
                                        ),
                                )
                                .child(
                                    button("menu-sign-out", "Выйти из аккаунта")
                                        .debug_selector(|| "menu-sign-out".into())
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.menu = AccountMenu::ConfirmSignOut;
                                            cx.notify();
                                        })),
                                ),
                        )
                    }),
            )
    }

    fn chat_row(&self, id: &ChatId, cx: &mut Context<Self>) -> AnyElement {
        let store = self.store.read(cx);
        let Some(chat) = store.chat(id) else {
            return div().into_any_element();
        };
        let selected = store.selected() == Some(id);
        let tag = format!("chat-{}", id.0);
        let preview = chat_preview(store, chat);
        let time = chat
            .last_message
            .as_ref()
            .map(|m| chat_time(m.timestamp, self.clock));
        let (unread, muted, pinned) = (chat.unread, chat.muted, chat.pinned_rank.is_some());
        let click_id = id.clone();
        let row_tag = tag.clone();

        div()
            .id(SharedString::from(tag.clone()))
            .debug_selector(move || format!("{row_tag}-row"))
            .h(px(ROW_HEIGHT))
            .w_full()
            .px(px(10.))
            .flex()
            .items_center()
            .gap(px(12.))
            .cursor_pointer()
            .bg(rgb(if selected { ROW_SELECTED } else { PANEL }))
            .hover(|s| s.bg(rgb(if selected { ROW_SELECTED } else { ROW_HOVER })))
            .on_click(cx.listener(move |this, _, _, cx| this.select(click_id.clone(), cx)))
            .child(avatar(
                store,
                chat.avatar.as_ref(),
                &id.0,
                &chat.title,
                48.,
                format!("{tag}-avatar"),
            ))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(px(15.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .ellipsis(chat.title.clone()),
                            )
                            .when(muted, |d| marker(d, format!("{tag}-muted"), "🔇"))
                            .when_some(time, |d, time| {
                                d.child(
                                    div()
                                        .flex_none()
                                        .text_size(px(12.))
                                        .text_color(rgb(MUTED))
                                        .child(time),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(preview_view(preview, &tag))
                            .when(pinned, |d| marker(d, format!("{tag}-pinned"), "📌"))
                            .when(unread > 0, |d| {
                                d.child(
                                    div()
                                        .debug_selector(move || {
                                            format!(
                                                "{tag}-badge{}",
                                                if muted { "-muted" } else { "" }
                                            )
                                        })
                                        .flex_none()
                                        .min_w(px(20.))
                                        .h(px(20.))
                                        .px(px(6.))
                                        .rounded_full()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_size(px(12.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .bg(rgb(if muted { BADGE_MUTED } else { BADGE }))
                                        .child(unread.to_string()),
                                )
                            }),
                    ),
            )
            .into_any_element()
    }

    fn chat_pane(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let store = self.store.read(cx);
        let thread = store.selected_thread().cloned();
        let Some(selected) = thread
            .as_ref()
            .map(|id| ChatId(id.0.clone()))
            .or_else(|| store.selected().cloned())
        else {
            return div()
                .debug_selector(|| "no-chat".into())
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_color(rgb(MUTED))
                .child("Выберите чат, чтобы начать чтение")
                .into_any_element();
        };
        let Some((list, rows)) = self
            .open
            .as_ref()
            .filter(|o| o.chat == selected)
            .map(|o| (o.list.clone(), o.rows.clone()))
        else {
            return div().flex_1().into_any_element();
        };
        let summary: Option<&ChatSummary> = store.chat(&selected);
        let title = summary.map_or_else(|| "Чат".to_string(), |c| c.title.clone());
        let subtitle = summary.map_or("", |c| match c.kind {
            ChatKind::Private => "Личный чат",
            ChatKind::Group => "Группа",
            ChatKind::Channel => "Канал",
        });
        let typing = store.typing_text(&selected);
        let header_avatar = avatar(
            store,
            summary.and_then(|c| c.avatar.as_ref()),
            &selected.0,
            &title,
            40.,
            "header-avatar".into(),
        );
        // Only the avatar of a private chat with a known partner opens the card; the partner's
        // name and avatar are the chat's own.
        let card_seed = summary
            .filter(|c| matches!(c.kind, ChatKind::Private))
            .and_then(|c| {
                Some(UserCardSeed {
                    user: c.partner.clone()?,
                    name: Some(c.title.clone()),
                    avatar: c.avatar.clone(),
                })
            });
        let header_avatar = match card_seed {
            Some(seed) => div()
                .id("header-avatar-open")
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.open_user_card(seed.clone(), cx)
                }))
                .child(header_avatar)
                .into_any_element(),
            None => header_avatar.into_any_element(),
        };
        let timeline = store.timeline(&selected);
        let loaded = timeline.is_some_and(|t| t.loaded);
        let empty = timeline.is_some_and(|t| t.loaded && t.messages.is_empty());
        let loading_older = timeline.is_some_and(|t| t.loading_older);
        let in_thread = thread.is_some();
        // The title of an open thread and its parent message: from the list the store holds, or from the
        // parent chat when the list lacks the thread.
        let thread_head = in_thread.then(|| {
            (
                threads::header_title(store.thread_title()),
                (store.thread_followed()).map(|followed| (followed, store.follow_pending())),
                store.thread_parent().map(|(_, message)| message.clone()),
            )
        });
        // A message without a thread opened to be discussed: there is no page to wait for.
        let unstarted =
            in_thread && timeline.is_none_or(|t| t.messages.is_empty()) && store.thread_unstarted();
        // Whether the empty page is known to be the whole thread, and whether the connection can
        // still deliver one.
        let start_known = timeline.is_some_and(|t| t.reached_start);
        let connection = store.connection();
        // Offline the notice of an unread thread says it all.
        let thread_failed =
            in_thread && store.thread_failed() && connection != ConnectionState::Offline;

        #[cfg(test)]
        timeline::painted::CLAMPED.with(|all| all.borrow_mut().clear());
        // What the entry said before the connection was lost may be over.
        let meeting = summary
            .and_then(|chat| chat.meeting.clone())
            .filter(|_| connection == ConnectionState::Online);
        let meeting_bar = meeting.map(|link| {
            div()
                .debug_selector(|| "active-call-bar".into())
                .flex_none()
                .px(px(16.))
                .py(px(6.))
                .flex()
                .items_center()
                .gap(px(12.))
                .bg(rgb(PANEL))
                .border_b_1()
                .border_color(rgb(DIVIDER))
                .text_size(px(13.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .text_color(rgb(ACCENT))
                                .ellipsis("Идёт групповой звонок"),
                        )
                        .child(
                            div()
                                .text_color(rgb(MUTED))
                                .ellipsis("Откроется в браузере"),
                        ),
                )
                .child(
                    button("active-call-join", "Присоединиться")
                        .debug_selector(|| "active-call-join".into())
                        .flex_none()
                        .on_click(move |_, _, cx| cx.open_url(link.as_str())),
                )
        });
        // Author only outside private chats; no preview yet leaves the label alone.
        let pinned_bar = summary.and_then(|c| {
            let pinned = c.pinned_message.as_ref()?;
            let line = pinned_message_text(c.kind, pinned.preview.as_ref());
            Some(
                div()
                    .id("pinned-message")
                    .debug_selector(|| "pinned-message".into())
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| this.scroll_to_pinned(cx)))
                    .flex_none()
                    .px(px(16.))
                    .py(px(6.))
                    .flex()
                    .flex_col()
                    .bg(rgb(PANEL))
                    .border_b_1()
                    .border_color(rgb(DIVIDER))
                    .hover(|d| d.bg(rgb(ROW_HOVER)))
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(rgb(ACCENT))
                            .child("Закреплённое сообщение"),
                    )
                    .when_some(line, |d, text| {
                        d.child(
                            // One row of `ClampedText`: it is shaped at the width it is painted at, on every
                            // frame, so the cut and the `…` follow the bar (gpui's own line for text that does
                            // not wrap is measured once at whatever width taffy offers first and keeps it).
                            div()
                                .debug_selector(|| "pinned-message-text".into())
                                .overflow_hidden()
                                .text_size(px(13.))
                                .text_color(rgb(MUTED))
                                .child(timeline::fragment_lines(&bar_text(&text), 1)),
                        )
                    }),
            )
        });

        let ctx = RowContext {
            store: self.store.clone(),
            player: self.player.clone(),
            desktop: cx.weak_entity(),
            chat: selected.clone(),
            clock: self.clock,
            rows,
            texts: self.texts.clone(),
            picking: self.picking.clone(),
            in_thread,
        };
        let parent = thread_head.as_ref().map(|(_, _, parent)| {
            threads::parent_block(
                parent
                    .as_ref()
                    .map(|message| timeline::parent_row(&ctx, message, cx)),
            )
        });
        let content = if thread_failed && (!loaded || empty) {
            threads::load_error(cx).size_full().into_any_element()
        } else if unstarted {
            centered("thread-start", "Начало обсуждения")
        } else if !loaded {
            centered("timeline-loading-initial", "Загрузка сообщений…")
        } else if empty {
            let (selector, text) = if in_thread {
                threads::empty_notice(start_known, connection)
            } else {
                ("timeline-empty", "Сообщений пока нет")
            };
            centered(selector, text)
        } else {
            let probe_list = list.clone();
            let (probe_store, probe_chat, probe_desktop) =
                (self.store.clone(), selected.clone(), cx.weak_entity());
            let (clear_texts, texts, picking, capture) = (
                self.texts.clone(),
                self.texts.clone(),
                self.picking.clone(),
                cx.weak_entity(),
            );
            div()
                .debug_selector(|| "timeline".into())
                .relative()
                .size_full()
                // A click on the timeline that no text took clears the text selection and leaves focus
                // alone; message mode keeps its marks, only Escape and the bar leave it.
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _: &MouseDownEvent, _, cx| {
                        if !this.in_mode(cx) {
                            this.clear_selection(cx);
                        }
                    }),
                )
                // Before the list: the layouts of the previous frame go, the rows of this one add theirs.
                .child(
                    canvas(
                        move |_, _, _| clear_texts.borrow_mut().clear(),
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .size_0(),
                )
                // Records where the timeline is, for the popover that must stay inside it. The bounds
                // go into the cell in prepaint (the popover, a later element, reads them in the same
                // frame); the list's height cap is taken at render, so a change also asks for one more
                // render of `Desktop` (after the draw: `Window::refresh` does nothing during it).
                // Equal bounds do nothing.
                .child(
                    canvas(
                        {
                            let (area, desktop) = (self.timeline_area.clone(), cx.weak_entity());
                            move |bounds, window, cx| {
                                if area.get() != Some(bounds) {
                                    area.set(Some(bounds));
                                    window.defer(cx, move |_, cx| {
                                        desktop.update(cx, |_, cx| cx.notify()).ok();
                                    });
                                }
                            }
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .inset_0(),
                )
                .child(
                    gpui::list(list, move |ix, _, cx| timeline::message_row(&ctx, ix, cx))
                        .size_full(),
                )
                // After the list: while a drag is on, a move or the release anywhere in the window, also
                // outside the list and the window, reaches the selection (element handlers only see
                // what is under the pointer). Registered on every frame because the release of a quick
                // click arrives before the next frame; the drag is checked inside.
                .child(
                    canvas(
                        |_, _, _| {},
                        move |_, _, window, cx| {
                            if picking.read(cx).drag.is_some() {
                                window.set_window_cursor_style(CursorStyle::IBeam);
                            }
                            window.on_mouse_event({
                                let (picking, capture, texts) =
                                    (picking.clone(), capture.clone(), texts.clone());
                                move |event: &MouseMoveEvent, phase, _, cx| {
                                    if phase == DispatchPhase::Bubble
                                        && picking.read(cx).drag.is_some()
                                    {
                                        capture
                                            .update(cx, |this, cx| {
                                                let registry = texts.borrow();
                                                this.drag_to(
                                                    event.position,
                                                    &registry.texts,
                                                    &registry.rows,
                                                    cx,
                                                )
                                            })
                                            .ok();
                                    }
                                }
                            });
                            window.on_mouse_event({
                                let (picking, capture) = (picking.clone(), capture.clone());
                                move |event: &MouseUpEvent, phase, _, cx| {
                                    if phase == DispatchPhase::Bubble
                                        && event.button == MouseButton::Left
                                        && picking.read(cx).drag.is_some()
                                    {
                                        capture.update(cx, |this, cx| this.drag_end(cx)).ok();
                                    }
                                }
                            });
                        },
                    )
                    .absolute()
                    .size_0(),
                )
                // Runs after the list is laid out: asks for older history when the top is in view.
                .child(
                    canvas(
                        move |_, window, cx| {
                            if at_top(&probe_list) {
                                let (store, chat) = (probe_store.clone(), probe_chat.clone());
                                window.defer(cx, move |_, cx| {
                                    store.update(cx, |s, cx| s.load_older(&chat, cx))
                                });
                            }
                            let desktop = probe_desktop.clone();
                            window.defer(cx, move |window, cx| {
                                desktop
                                    .update(cx, |this, cx| this.check_read(window, cx))
                                    .ok();
                            });
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .size_0(),
                )
                .when(loading_older, |d| {
                    d.child(
                        div()
                            .absolute()
                            .top(px(8.))
                            .w_full()
                            .flex()
                            .justify_center()
                            .child(
                                div()
                                    .debug_selector(|| "timeline-loading".into())
                                    .px(px(12.))
                                    .py(px(3.))
                                    .rounded_full()
                                    .bg(rgb(PANEL))
                                    .text_size(px(13.))
                                    .text_color(rgb(MUTED))
                                    .child("Загрузка…"),
                            ),
                    )
                })
                .into_any_element()
        };

        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .when(in_thread, |d| d.debug_selector(|| "thread-view".into()))
            .child(match thread_head {
                Some((title, follow, _)) => threads::pane_header(title, follow, cx),
                None => div()
                    .id("chat-header")
                    .debug_selector(|| "chat-header".into())
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.info_action(window, cx, Desktop::toggle_info)
                    }))
                    .h(px(56.))
                    .flex_none()
                    .px(px(16.))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .bg(rgb(PANEL))
                    .border_b_1()
                    .border_color(rgb(DIVIDER))
                    .child(header_avatar)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .debug_selector(|| "header-title".into())
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(title),
                            )
                            .child(match typing {
                                Some(text) => div()
                                    .debug_selector(|| "header-typing".into())
                                    .text_size(px(13.))
                                    .text_color(rgb(ACCENT))
                                    .child(text),
                                None => div()
                                    .text_size(px(13.))
                                    .text_color(rgb(MUTED))
                                    .child(subtitle),
                            }),
                    )
                    .into_any_element(),
            })
            .children(meeting_bar)
            .children(pinned_bar)
            .children((thread_failed && loaded && !empty).then(|| threads::load_error(cx)))
            .children(parent)
            .child(div().flex_1().min_h_0().child(content))
            .child(self.composer_view(cx))
            .into_any_element()
    }
}

/// True when the oldest loaded message is in view, or everything fits so no scrolling could reach it.
fn at_top(list: &ListState) -> bool {
    list.item_count() > 0
        && list.viewport_bounds().size.height > px(0.)
        && (list.logical_scroll_top().item_ix == 0
            || list.max_offset_for_scrollbar().height <= px(0.))
}

fn centered(selector: &'static str, text: &'static str) -> AnyElement {
    div()
        .debug_selector(move || selector.into())
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .text_color(rgb(MUTED))
        .child(text)
        .into_any_element()
}

fn marker(parent: Div, selector: String, glyph: &'static str) -> Div {
    parent.child(
        div()
            .debug_selector(move || selector)
            .flex_none()
            .text_size(px(12.))
            .child(glyph),
    )
}

fn connection_text(state: ConnectionState) -> Option<&'static str> {
    match state {
        ConnectionState::Online => None,
        ConnectionState::Connecting => Some("Подключение…"),
        ConnectionState::Offline => Some("Нет сети · переподключение…"),
    }
}

/// How a creation entry of the menu looks. An enabled entry is the menu's usual button; a disabled one is
/// muted and loses the hover and the pointer cursor, because it does nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct MenuEntryStyle {
    pub(crate) muted: bool,
    pub(crate) interactive: bool,
}

pub(crate) fn menu_entry_style(enabled: bool) -> MenuEntryStyle {
    MenuEntryStyle {
        muted: !enabled,
        interactive: enabled,
    }
}

/// A menu row with hover and pointer only when enabled. The caller adds the click handler.
fn menu_entry(
    id: impl Into<SharedString>,
    label: impl IntoElement,
    enabled: bool,
) -> Stateful<Div> {
    let style = menu_entry_style(enabled);
    let id = id.into();
    div()
        .id(id.clone())
        .debug_selector(move || id.to_string())
        .px(px(14.))
        .py(px(8.))
        .rounded(px(8.))
        .text_size(px(14.))
        .bg(rgb(FIELD))
        .when(style.muted, |d| d.text_color(rgb(MUTED)))
        .when(style.interactive, |d| {
            d.cursor_pointer().hover(|s| s.bg(rgb(ROW_HOVER)))
        })
        .child(label)
}

/// The line of the pinned-message bar under its label: the author only outside private chats, then the
/// text on one line. `None` while the text of the pinned message is not known: the label stays alone.
pub(crate) fn pinned_message_text(
    kind: ChatKind,
    preview: Option<&MessagePreview>,
) -> Option<String> {
    preview.map(|p| match &p.author {
        Some(author) if kind != ChatKind::Private => format!("{author}: {}", one_line(&p.text)),
        _ => one_line(&p.text),
    })
}

/// How many Unicode code points of a pinned text the bar takes (the spec: «first 1000 code points»). The
/// bar is rebuilt every frame and `clamp_rows` shapes the whole text, so this bounds that work for any text:
/// a count of visible characters would not, as one of them can be made of any number of code points.
const BAR_TEXT_CODE_POINTS: usize = 1000;

/// The text the bar's line is given: `text` itself when it has at most `BAR_TEXT_CODE_POINTS` code points,
/// otherwise its first ones followed by `…`, so a cut text never looks whole. The cut backs off to the start
/// of the visible character (extended grapheme cluster) it would split, and a character longer than the
/// limit that starts the text is left out whole: no character is ever shown in part.
pub(crate) fn bar_text(text: &str) -> Cow<'_, str> {
    // The byte offset where the code point after the limit starts; none: within the limit.
    let Some((cut, next)) = text.char_indices().nth(BAR_TEXT_CODE_POINTS) else {
        return Cow::Borrowed(text);
    };
    // Whether `cut` is a boundary depends only on the code points up to `next` (the one at `cut`), so the
    // last cluster of that prefix starts at `cut` if it is, and otherwise where the cluster `next` belongs
    // to starts: one walk back over at most the 1001 code points of the prefix.
    let end = text[..cut + next.len_utf8()]
        .grapheme_indices(true)
        .next_back()
        .map_or(0, |(start, _)| start);
    Cow::Owned(format!("{}…", &text[..end]))
}

/// What a chat row shows under the title.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Preview {
    Typing(String),
    Draft(String),
    Message(String),
}

/// Typing outranks the draft, and the draft outranks the last message.
pub(crate) fn chat_preview(store: &ChatStore, chat: &ChatSummary) -> Preview {
    if let Some(text) = store.typing_text(&chat.id) {
        return Preview::Typing(text);
    }
    if let Some(draft) = store.draft(&chat.id) {
        let text = if draft.text.trim().is_empty() {
            draft.reply_to.as_ref().map_or("", |r| r.text.as_str())
        } else {
            &draft.text
        };
        return Preview::Draft(one_line(text));
    }
    Preview::Message(
        chat.last_message
            .as_ref()
            .map_or_else(String::new, |m| match &m.author {
                Some(author) => format!("{author}: {}", one_line(&m.text)),
                None => one_line(&m.text),
            }),
    )
}

fn preview_view(preview: Preview, tag: &str) -> Div {
    let line = div()
        .flex_1()
        .min_w_0()
        .text_size(px(14.))
        .text_color(rgb(MUTED));
    match preview {
        Preview::Typing(text) => {
            let selector = format!("{tag}-typing");
            line.debug_selector(move || selector)
                .text_color(rgb(ACCENT))
                .ellipsis(text)
        }
        Preview::Draft(text) => {
            let selector = format!("{tag}-draft");
            line.debug_selector(move || selector)
                .flex()
                .gap(px(4.))
                .child(div().flex_none().text_color(rgb(DANGER)).child("Черновик:"))
                .child(div().flex_1().min_w_0().ellipsis(text))
        }
        Preview::Message(text) => line.ellipsis(text),
    }
}

impl Render for Desktop {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let session = self.store.read(cx).session();
        // A selection must not outlive what it was made on: an overlay covering the chat, a sign-out,
        // or an edit of its text (D8). The rows below read the state after this.
        // The delete dialog of message mode covers the chat but keeps the marks it asks about.
        if self.blocked_apart_from_delete(cx)
            || (!self.delete_pending.is_empty() && !self.in_mode(cx))
        {
            self.drop_selection(cx);
        } else {
            self.validate_selection(cx);
        }
        if self.blocked(cx) != self.covered {
            cx.defer_in(window, |this, window, cx| {
                if this.blocked(cx) != this.covered {
                    this.place_focus(window, cx);
                }
            });
        }
        let sidebar = self.sidebar(cx);
        let pane = self.chat_pane(cx);
        let info = self.info_chat().map(|chat| {
            info_panel::render(
                &chat,
                self.info_view,
                &self.store,
                &self.chat_search,
                self.clock,
                cx,
            )
        });
        let profile = self.profile.then(|| profile::render(&self.store, cx));
        let user_card = self.user_card.then(|| user_card::render(&self.store, cx));
        let new_chat = self
            .new_chat
            .as_ref()
            .map(|dialog| new_chat::render(dialog, self.info_chat(), &self.store, cx));
        let chat_dialog = self
            .chat_dialog
            .as_ref()
            .and_then(|dialog| dialog.render(&self.store, cx));
        let status_dialog = self
            .status_dialog
            .as_ref()
            .map(|dialog| dialog.render(&self.store, cx));
        let log = self.log.as_ref().map(|view| self.log_panel(view, cx));
        let toast = self.toast_view();
        let menu = self.message_menu_view(cx);
        let reactors = self.reactors_view(cx);
        let viewer = self.viewer_view(window, cx);
        let delete = self.delete_dialog(cx);

        let root = div()
            .key_context("BlazingTelesram")
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .flex()
            .bg(rgb(BG))
            .text_color(rgb(INK))
            .text_size(px(14.))
            .on_action(cx.listener(|this, _: &Search, window, cx| {
                if !this.blocked(cx) {
                    window.focus(&this.search.focus_handle(cx));
                }
            }))
            .on_action(cx.listener(|this, _: &ToggleLog, _, cx| this.toggle_log(cx)))
            .on_action(cx.listener(|this, _: &Dismiss, window, cx| {
                this.info_action(window, cx, Desktop::dismiss)
            }))
            .on_action(cx.listener(|this, _: &ViewerPrev, _, cx| this.step_viewer(-1, cx)))
            .on_action(cx.listener(|this, _: &ViewerNext, _, cx| this.step_viewer(1, cx)))
            .on_action(cx.listener(|this, _: &CopySelection, _, cx| this.copy_selection(cx)))
            .on_action(cx.listener(|this, _: &SelectAllText, _, cx| {
                if !this.blocked(cx) {
                    this.select_all_text(cx);
                }
            }))
            .child(sidebar)
            .child(pane)
            .children(info)
            .children(profile)
            .children(user_card)
            .children(new_chat)
            .children(chat_dialog)
            .children(status_dialog)
            .children(viewer)
            .children(log)
            .children(toast)
            .children(menu)
            .children(reactors)
            .children(delete)
            .when(
                self.menu == AccountMenu::ConfirmSignOut && session == SessionState::Active,
                |d| {
                    d.child(overlay(
                        "sign-out-dialog",
                        "Выйти из аккаунта?",
                        "Сессия, локальный кэш и загруженные файлы будут удалены.",
                        vec![
                            button("cancel-sign-out", "Отмена")
                                .debug_selector(|| "cancel-sign-out".into())
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.menu = AccountMenu::Closed;
                                    cx.notify();
                                })),
                            button("confirm-sign-out", "Выйти")
                                .debug_selector(|| "confirm-sign-out".into())
                                .text_color(rgb(ACCENT))
                                .on_click(cx.listener(|this, _, _, cx| this.confirm_sign_out(cx))),
                        ],
                    ))
                },
            )
            .when(session == SessionState::Expired, |d| {
                d.child(overlay(
                    "session-expired",
                    "Сессия истекла",
                    "Выйдите и войдите снова, чтобы продолжить чтение.",
                    vec![
                        button("expired-sign-out", "Выйти")
                            .debug_selector(|| "expired-sign-out".into())
                            .on_click(cx.listener(|this, _, _, cx| this.confirm_sign_out(cx))),
                    ],
                ))
            })
            .when(session == SessionState::SignedOut, |d| {
                d.child(overlay(
                    "signed-out",
                    "Вы вышли из аккаунта",
                    "Данные сессии удалены.",
                    vec![],
                ))
            });
        // A window the compositor does not decorate gets a title bar and resize bands (D6).
        crate::window_chrome::frame(window, crate::WINDOW_TITLE, root)
    }
}

impl Desktop {
    fn log_panel(&self, view: &LogView, cx: &mut Context<Self>) -> Div {
        let count = view.lines.len();
        div()
            .debug_selector(|| "log-view".into())
            .absolute()
            .size_full()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x000000aa))
            .child(
                div()
                    .w(relative(0.9))
                    .h(relative(0.85))
                    .p(px(16.))
                    .rounded(px(12.))
                    .bg(rgb(PANEL))
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                div()
                                    .flex_1()
                                    .text_size(px(17.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .child("Журнал"),
                            )
                            .child(
                                div()
                                    .text_color(rgb(MUTED))
                                    .text_size(px(12.))
                                    .child(format!("{count} записей")),
                            )
                            .child(
                                button("log-copy", "Копировать")
                                    .debug_selector(|| "log-copy".into())
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if let Some(text) = this.log_text() {
                                            cx.write_to_clipboard(ClipboardItem::new_string(text));
                                        }
                                    })),
                            )
                            .child(
                                button("log-close", "Закрыть")
                                    .debug_selector(|| "log-close".into())
                                    .on_click(cx.listener(|this, _, _, cx| this.toggle_log(cx))),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .p(px(8.))
                            .rounded(px(8.))
                            .bg(rgb(BG))
                            .font_family(log_font_family(cx))
                            .map(|mut view| {
                                view.text_style()
                                    .get_or_insert_with(Default::default)
                                    .font_fallbacks = log_font_fallbacks();
                                view
                            })
                            .text_size(px(12.))
                            .child(
                                uniform_list(
                                    "log-lines",
                                    count,
                                    cx.processor(|this, range: Range<usize>, _, _| {
                                        let Some(view) = this.log.as_ref() else {
                                            return Vec::new();
                                        };
                                        range
                                            .filter_map(|ix| view.lines.get(ix))
                                            .map(|line| {
                                                let color = match line.level {
                                                    tracing::Level::ERROR => LOG_ERROR,
                                                    tracing::Level::WARN => LOG_WARN,
                                                    tracing::Level::INFO => INK,
                                                    _ => MUTED,
                                                };
                                                div()
                                                    .text_color(rgb(color))
                                                    .ellipsis(log_line(line, this.clock))
                                            })
                                            .collect()
                                    }),
                                )
                                .track_scroll(view.scroll.clone())
                                .size_full(),
                            ),
                    ),
            )
    }
}

/// One record as shown and copied: `HH:MM:SS.mmm LEVEL target message fields`.
fn log_line(line: &LogLine, clock: Clock) -> String {
    format!(
        "{} {:<5} {} {}",
        log_time(line.time_us, clock),
        line.level,
        line.target,
        line.text
    )
}

/// Full-window modal that blocks everything beneath it.
pub(crate) fn overlay(
    selector: &'static str,
    title: impl Into<SharedString>,
    text: impl Into<SharedString>,
    actions: Vec<Stateful<Div>>,
) -> Div {
    div()
        .debug_selector(move || selector.into())
        .absolute()
        .size_full()
        .occlude()
        .flex()
        .items_center()
        .justify_center()
        .bg(rgba(0x000000aa))
        .child(
            div()
                .w(px(380.))
                .p(px(20.))
                .rounded(px(12.))
                .bg(rgb(PANEL))
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(
                    div()
                        .text_size(px(17.))
                        .font_weight(FontWeight::MEDIUM)
                        .child(title.into()),
                )
                .child(div().text_color(rgb(MUTED)).child(text.into()))
                .child(div().flex().justify_end().gap(px(8.)).children(actions)),
        )
}

/// The monospace family of the log view and the families to use when it is missing, per platform
/// family (design D6): the system's own coding font first.
fn log_font_for(family: Family) -> (&'static str, &'static [&'static str]) {
    match family {
        Family::Mac => ("Menlo", &[]),
        Family::Windows => ("Consolas", &["Courier New"]),
        Family::Linux => (
            "DejaVu Sans Mono",
            &["Liberation Mono", "Noto Sans Mono", "Ubuntu Mono"],
        ),
    }
}

/// The first of `first` and `rest` that is among the `installed` family names, else `first`.
fn first_installed(
    first: &'static str,
    rest: &[&'static str],
    installed: &[String],
) -> &'static str {
    std::iter::once(first)
        .chain(rest.iter().copied())
        .find(|name| installed.iter().any(|f| f == name))
        .unwrap_or(first)
}

/// The family the log view asks for. gpui 0.2.2 honours `FontFallbacks` on macOS and Windows but
/// not on Linux (its text system there only looks the one family up), so on Linux the first
/// installed family of the list is chosen here, once: the installed fonts do not change while the
/// app runs. None of them installed leaves the first, and gpui's own stack decides.
fn log_font_family(cx: &App) -> SharedString {
    let (first, rest) = log_font_for(CURRENT);
    if CURRENT != Family::Linux {
        return first.into();
    }
    static PICKED: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();
    let picked =
        PICKED.get_or_init(|| first_installed(first, rest, &cx.text_system().all_font_names()));
    (*picked).into()
}

/// The fallbacks handed to gpui: only where it honours them (Windows).
fn log_font_fallbacks() -> Option<FontFallbacks> {
    let (_, rest) = log_font_for(CURRENT);
    (CURRENT == Family::Windows)
        .then(|| FontFallbacks::from_fonts(rest.iter().map(|f| f.to_string()).collect()))
}

#[cfg(test)]
mod log_font_tests {
    use super::{first_installed, log_font_fallbacks, log_font_for};
    use crate::keys::{CURRENT, Family};

    #[test]
    fn each_family_has_its_coding_font_and_macos_keeps_menlo_alone() {
        assert_eq!(log_font_for(Family::Mac), ("Menlo", &[][..]));
        assert_eq!(
            log_font_for(Family::Windows),
            ("Consolas", &["Courier New"][..])
        );
        assert_eq!(
            log_font_for(Family::Linux),
            (
                "DejaVu Sans Mono",
                &["Liberation Mono", "Noto Sans Mono", "Ubuntu Mono"][..]
            )
        );
    }

    #[test]
    fn the_log_view_uses_the_current_platforms_family() {
        let expected = if cfg!(target_os = "macos") {
            "Menlo"
        } else if cfg!(windows) {
            "Consolas"
        } else {
            "DejaVu Sans Mono"
        };
        assert_eq!(log_font_for(CURRENT).0, expected);
        // Only Windows hands fallbacks to gpui; Linux picks an installed family itself.
        assert_eq!(log_font_fallbacks().is_some(), cfg!(windows));
    }

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn the_first_installed_family_of_the_list_wins() {
        let (first, rest) = log_font_for(Family::Linux);
        let all = names(&[
            "Noto Sans",
            "Ubuntu Mono",
            "Liberation Mono",
            "DejaVu Sans Mono",
        ]);
        assert_eq!(first_installed(first, rest, &all), "DejaVu Sans Mono");
        let no_dejavu = names(&["Noto Sans", "Ubuntu Mono", "Liberation Mono"]);
        assert_eq!(first_installed(first, rest, &no_dejavu), "Liberation Mono");
        let only_ubuntu = names(&["Noto Sans", "Ubuntu Mono"]);
        assert_eq!(first_installed(first, rest, &only_ubuntu), "Ubuntu Mono");
    }

    #[test]
    fn with_none_installed_the_first_is_kept_for_gpuis_own_stack() {
        let (first, rest) = log_font_for(Family::Linux);
        assert_eq!(first_installed(first, rest, &names(&["Noto Sans"])), first);
        assert_eq!(first_installed(first, rest, &[]), first);
    }
}
