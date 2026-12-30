//! Chat info panel: people, search and content lists of the open chat, right of the chat pane.
//!
//! The members view follows the store's `MembersState` (`body`); the rows are built on demand
//! for the visible range, because a list may hold a thousand people. Only users are listed: the server's
//! `groups` and `departments` entries have no modelled shape (design D6) and the panel never invents them.

use crate::chat_dialog::leave_word;
use crate::desktop::Desktop;
use crate::format::Clock;
use crate::input::TextInput;
use crate::new_chat::{Candidate, Mode};
use crate::search_results::{self, StatusLine};
use crate::store::{ChatStore, MembersState, SearchStatus, UserCardSeed};
use crate::theme::*;
use crate::widgets::{Ellipsis, avatar, button};
use bt_chat_core::model::{
    ChangeOutcome, ChatChange, ChatId, ChatKind, ConnectionState, MediaTab, Member, MemberRole,
    SearchFailure,
};
use gpui::{prelude::*, *};
use std::ops::Range;

pub const WIDTH: f32 = 320.;
const ROW_HEIGHT: f32 = 52.;
pub(crate) const MEDIA_TITLE: &str = "Медиа, файлы и ссылки";
pub(crate) const IMPORTANT_TITLE: &str = "Важные сообщения";
/// The header holds the 56 px avatar (design D1) with 8 px above and below.
const HEADER_HEIGHT: f32 = 72.;

/// What the panel shows below its header.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Body {
    /// The request is on its way, or has not been made yet: never an empty list.
    Loading,
    /// The client was offline when the panel was opened.
    Offline,
    /// The request failed; the text is the reason (for a refused list it says the list is not available
    /// to this account).
    Failed(String),
    /// `shown` people are listed; `partial` is set when the paging bound was reached and more may exist.
    Ready { shown: usize, partial: bool },
}

/// What the panel shows for the list `state` while the client is in `connection`. A loaded list is shown
/// only while the client is online: a list that is on screen when the connection drops, or that arrives
/// after it dropped, gives way to the offline notice instead of being presented as current.
pub fn body(state: Option<&MembersState>, connection: ConnectionState) -> Body {
    match state {
        None | Some(MembersState::Loading) => Body::Loading,
        Some(MembersState::Failed { offline: true, .. }) => Body::Offline,
        Some(MembersState::Failed { reason, .. }) => Body::Failed(reason.clone()),
        Some(MembersState::Ready(_)) if connection != ConnectionState::Online => Body::Offline,
        Some(MembersState::Ready(members)) => Body::Ready {
            shown: members.users.len(),
            partial: members.partial,
        },
    }
}

/// The line over the list: the count, or, for a bounded list, how many are shown and that more may exist.
pub fn count_text(shown: usize, partial: bool) -> String {
    if partial {
        format!("Показано участников: {shown}. Список может быть неполным")
    } else {
        format!("Участников: {shown}")
    }
}

/// Which view of the panel is open, below its shared header.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InfoView {
    #[default]
    Root,
    Members,
    Search,
    Media(MediaTab),
    Important,
}

/// One navigation row of the first view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RootRow {
    /// «Участники»; `count` is the number to show beside it, when there is one.
    Members {
        count: Option<String>,
    },
    Search {
        channel: bool,
    },
    Media,
    Important,
}

/// The number beside the row «Участники»: the people of a loaded list while the client is online, followed
/// by «+» when the list may be incomplete; nothing while the list is loading, failed or unavailable offline.
pub fn members_count_text(
    state: Option<&MembersState>,
    connection: ConnectionState,
) -> Option<String> {
    match state {
        Some(MembersState::Ready(members)) if connection == ConnectionState::Online => {
            let more = if members.partial { "+" } else { "" };
            Some(format!("{}{more}", members.users.len()))
        }
        _ => None,
    }
}

/// Navigation follows the partner row in a private chat.
/// A row is shown in every state of the list, because it is how the user reaches that state.
pub fn root_rows(
    kind: ChatKind,
    state: Option<&MembersState>,
    connection: ConnectionState,
) -> Vec<RootRow> {
    let search = RootRow::Search {
        channel: kind == ChatKind::Channel,
    };
    let members = || RootRow::Members {
        count: members_count_text(state, connection),
    };
    match kind {
        ChatKind::Private => vec![search, RootRow::Media, RootRow::Important],
        ChatKind::Group => vec![members(), search, RootRow::Media, RootRow::Important],
        ChatKind::Channel => vec![members(), search, RootRow::Media],
    }
}

