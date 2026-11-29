//! The Windows `Notifier`: WinRT toast notifications through the `windows` crate called directly
//! (design D10, research S0.7 N9).
//!
//! **It has never been run.** The Windows hand check was dropped (user decision of 2026-11-29): this
//! compiles for Windows, and the parts that do not touch WinRT are tested on every OS. Whether a
//! toast of an unpackaged app shows under the registered name, whether `Activated` reaches a process
//! that is not packaged, and how a toast with the same Tag and Group replaces the earlier one are
//! from Microsoft's documentation only.
//!
//! The calls are made on the caller's thread, the UI thread (GPUI initialises COM there); the click
//! comes back on a thread of the system's pool and is sent to `clicks()`, which any thread may do.
//!
//! An unpackaged app needs an Application User Model ID: `open` writes its display name under
//! `HKCU\Software\Classes\AppUserModelId\<id>` and shows the toasts through a notifier of that id.
//! A toast is identified by its Tag and Group; one with the same pair replaces the earlier. The
//! Group is the chat (so removing the group is `withdraw(chat)`) and the Tag is one per message
//! (so several messages of one chat stay several toasts). Both have a documented length limit (16
//! characters before Windows 10 build 15063, 64 from it) that a chat id or a message id can exceed,
//! so both are the 16 hexadecimal characters of a 64-bit FNV-1a hash: it is the same in every run,
//! so a toast an earlier run left in the Action Center is still removed by `withdraw`. A collision
//! between two chats' groups would make `withdraw` of one remove the other's toasts; at 64 bits that
//! is accepted.
//!
//! The title and the body go into the toast's XML as text nodes of the DOM, which escapes them: the
//! text is not parsed as markup. Nothing here logs a title, a body, a chat id or a message id.

use crate::alerts::{Notification, Notifier, Permission};
use bt_chat_core::model::ChatId;

/// The Application User Model ID of the app, and the name Windows shows for it on a toast.
#[cfg(windows)]
const APP_USER_MODEL_ID: &str = "BlazingTelesram.Desktop";
#[cfg(windows)]
const DISPLAY_NAME: &str = "Blazing Telesram";

/// The notifier over the toast notifications, ready to be asked.
#[cfg(windows)]
pub fn create() -> Option<Box<dyn Notifier>> {
    match winrt::Toaster::open() {
        Ok(toaster) => Some(Box::new(Windows::new(toaster))),
        Err(failure) => {
            tracing::warn!(%failure, "cannot start the toast notifier");
            None
        }
    }
}

/// What a failed call says: the name of its error and nothing of the notification.
#[derive(Debug, PartialEq, Eq)]
struct Failure(String);

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// One toast, as the notification platform is given it.
#[derive(Debug, PartialEq, Eq)]
struct Toast {
    /// The 16 hexadecimal characters that stand for the chat: see `group_of`.
    group: String,
    /// The 16 hexadecimal characters that stand for the message: see `tag_of`.
    tag: String,
    title: String,
    body: String,
}

/// The calls made on the notification platform.
trait Toasts {
    /// Whether the user and the system allow this app's toasts.
    fn enabled(&self) -> Result<bool, Failure>;
    /// Shows `toast`; `clicked` runs, on any thread, when the user activates it.
    fn show(&self, toast: &Toast, clicked: Box<dyn Fn() + Send>) -> Result<(), Failure>;
    /// Removes the toasts of the group from the screen and the Action Center.
    fn remove_group(&self, group: &str) -> Result<(), Failure>;
    /// Removes every toast of the app.
    fn clear(&self) -> Result<(), Failure>;
}

/// The 16 lowercase hexadecimal characters of the 64-bit FNV-1a hash of `text`.
fn digest(text: &str) -> String {
    const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    let hash = text.bytes().fold(OFFSET, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(PRIME)
    });
    format!("{hash:016x}")
}

/// The Group of the toasts of `chat`.
fn group_of(chat: &ChatId) -> String {
    digest(&chat.0)
}

/// The Tag of the toast of the message whose `Notification.id` is `id`.
fn tag_of(id: &str) -> String {
    digest(id)
}

/// The notifier: asks the platform whether toasts are allowed, shows one toast per notification and
/// reports a click as the chat's id.
struct Windows<T: Toasts> {
    toaster: T,
    permission: Permission,
    clicks: async_channel::Sender<ChatId>,
    clicked: async_channel::Receiver<ChatId>,
}

