//! The dialogs over the status menu: the form of a saved status, and the question before one is removed.
//!
//! Only "Сохранить" and the confirmed "Удалить" send. The server keeps the saved statuses as one list, so
//! a dialog keeps the list it was opened on, and its edit is refused when that list is not current any more.

use crate::desktop::{Desktop, overlay};
use crate::input::TextInput;
use crate::store::ChatStore;
use crate::theme::*;
use crate::widgets::button;
use bt_chat_core::model::{
    Availability, ConnectionState, CustomStatus, Notifications, SavedStatus, SavedStatusEdit,
};
use gpui::{prelude::*, *};
use yandex_proto::bucket::SAVED_STATUS_TEXT;
use yandex_proto::wire::SAVED_STATUS_LIMIT;

/// The choices of the form; the first is the web client's default.
pub const EMOJI: [&str; 24] = [
    "😃", "🌴", "🤒", "📵", "🍔", "☕", "🏠", "🚗", "🚆", "🎧", "💻", "📚", "📞", "📅", "🔨", "⏳",
    "🏃", "💪", "😴", "🤔", "🎉", "🔥", "👶", "🐶",
];

pub enum StatusDialog {
    Form(StatusForm),
    /// The question before the entry `index` of `before` is removed.
    Remove {
        before: Vec<SavedStatus>,
        index: usize,
    },
}

impl StatusDialog {
    pub fn render(&self, store: &Entity<ChatStore>, cx: &Context<Desktop>) -> Div {
        match self {
            Self::Form(form) => render_form(form, store.read(cx), cx),
            Self::Remove { before, index } => {
                render_remove(&before[*index], store.read(cx).can_edit_saved(), cx)
            }
        }
    }
}

pub struct StatusForm {
    pub before: Vec<SavedStatus>,
    /// The entry being changed; `None` for a new one.
    pub index: Option<usize>,
    pub text: Entity<TextInput>,
    pub emoji: String,
    pub notify: bool,
    /// The entry this form sent and awaits the answer to.
    pub saving: Option<SavedStatus>,
    /// Why the last save did not end the form.
    pub notice: Option<String>,
    _repaint: Subscription,
}

impl StatusForm {
    pub fn new(before: Vec<SavedStatus>, index: Option<usize>, cx: &mut Context<Desktop>) -> Self {
        let entry = index.and_then(|index| before.get(index));
        let emoji = entry
            .map_or(EMOJI[0], |entry| &entry.custom.emoji)
            .to_owned();
        let notify = entry.is_none_or(|entry| entry.notifications == Notifications::Enabled);
        let text = cx.new(|cx| TextInput::single_line("Текст статуса", cx));
        if let Some(entry) = entry {
            text.update(cx, |input, cx| input.set_text(&entry.custom.text, cx));
        }
        Self {
            _repaint: cx.observe(&text, |_, _, cx| cx.notify()),
            before,
            index,
            text,
            emoji,
            notify,
            saving: None,
            notice: None,
        }
    }

    fn too_long(&self, cx: &App) -> bool {
        self.text.read(cx).content.chars().count() > SAVED_STATUS_TEXT
    }

    /// The entry the fields describe; `None` while the text is not valid.
    pub fn entry(&self, cx: &App) -> Option<SavedStatus> {
        let text = self.text.read(cx).content.trim();
        if text.is_empty() || self.too_long(cx) {
            return None;
        }
        let old = self.index.and_then(|index| self.before.get(index));
        // The switch decides the availability too, as in the web client; an entry whose switch was not
        // touched keeps its own.
        let (availability, notifications) = match old {
            Some(old) if self.notify == (old.notifications == Notifications::Enabled) => {
                (old.availability, old.notifications)
            }
            _ if self.notify => (Availability::Default, Notifications::Enabled),
            _ => (Availability::DoNotDisturb, Notifications::Disabled),
        };
        Some(SavedStatus {
            availability,
            notifications,
            custom: CustomStatus {
                text: text.to_owned(),
                emoji: self.emoji.clone(),
            },
        })
    }

    /// A new entry has no place in the list.
    pub fn full(&self) -> bool {
        self.index.is_none() && self.before.len() >= SAVED_STATUS_LIMIT
    }

