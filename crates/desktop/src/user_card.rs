//! The card of one person, read-only, as a modal over the chat.
//!
//! What it shows is a pure function of the store's `UserCardState` (`body`). The seed, the name and
//! avatar the opening surface already knew, is drawn in every state, so the card is never anonymous.
//! A line the server does not carry is not drawn at all: no label, no placeholder. There is no control
//! that changes the person; the actions copy, open a private chat or its content, retry and close.

use crate::desktop::{Desktop, bar_text};
use crate::info_panel::{self, InfoView};
use crate::new_chat;
use crate::store::{ChatStore, UserCardState};
use crate::theme::*;
use crate::timeline::fragment_lines;
use crate::widgets::{avatar, button};
use bt_chat_core::model::{ChatId, CommonChat, ConnectionState, MediaTab, Presence};
use gpui::{prelude::*, *};

/// The title of the card's header.
pub const HEADER_TITLE: &str = "Пользователь";

/// The height of the header line.
const HEADER_HEIGHT: f32 = 44.;

/// The window's free space above and below the card, so a tall card never touches its edge.
const WINDOW_MARGIN: f32 = 32.;

/// The value line that the «Копировать почту» action follows.
const EMAIL_LINE: &str = "user-card-email";

/// What the view shows below the name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Body {
    /// The request is on its way.
    Loading,
    /// The client could not ask the server, or was not online when the card arrived.
    Offline,
    /// The request failed; the text is the reason.
    Failed(String),
    /// The server has no record of the person.
    NotFound,
    /// The person as the server describes them. Every line is set only when the server sent a
    /// non-blank text; a deleted account shows none of them.
    Ready {
        name: Option<String>,
        position: Option<String>,
        department: Option<String>,
        email: Option<String>,
        nickname: Option<String>,
        deleted: bool,
        me: bool,
    },
}

impl Body {
    /// «Написать» is offered for a loaded person who is somebody else and not deleted.
    pub fn can_write(&self) -> bool {
        matches!(
            self,
            Body::Ready {
                me: false,
                deleted: false,
                ..
            }
        )
    }

    /// The labelled lines of a loaded person, in the order they are drawn: the selector of the value, the
    /// label and the value. A line the server did not give is not in the list, and a deleted account has
    /// none (`body` clears them).
    pub fn lines(&self) -> Vec<(&'static str, &'static str, String)> {
        let Body::Ready {
            position,
            department,
            email,
            nickname,
            ..
        } = self
        else {
            return Vec::new();
        };
        [
            ("user-card-position", "Должность", position),
            ("user-card-department", "Подразделение", department),
            (EMAIL_LINE, "Почта", email),
            ("user-card-nickname", "Ник", nickname),
        ]
        .into_iter()
        .filter_map(|(selector, label, value)| Some((selector, label, value.clone()?)))
        .collect()
    }
}

/// What the view shows for `state` while the client is in `connection`. A loaded card is shown only
/// while the client is online: one on screen when the connection drops, or arriving after it dropped,
/// gives way to the offline notice instead of being presented as current.
pub fn body(state: &UserCardState, connection: ConnectionState) -> Body {
    match state {
        UserCardState::Loading => Body::Loading,
        UserCardState::Failed { offline: true, .. } => Body::Offline,
        UserCardState::Failed { reason, .. } => Body::Failed(reason.clone()),
        UserCardState::Missing => Body::NotFound,
        UserCardState::Ready(_) if connection != ConnectionState::Online => Body::Offline,
        UserCardState::Ready(card) => {
            let line = |text: &Option<String>| text.clone().filter(|_| !card.deleted);
            Body::Ready {
                name: card.name.clone(),
                position: line(&card.position),
                department: line(&card.department),
                email: line(&card.email),
                nickname: line(&card.nickname),
                deleted: card.deleted,
                me: card.me,
            }
        }
    }
}

