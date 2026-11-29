//! The Linux `Notifier`: the freedesktop notification service (`org.freedesktop.Notifications`)
//! through `zbus` called directly (design D10, research S0.7 N7).
//!
//! No D-Bus call is made on the UI thread: a notification daemon that hangs while it starts would
//! hold a blocking call for the bus timeout. So `Linux` only sends commands over a channel to one
//! worker thread, which owns the connection and makes every call (`GetServerInformation`, `Notify`,
//! `CloseNotification`); one more thread reads the service's `ActionInvoked` and
//! `NotificationClosed` signals and turns a click on the default action into the chat's id on the
//! `clicks()` channel. The server ids the service hands out are kept in a table to find the chat of
//! a click and the notifications of a chat to withdraw.
//!
//! `permission()` is `Undetermined` until the probe answers, `Granted` when a notification service
//! answered `GetServerInformation`, `Denied` when it did not (no session bus, no daemon): `Alerts`
//! then shows nothing, which is the honest outcome of a desktop without notifications. The probe is
//! made once; a daemon that starts later is not noticed until the next start.
//!
//! The body is escaped: a daemon parses markup in it, so a message with `<` would be cut or restyled.
//! A click reaches the app only where the daemon invokes the default action on a click (`dunst`
//! needs `mouse_left_click = do_action, close_current`).
//! Nothing here logs a title, a body, a chat id or a message id: only the daemon's name and version
//! and the name of a failed call's error.

use crate::alerts::{Notification, Notifier, Permission};
use bt_chat_core::model::ChatId;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use zbus::blocking::{Connection, MessageIterator};
use zbus::message::Type;
use zbus::zvariant::Value;
use zbus::{MatchRule, Message};

const SERVICE: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";

/// Shown by the daemon as the application's name.
const APP_NAME: &str = "Blazing Telesram";

/// The `desktop-entry` hint: a name only, no file has to exist.
const DESKTOP_ENTRY: &str = "blazing-telesram";

/// The action a click on the notification invokes, and its label (daemons that list actions show it).
const DEFAULT_ACTION: &str = "default";
const ACTION_LABEL: &str = "Открыть";

/// The notifier over the notification service, started (one idle thread) and ready to be asked.
pub fn create() -> Option<Box<dyn Notifier>> {
    match spawn(connect) {
        Ok(notifier) => Some(Box::new(notifier)),
        Err(error) => {
            tracing::warn!(kind = ?error.kind(), "cannot start the notification thread");
            None
        }
    }
}

/// The text of a failed call, with nothing from the notification in it.
#[derive(Debug, PartialEq, Eq)]
struct Failure(String);

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<zbus::Error> for Failure {
    /// The error name of a daemon's refusal; for any other error a fixed word (its text may hold
    /// a path or the daemon's own message).
    fn from(error: zbus::Error) -> Failure {
        Failure(match error {
            zbus::Error::MethodError(name, _, _) => name.to_string(),
            zbus::Error::InputOutput(_) => "io".to_owned(),
            _ => "bus".to_owned(),
        })
    }
}

/// What the daemon says about itself.
#[derive(Debug, PartialEq, Eq)]
struct Server {
    name: String,
    version: String,
}

/// The calls made on the notification service.
trait Service {
    fn server(&self) -> Result<Server, Failure>;
    /// Shows `notification`; the service's id for it.
    fn notify(&self, notification: &Notification) -> Result<u32, Failure>;
    fn close(&self, id: u32) -> Result<(), Failure>;
    /// Ends the connection: the signal reader ends with it.
    fn finish(self);
}

/// What the service tells about a notification of ours.
#[derive(Debug, PartialEq, Eq)]
enum Signal {
    Action { id: u32, key: String },
    Closed { id: u32 },
}

/// The signal in `message`; `None` for any other message or a body of another shape.
fn signal_of(message: &Message) -> Option<Signal> {
    let header = message.header();
    let body = message.body();
    match header.member()?.as_str() {
        "ActionInvoked" => {
            let (id, key): (u32, String) = body.deserialize().ok()?;
            Some(Signal::Action { id, key })
        }
        "NotificationClosed" => {
            let (id, _reason): (u32, u32) = body.deserialize().ok()?;
            Some(Signal::Closed { id })
        }
        _ => None,
    }
}

