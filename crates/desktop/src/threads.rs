//! The thread list of the sidebar and the parts of the thread view that a chat has not.
//!
//! What the list shows is a pure function of the store's `ThreadsState`, the query and the filter
//! (`list_body`, `row_text`); the rows are built on demand for the visible range. The view itself is the
//! chat pane with a thread's messages in the timeline (they are the store's timeline under the thread's id),
//! a header and the parent message above the replies. Nothing here sends anything but the requests that
//! read: the list and the thread.

use crate::desktop::Desktop;
use crate::format::{Clock, chat_time, one_line, replies_label};
use crate::store::{ChatStore, ThreadsState};
use crate::theme::*;
use crate::widgets::{Ellipsis, button};
use bt_chat_core::model::{ConnectionState, ThreadFilter, ThreadId, ThreadSummary};
use gpui::{prelude::*, *};
use std::ops::Range;

const ROW_HEIGHT: f32 = 76.;
/// The tallest the parent message may grow before it scrolls inside its own block.
const PARENT_MAX_HEIGHT: f32 = 180.;

/// What the list shows in place of rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ListBody {
    /// No list has arrived yet and none failed.
    Loading,
    /// The first load failed and there is nothing to show; the retry asks again.
    Failed,
    /// The account has no thread at all.
    Empty,
    /// The «Непрочитанные» filter is on and no thread has unread replies.
    UnreadEmpty,
    /// The query matches no thread.
    NoMatch,
    /// `shown` rows are listed.
    Rows,
}

/// What the list shows when `shown` rows of `state` pass the filter and the query `query`.
pub(crate) fn list_body(state: &ThreadsState, shown: usize, query: &str) -> ListBody {
    if shown > 0 {
        ListBody::Rows
    } else if state.error && state.rows.is_empty() {
        ListBody::Failed
    } else if !state.loaded {
        ListBody::Loading
    } else if state.rows.is_empty() {
        ListBody::Empty
    } else if !query.trim().is_empty() {
        ListBody::NoMatch
    } else {
        ListBody::UnreadEmpty
    }
}

/// The texts of one row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RowText {
    /// The parent chat's name.
    pub chat: String,
    /// The time of the newest reply.
    pub time: String,
    /// The parent message's author, when the parent is known and has one.
    pub author: Option<String>,
    /// The parent message on one line; a placeholder while the parent is unknown.
    pub text: String,
    /// «3 ответа».
    pub replies: String,
}

pub(crate) fn row_text(row: &ThreadSummary, clock: Clock) -> RowText {
    let (author, text) = match &row.parent {
        Some(parent) => (
            parent.author_name.clone(),
            one_line(&parent.body.preview_text()),
        ),
        None => (None, "Сообщение недоступно".to_string()),
    };
    RowText {
        chat: row.parent_chat_title.clone(),
        time: chat_time(row.last_ts, clock),
        author,
        text,
        replies: replies_label(row.replies),
    }
}

/// The header of an open thread, from the parent chat's name and the reply count: «Тред · <parent chat> ·
/// N ответов»; just «Тред» while neither the list nor the parent message tells them.
pub(crate) fn header_title(known: Option<(&str, u32)>) -> String {
    match known {
        Some((chat, replies)) => format!("Тред · {chat} · {}", replies_label(replies)),
        None => "Тред".to_string(),
    }
}

/// What a loaded thread with no message to show says in the main area, as `(debug selector, text)`.
/// `start_known` is the timeline's `reached_start`: the server (or the cache of its answer) said the
/// thread begins here, so the empty page is the whole thread. An empty page that does not say so is
/// only an unread cache: offline the thread is «unavailable» (whatever its row counts, the list may
/// be older than the thread), while connecting its page is still to come.
pub(crate) fn empty_notice(
    start_known: bool,
    connection: ConnectionState,
) -> (&'static str, &'static str) {
    match (start_known, connection) {
        (true, _) => ("timeline-empty", "Ответов пока нет"),
        (false, ConnectionState::Offline) => ("thread-unavailable", "Ответы недоступны без сети"),
        (false, _) => ("timeline-loading-initial", "Загрузка сообщений…"),
    }
}

