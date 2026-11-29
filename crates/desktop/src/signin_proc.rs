//! The app side of the sign-in helper (design D7, "App"): start the process, collect what it
//! prints, say how it ended. No window here; `signin_wait` is the window.
//!
//! The cookies travel over the helper's stdout pipe only. Nothing here logs more than an exit
//! code, and `Finished` (which holds the pipe's text) has a `Debug` that shows lengths.

use crate::login_cookies::LoginCookie;
use crate::signin_proto::{Exit, Word, decode};
use std::io::{self, Read};
use std::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// How often the watcher thread asks whether the helper has ended.
const WATCH_EVERY: Duration = Duration::from_millis(50);
/// How long the pipes are read after the helper ended. WebKit's own processes inherit them and may
/// outlive the helper, so the end of the pipe is not waited for; what the helper wrote before it
/// exited is already in the pipe and read by then.
const DRAIN: Duration = Duration::from_secs(1);
/// What is kept of one pipe; the rest is read and dropped so the helper never blocks on a write.
const KEEP: usize = 1 << 20;
/// How long a reader sleeps when its pipe has nothing to read.
const READ_POLL: Duration = Duration::from_millis(10);
/// How long `finish` waits for a reader it told to stop.
const STOP_WAIT: Duration = Duration::from_millis(200);

/// The helper's command line: this executable and the one argument.
#[cfg(not(target_os = "macos"))]
pub fn command() -> io::Result<Command> {
    let mut command = Command::new(std::env::current_exe()?);
    command.arg(crate::signin_proto::HELPER_ARG);
    Ok(command)
}

/// What a helper that ran said.
pub struct Finished {
    /// The exit code; `None` when a signal ended it (or the status could not be read).
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

impl std::fmt::Debug for Finished {
    /// The stdout holds cookie values: lengths only.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Finished")
            .field("code", &self.code)
            .field("stdout_len", &self.stdout.len())
            .field("stderr_len", &self.stderr.len())
            .finish()
    }
}

/// Why web sign-in is unavailable. Each one has a fixed text; none carries text of the helper.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The helper found no usable display (`gtk-unavailable`).
    NoDisplay,
    /// The helper could not make its web view (`webview-unavailable`).
    NoWebView,
    /// Every other end: a crash, a missing library (127), a signal, a spawn failure, a bad line.
    Other,
}

impl Failure {
    pub fn text(self) -> &'static str {
        match self {
            Failure::NoDisplay => {
                "Не удалось открыть окно входа: нет графического сеанса \
                 (запустите приложение из рабочего стола)"
            }
            #[cfg(target_os = "windows")]
            Failure::NoWebView => "Не удалось открыть окно входа: установите WebView2 Runtime",
            #[cfg(not(target_os = "windows"))]
            Failure::NoWebView => {
                "Не удалось открыть окно входа: установите WebKitGTK 4.1 (libwebkit2gtk-4.1)"
            }
            Failure::Other => {
                "Не удалось открыть окно входа. Запустите приложение снова; если не поможет, \
                 проверьте, что установлены GTK 3 и WebKitGTK 4.1 (на Windows: WebView2 Runtime)"
            }
        }
    }
}

/// What the app does next.
#[derive(Debug)]
pub enum Outcome {
    /// Sign in with these cookies (they hold the session).
    Cookies(Vec<LoginCookie>),
    /// The user closed the helper's window: quit, store nothing.
    Closed,
    /// Web sign-in is unavailable; there is no other way to sign in (Q4).
    Unavailable(Failure),
}

