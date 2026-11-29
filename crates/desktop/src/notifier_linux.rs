//! The Linux `Notifier`: the freedesktop notification service (`org.freedesktop.Notifications`)
//! through `zbus` called directly (design D10, research S0.7 N7).
//!
//! No D-Bus call is made on the UI thread: a notification daemon that hangs while it starts would
//! hold a blocking call for the bus timeout. So `Linux` only sends commands over a channel to one
//! worker thread, which owns the connection and makes every call (`GetServerInformation`, `Notify`,
//! `CloseNotification`) and is the only one that touches the table of the notifications on screen.
//! One more thread (`forward`) does nothing but hand the service's `ActionInvoked` and
//! `NotificationClosed` signals to the worker through the same channel, and never waits for
//! anything else: the connection stops all traffic, replies included, while its queue of signals is
//! full, so a reader that waited for the worker (itself waiting for a reply) would stall both. The
//! worker handles a signal only between calls, so a click that the bus delivers before the reply
//! to `Notify` waits in the channel until the id is stored. A click on the default action becomes
//! the chat's id on the `clicks()` channel. The server ids the service hands out are kept in the
//! table, each with the unique bus name of the daemon that gave it (`Slot`: a daemon that restarts
//! counts from 1 again, and its number may then be another app's), to find the chat of a click and
//! the notifications of a chat to withdraw. No lock is held across a call on the bus.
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
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;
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

/// A notification as the service numbers it. The numbers count per daemon, and a daemon that
/// restarts counts from 1 again, so an id means something only with the unique bus name of the
/// daemon that gave it: another app's notification may carry the same number in the new daemon.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Slot {
    owner: String,
    id: u32,
}

/// The calls made on the notification service.
trait Service {
    fn server(&self) -> Result<Server, Failure>;
    /// Shows `notification`; the service's slot for it.
    fn notify(&self, notification: &Notification) -> Result<Slot, Failure>;
    /// Closes the notification in `slot`, asking the daemon that gave it and no other.
    fn close(&self, slot: &Slot) -> Result<(), Failure>;
    /// Ends the connection: the signal reader ends with it.
    fn finish(self);
}

/// What the service tells about a notification of ours.
#[derive(Debug, PartialEq, Eq)]
enum Signal {
    Action { slot: Slot, key: String },
    Closed { slot: Slot },
}

