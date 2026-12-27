//! Files and links in the chat info panel. Only visible rows are built; the last row
//! doubles as the paging trigger, even if the server page contained no usable items.

use crate::desktop::Desktop;
use crate::format::{Clock, chat_time, human_size};
use crate::info_panel::InfoView;
use crate::store::{ChatStore, MediaStatus};
use crate::theme::*;
use crate::viewer::{Action, ActionLine, action_line, reveal_label};
use crate::widgets::{Ellipsis, button};
use bt_chat_core::model::{
    ChatId, ConnectionState, MediaFailure, MediaListItem, MediaRef, MediaTab, MessageTs,
};
use gpui::{prelude::*, *};
use std::ops::Range;

fn empty_text(tab: MediaTab) -> &'static str {
    match tab {
        MediaTab::Files => "В этом чате нет файлов",
        MediaTab::Links => "В этом чате нет ссылок",
    }
}

fn tab_button(tab: MediaTab, active: MediaTab, cx: &Context<Desktop>) -> Stateful<Div> {
    let (id, label) = match tab {
        MediaTab::Files => ("media-tab-files", "Файлы"),
        MediaTab::Links => ("media-tab-links", "Ссылки"),
    };
    div()
        .id(id)
        .debug_selector(move || id.into())
        .flex_1()
        .flex()
        .justify_center()
        .py(px(12.))
        .border_b_2()
        .border_color(rgb(if active == tab { ACCENT } else { DIVIDER }))
        .when(active == tab, |d| d.text_color(rgb(ACCENT)))
        .when(active != tab, |d| {
            d.cursor_pointer().hover(|s| s.bg(rgb(ROW_HOVER))).on_click(
                cx.listener(move |this, _, _, cx| this.set_info_view(InfoView::Media(tab), cx)),
            )
        })
        .child(label)
}

fn file_details(size: u64, author: Option<&str>, timestamp: MessageTs, clock: Clock) -> String {
    format!(
        "{} · {} · {}",
        human_size(size),
        chat_time(timestamp, clock),
        author.unwrap_or("Без имени")
    )
}

fn actions(
    ts: MessageTs,
    media: &MediaRef,
    name: &str,
    line: ActionLine,
    cx: &Context<Desktop>,
) -> Div {
    let action = line.action;
    let suffix = match action {
        Action::Download | Action::DownloadAgain => "download",
        Action::Retry => "retry",
        Action::Cancel => "cancel",
    };
    let control = div()
        .id(SharedString::from(format!("media-file-{ts}-{suffix}")))
        .debug_selector(move || format!("media-file-{ts}-{suffix}"))
        .flex_none()
        .child(action.label())
        .when(line.enabled, |d| {
            let media = media.clone();
            let name = name.to_owned();
            d.text_color(rgb(ACCENT))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| match action {
                    Action::Cancel => this.store.read(cx).cancel_download(&media),
                    Action::Download | Action::DownloadAgain | Action::Retry => {
                        this.store.update(cx, |store, cx| {
                            store.download(media.clone(), Some(name.clone()), cx)
                        });
                    }
                }))
        });
    let kind = if line.reveal { "saved" } else { "status" };
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .text_size(px(12.))
        .text_color(rgb(MUTED))
        .child(control)
        .children(line.status.map(|status| {
            div()
                .debug_selector(move || format!("media-file-{ts}-{kind}"))
                .flex_1()
                .min_w_0()
                .ellipsis(status)
        }))
        .when(line.reveal, |d| {
            let media = media.clone();
            d.child(
                div()
                    .id(SharedString::from(format!("media-file-{ts}-reveal")))
                    .debug_selector(move || format!("media-file-{ts}-reveal"))
                    .flex_none()
                    .text_color(rgb(ACCENT))
                    .cursor_pointer()
                    .child(reveal_label())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.store.update(cx, |s, cx| s.reveal_download(&media, cx));
                    })),
            )
        })
}

fn row(tab: MediaTab) -> Div {
    let height = match tab {
        MediaTab::Files => 84.,
        MediaTab::Links => 64.,
    };
    div()
        .w_full()
        .h(px(height))
        .px(px(16.))
        .flex()
        .flex_col()
        .justify_center()
        .gap(px(2.))
        .text_size(px(14.))
}

fn item_row(
    items: &[MediaListItem],
    ix: usize,
    store: &ChatStore,
    clock: Clock,
    cx: &Context<Desktop>,
) -> Div {
    match &items[ix] {
        MediaListItem::File {
            timestamp,
            author,
            media,
            name,
            size,
        } => {
            let ts = *timestamp;
            let online = store.connection() == ConnectionState::Online;
            let line = action_line(store.download_state(media), online);
            row(MediaTab::Files)
                .debug_selector(move || format!("media-file-row-{ts}"))
                .child(div().font_weight(FontWeight::MEDIUM).ellipsis(name.clone()))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(MUTED))
                        .ellipsis(file_details(*size, author.as_deref(), ts, clock)),
                )
                .child(actions(ts, media, name, line, cx))
        }
        MediaListItem::Link {
            timestamp,
            address,
            title,
            ..
        } => {
            let ts = *timestamp;
            // The visible range can start in the middle of a multi-address message.
            let first = items[..ix].partition_point(
                |item| matches!(item, MediaListItem::Link { timestamp, .. } if *timestamp > ts),
            );
            let n = ix - first;
            row(MediaTab::Links)
                .debug_selector(move || format!("media-link-row-{ts}-{n}"))
                .children(title.as_ref().map(|title| {
                    div()
                        .font_weight(FontWeight::MEDIUM)
                        .ellipsis(title.clone())
                }))
                .child(div().ellipsis(address.clone()))
        }
    }
}

