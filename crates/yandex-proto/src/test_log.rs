//! Test helper: captures `tracing` output into a string.

use std::io;
use std::sync::{Arc, LazyLock, Mutex};

use tracing::Dispatch;
use tracing::subscriber::{DefaultGuard, NoSubscriber};
use tracing_subscriber::fmt::MakeWriter;

/// A second dispatcher that lives as long as the test process and is interested in nothing.
///
/// With exactly one dispatcher registered, tracing builds a callsite's interest, on its first
/// hit, from the *hitting thread's* default dispatcher. Tests run on parallel threads and a
/// capture is a thread default, so a callsite first hit by a test thread that has no capture
/// is cached as disabled for every thread: a capture installed by a test running at the same
/// time then misses that record, and only a later dispatcher registration would re-enable it.
/// With two dispatchers registered the interest is built from all of them, whoever hits first.
static ANCHOR: LazyLock<Dispatch> = LazyLock::new(|| Dispatch::new(NoSubscriber::default()));

#[derive(Clone, Default)]
pub(crate) struct Capture(Arc<Mutex<Vec<u8>>>);

impl Capture {
    /// Captures everything down to TRACE for the current thread; use it from a current-thread
    /// runtime (`#[tokio::test]`) so every task runs under it.
    pub fn install(&self) -> DefaultGuard {
        self.install_at(tracing::Level::TRACE)
    }

    pub fn install_at(&self, level: tracing::Level) -> DefaultGuard {
        LazyLock::force(&ANCHOR);
        let subscriber = tracing_subscriber::fmt()
            .with_writer(self.clone())
            .with_max_level(level)
            .with_ansi(false)
            .finish();
        tracing::subscriber::set_default(subscriber)
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().unwrap()).into_owned()
    }

    /// Fails when any of `secrets` appears in the captured output.
    pub fn assert_absent(&self, secrets: &[&str]) {
        let text = self.text();
        for secret in secrets {
            assert!(
                !text.contains(secret),
                "{secret:?} leaked into the log:\n{text}"
            );
        }
    }
}

impl io::Write for Capture {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl MakeWriter<'_> for Capture {
    type Writer = Self;

    fn make_writer(&self) -> Self {
        self.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One callsite, hit from two threads, like a `debug!` in library code that many tests reach.
    fn probe() {
        tracing::debug!("first-hit probe");
    }

    /// A callsite whose first hit comes from a thread with no subscriber of its own, while this
    /// capture is the only dispatcher alive, must still reach the capture: tracing builds the
    /// callsite's interest from the hitting thread's default, which would otherwise disable it
    /// for every thread until the next dispatcher is registered.
    #[test]
    fn a_callsite_first_hit_by_a_bare_thread_is_still_captured() {
        let capture = Capture::default();
        let _guard = capture.install_at(tracing::Level::DEBUG);
        std::thread::spawn(probe).join().unwrap();
        probe();
        assert!(
            capture.text().contains("first-hit probe"),
            "{}",
            capture.text()
        );
    }
}