fn notice(selector: &'static str, text: impl Into<SharedString>) -> Div {
    div()
        .debug_selector(move || selector.into())
        .px(px(16.))
        .py(px(10.))
        .text_color(rgb(MUTED))
        .child(text.into())
}

fn retry(cx: &mut Context<Desktop>) -> Stateful<Div> {
    button("info-retry", "Повторить")
        .debug_selector(|| "info-retry".into())
        .on_click(cx.listener(|this, _, _, cx| this.reload_info(cx)))
}

/// One person: avatar (or initials) and name, which together open the person's card, the administrator
/// marker for the admin role only and "Написать" (which starts the private chat flow) on every row but
/// the current user's. A click on "Написать" does only that: it does not reach the card.
/// Debug selectors: `member-<guid>`, `member-<guid>-avatar`, `member-<guid>-name`, `member-<guid>-admin`,
/// `member-<guid>-write`.
fn member_row(store: &ChatStore, member: &Member, cx: &Context<Desktop>) -> Div {
    let tag = format!("member-{}", member.user.0);
    let name = member.name.clone().unwrap_or_else(|| "Без имени".into());
    let admin = member.role == MemberRole::Admin;
    let admin_tag = format!("{tag}-admin");
    let write_tag = format!("{tag}-write");
    let row_tag = tag.clone();
    let name_tag = format!("{tag}-name");
    let open_tag = format!("{tag}-open");
    let person = Candidate {
        user: member.user.clone(),
        name: name.clone(),
        avatar: member.avatar.clone(),
    };
    let seed = UserCardSeed {
        user: member.user.clone(),
        name: member.name.clone(),
        avatar: member.avatar.clone(),
    };
    div()
        .debug_selector(move || row_tag)
        .h(px(ROW_HEIGHT))
        .w_full()
        .px(px(16.))
        .flex()
        .items_center()
        .gap(px(12.))
        .child(
            div()
                .id(SharedString::from(open_tag))
                .h_full()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(12.))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| this.open_user_card(seed.clone(), cx)))
                .child(avatar(
                    store,
                    member.avatar.as_ref(),
                    &member.user.0,
                    &name,
                    36.,
                    format!("{tag}-avatar"),
                ))
                .child(
                    div()
                        .debug_selector(move || name_tag)
                        .flex_1()
                        .min_w_0()
                        .ellipsis(name),
                ),
        )
        .when(admin, |row| {
            row.child(
                div()
                    .debug_selector(move || admin_tag)
                    .flex_none()
                    .px(px(8.))
                    .py(px(2.))
                    .rounded_full()
                    .bg(rgb(FIELD))
                    .text_size(px(12.))
                    .text_color(rgb(ACCENT))
                    .child("админ"),
            )
        })
        .when(!member.me, |row| {
            row.child(
                button(SharedString::from(write_tag.clone()), "Написать")
                    .debug_selector(move || write_tag)
                    .flex_none()
                    .px(px(8.))
                    .py(px(3.))
                    .text_size(px(12.))
                    .text_color(rgb(ACCENT))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.open_new_chat(Mode::Private, Some(person.clone()), cx)
                    })),
            )
        })
}

/// The rows of `range` of the loaded list of `chat`; nothing while there is no list.
fn rows(store: &ChatStore, chat: &ChatId, range: Range<usize>, cx: &Context<Desktop>) -> Vec<Div> {
    let Some(MembersState::Ready(members)) = store.members_state(chat) else {
        return Vec::new();
    };
    range
        .filter_map(|ix| members.users.get(ix))
        .map(|member| member_row(store, member, cx))
        .collect()
}

