//! The real `Notifier`: user notifications through `UNUserNotificationCenter`.
//!
//! The centre needs an application bundle with a bundle identifier: in a bare binary
//! `+currentNotificationCenter` raises an `NSException` from inside a `dispatch_once` block that
//! nothing can catch and the process aborts. So `create()` reads the bundle identifier first and
//! returns `None` before any call into the centre when there is none (the badge, `dock.rs`, does not
//! depend on it). The bundle must also be ad-hoc signed (`scripts/bundle.sh`): in an unsigned one the
//! centre answers every request with an error, which `permission()` reads as a refusal.
//!
//! The completion handlers of the centre run on any thread and hold only atomics, the centre itself
//! and the sender of the click channel; nothing here relies on a thread.
//! Nothing here logs a title, a body, a chat id or an identifier of a message: only the error code
//! of a failed call.

use crate::alerts::{Notification, Notifier, Permission};
use async_channel::{Receiver, Sender};
use block2::{DynBlock, RcBlock};
use bt_chat_core::model::ChatId;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AnyThread, DefinedClass, define_class, msg_send};
use objc2_foundation::{NSArray, NSBundle, NSDictionary, NSError, NSString};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNMutableNotificationContent, UNNotification,
    UNNotificationPresentationOptions, UNNotificationRequest, UNNotificationResponse,
    UNNotificationSettings, UNNotificationSound, UNUserNotificationCenter,
    UNUserNotificationCenterDelegate,
};
use std::ptr::NonNull;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, AtomicU32, AtomicU64, Ordering};

/// The key of the chat id in the user info of a notification, the only thing it carries.
const CHAT_KEY: &str = "chat";

/// The notifier over the system's notification centre, or `None` when this process is not an
/// application bundle (no bundle identifier), before the centre is touched.
pub fn create() -> Option<Box<dyn Notifier>> {
    create_with(main_bundle_identifier, || Box::new(Center::new()))
}

fn main_bundle_identifier() -> Option<String> {
    NSBundle::mainBundle()
        .bundleIdentifier()
        .map(|identifier| identifier.to_string())
}

/// The guard: `build` runs only when `identifier` finds a non-empty bundle identifier.
fn create_with(
    identifier: impl FnOnce() -> Option<String>,
    build: impl FnOnce() -> Box<dyn Notifier>,
) -> Option<Box<dyn Notifier>> {
    if identifier().is_none_or(|identifier| identifier.is_empty()) {
        tracing::info!("notifications unavailable: not running from an application bundle");
        return None;
    }
    Some(build())
}

/// The chat id as the user info of a notification.
fn user_info(chat: &ChatId) -> Retained<NSDictionary> {
    let key = NSString::from_str(CHAT_KEY);
    let value = NSString::from_str(&chat.0);
    let typed = NSDictionary::from_retained_objects(&[&*key], &[value]);
    // SAFETY: the dictionary is only read back as `NSString` keys and `AnyObject` values, which
    // every object is.
    unsafe { Retained::cast_unchecked(typed) }
}

/// The chat id from the user info of a clicked notification: `None` unless it holds a non-empty
/// string under the key.
fn chat_of(info: &NSDictionary) -> Option<ChatId> {
    // SAFETY: the keys of the dictionary are the strings it was built with; looking one up
    // by an `NSString` is what the dictionary does for any key object.
    let typed: &NSDictionary<NSString, AnyObject> =
        unsafe { &*(info as *const NSDictionary as *const NSDictionary<NSString, AnyObject>) };
    let value = typed.objectForKey(&NSString::from_str(CHAT_KEY))?;
    let chat = value.downcast::<NSString>().ok()?.to_string();
    (!chat.is_empty()).then_some(ChatId(chat))
}

/// What the completion of `requestAuthorization` reported.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Completion {
    /// It failed with an error: the unsigned-bundle case.
    Failed,
    /// No error, not granted: the user chose "Don't Allow".
    Refused,
    /// No error, granted.
    Accepted,
}

impl Completion {
    fn of(granted: bool, error: bool) -> Self {
        if error {
            Self::Failed
        } else if granted {
            Self::Accepted
        } else {
            Self::Refused
        }
    }