/// The failure of an open thread's newest page with its retry, above the replies that are known.
/// Debug selectors: `thread-load-error`, `thread-load-retry`.
pub(crate) fn load_error(cx: &mut Context<Desktop>) -> Div {
    div()
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(12.))
        .py(px(8.))
        .debug_selector(|| "thread-load-error".into())
        .child("Не удалось загрузить ответы")
        .child(
            button("thread-load-retry", "Повторить")
                .debug_selector(|| "thread-load-retry".into())
                .on_click(cx.listener(|this, _, _, cx| {
                    this.store.update(cx, |store, cx| store.reload_thread(cx))
                })),
        )
}

/// The sidebar entry «Треды» with the number of unread replies, muted threads not counted;
/// no number at zero. Debug selectors: `sidebar-threads`, `sidebar-threads-badge`.
pub(crate) fn entry(unread: u32, cx: &mut Context<Desktop>) -> Stateful<Div> {
    div()
        .id("sidebar-threads")
        .debug_selector(|| "sidebar-threads".into())
        .flex_none()
        .mx(px(8.))
        .mb(px(4.))
        .px(px(12.))
        .py(px(8.))
        .rounded(px(8.))
        .flex()
        .items_center()
        .gap(px(8.))
        .cursor_pointer()
        .hover(|s| s.bg(rgb(ROW_HOVER)))
        .child(div().flex_1().child("Треды"))
        .when(unread > 0, |d| {
            d.child(
                div()
                    .debug_selector(|| "sidebar-threads-badge".into())
                    .flex_none()
                    .min_w(px(20.))
                    .h(px(20.))
                    .px(px(6.))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(rgb(BADGE))
                    .text_size(px(12.))
                    .child(unread.to_string()),
            )
        })
        .on_click(cx.listener(|this, _, _, cx| this.open_threads(cx)))
}

/// The row that replaces the filter pills while the list is shown: back, the title and the unread filter.
/// Debug selectors: `threads-back`, `threads-filter-unread`.
pub(crate) fn list_header(filter: ThreadFilter, cx: &mut Context<Desktop>) -> Div {
    let active = filter == ThreadFilter::Unread;
    div()
        .flex_none()
        .px(px(8.))
        .pb(px(6.))
        .flex()
        .items_center()
        .gap(px(8.))
        .child(
            div()
                .id("threads-back")
                .debug_selector(|| "threads-back".into())
                .size(px(32.))
                .flex_none()
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(18.))
                .text_color(rgb(MUTED))
                .cursor_pointer()
                .hover(|s| s.bg(rgb(ROW_HOVER)))
                .child("←")
                .on_click(cx.listener(|this, _, _, cx| this.close_threads(cx))),
        )
        .child(
            div()
                .flex_1()
                .font_weight(FontWeight::MEDIUM)
                .child("Треды"),
        )
        .child(
            div()
                .id("threads-filter-unread")
                .debug_selector(|| "threads-filter-unread".into())
                .px(px(10.))
                .py(px(4.))
                .rounded_full()
                .text_size(px(13.))
                .cursor_pointer()
                .when(active, |d| d.bg(rgb(ROW_SELECTED)).text_color(rgb(INK)))
                .when(!active, |d| {
                    d.text_color(rgb(MUTED)).hover(|s| s.bg(rgb(ROW_HOVER)))
                })
                .child("Непрочитанные")
                .on_click(cx.listener(|this, _, _, cx| this.toggle_thread_filter(cx))),
        )
}

fn notice(selector: &'static str, text: &'static str) -> Div {
    div()
        .debug_selector(move || selector.into())
        .flex()
        .justify_center()
        .pt(px(40.))
        .px(px(16.))
        .text_color(rgb(MUTED))
        .child(text)
}