fn presence_text(presence: Presence, now: i64) -> Option<SharedString> {
    let seen = match presence {
        Presence::Unknown => return None,
        Presence::Online { .. } => return Some("В сети".into()),
        Presence::LastSeen(seen) => seen,
    };
    let minutes = (now.saturating_sub(seen) / 60_000_000).max(1);
    let (n, forms) = match minutes {
        1..=59 => (minutes, ["минуту", "минуты", "минут"]),
        60..=1439 => (minutes / 60, ["час", "часа", "часов"]),
        _ => (minutes / 1440, ["день", "дня", "дней"]),
    };
    let unit = match (n % 10, n % 100) {
        (_, 11..=14) => forms[2],
        (1, _) => forms[0],
        (2..=4, _) => forms[1],
        _ => forms[2],
    };
    Some(format!("был(а) {n} {unit} назад").into())
}

fn notice(selector: &'static str, text: impl Into<SharedString>) -> Div {
    div()
        .debug_selector(move || selector.into())
        .text_color(rgb(MUTED))
        .child(text.into())
}

fn retry(cx: &Context<Desktop>) -> Stateful<Div> {
    button("user-card-retry", "Повторить")
        .debug_selector(|| "user-card-retry".into())
        .on_click(cx.listener(|this, _, _, cx| this.reload_user_card(cx)))
}

/// One labelled line. Debug selectors: `<selector>` on the value, `<selector>-label` on the label.
///
/// The label column is as wide as the widest label of the card (`labels`) and no label wraps, whatever
/// the font: an invisible copy of every label with a line height of zero gives the cell that width and
/// no height, so the values of all lines start in one column.
///
/// A value longer than its cell is one row ending with `…`. It is drawn by `fragment_lines` (one row of
/// `ClampedText`), which shapes it at the width it is painted at on every frame: gpui's `truncate()` on
/// text that does not wrap measures it once, at whatever width taffy offers first, and keeps that size, so
/// here the value was cut at the card's edge by `overflow_hidden` with no `…`. `bar_text` bounds the work
/// per frame for a value of any length.
fn line(
    selector: &'static str,
    label: &'static str,
    value: String,
    labels: &[&'static str],
) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(12.))
        .child(
            div()
                .debug_selector(move || format!("{selector}-label"))
                .flex_none()
                .flex()
                .flex_col()
                .whitespace_nowrap()
                .text_color(rgb(MUTED))
                .child(
                    div()
                        .invisible()
                        .line_height(px(0.))
                        .children(labels.iter().map(|label| div().child(*label))),
                )
                .child(label),
        )
        .child(
            div()
                .debug_selector(move || selector.into())
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .child(fragment_lines(&bar_text(&value), 1)),
        )
}

pub(crate) fn common_title(items: &[CommonChat]) -> String {
    format!("Общие чаты {}", items.len())
}

fn common_section(state: &ChatStore, generation: u64, cx: &Context<Desktop>) -> Div {
    let items = state.common_chats();
    div()
        .flex_none()
        .flex()
        .flex_col()
        .child(
            div()
                .debug_selector(|| "user-card-common".into())
                .text_color(rgb(ACCENT))
                .font_weight(FontWeight::MEDIUM)
                .pb(px(6.))
                .child(common_title(items)),
        )
        .children(items.iter().enumerate().map(|(index, item)| {
            div()
                .id(("user-card-common", index))
                .debug_selector(move || format!("user-card-common-{index}"))
                .flex_none()
                .h(px(48.))
                .flex()
                .items_center()
                .gap(px(10.))
                .rounded(px(6.))
                .child(avatar(
                    state,
                    item.avatar.as_ref(),
                    &item.chat.0,
                    &item.title,
                    36.,
                    format!("user-card-common-{index}-avatar"),
                ))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .child(fragment_lines(&bar_text(&item.title), 1)),
                )
                .when(state.chat(&item.chat).is_some(), |row| {
                    row.cursor_pointer()
                        .hover(|s| s.bg(rgb(ROW_HOVER)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.open_common_chat(generation, index, cx)
                        }))
                })
        }))
}