    fn encode(completion: Option<Self>) -> u8 {
        match completion {
            None => 0,
            Some(Self::Failed) => 1,
            Some(Self::Refused) => 2,
            Some(Self::Accepted) => 3,
        }
    }

    fn decode(code: u8) -> Option<Self> {
        match code {
            1 => Some(Self::Failed),
            2 => Some(Self::Refused),
            3 => Some(Self::Accepted),
            _ => None,
        }
    }
}

/// The permission from what the system reported: a failed completion stays `Denied` over a
/// settings status of 0 (the unsigned bundle never leaves it), a completion without an error and
/// not granted is `Denied`, and otherwise `authorizationStatus` decides: 0 undetermined, 1 denied,
/// 2 authorized, 3 provisional and 4 ephemeral granted.
fn permission_of(completion: Option<Completion>, status: isize) -> Permission {
    match completion {
        Some(Completion::Failed | Completion::Refused) => Permission::Denied,
        Some(Completion::Accepted) | None => match status {
            1 => Permission::Denied,
            2..=4 => Permission::Granted,
            _ => Permission::Undetermined,
        },
    }
}

/// What the completion handlers leave for `permission()`.
struct Answers {
    completion: AtomicU8,
    /// The newest settings read that has answered: its ticket in the high half, the
    /// `authorizationStatus` in the low half.
    status: AtomicU64,
    /// The tickets handed to the settings reads so far.
    issued: AtomicU32,
}

impl Answers {
    fn new() -> Self {
        Self {
            completion: AtomicU8::new(Completion::encode(None)),
            status: AtomicU64::new(0),
            issued: AtomicU32::new(0),
        }
    }

    /// The ticket of a settings read that is about to be issued: a later read has a larger one.
    fn begin_read(&self) -> u32 {
        self.issued.fetch_add(1, Ordering::AcqRel) + 1
    }

    /// Records the answer of the read with `ticket`, unless a read issued later has answered
    /// already: the handlers run on any thread in any order, and the older answer is stale.
    fn finish_read(&self, ticket: u32, status: isize) {
        let packed = (u64::from(ticket) << 32) | u64::from(status as i32 as u32);
        self.status
            .try_update(Ordering::AcqRel, Ordering::Acquire, |current| {
                (ticket > (current >> 32) as u32).then_some(packed)
            })
            .ok();
    }

    fn status(&self) -> isize {
        let packed = self.status.load(Ordering::Acquire);
        isize::try_from(packed as u32 as i32).unwrap_or(0)
    }

    fn permission(&self) -> Permission {
        let completion = Completion::decode(self.completion.load(Ordering::Acquire));
        permission_of(completion, self.status())
    }
}

/// The error code of a completion handler's `NSError`, if there is one.
fn error_code(error: *mut NSError) -> Option<isize> {
    // SAFETY: a completion handler gets either nil or a valid `NSError` that lives for the call.
    NonNull::new(error).map(|error| unsafe { error.as_ref() }.code())
}

/// Reads the authorization status into `answers`.
fn read_status(center: &UNUserNotificationCenter, answers: &Arc<Answers>) {
    let ticket = answers.begin_read();
    let answers = answers.clone();
    let handler = RcBlock::new(move |settings: NonNull<UNNotificationSettings>| {
        // SAFETY: the centre hands over a valid settings object for the call.
        let status = unsafe { settings.as_ref() }.authorizationStatus().0;
        answers.finish_read(ticket, status);
    });
    center.getNotificationSettingsWithCompletionHandler(&handler);
}

/// The ids of the delivered notifications, as `(thread, id)` pairs, that belong to `chat`.
fn ids_of_chat(delivered: impl IntoIterator<Item = (String, String)>, chat: &str) -> Vec<String> {
    delivered
        .into_iter()
        .filter(|(thread, _)| thread == chat)
        .map(|(_, id)| id)
        .collect()
}

struct DelegateIvars {
    clicks: Sender<ChatId>,
}