#[derive(Clone, Copy)]
enum Footer {
    Loading,
    Empty,
    Error,
    More,
    LoadingMore,
}

fn footer(
    state: Footer,
    chat: &ChatId,
    tab: MediaTab,
    store: &Entity<ChatStore>,
    cx: &Context<Desktop>,
) -> Div {
    let base = row(tab).items_start().text_color(rgb(MUTED));
    match state {
        Footer::Loading => base
            .debug_selector(|| "media-loading".into())
            .child("Загрузка…"),
        Footer::Empty => base
            .debug_selector(|| "media-empty".into())
            .child(div().w_full().ellipsis(empty_text(tab))),
        Footer::Error => {
            let chat = chat.clone();
            base.debug_selector(|| "media-error".into())
                .child("Не удалось загрузить")
                .child(
                    button("media-retry", "Повторить")
                        .debug_selector(|| "media-retry".into())
                        .py(px(4.))
                        .text_color(rgb(ACCENT))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.store.update(cx, |s, cx| s.retry_media(&chat, tab, cx));
                        })),
                )
        }
        Footer::LoadingMore => base
            .debug_selector(|| "media-more".into())
            .child("Загрузка…"),
        Footer::More => {
            // Measurement is not a scroll. Only a laid-out, visible footer can ask for
            // another page. Defer the mutation until after layout, as in the timeline.
            let (store, chat) = (store.clone(), chat.clone());
            base.debug_selector(|| "media-more".into()).child(
                canvas(
                    move |bounds, window, cx| {
                        let clip = window.content_mask().bounds;
                        if bounds.origin.y < clip.origin.y + clip.size.height
                            && bounds.origin.y + bounds.size.height > clip.origin.y
                        {
                            let (store, chat) = (store.clone(), chat.clone());
                            window.defer(cx, move |_, cx| {
                                store.update(cx, |s, cx| s.load_more_media(&chat, tab, cx));
                            });
                        }
                    },
                    |_, _, _, _| {},
                )
                .size_full(),
            )
        }
    }
}

pub(crate) fn render(
    chat: &ChatId,
    tab: MediaTab,
    store: &Entity<ChatStore>,
    clock: Clock,
    cx: &mut Context<Desktop>,
) -> Div {
    let head = div()
        .debug_selector(|| "media-view".into())
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .child(
            div()
                .flex_none()
                .flex()
                .child(tab_button(MediaTab::Files, tab, cx))
                .child(tab_button(MediaTab::Links, tab, cx)),
        );
    let state = store.read(cx);
    let Some(list) = state.media_list(tab) else {
        return head;
    };
    let count = list.items.len();
    let offline = state.connection() != ConnectionState::Online
        || matches!(list.status, MediaStatus::Failed(MediaFailure::Offline));
    let tail = match list.status {
        _ if offline => None,
        MediaStatus::Failed(_) => Some(Footer::Error),
        MediaStatus::Loading if list.more || count > 0 => Some(Footer::LoadingMore),
        MediaStatus::Loading => Some(Footer::Loading),
        MediaStatus::Ready if list.more => Some(Footer::More),
        MediaStatus::Ready if count == 0 => Some(Footer::Empty),
        MediaStatus::Ready => None,
    };
    let id = match tab {
        MediaTab::Files => "media-files-list",
        MediaTab::Links => "media-links-list",
    };
    let chat = chat.clone();
    head.when(offline, |d| {
        d.child(
            div()
                .debug_selector(|| "media-offline".into())
                .flex_none()
                .px(px(16.))
                .py(px(10.))
                .text_color(rgb(MUTED))
                .child("Нет соединения"),
        )
    })
    .child(
        div().flex_1().min_h_0().child(
            uniform_list(
                id,
                count + usize::from(tail.is_some()),
                cx.processor(move |this, range: Range<usize>, _, cx| {
                    let store = this.store.read(cx);
                    let Some(list) = store.media_list(tab) else {
                        return Vec::new();
                    };
                    range
                        .filter_map(|ix| {
                            if ix < list.items.len() {
                                Some(item_row(&list.items, ix, store, clock, cx))
                            } else {
                                tail.map(|state| footer(state, &chat, tab, &this.store, cx))
                            }
                        })
                        .collect::<Vec<_>>()
                }),
            )
            .size_full(),
        ),
    )
}