/// The modal: a header with the title and a close control, a body that scrolls when the window is too
/// short for it, and the actions below it. Debug selectors: `user-card`, `user-card-panel`,
/// `user-card-header`, `user-card-header-close`, `user-card-scroll`, `user-card-avatar`,
/// `user-card-dot`, `user-card-presence`, `user-card-common`, `user-card-common-<index>`,
/// `user-card-name`, `user-card-position`, `user-card-department`, `user-card-email`,
/// `user-card-nickname` (each with a `-label`), `user-card-copy-email`, `user-card-copy-id`,
/// `user-card-write`, `user-card-retry`, `user-card-close`, `user-card-loading`, `user-card-offline`,
/// `user-card-error`, `user-card-error-reason`, `user-card-notfound`, `user-card-deleted`,
/// `user-card-row-media`, `user-card-row-important`.
pub fn render(store: &Entity<ChatStore>, cx: &mut Context<Desktop>) -> Div {
    let state = store.read(cx);
    let Some(view) = state.user_card_state() else {
        return div();
    };
    let shown = body(&view.state, state.connection());
    let (name, media) = match (&shown, &view.state) {
        (Body::Ready { name, .. }, UserCardState::Ready(card)) => (
            name.clone().or_else(|| view.seed.name.clone()),
            card.avatar.as_ref().or(view.seed.avatar.as_ref()),
        ),
        _ => (view.seed.name.clone(), view.seed.avatar.as_ref()),
    };
    let name = name.unwrap_or_else(|| "Без имени".into());
    let presence = state.card_presence();
    let portrait = div()
        .relative()
        .flex_none()
        .size(px(96.))
        .child(avatar(
            state,
            media,
            &view.seed.user.0,
            &name,
            96.,
            "user-card-avatar".into(),
        ))
        .when(matches!(presence, Presence::Online { .. }), |d| {
            d.child(
                div()
                    .debug_selector(|| "user-card-dot".into())
                    .absolute()
                    .right(px(5.))
                    .bottom(px(5.))
                    .size(px(18.))
                    .rounded_full()
                    .border_2()
                    .border_color(rgb(PANEL))
                    .bg(rgb(ACCENT)),
            )
        });
    let person = div()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(10.))
        .child(portrait)
        .child(
            div()
                .debug_selector(|| "user-card-name".into())
                .max_w_full()
                .overflow_hidden()
                .text_size(px(20.))
                .font_weight(FontWeight::MEDIUM)
                // One row of `ClampedText`, as in `line`: gpui's `truncate()` would leave a long name
                // cut at the card's edge with no `…`.
                .child(fragment_lines(&bar_text(&name), 1)),
        )
        .when_some(presence_text(presence, state.presence_now()), |d, text| {
            d.child(notice("user-card-presence", text))
        });
    let header = div()
        .debug_selector(|| "user-card-header".into())
        .h(px(HEADER_HEIGHT))
        .flex_none()
        .pl(px(20.))
        .pr(px(12.))
        .flex()
        .items_center()
        .justify_between()
        .child(div().font_weight(FontWeight::MEDIUM).child(HEADER_TITLE))
        .child(
            div()
                .id("user-card-header-close")
                .debug_selector(|| "user-card-header-close".into())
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
                .on_click(cx.listener(|this, _, _, cx| this.close_user_card(cx))),
        );
    let write = shown.can_write();
    let private_chat = if write {
        new_chat::existing_chat(state, &view.seed.user)
    } else {
        None
    };
    let lines = shown.lines();
    let labels: Vec<&'static str> = lines.iter().map(|(_, label, _)| *label).collect();
    let content = match shown {
        Body::Loading => notice("user-card-loading", "Загрузка…").into_any_element(),
        Body::Offline => div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(10.))
            .child(notice("user-card-offline", "Сведения недоступны без сети"))
            .child(retry(cx))
            .into_any_element(),
        Body::Failed(reason) => div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(10.))
            .child(notice("user-card-error", "Не удалось загрузить сведения"))
            .child(
                div()
                    .debug_selector(|| "user-card-error-reason".into())
                    .text_size(px(13.))
                    .text_color(rgb(MUTED))
                    .child(reason),
            )
            .child(retry(cx))
            .into_any_element(),
        Body::NotFound => div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(10.))
            .child(notice("user-card-notfound", "Пользователь не найден"))
            .child(retry(cx))
            .into_any_element(),
        Body::Ready { deleted, .. } => div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(10.))
            .when(deleted, |d| {
                d.child(notice("user-card-deleted", "Аккаунт удалён"))
            })
            .child(div().w_full().flex().flex_col().gap(px(8.)).children(
                lines.into_iter().flat_map(|(selector, label, value)| {
                    let copy_email = (selector == EMAIL_LINE).then(|| {
                        button("user-card-copy-email", "Копировать почту")
                            .debug_selector(|| "user-card-copy-email".into())
                            .on_click(cx.listener(|this, _, _, cx| this.copy_user_card_email(cx)))
                            .into_any_element()
                    });
                    [line(selector, label, value, &labels).into_any_element()]
                        .into_iter()
                        .chain(copy_email)
                }),
            ))
            .when(!state.common_chats().is_empty(), |d| {
                d.child(common_section(state, view.generation, cx).w_full())
            })
            .when_some(private_chat, |d, chat| {
                let row = |chat: ChatId, id, label, view| {
                    info_panel::navigation_row(id, label, None)
                        .w_full()
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.open_chat_panel_at(chat.clone(), view, window, cx)
                        }))
                };
                d.child(row(
                    chat.clone(),
                    "user-card-row-media",
                    info_panel::MEDIA_TITLE,
                    InfoView::Media(MediaTab::Files),
                ))
                .child(row(
                    chat,
                    "user-card-row-important",
                    info_panel::IMPORTANT_TITLE,
                    InfoView::Important,
                ))
            })
            .into_any_element(),
    };
    div()
        .debug_selector(|| "user-card".into())
        .absolute()
        .size_full()
        .occlude()
        .flex()
        .items_center()
        .justify_center()
        .py(px(WINDOW_MARGIN))
        .bg(rgba(0x000000aa))
        .child(
            div()
                .debug_selector(|| "user-card-panel".into())
                .w(px(380.))
                .max_h_full()
                .rounded(px(12.))
                .bg(rgb(PANEL))
                .flex()
                .flex_col()
                .child(header)
                .child(
                    div()
                        .id("user-card-scroll")
                        .debug_selector(|| "user-card-scroll".into())
                        .flex_shrink()
                        .min_h_0()
                        .overflow_y_scroll()
                        .px(px(20.))
                        .flex()
                        .flex_col()
                        .gap(px(16.))
                        .child(person.flex_none())
                        .child(div().flex_none().flex().flex_col().child(content)),
                )
                .child(
                    div()
                        .flex_none()
                        .p(px(20.))
                        .flex()
                        .justify_between()
                        .gap(px(8.))
                        .child(
                            button("user-card-copy-id", "Копировать ID")
                                .debug_selector(|| "user-card-copy-id".into())
                                .on_click(cx.listener(|this, _, _, cx| this.copy_user_card_id(cx))),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(8.))
                                .when(write, |d| {
                                    d.child(
                                        button("user-card-write", "Написать")
                                            .debug_selector(|| "user-card-write".into())
                                            .text_color(rgb(ACCENT))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.write_to_person(cx)
                                            })),
                                    )
                                })
                                .child(
                                    button("user-card-close", "Закрыть")
                                        .debug_selector(|| "user-card-close".into())
                                        .on_click(
                                            cx.listener(|this, _, _, cx| this.close_user_card(cx)),
                                        ),
                                ),
                        ),
                ),
        )
}