/// The list view's body for `body`; the rows are the loaded list of `chat`.
fn list(chat: &ChatId, body: Body, cx: &mut Context<Desktop>) -> AnyElement {
    match body {
        Body::Loading => notice("info-loading", "Загрузка участников…").into_any_element(),
        Body::Offline => div()
            .flex()
            .flex_col()
            .items_start()
            .child(notice(
                "info-offline",
                "Список участников недоступен без сети",
            ))
            .child(div().px(px(16.)).child(retry(cx)))
            .into_any_element(),
        Body::Failed(reason) => div()
            .flex()
            .flex_col()
            .items_start()
            .child(notice("info-error", "Не удалось загрузить участников"))
            .child(
                div()
                    .debug_selector(|| "info-error-reason".into())
                    .px(px(16.))
                    .pb(px(10.))
                    .text_size(px(13.))
                    .text_color(rgb(MUTED))
                    .child(reason),
            )
            .child(div().px(px(16.)).child(retry(cx)))
            .into_any_element(),
        Body::Ready { shown, partial } => {
            let chat = chat.clone();
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .child(
                    notice(
                        if partial {
                            "info-partial"
                        } else {
                            "info-count"
                        },
                        count_text(shown, partial),
                    )
                    .flex_none()
                    .text_size(px(13.)),
                )
                .when(shown == 0, |d| {
                    d.child(notice("info-empty", "Нет данных об участниках"))
                })
                .when(shown > 0, |d| {
                    d.child(
                        div()
                            .debug_selector(|| "info-members".into())
                            .flex_1()
                            .min_h_0()
                            .child(
                                uniform_list(
                                    "info-members",
                                    shown,
                                    cx.processor(move |this, range: Range<usize>, _, cx| {
                                        rows(this.store.read(cx), &chat, range, cx)
                                    }),
                                )
                                .size_full(),
                            ),
                    )
                })
                .into_any_element()
        }
    }
}

/// One line of the first view: the label at the left, the count (when there is one) and «›» at the right.
fn root_row(row: RootRow, cx: &mut Context<Desktop>) -> Stateful<Div> {
    let (id, label, count, view) = match row {
        RootRow::Members { count } => ("info-row-members", "Участники", count, InfoView::Members),
        RootRow::Search { channel } => (
            "info-row-search",
            if channel {
                "Поиск в канале"
            } else {
                "Поиск в чате"
            },
            None,
            InfoView::Search,
        ),
        RootRow::Media => (
            "info-row-media",
            MEDIA_TITLE,
            None,
            InfoView::Media(MediaTab::Files),
        ),
        RootRow::Important => (
            "info-row-important",
            IMPORTANT_TITLE,
            None,
            InfoView::Important,
        ),
    };
    navigation_row(id, label, count).on_click(cx.listener(move |this, _, window, cx| {
        this.set_info_view(view, cx);
        if view == InfoView::Search {
            window.focus(&this.chat_search.focus_handle(cx));
        }
    }))
}

/// The panel and the user card offer the same navigation rows for chat content.
pub(crate) fn navigation_row(
    id: &'static str,
    label: &'static str,
    count: Option<String>,
) -> Stateful<Div> {
    div()
        .id(id)
        .debug_selector(move || id.into())
        .h(px(ROW_HEIGHT))
        .flex_none()
        .px(px(16.))
        .flex()
        .items_center()
        .gap(px(8.))
        .cursor_pointer()
        .hover(|s| s.bg(rgb(ROW_HOVER)))
        .child(div().flex_1().child(label))
        .when_some(count, |d, count| {
            d.child(
                div()
                    .debug_selector(|| "info-row-members-count".into())
                    .text_color(rgb(MUTED))
                    .child(count),
            )
        })
        .child(div().text_color(rgb(MUTED)).child("›"))
}

/// What the user is told of the answer to a change; an accepted one shows in the panel itself.
pub fn change_notice(change: &ChatChange, outcome: &ChangeOutcome) -> Option<String> {
    let what = match change {
        ChatChange::Muted(_) => "Звук чата",
        ChatChange::Info { .. } => "Настройки чата",
        ChatChange::Leave => "Выход из чата",
    };
    match outcome {
        ChangeOutcome::Accepted => None,
        ChangeOutcome::Refused(reason) => Some(format!("{what}: не выполнено. {reason}")),
        ChangeOutcome::Unknown => Some(format!("{what}: результат неизвестен, ответ не получен")),
    }
}

/// A control that changes the chat, dimmed and inert while `enabled` is false.
fn tile(
    id: &'static str,
    label: &'static str,
    enabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .debug_selector(move || id.into())
        .flex_1()
        .min_w_0()
        .py(px(8.))
        .rounded(px(10.))
        .bg(rgb(FIELD))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .child(label)
        .map(|d| {
            if enabled {
                d.cursor_pointer()
                    .hover(|s| s.bg(rgb(ROW_HOVER)))
                    .on_click(on_click)
            } else {
                d.opacity(0.5)
            }
        })
}