impl<T: Toasts> Windows<T> {
    fn new(toaster: T) -> Windows<T> {
        let (clicks, clicked) = async_channel::unbounded();
        Windows {
            toaster,
            permission: Permission::Undetermined,
            clicks,
            clicked,
        }
    }
}

impl<T: Toasts> Notifier for Windows<T> {
    /// Windows asks nobody: the setting the user made in the system's notification settings is read
    /// once. A later change is not noticed until the next start.
    fn request_permission(&mut self) {
        self.permission = match self.toaster.enabled() {
            Ok(true) => Permission::Granted,
            Ok(false) => {
                tracing::info!("toast notifications are disabled for the app");
                Permission::Denied
            }
            Err(failure) => {
                tracing::warn!(%failure, "cannot read the toast notification setting");
                Permission::Denied
            }
        };
    }

    fn permission(&self) -> Permission {
        self.permission
    }

    fn show(&mut self, notification: Notification) {
        let clicks = self.clicks.clone();
        let chat = notification.chat.clone();
        let toast = Toast {
            group: group_of(&notification.chat),
            tag: tag_of(&notification.id),
            title: notification.title,
            body: notification.body,
        };
        let clicked = Box::new(move || {
            // The channel is unbounded and its receiver lives as long as the notifier: a closed
            // channel means the notifier is gone, and so is anyone to open the chat.
            let _ = clicks.try_send(chat.clone());
        });
        if let Err(failure) = self.toaster.show(&toast, clicked) {
            tracing::warn!(%failure, "cannot show a toast");
        }
    }

    fn withdraw(&mut self, chat: &ChatId) {
        if let Err(failure) = self.toaster.remove_group(&group_of(chat)) {
            tracing::warn!(%failure, "cannot remove the toasts of a chat");
        }
    }

    fn withdraw_all(&mut self) {
        if let Err(failure) = self.toaster.clear() {
            tracing::warn!(%failure, "cannot remove the toasts");
        }
    }

    fn clicks(&self) -> async_channel::Receiver<ChatId> {
        self.clicked.clone()
    }
}

