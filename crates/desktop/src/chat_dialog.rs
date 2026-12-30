//! The two dialogs the info panel opens over a chat: its settings, and the question before leaving it.
//!
//! Settings are the title and the description of a group. Only "Сохранить" sends, and only the texts the
//! user changed. The dialog keeps what was typed through a refusal and an unknown outcome; it closes when
//! the server took the change.

use crate::desktop::{Desktop, overlay};
use crate::input::TextInput;
use crate::new_chat::title_ok;
use crate::store::ChatStore;
use crate::theme::*;
use crate::widgets::button;
use bt_chat_core::model::{ChatChange, ChatId, ChatKind, ChatSummary};
use gpui::{prelude::*, *};
use yandex_proto::manage::{MAX_CHAT_DESCRIPTION, MAX_CHAT_TITLE};

pub enum ChatDialog {
    Settings(ChatSettings),
    /// The question before the account leaves the chat.
    Leave(ChatId),
}

impl ChatDialog {
    pub fn chat(&self) -> &ChatId {
        match self {
            Self::Settings(settings) => &settings.chat,
            Self::Leave(chat) => chat,
        }
    }

    pub fn render(&self, store: &Entity<ChatStore>, cx: &Context<Desktop>) -> Option<Div> {
        match self {
            Self::Settings(settings) => Some(render_settings(settings, store, cx)),
            Self::Leave(chat) => render_leave(chat, store.read(cx), cx),
        }
    }
}

/// How leaving a chat of this kind is called.
pub fn leave_word(kind: ChatKind) -> &'static str {
    match kind {
        ChatKind::Channel => "Отписаться",
        ChatKind::Group | ChatKind::Private => "Выйти",
    }
}

fn render_leave(chat: &ChatId, store: &ChatStore, cx: &Context<Desktop>) -> Option<Div> {
    let entry = store.chat(chat)?;
    let (question, text) = match entry.kind {
        ChatKind::Channel => (
            format!("Отписаться от канала «{}»?", entry.title),
            "Вы перестанете быть подписчиком.",
        ),
        ChatKind::Group | ChatKind::Private => (
            format!("Выйти из чата «{}»?", entry.title),
            "Вы перестанете быть участником.",
        ),
    };
    let confirm = button("leave-confirm", leave_word(entry.kind))
        .debug_selector(|| "leave-confirm".into())
        .map(|b| {
            if store.can_change(chat) {
                b.text_color(rgb(DANGER))
                    .on_click(cx.listener(|this, _, _, cx| this.confirm_leave(cx)))
            } else {
                b.text_color(rgb(MUTED)).cursor_default()
            }
        });
    Some(overlay(
        "leave-dialog",
        question,
        text,
        vec![
            button("leave-stay", "Остаться")
                .debug_selector(|| "leave-stay".into())
                .on_click(cx.listener(|this, _, _, cx| this.close_chat_dialog(cx))),
            confirm,
        ],
    ))
}

pub struct ChatSettings {
    pub chat: ChatId,
    pub title: Entity<TextInput>,
    pub description: Entity<TextInput>,
    /// The texts the dialog opened with.
    before: (String, String),
    /// Why the last save did not end the dialog.
    pub notice: Option<String>,
    _repaint: [Subscription; 2],
}

impl ChatSettings {
    pub fn new(chat: &ChatSummary, cx: &mut Context<Desktop>) -> Self {
        let before = (
            chat.title.clone(),
            chat.description.clone().unwrap_or_default(),
        );
        let title = cx.new(|cx| TextInput::single_line("Название", cx));
        title.update(cx, |input, cx| input.set_text(&before.0, cx));
        let description = cx.new(|cx| TextInput::multi_line("Описание", cx));
        description.update(cx, |input, cx| input.set_text(&before.1, cx));
        Self {
            chat: chat.id.clone(),
            _repaint: [
                cx.observe(&title, |_, _, cx| cx.notify()),
                cx.observe(&description, |_, _, cx| cx.notify()),
            ],
            title,
            description,
            before,
            notice: None,
        }
    }

    /// The save the fields ask for; `None` while nothing changed or a text is not valid.
    pub fn change(&self, cx: &App) -> Option<ChatChange> {
        let title = self.title.read(cx).content.as_ref();
        let description = self.description.read(cx).content.to_string();
        if !title_ok(title) || description.chars().count() > MAX_CHAT_DESCRIPTION {
            return None;
        }
        let before = self.before.0.as_str();
        let title = (title != before && title.trim() != before).then(|| title.trim().to_owned());
        let description = (description != self.before.1).then_some(description);
        (title.is_some() || description.is_some())
            .then_some(ChatChange::Info { title, description })
    }
}

/// A named field; `limit` is told once `length` is over it.
fn field(
    id: &'static str,
    label: &'static str,
    input: &Entity<TextInput>,
    limit: usize,
    cx: &App,
) -> Div {
    let long = input.read(cx).content.chars().count() > limit;
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(div().text_size(px(13.)).text_color(rgb(MUTED)).child(label))
        .child(
            div()
                .id(id)
                .debug_selector(move || id.into())
                .max_h(px(160.))
                .overflow_y_scroll()
                .px(px(12.))
                .py(px(7.))
                .rounded(px(12.))
                .bg(rgb(FIELD))
                .child(input.clone()),
        )
        .when(long, |d| {
            d.child(
                div()
                    .text_size(px(13.))
                    .text_color(rgb(LOG_ERROR))
                    .child(format!("{label}: не больше {limit} символов")),
            )
        })
}

fn render_settings(dialog: &ChatSettings, store: &Entity<ChatStore>, cx: &Context<Desktop>) -> Div {
    let free = store.read(cx).can_change(&dialog.chat);
    let enabled = free && dialog.change(cx).is_some();
    let save = button("chat-settings-save", "Сохранить")
        .debug_selector(|| "chat-settings-save".into())
        .map(|b| {
            if enabled {
                b.text_color(rgb(ACCENT))
                    .on_click(cx.listener(|this, _, _, cx| this.save_chat_settings(cx)))
            } else {
                b.text_color(rgb(MUTED)).cursor_default()
            }
        });
    div()
        .debug_selector(|| "chat-settings".into())
        .absolute()
        .size_full()
        .p(px(16.))
        .occlude()
        .flex()
        .items_center()
        .justify_center()
        .bg(rgba(0x000000aa))
        .child(
            div()
                .w(px(420.))
                .p(px(20.))
                .rounded(px(12.))
                .bg(rgb(PANEL))
                .flex()
                .flex_col()
                .gap(px(12.))
                .child(
                    div()
                        .text_size(px(17.))
                        .font_weight(FontWeight::MEDIUM)
                        .child("Настройки чата"),
                )
                .child(field(
                    "chat-settings-title",
                    "Название",
                    &dialog.title,
                    MAX_CHAT_TITLE,
                    cx,
                ))
                .child(field(
                    "chat-settings-description",
                    "Описание",
                    &dialog.description,
                    MAX_CHAT_DESCRIPTION,
                    cx,
                ))
                .children(dialog.notice.clone().map(|notice| {
                    div()
                        .debug_selector(|| "chat-settings-notice".into())
                        .text_color(rgb(LOG_ERROR))
                        .child(notice)
                }))
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(8.))
                        .child(
                            button("chat-settings-cancel", "Отмена")
                                .debug_selector(|| "chat-settings-cancel".into())
                                .on_click(cx.listener(|this, _, _, cx| this.close_chat_dialog(cx))),
                        )
                        .child(save),
                ),
        )
}