/// The controls of `chat` over the navigation rows of the first view: the sound for every chat, the others
/// where the server gives the right.
fn tiles(store: &ChatStore, chat: &ChatId, cx: &Context<Desktop>) -> Option<Div> {
    let entry = store.chat(chat)?;
    let (muted, enabled) = (entry.muted, store.can_change(chat));
    let target = chat.clone();
    let sound = tile(
        "info-tile-sound",
        "Звук",
        enabled,
        cx.listener(move |this, _, _, cx| {
            let (chat, change) = (target.clone(), ChatChange::Muted(!muted));
            this.store
                .update(cx, |store, cx| store.change_chat(chat, change, cx))
        }),
    )
    .child(
        div()
            .text_size(px(12.))
            .text_color(rgb(MUTED))
            .child(if muted {
                "выключен"
            } else {
                "включён"
            }),
    );
    let target = chat.clone();
    let settings = entry.rights.edit.then(|| {
        tile(
            "info-tile-settings",
            "Настройки",
            enabled,
            cx.listener(move |this, _, _, cx| this.open_chat_settings(&target, cx)),
        )
    });
    let target = chat.clone();
    let leave = entry.rights.leave.then(|| {
        tile(
            "info-tile-leave",
            leave_word(entry.kind),
            enabled,
            cx.listener(move |this, _, _, cx| this.ask_to_leave(target.clone(), cx)),
        )
    });
    Some(
        div()
            .flex_none()
            .p(px(12.))
            .flex()
            .gap(px(8.))
            .child(sound)
            .children(settings)
            .children(leave),
    )
}

fn search(
    store: &Entity<ChatStore>,
    field: Option<&Entity<TextInput>>,
    clock: Clock,
    cx: &mut Context<Desktop>,
) -> Div {
    let store = store.read(cx);
    let state = store.in_chat_search_state();
    let status = if store.connection() != ConnectionState::Online {
        Some(SearchStatus::Failed(SearchFailure::Offline))
    } else {
        state.map(|s| s.status)
    };
    let message = match status {
        Some(SearchStatus::Failed(SearchFailure::Offline)) => {
            Some(notice("chat-search-offline", "Нет соединения"))
        }
        Some(SearchStatus::Failed(SearchFailure::Failed)) => Some(
            div()
                .flex()
                .flex_col()
                .items_start()
                .child(notice("chat-search-error", StatusLine::Failed.text()))
                .child(
                    div().px(px(16.)).child(
                        button("chat-search-retry", "Повторить")
                            .debug_selector(|| "chat-search-retry".into())
                            .on_click(cx.listener(|this, _, _, cx| this.run_chat_search(cx))),
                    ),
                ),
        ),
        Some(SearchStatus::Loading) => {
            Some(notice("chat-search-loading", StatusLine::Loading.text()))
        }
        Some(SearchStatus::Ready) if state.is_some_and(|s| s.hits.is_empty()) => {
            Some(if field.is_some() {
                notice("chat-search-empty", "Ничего не найдено")
            } else {
                notice("important-empty", "В этом чате нет важных сообщений")
            })
        }
        _ => None,
    };
    let (selector, heading) = match field {
        Some(field) => (
            "chat-search",
            div()
                .debug_selector(|| "chat-search-field".into())
                .flex_none()
                .m(px(12.))
                .px(px(12.))
                .py(px(7.))
                .rounded(px(20.))
                .bg(rgb(FIELD))
                .key_context("Search")
                .child(field.clone()),
        ),
        None => (
            "important-list",
            div()
                .flex_none()
                .px(px(16.))
                .py(px(12.))
                .font_weight(FontWeight::MEDIUM)
                .child(IMPORTANT_TITLE),
        ),
    };
    div()
        .debug_selector(move || selector.into())
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .child(heading)
        .children(message)
        .when_some(state, |d, state| {
            d.when(state.full, |d| {
                d.child(notice("chat-search-more", "Показаны первые 100").flex_none())
            })
            .child(
                div()
                    .id("chat-search-results")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children(
                        state
                            .hits
                            .iter()
                            .map(|hit| search_results::chat_hit(hit, clock)),
                    ),
            )
        })
}