/// The outcome of a helper that was started (`Ok`) or could not be (`Err`, its error kind: the
/// text of an OS error can hold a path). Logs the exit code and nothing else.
pub fn outcome(ended: Result<Finished, io::ErrorKind>) -> Outcome {
    let finished = match ended {
        Ok(finished) => finished,
        Err(kind) => {
            tracing::warn!(?kind, "cannot start the sign-in helper");
            return Outcome::Unavailable(Failure::Other);
        }
    };
    tracing::info!(code = ?finished.code, "the sign-in helper ended");
    match Exit::from_status(finished.code) {
        Exit::Cookies => match decode(&finished.stdout) {
            Ok(cookies) => Outcome::Cookies(cookies),
            Err(error) => {
                tracing::warn!(%error, "the sign-in helper's output is unusable");
                Outcome::Unavailable(Failure::Other)
            }
        },
        Exit::Closed => Outcome::Closed,
        // 5 is the helper answering our own closed stdin: we never close it while we wait.
        Exit::AppGone => Outcome::Unavailable(Failure::Other),
        Exit::Unavailable => Outcome::Unavailable(match Word::parse(&finished.stderr) {
            Some(Word::GtkUnavailable) => Failure::NoDisplay,
            Some(Word::WebviewUnavailable) => Failure::NoWebView,
            None => Failure::Other,
        }),
    }
}

/// A started helper. Dropping it kills the process, so a closed window, a cancel or a panic never
/// leaves one behind (if the app dies without dropping it, the helper's stdin reaches its end and
/// the helper quits by itself).
pub struct Running {
    child: Arc<Mutex<Child>>,
    stdin: Option<ChildStdin>,
    ended: async_channel::Receiver<Finished>,
}

/// Starts `command` as the helper: stdin, stdout and stderr are pipes, nothing else is shared.
pub fn start(mut command: Command) -> io::Result<Running> {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let stdin = child.stdin.take();
    let stdout = child.stdout.take().map(Collector::start);
    let stderr = child.stderr.take().map(Collector::start);
    let child = Arc::new(Mutex::new(child));
    let (tx, ended) = async_channel::bounded(1);
    let watched = child.clone();
    thread::spawn(move || {
        let code = wait(&watched);
        let finished = Finished {
            code,
            stdout: stdout.map(Collector::finish).unwrap_or_default(),
            stderr: stderr.map(Collector::finish).unwrap_or_default(),
        };
        let _ = tx.send_blocking(finished);
    });
    Ok(Running {
        child,
        stdin,
        ended,
    })
}

impl Running {
    /// Delivers once, when the process has ended and its output is read. Closed unanswered when
    /// the watcher thread died.
    pub fn ended(&self) -> async_channel::Receiver<Finished> {
        self.ended.clone()
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        {
            let mut child = lock(&self.child);
            // Already ended, or not killable: nothing to do either way.
            let _ = child.kill();
            let _ = child.wait();
        }
        drop(self.stdin.take());
    }
}

fn lock(child: &Mutex<Child>) -> MutexGuard<'_, Child> {
    child.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Polls instead of blocking in `wait()`: `Drop` needs the same lock to kill the process.
fn wait(child: &Mutex<Child>) -> Option<i32> {
    loop {
        let status = lock(child).try_wait();
        match status {
            Ok(Some(status)) => return status.code(),
            Ok(None) => thread::sleep(WATCH_EVERY),
            Err(_) => return None,
        }
    }
}

/// Reads one pipe on a thread of its own. On Unix the pipe is non-blocking and the thread polls
/// it, so it ends when told to even if a grandchild still holds the other end; a blocking read
/// would stay in `read()` for as long as that process lives, with its thread and descriptor. On
/// Windows the read blocks (std has no non-blocking pipe there): the thread then ends with the
/// last process that holds the pipe, and `finish` does not wait for it.
struct Collector {
    text: Arc<Mutex<Vec<u8>>>,
    stop: Arc<AtomicBool>,
    reader: JoinHandle<()>,
}

/// A pipe end of the helper that can be made non-blocking.
trait Pipe: Read + Send + 'static {
    fn make_nonblocking(&self);
}

impl Pipe for ChildStdout {
    fn make_nonblocking(&self) {
        nonblocking(self);
    }
}