#[cfg(test)]
mod tests {
    // Not `super::*`: it would bring gpui's `test` attribute macro over `#[test]`.
    use super::{Body, UserCardState, body};
    use bt_chat_core::model::{ConnectionState, MediaKind, MediaRef, UserCard, UserId};

    #[test]
    fn heartbeat_text_uses_elapsed_microseconds_and_russian_plurals() {
        use bt_chat_core::model::Presence;
        let now = 1_700_000_000_000_000;
        let online = Presence::Online {
            last_seen: now,
            until: now + 60_000_000,
        };
        assert_eq!(super::presence_text(online, now), Some("В сети".into()));
        assert_eq!(super::presence_text(Presence::Unknown, now), None);
        for (minutes, text) in [
            (1, "был(а) 1 минуту назад"),
            (22, "был(а) 22 минуты назад"),
            (11, "был(а) 11 минут назад"),
            (60, "был(а) 1 час назад"),
            (180, "был(а) 3 часа назад"),
            (60 * 12, "был(а) 12 часов назад"),
            (1440, "был(а) 1 день назад"),
            (1440 * 24, "был(а) 24 дня назад"),
            (1440 * 111, "был(а) 111 дней назад"),
        ] {
            let seen = Presence::LastSeen(now - minutes * 60_000_000);
            assert_eq!(super::presence_text(seen, now), Some(text.into()));
        }
    }