/// A round header control with a text glyph: `id` is also its debug selector.
fn header_control(id: &'static str, glyph: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .debug_selector(move || id.into())
        .size(px(32.))
        .flex_none()
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .text_color(rgb(MUTED))
        .cursor_pointer()
        .hover(|s| s.bg(rgb(ROW_HOVER)))
        .child(glyph)
}

/// The panel of `chat` in `view`. A private chat shows its partner above the navigation rows.
/// Debug selectors: `info-panel`, `info-avatar` (with `-image` or `-initials`), `info-title`, `info-back`,
/// `info-close`, `info-tile-sound`, `info-tile-settings`, `info-tile-leave`, `info-row-members`, `info-row-members-count`, `info-loading`, `info-offline`,
/// `info-error`, `info-error-reason`, `info-retry`, `info-count`, `info-partial`, `info-empty`, `info-members`.
pub fn render(
    chat: &ChatId,
    view: InfoView,
    store: &Entity<ChatStore>,
    field: &Entity<TextInput>,
    clock: Clock,
    cx: &mut Context<Desktop>,
) -> Div {
    let (header_avatar, title, kind, chat_kind) = {
        let state = store.read(cx);
        let summary = state.chat(chat);
        let title = summary.map_or_else(|| "Чат".to_string(), |c| c.title.clone());
        let kind = summary.map_or("", |c| match c.kind {
            ChatKind::Private => "Личный чат",
            ChatKind::Group => "Группа",
            ChatKind::Channel => "Канал",
        });
        let header_avatar = avatar(
            state,
            summary.and_then(|c| c.avatar.as_ref()),
            &chat.0,
            &title,
            56.,
            "info-avatar".into(),
        );
        (header_avatar, title, kind, summary.map(|c| c.kind))
    };
    let content = match (view, chat_kind) {
        (InfoView::Search, _) => search(store, Some(field), clock, cx).into_any_element(),
        (InfoView::Important, _) => search(store, None, clock, cx).into_any_element(),
        (InfoView::Media(tab), _) => {
            crate::media_view::render(chat, tab, store, clock, cx).into_any_element()
        }
        (InfoView::Root, Some(kind)) => {
            let state = store.read(cx);
            let members = state.members_state(chat);
            let navigation = root_rows(kind, members, state.connection());
            let partner = if kind == ChatKind::Private {
                Some(match body(members, state.connection()) {
                    Body::Ready { shown: 0, .. } => {
                        notice("info-empty", "Нет данных об участниках").into_any_element()
                    }
                    Body::Ready { shown, .. } => div()
                        .debug_selector(|| "info-members".into())
                        .children(rows(state, chat, 0..shown, cx))
                        .into_any_element(),
                    other => list(chat, other, cx),
                })
            } else {
                None
            };
            div()
                .id("info-root")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .children(tiles(store.read(cx), chat, cx))
                .children(partner)
                .children(navigation.into_iter().map(|row| root_row(row, cx)))
                .into_any_element()
        }
        _ => {
            let state = store.read(cx);
            list(
                chat,
                body(state.members_state(chat), state.connection()),
                cx,
            )
        }
    };
    let show_back = view != InfoView::Root;
    div()
        .debug_selector(|| "info-panel".into())
        .w(px(WIDTH))
        .flex_none()
        .h_full()
        .flex()
        .flex_col()
        .bg(rgb(PANEL))
        .border_l_1()
        .border_color(rgb(DIVIDER))
        .child(
            div()
                .h(px(HEADER_HEIGHT))
                .flex_none()
                .px(px(16.))
                .flex()
                .items_center()
                .gap(px(8.))
                .border_b_1()
                .border_color(rgb(DIVIDER))
                .children(show_back.then(|| {
                    header_control("info-back", "‹").on_click(cx.listener(|this, _, window, cx| {
                        this.info_action(window, cx, |this, cx| {
                            this.set_info_view(InfoView::Root, cx)
                        })
                    }))
                }))
                .child(header_avatar)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .debug_selector(|| "info-title".into())
                                .font_weight(FontWeight::MEDIUM)
                                .ellipsis(title),
                        )
                        .child(div().text_size(px(13.)).text_color(rgb(MUTED)).child(kind)),
                )
                .child(header_control("info-close", "✕").on_click(cx.listener(
                    |this, _, window, cx| this.info_action(window, cx, Desktop::close_info),
                ))),
        )
        .child(content)
}