define_class!(
    // The centre calls the delegate from whatever thread it likes; it only sends on a channel.
    #[unsafe(super(NSObject))]
    #[name = "BtNotificationDelegate"]
    #[ivars = DelegateIvars]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl UNUserNotificationCenterDelegate for Delegate {
        /// The app is in the front: without this answer nothing is shown. The policy of `Alerts`
        /// has already decided that this one is worth showing.
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn will_present(
            &self,
            _center: &UNUserNotificationCenter,
            _notification: &UNNotification,
            handler: &DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
        ) {
            handler.call((UNNotificationPresentationOptions::Banner
                | UNNotificationPresentationOptions::Sound,));
        }

        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn did_receive(
            &self,
            _center: &UNUserNotificationCenter,
            response: &UNNotificationResponse,
            handler: &DynBlock<dyn Fn()>,
        ) {
            let info = response.notification().request().content().userInfo();
            if let Some(chat) = chat_of(&info) {
                // Unbounded: it fails only when `Alerts` is gone, and then there is nobody to tell.
                self.ivars().clicks.try_send(chat).ok();
            }
            handler.call(());
        }
    }
);

impl Delegate {
    fn new(clicks: Sender<ChatId>) -> Retained<Self> {
        let this = Self::alloc().set_ivars(DelegateIvars { clicks });
        // SAFETY: `init` of `NSObject`, the superclass, on a freshly allocated object.
        unsafe { msg_send![super(this), init] }
    }
}

/// `UNUserNotificationCenter` behind `Notifier`.
struct Center {
    center: Retained<UNUserNotificationCenter>,
    /// The centre holds its delegate weakly: this is what keeps it alive.
    _delegate: Retained<Delegate>,
    answers: Arc<Answers>,
    clicks: Receiver<ChatId>,
}

impl Center {
    /// Installs the delegate before the first request and reads the settings once.
    fn new() -> Self {
        let (sender, clicks) = async_channel::unbounded();
        let center = UNUserNotificationCenter::currentNotificationCenter();
        let delegate = Delegate::new(sender);
        center.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        let answers = Arc::new(Answers::new());
        read_status(&center, &answers);
        Self {
            center,
            _delegate: delegate,
            answers,
            clicks,
        }
    }
}

impl Notifier for Center {
    fn request_permission(&mut self) {
        let answers = self.answers.clone();
        let center = self.center.clone();
        let handler = RcBlock::new(move |granted: Bool, error: *mut NSError| {
            let code = error_code(error);
            if let Some(code) = code {
                tracing::info!(code, "notification permission request failed");
            }
            let completion = Completion::of(granted.as_bool(), code.is_some());
            answers
                .completion
                .store(Completion::encode(Some(completion)), Ordering::Release);
            read_status(&center, &answers);
        });
        self.center
            .requestAuthorizationWithOptions_completionHandler(
                UNAuthorizationOptions::Alert
                    | UNAuthorizationOptions::Sound
                    | UNAuthorizationOptions::Badge,
                &handler,
            );
    }

    fn permission(&self) -> Permission {
        self.answers.permission()
    }