impl Pipe for ChildStderr {
    fn make_nonblocking(&self) {
        nonblocking(self);
    }
}

#[cfg(unix)]
fn nonblocking(fd: &impl std::os::fd::AsRawFd) {
    let fd = fd.as_raw_fd();
    // SAFETY: `fcntl` with F_GETFL / F_SETFL reads and writes the status flags of a descriptor
    // this process owns (`fd` is borrowed from a live pipe end); no memory is involved.
    unsafe {
        let flags = libc::fcntl(fd, libc::F_GETFL);
        if flags >= 0 {
            libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK);
        }
    }
}

#[cfg(not(unix))]
fn nonblocking<T>(_: &T) {}

impl Collector {
    fn start(mut pipe: impl Pipe) -> Collector {
        pipe.make_nonblocking();
        let text = Arc::new(Mutex::new(Vec::new()));
        let sink = text.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let reader = thread::spawn(move || {
            let mut chunk = [0u8; 4096];
            while !stopped.load(Ordering::Acquire) {
                match pipe.read(&mut chunk) {
                    Ok(0) => break,
                    Ok(n) => {
                        let mut kept = sink.lock().unwrap_or_else(PoisonError::into_inner);
                        let room = KEEP.saturating_sub(kept.len()).min(n);
                        kept.extend_from_slice(&chunk[..room]);
                    }
                    Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                        thread::sleep(READ_POLL);
                    }
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                    Err(_) => break,
                }
            }
        });
        Collector { text, stop, reader }
    }

    /// What was read, once the pipe ended or `DRAIN` passed; then the thread is told to stop.
    fn finish(self) -> String {
        let deadline = Instant::now() + DRAIN;
        while !self.reader.is_finished() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }
        self.stop.store(true, Ordering::Release);
        // A polling reader ends within one `READ_POLL`; a blocked Windows one is left to end with
        // its pipe.
        let deadline = Instant::now() + STOP_WAIT;
        while !self.reader.is_finished() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }
        if self.reader.is_finished() {
            let _ = self.reader.join();
        }
        let text = self.text.lock().unwrap_or_else(PoisonError::into_inner);
        String::from_utf8_lossy(&text).into_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signin_proto::encode;

    const SECRET: &str = "s3cr3t-session-value";

    fn cookie(name: &str, domain: &str, value: &str) -> LoginCookie {
        LoginCookie {
            name: name.into(),
            value: value.into(),
            domain: domain.into(),
            path: "/".into(),
            expires_unix: Some(1_900_000_000),
            secure: true,
            http_only: true,
        }
    }

    fn session() -> Vec<LoginCookie> {
        vec![cookie("Session_id", ".yandex.ru", SECRET)]
    }

    fn finished(code: Option<i32>, stdout: &str, stderr: &str) -> Finished {
        Finished {
            code,
            stdout: stdout.into(),
            stderr: stderr.into(),
        }
    }

    /// A stand-in for the helper: `sh -c script`, with `line` as `$1`.
    fn script(script: &str, line: &str) -> Command {
        let mut command = Command::new("sh");
        command.args(["-c", script, "sh", line]);
        command
    }

    /// What the app would do, blocking: start, wait for the end, map it.
    fn run(command: Command) -> Outcome {
        let running = start(command).expect("sh starts");
        let ended = running.ended().recv_blocking().expect("the watcher ends");
        outcome(Ok(ended))
    }

    #[test]
    fn exit_zero_with_the_session_line_is_the_cookies() {
        let line = encode(&session());
        let Outcome::Cookies(cookies) = outcome(Ok(finished(Some(0), &format!("{line}\n"), "")))
        else {
            panic!("not the cookies");
        };
        assert_eq!(cookies.len(), 1);
        assert_eq!(cookies[0].name, "Session_id");
    }

    #[test]
    fn a_closed_window_is_closed() {
        assert!(matches!(
            outcome(Ok(finished(Some(3), "", ""))),
            Outcome::Closed
        ));
    }

    #[test]
    fn every_other_end_is_unavailable() {
        let line = encode(&session());
        let doubled = format!("{line}\n{line}");
        let bad_lines = ["", "not json", "{\"cookies\":[]}", doubled.as_str()];
        for bad in bad_lines {
            assert!(
                matches!(
                    outcome(Ok(finished(Some(0), bad, ""))),
                    Outcome::Unavailable(Failure::Other)
                ),
                "exit 0 with {} bytes of output",
                bad.len()
            );
        }
        // 5 (our own closed stdin), a panic, a missing library, an unknown code, a signal.
        for code in [Some(5), Some(101), Some(127), Some(2), Some(-1), None] {
            assert!(
                matches!(
                    outcome(Ok(finished(code, &line, ""))),
                    Outcome::Unavailable(Failure::Other)
                ),
                "{code:?}"
            );
        }
        assert!(matches!(
            outcome(Err(io::ErrorKind::NotFound)),
            Outcome::Unavailable(Failure::Other)
        ));
    }

    #[test]
    fn exit_four_names_what_is_missing_by_the_fixed_word() {
        let cases = [
            ("gtk-unavailable\n", Failure::NoDisplay),
            ("webview-unavailable\n", Failure::NoWebView),
            // Library noise before the word, and a word that is not one.
            ("libEGL warning: x\n\ngtk-unavailable\n", Failure::NoDisplay),
            ("", Failure::Other),
            ("something else\n", Failure::Other),
        ];
        for (stderr, expected) in cases {
            let Outcome::Unavailable(failure) = outcome(Ok(finished(Some(4), "", stderr))) else {
                panic!("exit 4 is unavailable");
            };
            assert_eq!(failure, expected, "{stderr:?}");
        }
    }

    #[test]
    fn the_failure_texts_are_fixed_and_name_what_to_install() {
        for failure in [Failure::NoDisplay, Failure::NoWebView, Failure::Other] {
            assert!(failure.text().starts_with("Не удалось открыть окно входа"));
        }
        assert!(Failure::NoWebView.text().contains("установите"));
        assert_ne!(Failure::NoDisplay.text(), Failure::NoWebView.text());
    }

    #[test]
    fn a_helper_that_prints_the_line_and_exits_zero_gives_the_cookies() {
        let line = encode(&session());
        let Outcome::Cookies(cookies) = run(script("printf '%s\\n' \"$1\"; exit 0", &line)) else {
            panic!("not the cookies");
        };
        assert_eq!(cookies[0].value, SECRET);
    }

    #[test]
    fn exit_three_and_exit_four_of_a_real_process() {
        assert!(matches!(run(script("exit 3", "")), Outcome::Closed));
        let command = script(
            "echo 'libEGL warning: x' >&2; echo gtk-unavailable >&2; exit 4",
            "",
        );
        assert!(matches!(
            run(command),
            Outcome::Unavailable(Failure::NoDisplay)
        ));
    }

    #[test]
    fn a_process_that_cannot_be_started_is_unavailable() {
        let error = match start(Command::new("/nonexistent/sign-in-helper")) {
            Ok(_) => panic!("started"),
            Err(error) => error,
        };
        assert!(matches!(
            outcome(Err(error.kind())),
            Outcome::Unavailable(Failure::Other)
        ));
    }

    /// WebKit's processes inherit the helper's pipes and can outlive it: the end of the output is
    /// not waited for beyond `DRAIN`.
    #[cfg(unix)]
    #[test]
    fn a_grandchild_holding_the_pipe_does_not_hold_the_outcome() {
        let line = encode(&session());
        let started = Instant::now();
        let command = script("printf '%s\\n' \"$1\"; (sleep 4 &); exit 0", &line);
        assert!(matches!(run(command), Outcome::Cookies(_)));
        assert!(started.elapsed() < Duration::from_secs(3));
    }

    /// A process that keeps the pipe open past `DRAIN` (WebKit's, a grandchild) must not keep the
    /// reader thread in `read()`: it ends, drops its descriptor, and a retry leaks nothing.
    #[cfg(unix)]
    #[test]
    fn a_reader_ends_after_the_drain_while_a_process_still_holds_the_pipe() {
        let mut holder = Command::new("sleep")
            .arg("30")
            .stdout(Stdio::piped())
            .spawn()
            .expect("sleep starts");
        let collector = Collector::start(holder.stdout.take().expect("piped"));
        let text = collector.text.clone();
        let started = Instant::now();
        assert_eq!(collector.finish(), "");
        let elapsed = started.elapsed();
        let holder_alive = holder.try_wait().expect("status").is_none();
        let _ = holder.kill();
        let _ = holder.wait();
        assert!(
            holder_alive,
            "the pipe was still held when the reader ended"
        );
        assert!(elapsed < Duration::from_secs(3), "{elapsed:?}");
        // The thread owned the other `Arc` of the text and the pipe: both are gone with it.
        assert_eq!(
            Arc::strong_count(&text),
            1,
            "the reader thread is still running"
        );
    }

    /// Dropping the guard (Отмена, the window closed, a panic) ends the process.
    #[cfg(unix)]
    #[test]
    fn dropping_the_guard_kills_the_helper() {
        let running = start(script("sleep 30", "")).expect("sh starts");
        let ended = running.ended();
        drop(running);
        let finished = ended.recv_blocking().expect("the watcher ends");
        // A process a signal killed has no exit code.
        assert_eq!(finished.code, None);
    }

    /// Nothing but an exit code is logged, on any path: not the output, not a cookie value.
    #[test]
    fn no_log_line_holds_a_cookie_value() {
        let (sink, _guards) = capture_debug_log();
        let line = encode(&session());
        // The ends of the table above, through the same function the app calls.
        let _ = run(script("printf '%s\\n' \"$1\"; exit 0", &line));
        let _ = outcome(Ok(finished(
            Some(0),
            "not json with s3cr3t-session-value",
            "",
        )));
        let _ = outcome(Ok(finished(Some(0), &format!("{line}\n{line}"), "")));
        let _ = outcome(Ok(finished(Some(101), &line, &line)));
        let _ = outcome(Err(io::ErrorKind::NotFound));
        let log = sink.text();
        assert!(log.contains("the sign-in helper ended"), "{log}");
        assert!(!log.contains(SECRET), "{log}");
        assert!(!format!("{:?}", finished(Some(0), &line, &line)).contains(SECRET));
        assert!(!format!("{:?}", outcome(Ok(finished(Some(0), &line, "")))).contains(SECRET));
    }

    #[derive(Clone, Default)]
    struct LogSink(Arc<Mutex<Vec<u8>>>);

    impl io::Write for LogSink {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl tracing_subscriber::fmt::MakeWriter<'_> for LogSink {
        type Writer = Self;
        fn make_writer(&self) -> Self {
            self.clone()
        }
    }

    impl LogSink {
        fn text(&self) -> String {
            String::from_utf8_lossy(&self.0.lock().unwrap()).into_owned()
        }
    }

    /// What the tracing macros print at `debug` and above on this thread until the guards drop.
    /// The second dispatcher makes tracing rebuild callsite interest from all of them (see the same
    /// helper in `yandex_backend`'s tests).
    fn capture_debug_log() -> (
        LogSink,
        (
            tracing::subscriber::DefaultGuard,
            tracing::dispatcher::Dispatch,
        ),
    ) {
        let sink = LogSink::default();
        let guard = tracing::subscriber::set_default(
            tracing_subscriber::fmt()
                .with_writer(sink.clone())
                .with_max_level(tracing::Level::DEBUG)
                .with_ansi(false)
                .finish(),
        );
        let second = tracing::Dispatch::new(tracing::subscriber::NoSubscriber::default());
        (sink, (guard, second))
    }
}