    fn card() -> UserCard {
        UserCard {
            user: UserId("00000000-0000-4000-8000-000000000001".into()),
            name: Some("<name>".into()),
            avatar: Some(MediaRef {
                id: "<avatar>".into(),
                kind: MediaKind::Avatar,
            }),
            position: Some("<position>".into()),
            department: Some("<department>".into()),
            email: Some("<email>".into()),
            nickname: Some("<nickname>".into()),
            deleted: false,
            me: false,
        }
    }

    fn ready(card: UserCard) -> Body {
        body(&UserCardState::Ready(card), ConnectionState::Online)
    }

    #[test]
    fn loading_failed_missing_and_a_record_each_have_their_body() {
        let online = ConnectionState::Online;
        assert_eq!(body(&UserCardState::Loading, online), Body::Loading);
        assert_eq!(body(&UserCardState::Missing, online), Body::NotFound);
        assert_eq!(
            body(
                &UserCardState::Failed {
                    reason: "<reason>".into(),
                    offline: false
                },
                online
            ),
            Body::Failed("<reason>".into())
        );
        assert_eq!(
            body(
                &UserCardState::Failed {
                    reason: "<reason>".into(),
                    offline: true
                },
                online
            ),
            Body::Offline,
            "a refusal for lack of a connection is the offline notice, not an error"
        );
        assert_eq!(
            ready(card()),
            Body::Ready {
                name: Some("<name>".into()),
                position: Some("<position>".into()),
                department: Some("<department>".into()),
                email: Some("<email>".into()),
                nickname: Some("<nickname>".into()),
                deleted: false,
                me: false,
            }
        );
    }

    #[test]
    fn a_loaded_card_gives_way_to_the_offline_notice_while_not_online() {
        for connection in [ConnectionState::Offline, ConnectionState::Connecting] {
            assert_eq!(
                body(&UserCardState::Ready(card()), connection),
                Body::Offline,
                "a late Ready is not shown as current"
            );
        }
        assert_eq!(
            body(&UserCardState::Loading, ConnectionState::Offline),
            Body::Loading
        );
    }

    #[test]
    fn a_deleted_account_shows_no_lines_and_offers_no_write() {
        let shown = ready(UserCard {
            deleted: true,
            ..card()
        });
        assert_eq!(
            shown,
            Body::Ready {
                name: Some("<name>".into()),
                position: None,
                department: None,
                email: None,
                nickname: None,
                deleted: true,
                me: false,
            }
        );
        assert!(!shown.can_write());
    }

    #[test]
    fn an_absent_field_is_absent_not_a_placeholder() {
        let shown = ready(UserCard {
            position: None,
            department: None,
            email: None,
            nickname: None,
            avatar: None,
            ..card()
        });
        assert_eq!(
            shown,
            Body::Ready {
                name: Some("<name>".into()),
                position: None,
                department: None,
                email: None,
                nickname: None,
                deleted: false,
                me: false,
            }
        );
        assert!(shown.can_write());
        let nameless = ready(UserCard {
            name: None,
            ..card()
        });
        assert!(matches!(nameless, Body::Ready { name: None, .. }));
    }

    #[test]
    fn only_a_loaded_other_person_who_is_not_deleted_can_be_written_to() {
        assert!(ready(card()).can_write());
        assert!(!ready(UserCard { me: true, ..card() }).can_write());
        for body in [
            Body::Loading,
            Body::Offline,
            Body::NotFound,
            Body::Failed("<reason>".into()),
        ] {
            assert!(!body.can_write());
        }
    }
}