    fn show(&mut self, notification: Notification) {
        let content = UNMutableNotificationContent::new();
        content.setTitle(&NSString::from_str(&notification.title));
        content.setBody(&NSString::from_str(&notification.body));
        content.setThreadIdentifier(&NSString::from_str(&notification.chat.0));
        content.setSound(Some(&UNNotificationSound::defaultSound()));
        // SAFETY: the dictionary holds strings only, which is property-list data as the
        // property requires.
        unsafe { content.setUserInfo(&user_info(&notification.chat)) };
        let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
            &NSString::from_str(&notification.id),
            &content,
            None,
        );
        let handler = RcBlock::new(|error: *mut NSError| {
            if let Some(code) = error_code(error) {
                tracing::warn!(code, "adding a notification failed");
            }
        });
        self.center
            .addNotificationRequest_withCompletionHandler(&request, Some(&handler));
    }

    fn withdraw(&mut self, chat: &ChatId) {
        let center = self.center.clone();
        let chat = chat.0.clone();
        let handler = RcBlock::new(move |delivered: NonNull<NSArray<UNNotification>>| {
            // SAFETY: the centre hands over a valid array for the call.
            let delivered = unsafe { delivered.as_ref() }.to_vec();
            let pairs = delivered.iter().map(|notification| {
                let request = notification.request();
                (
                    request.content().threadIdentifier().to_string(),
                    request.identifier().to_string(),
                )
            });
            let ids: Vec<Retained<NSString>> = ids_of_chat(pairs, &chat)
                .iter()
                .map(|id| NSString::from_str(id))
                .collect();
            if !ids.is_empty() {
                center.removeDeliveredNotificationsWithIdentifiers(&NSArray::from_retained_slice(
                    &ids,
                ));
            }
        });
        self.center
            .getDeliveredNotificationsWithCompletionHandler(&handler);
    }

    fn withdraw_all(&mut self) {
        self.center.removeAllDeliveredNotifications();
    }

    fn clicks(&self) -> Receiver<ChatId> {
        self.clicks.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2_foundation::NSURL;
    use std::cell::Cell;

    fn info_with(value: Retained<NSString>) -> Retained<NSDictionary> {
        let key = NSString::from_str(CHAT_KEY);
        let typed = NSDictionary::from_retained_objects(&[&*key], &[value]);
        // SAFETY: as in `user_info`.
        unsafe { Retained::cast_unchecked(typed) }
    }

    #[test]
    fn the_chat_id_survives_the_user_info() {
        for chat in ["a", "chat:with:colons", "чат-1", "0/1"] {
            let id = ChatId(chat.into());
            assert_eq!(chat_of(&user_info(&id)), Some(id));
        }
    }

    #[test]
    fn a_missing_non_string_or_empty_chat_id_is_none() {
        let empty = NSDictionary::<NSString, NSString>::new();
        // SAFETY: as in `user_info`.
        let empty: Retained<NSDictionary> = unsafe { Retained::cast_unchecked(empty) };
        assert_eq!(chat_of(&empty), None, "no key");

        let other = NSString::from_str("other");
        let typed = NSDictionary::from_retained_objects(&[&*other], &[NSString::from_str("a")]);
        // SAFETY: as in `user_info`.
        let other: Retained<NSDictionary> = unsafe { Retained::cast_unchecked(typed) };
        assert_eq!(chat_of(&other), None, "another key");

        assert_eq!(chat_of(&info_with(NSString::from_str(""))), None, "empty");

        let url = NSURL::fileURLWithPath(&NSString::from_str("/tmp"));
        let key = NSString::from_str(CHAT_KEY);
        let typed = NSDictionary::from_retained_objects(&[&*key], &[url]);
        // SAFETY: as in `user_info`.
        let not_a_string: Retained<NSDictionary> = unsafe { Retained::cast_unchecked(typed) };
        assert_eq!(chat_of(&not_a_string), None, "not a string");
    }

    #[test]
    fn the_permission_follows_the_precedence_of_the_design() {
        use Permission::{Denied, Granted, Undetermined};
        let cases = [
            // The unsigned bundle: an error, and the status never leaves 0.
            (Some(Completion::Failed), 0, Denied),
            (Some(Completion::Failed), 2, Denied),
            // "Don't Allow": no error, not granted.
            (Some(Completion::Refused), 0, Denied),
            (Some(Completion::Refused), 1, Denied),
            (Some(Completion::Accepted), 0, Undetermined),
            (Some(Completion::Accepted), 1, Denied),
            (Some(Completion::Accepted), 2, Granted),
            // No completion yet: the settings read at creation (a second launch).
            (None, 0, Undetermined),
            (None, 1, Denied),
            (None, 2, Granted),
            (None, 3, Granted),
            (None, 4, Granted),
            (None, 5, Undetermined),
            (None, -1, Undetermined),
        ];
        for (completion, status, expected) in cases {
            assert_eq!(
                permission_of(completion, status),
                expected,
                "{completion:?} status {status}"
            );
        }
    }

    #[test]
    fn a_completion_is_made_from_the_answer_and_the_error() {
        assert_eq!(Completion::of(false, true), Completion::Failed);
        assert_eq!(Completion::of(true, true), Completion::Failed);
        assert_eq!(Completion::of(false, false), Completion::Refused);
        assert_eq!(Completion::of(true, false), Completion::Accepted);
        for completion in [
            None,
            Some(Completion::Failed),
            Some(Completion::Refused),
            Some(Completion::Accepted),
        ] {
            assert_eq!(
                Completion::decode(Completion::encode(completion)),
                completion
            );
        }
    }

    #[test]
    fn the_atomics_give_the_permission() {
        let answers = Answers::new();
        assert_eq!(answers.permission(), Permission::Undetermined);
        answers.completion.store(
            Completion::encode(Some(Completion::Failed)),
            Ordering::Release,
        );
        // A later read of 0 never lifts the refusal.
        let ticket = answers.begin_read();
        answers.finish_read(ticket, 0);
        assert_eq!(answers.permission(), Permission::Denied);
    }

    #[test]
    fn an_older_settings_answer_arriving_late_does_not_overwrite_a_newer_one() {
        // The read at creation (ticket 1) and the read after the grant (ticket 2).
        let answers = Answers::new();
        let at_creation = answers.begin_read();
        let after_grant = answers.begin_read();
        answers.completion.store(
            Completion::encode(Some(Completion::Accepted)),
            Ordering::Release,
        );

        // Reversed order: the newer answer first, the stale status 0 after it.
        answers.finish_read(after_grant, 2);
        answers.finish_read(at_creation, 0);
        assert_eq!(answers.status(), 2);
        assert_eq!(answers.permission(), Permission::Granted);

        // In order: the later answer wins, whatever its value.
        let answers = Answers::new();
        let at_creation = answers.begin_read();
        let after_grant = answers.begin_read();
        answers.finish_read(at_creation, 0);
        assert_eq!(answers.status(), 0);
        answers.finish_read(after_grant, 1);
        assert_eq!(answers.status(), 1);

        // A status below 0 survives the packing.
        let answers = Answers::new();
        let ticket = answers.begin_read();
        answers.finish_read(ticket, -1);
        assert_eq!(answers.status(), -1);
    }

    #[test]
    fn the_delivered_ids_of_one_chat_are_picked_by_thread() {
        let delivered = [
            ("a", "a:1"),
            ("b", "b:1"),
            ("a", "a:2"),
            ("", "other"),
            ("ab", "ab:1"),
        ]
        .map(|(thread, id)| (thread.to_owned(), id.to_owned()));
        assert_eq!(ids_of_chat(delivered.clone(), "a"), ["a:1", "a:2"]);
        assert_eq!(ids_of_chat(delivered.clone(), "ab"), ["ab:1"]);
        assert_eq!(ids_of_chat(delivered, "none"), Vec::<String>::new());
    }

    struct Quiet;

    impl Notifier for Quiet {
        fn request_permission(&mut self) {}
        fn permission(&self) -> Permission {
            Permission::Granted
        }
        fn show(&mut self, _: Notification) {}
        fn withdraw(&mut self, _: &ChatId) {}
        fn withdraw_all(&mut self) {}
        fn clicks(&self) -> Receiver<ChatId> {
            async_channel::unbounded().1
        }
    }

    #[test]
    fn without_a_bundle_identifier_the_centre_is_never_touched() {
        let built = Cell::new(0);
        let build = || {
            built.set(built.get() + 1);
            Box::new(Quiet) as Box<dyn Notifier>
        };
        assert!(create_with(|| None, build).is_none());
        assert!(create_with(|| Some(String::new()), build).is_none());
        assert_eq!(built.get(), 0, "the notifier is not built");

        assert!(create_with(|| Some("com.example.app".into()), build).is_some());
        assert_eq!(built.get(), 1);
    }

    #[test]
    fn a_test_process_has_no_bundle_identifier() {
        // The test binary is bare: the real source says so, and `create()` does not touch the centre.
        assert_eq!(main_bundle_identifier(), None);
        assert!(create().is_none());
    }
}