    /// The list with the entry of this form in it; `None` when nothing would change or it has no place.
    pub fn edit(&self, entry: SavedStatus) -> Option<SavedStatusEdit> {
        if self.full() || self.index.and_then(|index| self.before.get(index)) == Some(&entry) {
            return None;
        }
        let mut after = self.before.clone();
        match self.index {
            Some(index) => after[index] = entry,
            None => after.push(entry),
        }
        Some(SavedStatusEdit {
            before: self.before.clone(),
            after,
        })
    }
}

fn render_remove(entry: &SavedStatus, enabled: bool, cx: &Context<Desktop>) -> Div {
    let confirm = button("status-remove-confirm", "Удалить")
        .debug_selector(|| "status-remove-confirm".into())
        .map(|b| {
            if enabled {
                b.text_color(rgb(DANGER))
                    .on_click(cx.listener(|this, _, _, cx| this.confirm_status_removal(cx)))
            } else {
                b.text_color(rgb(MUTED)).cursor_default()
            }
        });
    overlay(
        "status-remove",
        format!(
            "Удалить статус «{} {}»?",
            entry.custom.emoji, entry.custom.text
        ),
        "Он исчезнет из списка сохранённых. Текущий статус не изменится.",
        vec![
            button("status-remove-cancel", "Отмена")
                .debug_selector(|| "status-remove-cancel".into())
                .on_click(cx.listener(|this, _, _, cx| this.close_status_dialog(cx))),
            confirm,
        ],
    )
}

fn render_form(form: &StatusForm, store: &ChatStore, cx: &Context<Desktop>) -> Div {
    let enabled =
        store.can_edit_saved() && form.entry(cx).and_then(|entry| form.edit(entry)).is_some();
    let save = button("status-form-save", "Сохранить")
        .debug_selector(|| "status-form-save".into())
        .map(|b| {
            if enabled {
                b.text_color(rgb(ACCENT))
                    .on_click(cx.listener(|this, _, _, cx| this.save_status_form(cx)))
            } else {
                b.text_color(rgb(MUTED)).cursor_default()
            }
        });
    // An entry made elsewhere may have an emoji that is not among the choices.
    let own = (!EMOJI.contains(&form.emoji.as_str())).then_some(form.emoji.as_str());
    let emoji = own.into_iter().chain(EMOJI).enumerate().map(|(ix, emoji)| {
        let choice = emoji.to_owned();
        div()
            .id(("status-form-emoji", ix))
            .debug_selector(move || format!("status-form-emoji-{ix}"))
            .size(px(36.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(8.))
            .text_size(px(20.))
            .cursor_pointer()
            .hover(|s| s.bg(rgb(ROW_HOVER)))
            .when(form.emoji == emoji, |d| d.bg(rgb(ROW_SELECTED)))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.edit_status_form(cx, |form| form.emoji.clone_from(&choice))
            }))
            .child(emoji.to_owned())
    });
    let notice = if form.too_long(cx) {
        Some(format!("Текст: не больше {SAVED_STATUS_TEXT} символов"))
    } else if store.connection() != ConnectionState::Online {
        Some("Нет соединения".into())
    } else {
        form.notice.clone()
    };
    div()
        .debug_selector(|| "status-form".into())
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
                        .child(match form.index {
                            Some(_) => "Изменить статус",
                            None => "Создать статус",
                        }),
                )
                .child(
                    div()
                        .debug_selector(|| "status-form-text".into())
                        .px(px(12.))
                        .py(px(7.))
                        .rounded(px(12.))
                        .bg(rgb(FIELD))
                        .child(form.text.clone()),
                )
                .child(div().flex().flex_wrap().gap(px(4.)).children(emoji))
                .child(
                    div().flex().child(
                        button(
                            "status-form-notify",
                            if form.notify {
                                "🔔 Уведомления включены"
                            } else {
                                "🔕 Уведомления выключены"
                            },
                        )
                        .debug_selector(|| "status-form-notify".into())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.edit_status_form(cx, |form| form.notify = !form.notify)
                        })),
                    ),
                )
                .children(notice.map(|notice| {
                    div()
                        .debug_selector(|| "status-form-notice".into())
                        .text_color(rgb(LOG_ERROR))
                        .child(notice)
                }))
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(8.))
                        .child(
                            button("status-form-cancel", "Отмена")
                                .debug_selector(|| "status-form-cancel".into())
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.close_status_dialog(cx)),
                                ),
                        )
                        .child(save),
                ),
        )
}