/// The list below `list_header`: the rows of `store`'s thread list that pass `query` and `filter`, or the
/// state that stands in for them. Debug selectors: `threads-list` (the rows), `threads-loading`,
/// `threads-error`, `threads-retry`, `threads-empty`, `threads-unread-empty`, `threads-no-match`,
/// and per row `thread-row-<n>`, `thread-row-<n>-unread` (`n` counts the shown rows from 0).
pub(crate) fn list(
    store: &Entity<ChatStore>,
    query: &str,
    filter: ThreadFilter,
    clock: Clock,
    cx: &mut Context<Desktop>,
) -> AnyElement {
    let state = store.read(cx).threads();
    let ids: Vec<ThreadId> = state
        .visible(query, filter)
        .into_iter()
        .map(|row| row.id.clone())
        .collect();
    match list_body(state, ids.len(), query) {
        ListBody::Loading => notice("threads-loading", "Загрузка тредов…").into_any_element(),
        ListBody::Failed => div()
            .flex()
            .flex_col()
            .items_center()
            .child(notice("threads-error", "Не удалось загрузить треды"))
            .child(
                div().pt(px(12.)).child(
                    button("threads-retry", "Повторить")
                        .debug_selector(|| "threads-retry".into())
                        .on_click(cx.listener(|this, _, _, cx| this.retry_threads(cx))),
                ),
            )
            .into_any_element(),
        ListBody::Empty => notice("threads-empty", "У вас пока нет тредов").into_any_element(),
        ListBody::UnreadEmpty => {
            notice("threads-unread-empty", "Нет непрочитанных тредов").into_any_element()
        }
        ListBody::NoMatch => notice("threads-no-match", "Ничего не найдено").into_any_element(),
        ListBody::Rows => {
            let count = ids.len();
            div()
                .debug_selector(|| "threads-list".into())
                .flex_1()
                .min_h_0()
                .child(
                    uniform_list(
                        "threads-list",
                        count,
                        cx.processor(move |this, range: Range<usize>, _, cx| {
                            let selected = this.store.read(cx).selected_thread().cloned();
                            range
                                .filter_map(|ix| {
                                    let wanted = ids.get(ix)?;
                                    let row = this
                                        .store
                                        .read(cx)
                                        .threads()
                                        .rows
                                        .iter()
                                        .find(|row| row.id == *wanted)
                                        .cloned()?;
                                    let open = selected.as_ref() == Some(&row.id);
                                    Some(row_view(&row, ix, open, clock, cx))
                                })
                                .collect::<Vec<_>>()
                        }),
                    )
                    .size_full(),
                )
                .into_any_element()
        }
    }
}

/// One row: the parent chat and the time of the newest reply, the parent's author and text, the reply count
/// and the unread mark (a muted thread keeps it, in the muted colour).
fn row_view(
    row: &ThreadSummary,
    n: usize,
    selected: bool,
    clock: Clock,
    cx: &mut Context<Desktop>,
) -> Stateful<Div> {
    let text = row_text(row, clock);
    let parent_line = match &text.author {
        Some(author) => format!("{author}: {}", text.text),
        None => text.text,
    };
    let (unread, muted) = (row.unread, row.muted);
    let id = row.id.clone();
    div()
        .id(SharedString::from(format!("thread-row-{n}")))
        .debug_selector(move || format!("thread-row-{n}"))
        .h(px(ROW_HEIGHT))
        .px(px(12.))
        .flex()
        .flex_col()
        .justify_center()
        .gap(px(2.))
        .cursor_pointer()
        .when(selected, |d| d.bg(rgb(ROW_SELECTED)))
        .when(!selected, |d| d.hover(|s| s.bg(rgb(ROW_HOVER))))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .font_weight(FontWeight::MEDIUM)
                        .ellipsis(text.chat),
                )
                .child(
                    div()
                        .flex_none()
                        .text_size(px(12.))
                        .text_color(rgb(MUTED))
                        .child(text.time),
                ),
        )
        .child(
            div()
                .min_w_0()
                .text_size(px(13.))
                .text_color(rgb(MUTED))
                .ellipsis(parent_line),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(
                    div()
                        .flex_1()
                        .text_size(px(12.))
                        .text_color(rgb(ACCENT))
                        .child(text.replies),
                )
                .when(unread > 0, |d| {
                    d.child(
                        div()
                            .debug_selector(move || format!("thread-row-{n}-unread"))
                            .flex_none()
                            .min_w(px(20.))
                            .h(px(20.))
                            .px(px(6.))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(rgb(if muted { BADGE_MUTED } else { BADGE }))
                            .text_size(px(12.))
                            .child(unread.to_string()),
                    )
                }),
        )
        .on_click(cx.listener(move |this, _, _, cx| this.open_thread(id.clone(), cx)))
}