/// `&`, `<` and `>` as entities (`&` first, so an entity is not escaped twice).
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            c => out.push(c),
        }
    }
    out
}

/// The service's ids of the notifications that are still on screen, with their chats.
#[derive(Default)]
struct Ids(HashMap<u32, ChatId>);

impl Ids {
    fn chat(&self, id: u32) -> Option<ChatId> {
        self.0.get(&id).cloned()
    }

    /// Removes and returns the ids of `chat`.
    fn take_chat(&mut self, chat: &ChatId) -> Vec<u32> {
        let ids: Vec<u32> = self
            .0
            .iter()
            .filter(|(_, owner)| *owner == chat)
            .map(|(id, _)| *id)
            .collect();
        for id in &ids {
            self.0.remove(id);
        }
        ids
    }

    fn take_all(&mut self) -> Vec<u32> {
        self.0.drain().map(|(id, _)| id).collect()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What the UI thread asks of the worker.
enum Command {
    Probe,
    Show(Notification),
    Withdraw(ChatId),
    WithdrawAll,
}

/// What the threads share: the answer of the probe and the ids on screen.
struct Shared {
    permission: AtomicU8,
    ids: Mutex<Ids>,
}

impl Shared {
    fn set(&self, permission: Permission) {
        let value = match permission {
            Permission::Undetermined => 0,
            Permission::Granted => 1,
            Permission::Denied => 2,
        };
        self.permission.store(value, Ordering::Release);
    }

    fn get(&self) -> Permission {
        match self.permission.load(Ordering::Acquire) {
            1 => Permission::Granted,
            2 => Permission::Denied,
            _ => Permission::Undetermined,
        }
    }
}

/// The worker's loop after the probe: every call on the service, in the order asked.
fn serve<S: Service>(service: &S, commands: &mpsc::Receiver<Command>, shared: &Shared) {
    while let Ok(command) = commands.recv() {
        match command {
            // Asked once: the answer is already given.
            Command::Probe => {}
            Command::Show(notification) => {
                // The table stays locked from before the call to after the id is stored: the
                // signal thread, which takes the same lock for every signal, cannot look an id up
                // before it is known, whichever of the reply and the first signal for it the bus
                // delivers first. Nothing else takes the lock for long, and the UI thread never.
                let mut ids = lock(&shared.ids);
                match service.notify(&notification) {
                    Ok(id) => {
                        ids.0.insert(id, notification.chat);
                    }
                    Err(failure) => {
                        tracing::warn!(reason = %failure, "cannot show a notification");
                    }
                }
            }
            Command::Withdraw(chat) => {
                let ids = lock(&shared.ids).take_chat(&chat);
                close_all(service, ids);
            }
            Command::WithdrawAll => {
                let ids = lock(&shared.ids).take_all();
                close_all(service, ids);
            }
        }
    }
}

fn close_all<S: Service>(service: &S, ids: Vec<u32>) {
    for id in ids {
        // The user may have closed it already: the service answers with an error then.
        if let Err(failure) = service.close(id) {
            tracing::debug!(reason = %failure, "cannot close a notification");
        }
    }
}

/// The signal thread's loop: a click on the default action of a notification of ours is its chat's
/// id on `clicks`; a closed notification leaves the table. Ends when the signals end.
fn dispatch(
    signals: impl Iterator<Item = Signal>,
    shared: &Shared,
    clicks: &async_channel::Sender<ChatId>,
) {
    for signal in signals {
        match signal {
            Signal::Action { id, key } if key == DEFAULT_ACTION => {
                let chat = lock(&shared.ids).chat(id);
                if let Some(chat) = chat {
                    // Unbounded: never blocks; a closed channel means the app is going away.
                    let _ = clicks.send_blocking(chat);
                }
            }
            Signal::Action { .. } => {}
            Signal::Closed { id } => {
                lock(&shared.ids).0.remove(&id);
            }
        }
    }
}

/// The real service: one blocking connection to the session bus.
struct Bus(Connection);

impl Service for Bus {
    fn server(&self) -> Result<Server, Failure> {
        let reply = self.0.call_method(
            Some(SERVICE),
            PATH,
            Some(SERVICE),
            "GetServerInformation",
            &(),
        )?;
        let (name, _vendor, version, _spec): (String, String, String, String) =
            reply.body().deserialize()?;
        Ok(Server { name, version })
    }

    fn notify(&self, notification: &Notification) -> Result<u32, Failure> {
        let body = escape(&notification.body);
        let hints: HashMap<&str, Value<'_>> = HashMap::from([
            ("desktop-entry", Value::from(DESKTOP_ENTRY)),
            ("category", Value::from("im.received")),
        ]);
        let reply = self.0.call_method(
            Some(SERVICE),
            PATH,
            Some(SERVICE),
            "Notify",
            &(
                APP_NAME,
                0u32,
                "",
                notification.title.as_str(),
                body.as_str(),
                vec![DEFAULT_ACTION, ACTION_LABEL],
                hints,
                -1i32,
            ),
        )?;
        Ok(reply.body().deserialize()?)
    }