/// The toasts of WinRT.
#[cfg(windows)]
mod winrt {
    use super::{APP_USER_MODEL_ID, DISPLAY_NAME, Failure, Toast, Toasts};
    use windows::Data::Xml::Dom::XmlDocument;
    use windows::Foundation::TypedEventHandler;
    use windows::UI::Notifications::{
        NotificationSetting, ToastNotification, ToastNotificationHistory, ToastNotificationManager,
        ToastNotifier, ToastTemplateType,
    };
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RegSetKeyValueW};
    use windows::core::{HSTRING, IInspectable, PCWSTR};

    impl From<windows::core::Error> for Failure {
        /// The error's code: its message is the system's text, which has no use in a log line.
        fn from(error: windows::core::Error) -> Failure {
            Failure(format!("{:#010x}", error.code().0 as u32))
        }
    }

    pub struct Toaster {
        notifier: ToastNotifier,
        history: ToastNotificationHistory,
        id: HSTRING,
    }

    /// `text` as a NUL-terminated UTF-16 string.
    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(Some(0)).collect()
    }

    /// Registers the app's display name under its Application User Model ID: an unpackaged app
    /// has no other place to name itself to the notification platform.
    fn register() -> Result<(), Failure> {
        let key = wide(&format!(
            "Software\\Classes\\AppUserModelId\\{APP_USER_MODEL_ID}"
        ));
        let name = wide("DisplayName");
        let value = wide(DISPLAY_NAME);
        // SAFETY: the three buffers are NUL-terminated and outlive the call; the size is in bytes
        // and counts the terminator, as `REG_SZ` wants.
        unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                PCWSTR(key.as_ptr()),
                PCWSTR(name.as_ptr()),
                REG_SZ.0,
                Some(value.as_ptr().cast()),
                (value.len() * 2) as u32,
            )
        }
        .ok()
        .map_err(Failure::from)
    }

    impl Toaster {
        pub fn open() -> Result<Toaster, Failure> {
            register()?;
            let id = HSTRING::from(APP_USER_MODEL_ID);
            Ok(Toaster {
                notifier: ToastNotificationManager::CreateToastNotifierWithId(&id)?,
                history: ToastNotificationManager::History()?,
                id,
            })
        }
    }

    /// Puts `text` in the `<text id="{id}">` node of the template; the DOM escapes it.
    fn set_text(document: &XmlDocument, id: &str, text: &str) -> windows::core::Result<()> {
        document
            .SelectSingleNode(&HSTRING::from(format!("//text[@id='{id}']")))?
            .SetInnerText(&HSTRING::from(text))
    }

    impl Toasts for Toaster {
        fn enabled(&self) -> Result<bool, Failure> {
            Ok(self.notifier.Setting()? == NotificationSetting::Enabled)
        }

        fn show(&self, toast: &Toast, clicked: Box<dyn Fn() + Send>) -> Result<(), Failure> {
            // Two lines of text: a title over a body.
            let document =
                ToastNotificationManager::GetTemplateContent(ToastTemplateType::ToastText02)?;
            set_text(&document, "1", &toast.title)?;
            set_text(&document, "2", &toast.body)?;
            let notification = ToastNotification::CreateToastNotification(&document)?;
            notification.SetGroup(&HSTRING::from(toast.group.as_str()))?;
            notification.SetTag(&HSTRING::from(toast.tag.as_str()))?;
            notification.Activated(&TypedEventHandler::<ToastNotification, IInspectable>::new(
                move |_, _| {
                    clicked();
                    Ok(())
                },
            ))?;
            self.notifier.Show(&notification)?;
            Ok(())
        }

        fn remove_group(&self, group: &str) -> Result<(), Failure> {
            Ok(self
                .history
                .RemoveGroupWithId(&HSTRING::from(group), &self.id)?)
        }

        fn clear(&self) -> Result<(), Failure> {
            Ok(self.history.ClearWithId(&self.id)?)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    /// What the fake platform was asked, and the click handlers it was given.
    #[derive(Default)]
    struct Platform {
        enabled: Option<bool>,
        shown: Vec<Toast>,
        handlers: Vec<Box<dyn Fn() + Send>>,
        removed: Vec<String>,
        cleared: usize,
        refuse: bool,
    }

    #[derive(Clone, Default)]
    struct Fake(Arc<Mutex<Platform>>);

    impl Fake {
        fn lock(&self) -> std::sync::MutexGuard<'_, Platform> {
            self.0.lock().unwrap()
        }

        fn refusal(&self) -> Result<(), Failure> {
            if self.lock().refuse {
                Err(Failure("0x80004005".into()))
            } else {
                Ok(())
            }
        }
    }

    impl Toasts for Fake {
        fn enabled(&self) -> Result<bool, Failure> {
            self.lock()
                .enabled
                .ok_or_else(|| Failure("0x80004005".into()))
        }

        fn show(&self, toast: &Toast, clicked: Box<dyn Fn() + Send>) -> Result<(), Failure> {
            self.refusal()?;
            let mut platform = self.lock();
            platform.shown.push(Toast {
                group: toast.group.clone(),
                tag: toast.tag.clone(),
                title: toast.title.clone(),
                body: toast.body.clone(),
            });
            platform.handlers.push(clicked);
            Ok(())
        }

        fn remove_group(&self, group: &str) -> Result<(), Failure> {
            self.refusal()?;
            self.lock().removed.push(group.to_owned());
            Ok(())
        }

        fn clear(&self) -> Result<(), Failure> {
            self.refusal()?;
            self.lock().cleared += 1;
            Ok(())
        }
    }

    fn notifier(platform: &Fake) -> Windows<Fake> {
        Windows::new(platform.clone())
    }

    fn chat(id: &str) -> ChatId {
        ChatId(id.to_owned())
    }

    fn notification(chat_id: &str, id: &str) -> Notification {
        Notification {
            chat: chat(chat_id),
            id: id.to_owned(),
            title: "Заголовок & <i>title</i>".to_owned(),
            body: "a < b & <b>c</b>".to_owned(),
        }
    }

    #[test]
    fn the_digest_is_fnv_1a_64_in_sixteen_lowercase_hex_characters() {
        // The reference vectors of the FNV authors.
        assert_eq!(digest(""), "cbf29ce484222325");
        assert_eq!(digest("a"), "af63dc4c8601ec8c");
        assert_eq!(digest("foobar"), "85944171f73967e8");
        for text in [
            "",
            "u1",
            "a chat id that is a good deal longer than sixty-four characters, yes it is",
            "Группа:1700000000123",
        ] {
            let digest = digest(text);
            assert_eq!(digest.len(), 16, "{text}");
            assert!(
                digest
                    .chars()
                    .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c)),
                "{digest}"
            );
        }
    }

    #[test]
    fn two_messages_of_one_chat_are_two_tags_in_one_group() {
        let first = notification("g", "g:1700000000");
        let second = notification("g", "g:1700000001");
        assert_eq!(group_of(&first.chat), group_of(&second.chat));
        assert_ne!(tag_of(&first.id), tag_of(&second.id));
        assert_ne!(group_of(&chat("g")), group_of(&chat("h")));
        // A tag is not the group: the group is the chat, the tag the message.
        assert_ne!(tag_of(&first.id), group_of(&first.chat));
    }

    #[test]
    fn the_permission_follows_the_setting_and_is_read_once() {
        let platform = Fake::default();
        let mut notifier = notifier(&platform);
        assert_eq!(notifier.permission(), Permission::Undetermined);

        platform.lock().enabled = Some(true);
        notifier.request_permission();
        assert_eq!(notifier.permission(), Permission::Granted);

        // Read once: a later change waits for the next start.
        platform.lock().enabled = Some(false);
        assert_eq!(notifier.permission(), Permission::Granted);
        notifier.request_permission();
        assert_eq!(notifier.permission(), Permission::Denied);
    }

    #[test]
    fn an_unreadable_setting_is_a_denial() {
        let platform = Fake::default();
        let mut notifier = notifier(&platform);
        notifier.request_permission();
        assert_eq!(notifier.permission(), Permission::Denied);
    }

    #[test]
    fn a_notification_is_shown_with_its_text_untouched_under_the_hashed_group_and_tag() {
        let platform = Fake::default();
        let mut notifier = notifier(&platform);
        let notification = notification("g", "g:1700000000");
        notifier.show(notification.clone());
        let platform = platform.lock();
        assert_eq!(
            platform.shown,
            [Toast {
                group: group_of(&notification.chat),
                tag: tag_of(&notification.id),
                // Not escaped here: the DOM does it, and the platform does not parse markup.
                title: notification.title,
                body: notification.body,
            }]
        );
    }

    #[test]
    fn a_refused_toast_is_dropped_and_the_next_is_shown() {
        let platform = Fake::default();
        let mut notifier = notifier(&platform);
        platform.lock().refuse = true;
        notifier.show(notification("g", "g:1"));
        assert!(platform.lock().shown.is_empty());
        platform.lock().refuse = false;
        notifier.show(notification("g", "g:2"));
        assert_eq!(platform.lock().shown.len(), 1);
    }

    #[test]
    fn withdraw_removes_the_group_of_that_chat_and_withdraw_all_every_toast() {
        let platform = Fake::default();
        let mut notifier = notifier(&platform);
        notifier.withdraw(&chat("g"));
        notifier.withdraw_all();
        {
            let platform = platform.lock();
            assert_eq!(platform.removed, [group_of(&chat("g"))]);
            assert_eq!(platform.cleared, 1);
        }
        // A refusal is only logged.
        platform.lock().refuse = true;
        notifier.withdraw(&chat("g"));
        notifier.withdraw_all();
        assert_eq!(platform.lock().removed.len(), 1);
        assert_eq!(platform.lock().cleared, 1);
    }

    #[test]
    fn a_click_on_any_thread_is_its_chat_on_the_clicks_channel() {
        let platform = Fake::default();
        let mut notifier = notifier(&platform);
        let clicks = notifier.clicks();
        notifier.show(notification("g", "g:1"));
        notifier.show(notification("h", "h:1"));
        assert!(clicks.try_recv().is_err(), "nothing was clicked");

        // The platform runs the handler on a thread of its own; the second toast is clicked first.
        let handlers = std::mem::take(&mut platform.lock().handlers);
        let mut handlers = handlers.into_iter();
        let first = handlers.next().unwrap();
        let second = handlers.next().unwrap();
        std::thread::spawn(second).join().unwrap();
        std::thread::spawn(first).join().unwrap();
        assert_eq!(clicks.try_recv().unwrap(), chat("h"));
        assert_eq!(clicks.try_recv().unwrap(), chat("g"));
        assert!(clicks.try_recv().is_err());
    }
}