/// What the user is told when a follow change was answered.
pub(crate) fn follow_notice(follow: bool, accepted: bool) -> &'static str {
    match (follow, accepted) {
        (true, true) => "Вы подписались на тред",
        (false, true) => "Вы отписались от треда",
        (true, false) => "Не удалось подписаться на тред",
        (false, false) => "Не удалось отписаться от треда",
    }
}

/// The header of the thread view, in place of the chat's: the title and the control that closes the view.
/// `follow` is whether the account follows the thread and whether a change of that waits for its answer
/// (then the control does nothing); without it there is no control.
/// Debug selectors: `thread-header`, `thread-header-title`, `thread-follow`, `thread-unfollow`,
/// `thread-close`.
pub(crate) fn pane_header(
    title: String,
    follow: Option<(bool, bool)>,
    cx: &mut Context<Desktop>,
) -> AnyElement {
    div()
        .debug_selector(|| "thread-header".into())
        .h(px(56.))
        .flex_none()
        .px(px(16.))
        .flex()
        .items_center()
        .gap(px(12.))
        .bg(rgb(PANEL))
        .border_b_1()
        .border_color(rgb(DIVIDER))
        .child(
            div()
                .debug_selector(|| "thread-header-title".into())
                .flex_1()
                .min_w_0()
                .font_weight(FontWeight::MEDIUM)
                .ellipsis(title),
        )
        .when_some(follow, |header, (followed, pending)| {
            let (selector, label) = if followed {
                ("thread-unfollow", "Отписаться от треда")
            } else {
                ("thread-follow", "Подписаться на тред")
            };
            header.child(
                div()
                    .id("thread-follow")
                    .debug_selector(move || selector.into())
                    .flex_none()
                    .px(px(10.))
                    .py(px(6.))
                    .rounded(px(8.))
                    .text_size(px(13.))
                    .child(label)
                    .when(pending, |b| b.text_color(rgb(MUTED)).cursor_default())
                    .when(!pending, |b| {
                        b.text_color(rgb(ACCENT))
                            .cursor_pointer()
                            .hover(|s| s.bg(rgb(ROW_HOVER)))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.store.update(cx, |store, cx| store.toggle_follow(cx))
                            }))
                    }),
            )
        })
        .child(
            div()
                .id("thread-close")
                .debug_selector(|| "thread-close".into())
                .size(px(32.))
                .flex_none()
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .text_color(rgb(MUTED))
                .cursor_pointer()
                .hover(|s| s.bg(rgb(ROW_HOVER)))
                .child("✕")
                .on_click(cx.listener(|this, _, _, cx| this.close_thread(cx))),
        )
        .into_any_element()
}

/// The thread's parent message above the replies: `row` is its rendered bubble, `None` while the parent is
/// unknown (a placeholder stands in). Debug selectors: `thread-parent`, `thread-parent-missing`.
pub(crate) fn parent_block(row: Option<Div>) -> AnyElement {
    match row {
        Some(row) => div()
            .id("thread-parent")
            .debug_selector(|| "thread-parent".into())
            .flex_none()
            .max_h(px(PARENT_MAX_HEIGHT))
            .overflow_y_scroll()
            .border_b_1()
            .border_color(rgb(DIVIDER))
            .child(row)
            .into_any_element(),
        None => div()
            .debug_selector(|| "thread-parent-missing".into())
            .flex_none()
            .px(px(16.))
            .py(px(10.))
            .border_b_1()
            .border_color(rgb(DIVIDER))
            .text_size(px(13.))
            .text_color(rgb(MUTED))
            .child("Исходное сообщение недоступно")
            .into_any_element(),
    }
}