    fn close(&self, id: u32) -> Result<(), Failure> {
        self.0
            .call_method(Some(SERVICE), PATH, Some(SERVICE), "CloseNotification", &id)?;
        Ok(())
    }

    fn finish(self) {
        let _ = self.0.close();
    }
}

/// Connects to the session bus and subscribes to the service's two signals (before the first
/// `Notify`, so no click is missed). The rule names the service by its well-known name: the bus
/// matches it to whoever owns it, so a daemon that restarts keeps being heard.
fn connect() -> Result<(Bus, impl Iterator<Item = Signal> + Send), Failure> {
    let connection = Connection::session()?;
    let rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender(SERVICE)?
        .interface(SERVICE)?
        .path(PATH)?
        .build();
    let messages = MessageIterator::for_match_rule(rule, &connection, None)?;
    // An error item means the connection is gone: the stream ends there.
    let signals = messages
        .map_while(Result::ok)
        .filter_map(|message| signal_of(&message));
    Ok((Bus(connection), signals))
}

/// `Notifier` for the UI thread: commands to the worker, the answers in shared atomics.
struct Linux {
    commands: mpsc::Sender<Command>,
    shared: Arc<Shared>,
    clicks: async_channel::Receiver<ChatId>,
}

/// Starts the worker, which waits for the probe before it touches the bus. `connect` makes the
/// service and the iterator of its signals.
fn spawn<S, I>(
    connect: impl FnOnce() -> Result<(S, I), Failure> + Send + 'static,
) -> std::io::Result<Linux>
where
    S: Service + Send + 'static,
    I: Iterator<Item = Signal> + Send + 'static,
{
    let (commands, received) = mpsc::channel();
    let (click_tx, clicks) = async_channel::unbounded();
    let shared = Arc::new(Shared {
        permission: AtomicU8::new(0),
        ids: Mutex::default(),
    });
    let worker = shared.clone();
    thread::Builder::new()
        .name("notifier".to_owned())
        .spawn(move || {
            // Nothing is asked of the bus before the probe is requested.
            loop {
                match received.recv() {
                    Ok(Command::Probe) => break,
                    Ok(_) => {}
                    Err(_) => return,
                }
            }
            let probed = connect().and_then(|(service, signals)| {
                service.server().map(|server| (service, signals, server))
            });
            let (service, signals, server) = match probed {
                Ok(probed) => probed,
                Err(failure) => {
                    tracing::info!(reason = %failure, "no notification service");
                    worker.set(Permission::Denied);
                    return;
                }
            };
            tracing::info!(name = %server.name, version = %server.version, "notification service");
            let reader = {
                let shared = worker.clone();
                thread::Builder::new()
                    .name("notifier-signals".to_owned())
                    .spawn(move || dispatch(signals, &shared, &click_tx))
            };
            if reader.is_err() {
                tracing::warn!("cannot start the thread that reads the clicks");
            }
            worker.set(Permission::Granted);
            serve(&service, &received, &worker);
            // The app dropped the notifier: closing the connection ends the signal reader.
            service.finish();
            if let Ok(reader) = reader {
                let _ = reader.join();
            }
        })?;
    Ok(Linux {
        commands,
        shared,
        clicks,
    })
}