/// The signal in `message`; `None` for any other message or a body of another shape. The slot's
/// owner is the unique name the signal was sent from.
fn signal_of(message: &Message) -> Option<Signal> {
    let header = message.header();
    let body = message.body();
    let owner = header.sender()?.to_string();
    match header.member()?.as_str() {
        "ActionInvoked" => {
            let (id, key): (u32, String) = body.deserialize().ok()?;
            Some(Signal::Action {
                slot: Slot { owner, id },
                key,
            })
        }
        "NotificationClosed" => {
            let (id, _reason): (u32, u32) = body.deserialize().ok()?;
            Some(Signal::Closed {
                slot: Slot { owner, id },
            })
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

/// The slots of the notifications that are still on screen, with their chats.
#[derive(Default)]
struct Ids(HashMap<Slot, ChatId>);

impl Ids {
    fn chat(&self, slot: &Slot) -> Option<ChatId> {
        self.0.get(slot).cloned()
    }

    /// Keeps `chat` for `slot`. The daemon that just answered owns the service's name now, so a
    /// slot of any other owner is of a daemon that is gone: it is dropped.
    fn insert(&mut self, slot: Slot, chat: ChatId) {
        self.0.retain(|kept, _| kept.owner == slot.owner);
        self.0.insert(slot, chat);
    }

    /// Removes and returns the slots of `chat`.
    fn take_chat(&mut self, chat: &ChatId) -> Vec<Slot> {
        let slots: Vec<Slot> = self
            .0
            .iter()
            .filter(|(_, owner)| *owner == chat)
            .map(|(slot, _)| slot.clone())
            .collect();
        for slot in &slots {
            self.0.remove(slot);
        }
        slots
    }

    fn take_all(&mut self) -> Vec<Slot> {
        self.0.drain().map(|(slot, _)| slot).collect()
    }
}

/// What the UI thread asks of the worker.
enum Command {
    Probe,
    Show(Notification),
    Withdraw(ChatId),
    WithdrawAll,
}

/// What the worker waits for: a command of the UI thread, a signal that the reader forwarded, or
/// the end (the notifier was dropped).
enum Event {
    Command(Command),
    Signal(Signal),
    Stop,
}

/// What the threads share: the answer of the probe.
struct Shared {
    permission: AtomicU8,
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

/// The worker's loop after the probe, on one thread: every call on the service in the order asked
/// and every signal in the order it arrived. `ids` is touched here only, so nothing is locked
/// while a call waits for its reply; and as a signal is handled only between calls, the id of the
/// notification it is about is stored by then, whichever the bus delivered first.
fn serve<S: Service>(
    service: &S,
    events: &mpsc::Receiver<Event>,
    ids: &mut Ids,
    clicks: &async_channel::Sender<ChatId>,
) {
    while let Ok(event) = events.recv() {
        match event {
            Event::Stop => break,
            // Asked once: the answer is already given.
            Event::Command(Command::Probe) => {}
            Event::Command(Command::Show(notification)) => match service.notify(&notification) {
                Ok(slot) => ids.insert(slot, notification.chat),
                Err(failure) => {
                    tracing::warn!(reason = %failure, "cannot show a notification");
                }
            },
            Event::Command(Command::Withdraw(chat)) => close_all(service, &ids.take_chat(&chat)),
            Event::Command(Command::WithdrawAll) => close_all(service, &ids.take_all()),
            Event::Signal(signal) => react(signal, ids, clicks),
        }
    }
}

fn close_all<S: Service>(service: &S, slots: &[Slot]) {
    for slot in slots {
        // The user may have closed it already, or its daemon may be gone: the bus answers with an
        // error then, and never closes another daemon's notification.
        if let Err(failure) = service.close(slot) {
            tracing::debug!(reason = %failure, "cannot close a notification");
        }
    }
}

/// A click on the default action of a notification of ours is its chat's id on `clicks`; a closed
/// notification leaves the table.
fn react(signal: Signal, ids: &mut Ids, clicks: &async_channel::Sender<ChatId>) {
    match signal {
        Signal::Action { slot, key } if key == DEFAULT_ACTION => {
            if let Some(chat) = ids.chat(&slot) {
                // Unbounded: never blocks; a closed channel means the app is going away.
                let _ = clicks.send_blocking(chat);
            }
        }
        Signal::Action { .. } => {}
        Signal::Closed { slot } => {
            ids.0.remove(&slot);
        }
    }
}

/// The signal thread's loop: every signal goes to the worker and that is all. It waits for
/// nothing but the next signal (the channel is unbounded), so the connection's queue is always
/// being emptied, even while the worker waits for the reply to a call. Ends when the signals end
/// or the worker is gone.
fn forward(signals: impl Iterator<Item = Signal>, events: &mpsc::Sender<Event>) {
    for signal in signals {
        if events.send(Event::Signal(signal)).is_err() {
            break;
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

    fn notify(&self, notification: &Notification) -> Result<Slot, Failure> {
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
        // The reply comes from the daemon's unique name: the owner the id is good for.
        let owner = reply
            .header()
            .sender()
            .map(ToString::to_string)
            .ok_or_else(|| Failure("bus".to_owned()))?;
        Ok(Slot {
            owner,
            id: reply.body().deserialize()?,
        })
    }

    fn close(&self, slot: &Slot) -> Result<(), Failure> {
        // To the unique name, not the service's: a daemon that took the name over is not asked.
        self.0.call_method(
            Some(slot.owner.as_str()),
            PATH,
            Some(SERVICE),
            "CloseNotification",
            &slot.id,
        )?;
        Ok(())
    }

    fn finish(self) {
        let _ = self.0.close();
    }
}

/// How long a call on the bus waits for its reply. A daemon that hangs must not keep the worker
/// (and so every later notification) for good; one that is merely slow to start answers well
/// within this.
const CALL_TIMEOUT: Duration = Duration::from_secs(10);

/// Connects to the session bus and subscribes to the service's two signals (before the first
/// `Notify`, so no click is missed). The rule names the service by its well-known name: the bus
/// matches it to whoever owns it, so a daemon that restarts keeps being heard. Every call made on
/// the connection gives up after `CALL_TIMEOUT` (the handshake with the bus itself is not timed).
fn connect() -> Result<(Bus, impl Iterator<Item = Signal> + Send), Failure> {
    let connection = zbus::blocking::connection::Builder::session()?
        .method_timeout(CALL_TIMEOUT)
        .build()?;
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

/// `Notifier` for the UI thread: events to the worker, the answers in shared atomics.
struct Linux {
    events: mpsc::Sender<Event>,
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
    let (events, received) = mpsc::channel();
    let (click_tx, clicks) = async_channel::unbounded();
    let shared = Arc::new(Shared {
        permission: AtomicU8::new(0),
    });
    let worker = shared.clone();
    let forwarded = events.clone();
    thread::Builder::new()
        .name("notifier".to_owned())
        .spawn(move || {
            // Nothing is asked of the bus before the probe is requested.
            loop {
                match received.recv() {
                    Ok(Event::Command(Command::Probe)) => break,
                    Ok(Event::Stop) | Err(_) => return,
                    Ok(_) => {}
                }
            }
            let (service, signals) = match connect() {
                Ok(connected) => connected,
                Err(failure) => {
                    tracing::info!(reason = %failure, "no notification service");
                    worker.set(Permission::Denied);
                    return;
                }
            };
            // The reader runs before the first call: the connection hands signals to a queue of 64
            // and holds everything up, replies too, while it is full. A probe that waits for its
            // reply must not be what stands between the queue and the thread that empties it.
            let reader = thread::Builder::new()
                .name("notifier-signals".to_owned())
                .spawn(move || forward(signals, &forwarded));
            if reader.is_err() {
                tracing::warn!("cannot start the thread that reads the clicks");
            }
            match service.server() {
                Ok(server) => {
                    tracing::info!(name = %server.name, version = %server.version, "notification service");
                    worker.set(Permission::Granted);
                    serve(&service, &received, &mut Ids::default(), &click_tx);
                }
                Err(failure) => {
                    tracing::info!(reason = %failure, "no notification service");
                    worker.set(Permission::Denied);
                }
            }
            // The app dropped the notifier, or there is no service: closing the connection ends
            // the signal reader.
            service.finish();
            if let Ok(reader) = reader {
                let _ = reader.join();
            }
        })?;
    Ok(Linux {
        events,
        shared,
        clicks,
    })
}

impl Linux {
    fn send(&self, command: Command) {
        // The worker ended (no service): nothing to tell it.
        let _ = self.events.send(Event::Command(command));
    }
}

impl Drop for Linux {
    /// The worker is not ended by the channel closing (the reader holds a sender too).
    fn drop(&mut self) {
        let _ = self.events.send(Event::Stop);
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
    use std::sync::atomic::AtomicBool;
    use std::sync::{Mutex, MutexGuard, PoisonError};
    use std::time::Instant;

    fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
        mutex.lock().unwrap_or_else(PoisonError::into_inner)
    }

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

    /// The unique name of the fake daemon until it restarts.
    const OWNER: &str = ":1.1";

    fn slot(id: u32) -> Slot {
        slot_of(OWNER, id)
    }

    fn slot_of(owner: &str, id: u32) -> Slot {
        Slot {
            owner: owner.to_owned(),
            id,
        }
    }

    /// What the fake service was asked.
    #[derive(Debug, PartialEq, Eq, Clone)]
    enum Call {
        Server,
        Notify(String),
        Close(Slot),
        Finish,
    }

    /// A service that numbers notifications from 1, can refuse, and records every call.
    struct Fake {
        calls: Arc<Mutex<Vec<Call>>>,
        owner: Mutex<String>,
        next: Mutex<u32>,
        refuse_server: bool,
        refuse_notify: bool,
        /// Signals that the bus delivers while a `Notify` is still waiting for its reply: they
        /// reach the worker's channel before the call returns.
        during_notify: Mutex<Option<(mpsc::Sender<Event>, Vec<Signal>)>>,
        /// The probe waits (up to two seconds) for this to be set, and is refused if it is not.
        probe_waits_for: Option<Arc<AtomicBool>>,
        /// `Notify` waits (up to two seconds) for this to be set before it answers, and fails if
        /// it is not.
        reply_waits_for: Option<Arc<AtomicBool>>,
    }

    /// Waits for `flag` for up to two seconds; running out of time is the call's failure.
    fn wait_for(flag: &AtomicBool) -> Result<(), Failure> {
        let started = Instant::now();
        while !flag.load(Ordering::SeqCst) {
            if started.elapsed() > Duration::from_secs(2) {
                return Err(Failure("timeout".to_owned()));
            }
            thread::sleep(Duration::from_millis(5));
        }
        Ok(())
    }

    impl Fake {
        fn new() -> (Fake, Arc<Mutex<Vec<Call>>>) {
            let calls = Arc::new(Mutex::new(Vec::new()));
            let fake = Fake {
                calls: calls.clone(),
                owner: Mutex::new(OWNER.to_owned()),
                next: Mutex::new(1),
                refuse_server: false,
                refuse_notify: false,
                during_notify: Mutex::default(),
                probe_waits_for: None,
                reply_waits_for: None,
            };
            (fake, calls)
        }

        /// The daemon restarts: another unique name, and the numbering starts again.
        fn restart(&self, owner: &str) {
            *lock(&self.owner) = owner.to_owned();
            *lock(&self.next) = 1;
        }
    }

    impl Service for Fake {
        fn server(&self) -> Result<Server, Failure> {
            lock(&self.calls).push(Call::Server);
            if let Some(flag) = &self.probe_waits_for {
                wait_for(flag)?;
            }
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

        fn notify(&self, notification: &Notification) -> Result<Slot, Failure> {
            lock(&self.calls).push(Call::Notify(notification.id.clone()));
            if let Some((events, early)) = lock(&self.during_notify).take() {
                for signal in early {
                    events
                        .send(Event::Signal(signal))
                        .expect("the worker is alive");
                }
            }
            if let Some(flag) = &self.reply_waits_for {
                wait_for(flag)?;
            }
            if self.refuse_notify {
                return Err(Failure("refused".to_owned()));
            }
            let mut next = lock(&self.next);
            let id = *next;
            *next += 1;
            Ok(slot_of(&lock(&self.owner), id))
        }

        fn close(&self, slot: &Slot) -> Result<(), Failure> {
            lock(&self.calls).push(Call::Close(slot.clone()));
            Ok(())
        }

        fn finish(self) {
            lock(&self.calls).push(Call::Finish);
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
                    Call::Close(slot) => Some(slot.id),
                    _ => None,
                })
                .collect(),
        )
    }

    /// The events are handled in order on the fake; the channel is closed so `serve` returns.
    /// Returns the chats that were clicked.
    fn run_events(fake: &Fake, ids: &mut Ids, events: Vec<Event>) -> Vec<ChatId> {
        let (tx, rx) = mpsc::channel();
        for event in events {
            tx.send(event).expect("receiver is alive");
        }
        drop(tx);
        let (click_tx, clicks) = async_channel::unbounded();
        serve(fake, &rx, ids, &click_tx);
        drop(click_tx);
        let mut clicked = Vec::new();
        while let Ok(chat) = clicks.try_recv() {
            clicked.push(chat);
        }
        clicked
    }

    fn run(fake: &Fake, ids: &mut Ids, commands: Vec<Command>) {
        run_events(
            fake,
            ids,
            commands.into_iter().map(Event::Command).collect(),
        );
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
        signal_message_from(Some(OWNER), member, body)
    }

    fn signal_message_from(
        sender: Option<&str>,
        member: &str,
        body: &(impl serde::Serialize + zbus::zvariant::DynamicType),
    ) -> Message {
        let mut message = Message::signal(PATH, SERVICE, member).expect("a valid signal");
        if let Some(sender) = sender {
            message = message.sender(sender).expect("a unique name");
        }
        message.build(body).expect("a built message")
    }

    #[test]
    fn the_two_signals_are_read_and_anything_else_is_not() {
        assert_eq!(
            signal_of(&signal_message("ActionInvoked", &(7u32, "default"))),
            Some(Signal::Action {
                slot: slot(7),
                key: "default".to_owned()
            })
        );
        assert_eq!(
            signal_of(&signal_message("NotificationClosed", &(7u32, 2u32))),
            Some(Signal::Closed { slot: slot(7) })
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
        // The owner is the unique name the signal came from; a message with none is no signal.
        assert_eq!(
            signal_of(&signal_message_from(
                Some(":1.9"),
                "NotificationClosed",
                &(7u32, 2u32)
            )),
            Some(Signal::Closed {
                slot: slot_of(":1.9", 7)
            })
        );
        assert_eq!(
            signal_of(&signal_message_from(
                None,
                "NotificationClosed",
                &(7u32, 2u32)
            )),
            None
        );
    }

    #[test]
    fn shown_notifications_are_numbered_by_the_service_and_a_refusal_leaves_no_id() {
        let (fake, calls) = Fake::new();
        let mut ids = Ids::default();
        run(
            &fake,
            &mut ids,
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
        assert_eq!(ids.chat(&slot(1)), Some(chat("a")));
        assert_eq!(ids.chat(&slot(2)), Some(chat("b")));

        let (mut refusing, _) = Fake::new();
        refusing.refuse_notify = true;
        let mut ids = Ids::default();
        run(
            &refusing,
            &mut ids,
            vec![Command::Show(notification("a", 1))],
        );
        assert_eq!(ids.chat(&slot(1)), None, "no id was given, none is kept");
    }

    #[test]
    fn withdraw_closes_the_notifications_of_that_chat_only_and_withdraw_all_every_one() {
        let (fake, calls) = Fake::new();
        let mut ids = Ids::default();
        run(
            &fake,
            &mut ids,
            vec![
                Command::Show(notification("a", 1)), // id 1
                Command::Show(notification("b", 2)), // id 2
                Command::Show(notification("a", 3)), // id 3
                Command::Withdraw(chat("a")),
            ],
        );
        assert_eq!(closed(&calls), [1, 3]);
        assert_eq!(ids.chat(&slot(2)), Some(chat("b")), "b is untouched");
        assert_eq!(ids.chat(&slot(1)), None);

        run(&fake, &mut ids, vec![Command::Withdraw(chat("a"))]);
        assert_eq!(
            closed(&calls),
            [1, 3],
            "a second withdraw has nothing to close"
        );

        run(&fake, &mut ids, vec![Command::WithdrawAll]);
        assert_eq!(closed(&calls), [1, 2, 3]);
        assert_eq!(ids.chat(&slot(2)), None);
    }

    /// `early` is in the worker's channel while the first `Notify` waits for its reply (so before
    /// the table knows its id, 1). Returns the table and the clicks.
    fn show_with_early_signals(early: Vec<Signal>) -> (Ids, Vec<ChatId>) {
        let (fake, _calls) = Fake::new();
        let (tx, rx) = mpsc::channel();
        *lock(&fake.during_notify) = Some((tx.clone(), early));
        tx.send(Event::Command(Command::Show(notification("a", 1))))
            .expect("receiver is alive");
        drop(tx);
        let (click_tx, clicks) = async_channel::unbounded();
        let mut ids = Ids::default();
        serve(&fake, &rx, &mut ids, &click_tx);
        drop(click_tx);
        let mut clicked = Vec::new();
        while let Ok(chat) = clicks.try_recv() {
            clicked.push(chat);
        }
        (ids, clicked)
    }

    #[test]
    fn a_click_that_beats_the_reply_to_notify_is_not_lost() {
        let (ids, clicked) = show_with_early_signals(vec![action(1, "default")]);
        assert_eq!(clicked, [chat("a")]);
        assert_eq!(ids.chat(&slot(1)), Some(chat("a")));
    }

    #[test]
    fn a_close_that_beats_the_reply_to_notify_leaves_no_id() {
        let (ids, clicked) = show_with_early_signals(vec![Signal::Closed { slot: slot(1) }]);
        assert!(clicked.is_empty());
        assert_eq!(
            ids.chat(&slot(1)),
            None,
            "the notification is gone: its id must not stay"
        );
    }

    fn signals_into(ids: &mut Ids, signals: Vec<Signal>) -> Vec<ChatId> {
        run_events(
            &Fake::new().0,
            ids,
            signals.into_iter().map(Event::Signal).collect(),
        )
    }

    fn action(id: u32, key: &str) -> Signal {
        action_from(OWNER, id, key)
    }

    fn action_from(owner: &str, id: u32, key: &str) -> Signal {
        Signal::Action {
            slot: slot_of(owner, id),
            key: key.to_owned(),
        }
    }

    #[test]
    fn a_click_is_its_chat_and_nothing_else_is() {
        let mut ids = Ids::default();
        ids.0.insert(slot(1), chat("a"));
        ids.0.insert(slot(2), chat("b"));
        let clicked = signals_into(
            &mut ids,
            vec![
                action(1, "default"),
                // Not ours, not the default action, and a close are no clicks.
                action(9, "default"),
                action(2, "other"),
                Signal::Closed { slot: slot(2) },
                // A closed notification is forgotten: a late action for it is no click.
                action(2, "default"),
                action(1, "default"),
            ],
        );
        assert_eq!(clicked, [chat("a"), chat("a")]);
        assert_eq!(ids.chat(&slot(2)), None);
        assert_eq!(
            ids.chat(&slot(1)),
            Some(chat("a")),
            "an action does not close"
        );
    }

    fn closes(calls: &Arc<Mutex<Vec<Call>>>) -> Vec<Call> {
        lock(calls)
            .iter()
            .filter(|call| matches!(call, Call::Close(_)))
            .cloned()
            .collect()
    }

    #[test]
    fn after_a_daemon_restart_another_owners_ids_are_not_ours() {
        let (fake, calls) = Fake::new();
        let mut ids = Ids::default();
        run(&fake, &mut ids, vec![Command::Show(notification("a", 1))]);
        // The daemon restarts and counts from 1 again: its notification 1 is another app's.
        fake.restart(":1.2");
        let clicked = signals_into(
            &mut ids,
            vec![
                action_from(":1.2", 1, "default"),
                Signal::Closed {
                    slot: slot_of(":1.2", 1),
                },
            ],
        );
        assert!(clicked.is_empty(), "a click on another app's notification");
        assert_eq!(
            ids.chat(&slot(1)),
            Some(chat("a")),
            "its closing is not ours"
        );

        // Withdrawing asks the old unique name, which the bus no longer has: never the new daemon.
        run(&fake, &mut ids, vec![Command::Withdraw(chat("a"))]);
        assert_eq!(closes(&calls), [Call::Close(slot(1))]);
    }

    #[test]
    fn the_first_answer_of_a_new_owner_drops_the_slots_of_the_old_one() {
        let (fake, calls) = Fake::new();
        let mut ids = Ids::default();
        run(&fake, &mut ids, vec![Command::Show(notification("a", 1))]);
        fake.restart(":1.2");
        run(&fake, &mut ids, vec![Command::Show(notification("b", 2))]);

        assert_eq!(ids.chat(&slot(1)), None);
        assert_eq!(ids.chat(&slot_of(":1.2", 1)), Some(chat("b")));
        let clicked = signals_into(
            &mut ids,
            vec![
                action_from(OWNER, 1, "default"),
                action_from(":1.2", 1, "default"),
            ],
        );
        assert_eq!(clicked, [chat("b")]);

        run(&fake, &mut ids, vec![Command::WithdrawAll]);
        assert_eq!(closes(&calls), [Call::Close(slot_of(":1.2", 1))]);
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
        // The worker handles the click after the call it was in returned and stored the id, so
        // there is nothing more to wait for before sending it.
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

    /// The connection holds signals in a queue of 64 and stops everything, replies too, while it is
    /// full: the probe must not be waiting for its reply with nobody reading the signals.
    #[test]
    fn the_signal_reader_runs_before_the_probe() {
        let (mut fake, _calls) = Fake::new();
        let reading = Arc::new(AtomicBool::new(false));
        fake.probe_waits_for = Some(reading.clone());
        let signals = std::iter::from_fn(move || {
            reading.store(true, Ordering::SeqCst);
            None::<Signal>
        });
        let mut notifier = spawn(move || Ok((fake, signals))).expect("threads start");
        notifier.request_permission();
        wait_until("the probe is answered", || {
            notifier.permission() != Permission::Undetermined
        });
        assert_eq!(notifier.permission(), Permission::Granted);
    }

    /// The connection's queue of signals is small and stops everything while it is full, the
    /// reply to `Notify` included. Here it holds 2 and the bus delivers 10 signals while `Notify`
    /// waits: the reply is given only once the bus has got all of them through. A reader that does
    /// not empty the queue (one that waits for the worker, which waits for the reply) means no
    /// reply, a failed call and a lost id.
    #[test]
    fn a_full_signal_queue_does_not_hold_back_the_reply_to_notify() {
        let (mut fake, calls) = Fake::new();
        let delivered = Arc::new(AtomicBool::new(false));
        fake.reply_waits_for = Some(delivered.clone());
        let (bus, queue) = mpsc::sync_channel(2);
        let mut notifier = spawn(move || Ok((fake, queue.into_iter()))).expect("threads start");
        notifier.request_permission();
        wait_until("granted", || notifier.permission() == Permission::Granted);
        notifier.show(notification("a", 1));
        wait_until("the call waits for its reply", || {
            lock(&calls).contains(&Call::Notify("a:1".to_owned()))
        });

        let bus = thread::spawn(move || {
            for n in 0..10 {
                bus.send(action(100 + n, "other"))
                    .expect("the reader is alive");
            }
            delivered.store(true, Ordering::SeqCst);
            // The click on the notification whose reply the bus held back.
            bus.send(action(1, "default")).expect("the reader is alive");
        });
        let clicks = notifier.clicks();
        let mut clicked = Vec::new();
        wait_until("the click on the notification is delivered", || {
            if let Ok(chat) = clicks.try_recv() {
                clicked.push(chat);
            }
            !clicked.is_empty()
        });
        assert_eq!(clicked, [chat("a")]);
        bus.join().expect("the bus thread ends");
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
        // The connection is closed after the refusal, so the reader that was started before the
        // probe ends too.
        wait_until("the connection is finished", || {
            lock(&calls).contains(&Call::Finish)
        });
        assert_eq!(*lock(&calls), [Call::Server, Call::Finish]);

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