impl Linux {
    fn send(&self, command: Command) {
        // The worker ended (no service): nothing to tell it.
        let _ = self.commands.send(command);
    }
}

impl Notifier for Linux {
    fn request_permission(&mut self) {
        self.send(Command::Probe);
    }

    fn permission(&self) -> Permission {
        self.shared.get()
    }

    fn show(&mut self, notification: Notification) {
        self.send(Command::Show(notification));
    }

    fn withdraw(&mut self, chat: &ChatId) {
        self.send(Command::Withdraw(chat.clone()));
    }

    fn withdraw_all(&mut self) {
        self.send(Command::WithdrawAll);
    }

    fn clicks(&self) -> async_channel::Receiver<ChatId> {
        self.clicks.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn chat(name: &str) -> ChatId {
        ChatId(name.to_owned())
    }

    fn notification(chat_name: &str, n: u32) -> Notification {
        Notification {
            chat: chat(chat_name),
            id: format!("{chat_name}:{n}"),
            title: "title".to_owned(),
            body: "body".to_owned(),
        }
    }

    /// What the fake service was asked.
    #[derive(Debug, PartialEq, Eq, Clone)]
    enum Call {
        Server,
        Notify(String),
        Close(u32),
        Finish,
    }

    /// A service that numbers notifications from 1, can refuse, and records every call.
    struct Fake {
        calls: Arc<Mutex<Vec<Call>>>,
        next: Mutex<u32>,
        refuse_server: bool,
        refuse_notify: bool,
        /// Signals that the bus delivers while a `Notify` is still waiting for its reply.
        during_notify: Mutex<Option<(mpsc::Sender<Signal>, Vec<Signal>)>>,
    }

    impl Fake {
        fn new() -> (Fake, Arc<Mutex<Vec<Call>>>) {
            let calls = Arc::new(Mutex::new(Vec::new()));
            let fake = Fake {
                calls: calls.clone(),
                next: Mutex::new(1),
                refuse_server: false,
                refuse_notify: false,
                during_notify: Mutex::default(),
            };
            (fake, calls)
        }
    }

    impl Service for Fake {
        fn server(&self) -> Result<Server, Failure> {
            lock(&self.calls).push(Call::Server);
            if self.refuse_server {
                return Err(Failure(
                    "org.freedesktop.DBus.Error.ServiceUnknown".to_owned(),
                ));
            }
            Ok(Server {
                name: "fake".to_owned(),
                version: "1".to_owned(),
            })
        }

        fn notify(&self, notification: &Notification) -> Result<u32, Failure> {
            lock(&self.calls).push(Call::Notify(notification.id.clone()));
            if let Some((signals, early)) = lock(&self.during_notify).take() {
                for signal in early {
                    signals.send(signal).expect("the reader is alive");
                }
                // The reader has time to look the id up before the reply is made.
                thread::sleep(Duration::from_millis(100));
            }
            if self.refuse_notify {
                return Err(Failure("refused".to_owned()));
            }
            let mut next = lock(&self.next);
            let id = *next;
            *next += 1;
            Ok(id)
        }

        fn close(&self, id: u32) -> Result<(), Failure> {
            lock(&self.calls).push(Call::Close(id));
            Ok(())
        }

        fn finish(self) {
            lock(&self.calls).push(Call::Finish);
        }
    }

    fn shared() -> Shared {
        Shared {
            permission: AtomicU8::new(0),
            ids: Mutex::default(),
        }
    }

    fn sorted(mut ids: Vec<u32>) -> Vec<u32> {
        ids.sort_unstable();
        ids
    }

    fn closed(calls: &Arc<Mutex<Vec<Call>>>) -> Vec<u32> {
        sorted(
            lock(calls)
                .iter()
                .filter_map(|call| match call {
                    Call::Close(id) => Some(*id),
                    _ => None,
                })
                .collect(),
        )
    }

    /// The commands are run in order on the fake; the channel is closed so `serve` returns.
    fn run(fake: &Fake, shared: &Shared, commands: Vec<Command>) {
        let (tx, rx) = mpsc::channel();
        for command in commands {
            tx.send(command).expect("receiver is alive");
        }
        drop(tx);
        serve(fake, &rx, shared);
    }

    fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
        let started = Instant::now();
        while !done() {
            assert!(
                started.elapsed() < Duration::from_secs(5),
                "timed out: {what}"
            );
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn the_body_is_escaped_once_and_the_ampersand_first() {
        assert_eq!(
            escape("a < b & <b>x</b> &amp; \"q\""),
            "a &lt; b &amp; &lt;b&gt;x&lt;/b&gt; &amp;amp; \"q\""
        );
        assert_eq!(escape("Привет, мир"), "Привет, мир");
        assert_eq!(escape(""), "");
    }

    fn signal_message(
        member: &str,
        body: &(impl serde::Serialize + zbus::zvariant::DynamicType),
    ) -> Message {
        Message::signal(PATH, SERVICE, member)
            .expect("a valid signal")
            .build(body)
            .expect("a built message")
    }

    #[test]
    fn the_two_signals_are_read_and_anything_else_is_not() {
        assert_eq!(
            signal_of(&signal_message("ActionInvoked", &(7u32, "default"))),
            Some(Signal::Action {
                id: 7,
                key: "default".to_owned()
            })
        );
        assert_eq!(
            signal_of(&signal_message("NotificationClosed", &(7u32, 2u32))),
            Some(Signal::Closed { id: 7 })
        );
        // Another member, and a body of another shape.
        assert_eq!(
            signal_of(&signal_message("NotificationReplied", &(7u32, "x"))),
            None
        );
        assert_eq!(signal_of(&signal_message("ActionInvoked", &"seven")), None);
        assert_eq!(
            signal_of(&signal_message("NotificationClosed", &(7u32,))),
            None
        );
    }

    #[test]
    fn shown_notifications_are_numbered_by_the_service_and_a_refusal_leaves_no_id() {
        let (fake, calls) = Fake::new();
        let shared = shared();
        run(
            &fake,
            &shared,
            vec![
                Command::Show(notification("a", 1)),
                Command::Show(notification("b", 2)),
            ],
        );
        assert_eq!(
            *lock(&calls),
            [
                Call::Notify("a:1".to_owned()),
                Call::Notify("b:2".to_owned())
            ]
        );
        assert_eq!(lock(&shared.ids).chat(1), Some(chat("a")));
        assert_eq!(lock(&shared.ids).chat(2), Some(chat("b")));

        let (mut refusing, _) = Fake::new();
        refusing.refuse_notify = true;
        let shared = self::shared();
        run(
            &refusing,
            &shared,
            vec![Command::Show(notification("a", 1))],
        );
        assert_eq!(
            lock(&shared.ids).chat(1),
            None,
            "no id was given, none is kept"
        );
    }

    #[test]
    fn withdraw_closes_the_notifications_of_that_chat_only_and_withdraw_all_every_one() {
        let (fake, calls) = Fake::new();
        let shared = shared();
        run(
            &fake,
            &shared,
            vec![
                Command::Show(notification("a", 1)), // id 1
                Command::Show(notification("b", 2)), // id 2
                Command::Show(notification("a", 3)), // id 3
                Command::Withdraw(chat("a")),
            ],
        );
        assert_eq!(closed(&calls), [1, 3]);
        assert_eq!(lock(&shared.ids).chat(2), Some(chat("b")), "b is untouched");
        assert_eq!(lock(&shared.ids).chat(1), None);

        run(&fake, &shared, vec![Command::Withdraw(chat("a"))]);
        assert_eq!(
            closed(&calls),
            [1, 3],
            "a second withdraw has nothing to close"
        );

        run(&fake, &shared, vec![Command::WithdrawAll]);
        assert_eq!(closed(&calls), [1, 2, 3]);
        assert_eq!(lock(&shared.ids).chat(2), None);
    }

    /// `early` reaches the signal thread while the first `Notify` is waiting for its reply (so
    /// before the table knows its id, 1). Returns the table and the clicks once both threads are done.
    fn show_with_early_signals(early: Vec<Signal>) -> (Arc<Shared>, Vec<ChatId>) {
        let (fake, _calls) = Fake::new();
        let (signal_tx, signal_rx) = mpsc::channel();
        *lock(&fake.during_notify) = Some((signal_tx, early));
        let shared = Arc::new(shared());
        let (click_tx, clicks) = async_channel::unbounded();
        let reader = {
            let shared = shared.clone();
            thread::spawn(move || dispatch(signal_rx.into_iter(), &shared, &click_tx))
        };
        run(&fake, &shared, vec![Command::Show(notification("a", 1))]);
        reader.join().expect("the reader ends with its signals");
        let mut clicked = Vec::new();
        while let Ok(chat) = clicks.try_recv() {
            clicked.push(chat);
        }
        (shared, clicked)
    }

    #[test]
    fn a_click_that_beats_the_reply_to_notify_is_not_lost() {
        let (shared, clicked) = show_with_early_signals(vec![action(1, "default")]);
        assert_eq!(clicked, [chat("a")]);
        assert_eq!(lock(&shared.ids).chat(1), Some(chat("a")));
    }

    #[test]
    fn a_close_that_beats_the_reply_to_notify_leaves_no_id() {
        let (shared, clicked) = show_with_early_signals(vec![Signal::Closed { id: 1 }]);
        assert!(clicked.is_empty());
        assert_eq!(
            lock(&shared.ids).chat(1),
            None,
            "the notification is gone: its id must not stay"
        );
    }

    fn signals_into(shared: &Shared, signals: Vec<Signal>) -> Vec<ChatId> {
        let (tx, rx) = async_channel::unbounded();
        dispatch(signals.into_iter(), shared, &tx);
        drop(tx);
        let mut clicked = Vec::new();
        while let Ok(chat) = rx.try_recv() {
            clicked.push(chat);
        }
        clicked
    }

    fn action(id: u32, key: &str) -> Signal {
        Signal::Action {
            id,
            key: key.to_owned(),
        }
    }

    #[test]
    fn a_click_is_its_chat_and_nothing_else_is() {
        let shared = shared();
        lock(&shared.ids).0.insert(1, chat("a"));
        lock(&shared.ids).0.insert(2, chat("b"));
        let clicked = signals_into(
            &shared,
            vec![
                action(1, "default"),
                // Not ours, not the default action, and a close are no clicks.
                action(9, "default"),
                action(2, "other"),
                Signal::Closed { id: 2 },
                // A closed notification is forgotten: a late action for it is no click.
                action(2, "default"),
                action(1, "default"),
            ],
        );
        assert_eq!(clicked, [chat("a"), chat("a")]);
        assert_eq!(lock(&shared.ids).chat(2), None);
        assert_eq!(
            lock(&shared.ids).chat(1),
            Some(chat("a")),
            "an action does not close"
        );
    }

    /// The worker and the signal thread together, over the fake: the permission goes
    /// `Undetermined`, then `Granted` after the probe; a shown notification reaches the service;
    /// a click comes back as its chat; and dropping the notifier ends the connection.
    #[test]
    fn the_threads_probe_show_and_deliver_a_click_and_end_with_the_notifier() {
        let (fake, calls) = Fake::new();
        let (signal_tx, signal_rx) = mpsc::channel();
        let mut notifier = spawn(move || Ok((fake, signal_rx.into_iter()))).expect("threads start");
        assert_eq!(notifier.permission(), Permission::Undetermined);
        // Nothing reaches the service before the probe is requested.
        thread::sleep(Duration::from_millis(50));
        assert!(lock(&calls).is_empty());

        notifier.request_permission();
        wait_until("granted", || notifier.permission() == Permission::Granted);
        notifier.show(notification("a", 1));
        wait_until("the notification reaches the service", || {
            lock(&calls).contains(&Call::Notify("a:1".to_owned()))
        });
        // The id is stored after the call returned: the click is made after it is known.
        wait_until("the id is kept", || {
            lock(&notifier.shared.ids).chat(1).is_some()
        });
        signal_tx
            .send(action(1, "default"))
            .expect("the reader is alive");
        let clicks = notifier.clicks();
        let clicked = clicks.recv_blocking().expect("a click");
        assert_eq!(clicked, chat("a"));

        notifier.withdraw(&chat("a"));
        wait_until("withdrawn", || closed(&calls) == [1]);

        drop(signal_tx);
        drop(notifier);
        wait_until("the connection is finished", || {
            lock(&calls).contains(&Call::Finish)
        });
    }

    #[test]
    fn no_service_is_a_denial_and_the_worker_ends() {
        let (mut fake, calls) = Fake::new();
        fake.refuse_server = true;
        let mut notifier = spawn(move || Ok((fake, std::iter::empty()))).expect("threads start");
        notifier.request_permission();
        wait_until("denied", || notifier.permission() == Permission::Denied);
        // The worker is gone: asking more is harmless and reaches nothing.
        notifier.show(notification("a", 1));
        notifier.withdraw_all();
        assert_eq!(*lock(&calls), [Call::Server]);

        let mut no_bus = spawn(|| -> Result<(Fake, std::iter::Empty<Signal>), Failure> {
            Err(Failure("io".to_owned()))
        })
        .expect("threads start");
        no_bus.request_permission();
        wait_until("denied without a bus", || {
            no_bus.permission() == Permission::Denied
        });
    }

    /// Needs a session bus and a notification daemon (`docs/vm.md`: `dbus-run-session`, `Xvfb`,
    /// `dunst` with `mouse_left_click = do_action, close_current`) and a click on the notification
    /// within 30 seconds; run by hand: `cargo test -- --ignored live_notification`.
    #[test]
    #[ignore = "needs a session bus, a notification daemon and a click"]
    fn live_notification() {
        let mut notifier = create().expect("the notifier starts");
        notifier.request_permission();
        wait_until("the daemon answers", || {
            notifier.permission() != Permission::Undetermined
        });
        assert_eq!(notifier.permission(), Permission::Granted);
        notifier.show(Notification {
            chat: chat("live-chat"),
            id: "live-chat:1".to_owned(),
            title: "Заголовок & <i>title</i>".to_owned(),
            body: "a < b & <b>c</b>".to_owned(),
        });
        let clicks = notifier.clicks();
        let started = Instant::now();
        let clicked = loop {
            if let Ok(chat) = clicks.try_recv() {
                break chat;
            }
            assert!(started.elapsed() < Duration::from_secs(30), "no click");
            thread::sleep(Duration::from_millis(50));
        };
        assert_eq!(clicked, chat("live-chat"));
        // A withdraw of one chat, then of everything: the driver reads the daemon's counts after.
        let other = |name: &str| Notification {
            chat: chat(name),
            id: format!("{name}:1"),
            title: "title".to_owned(),
            body: "body".to_owned(),
        };
        notifier.show(other("live-one"));
        thread::sleep(Duration::from_millis(500));
        notifier.withdraw(&chat("live-one"));
        notifier.show(other("live-two"));
        notifier.show(other("live-three"));
        thread::sleep(Duration::from_millis(500));
        notifier.withdraw_all();
        thread::sleep(Duration::from_millis(500));
        // Dropping the notifier ends the worker, and closing the connection ends the signal
        // reader: no thread of ours is left (a thread's name is in `/proc`, cut to 15 bytes).
        let ours = || {
            std::fs::read_dir("/proc/self/task")
                .expect("procfs")
                .filter_map(|task| std::fs::read_to_string(task.ok()?.path().join("comm")).ok())
                .filter(|name| matches!(name.trim(), "notifier" | "notifier-signal"))
                .count()
        };
        assert_eq!(ours(), 2, "the worker and the signal reader are running");
        drop(notifier);
        wait_until("the notifier's threads end", || ours() == 0);
    }
}
