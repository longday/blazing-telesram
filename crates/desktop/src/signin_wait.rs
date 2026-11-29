//! The window the app shows while the sign-in helper has the user's attention (design D7, "App"):
//! «Ожидание входа в браузере…» with Отмена, or the fixed failure text with Закрыть. The sign-in
//! itself happens in the helper process (`signin_proc`); this window starts it and acts on how it
//! ended.
//!
//! The cookies a helper hands over go to `verify` and `Session::save` and nowhere else.

use crate::signin_proc::{self, Failure, Outcome, Running};
use crate::theme::{BG, INK, MUTED};
use crate::widgets::button;
use gpui::{prelude::*, *};
use std::io;
use std::process::Command;
use yandex_proto::runtime::RuntimeDir;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// The helper's window is open.
    Waiting,
    /// The helper handed the cookies over; the server is asked who they belong to.
    Verifying,
    /// Web sign-in is unavailable: the text, and Закрыть.
    Failed(Failure),
}

pub struct SignInWait {
    runtime: RuntimeDir,
    /// How a helper is started; tests replace it.
    launch: fn() -> io::Result<Command>,
    state: State,
    /// Dropping it kills the process.
    helper: Option<Running>,
}

/// Not the helper window's title: that one is «Вход в Яндекс».
const TITLE: &str = crate::WINDOW_TITLE;

/// Closing this window before sign-in completes quits the app without writing anything.
pub fn open(runtime: RuntimeDir, cx: &mut App) -> Result<WindowHandle<SignInWait>, String> {
    let bounds = crate::fitted_window_bounds(size(px(460.), px(200.)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some(TITLE.into()),
            ..Default::default()
        }),
        ..Default::default()
    };
    cx.open_window(options, |window, cx| {
        // The title of the options alone left the title empty under sway (Wayland).
        window.set_window_title(TITLE);
        cx.new(|cx| SignInWait::new(runtime, signin_proc::command, window, cx))
    })
    .map_err(|error| error.to_string())
}

impl SignInWait {
    fn new(
        runtime: RuntimeDir,
        launch: fn() -> io::Result<Command>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> SignInWait {
        let mut this = SignInWait {
            runtime,
            launch,
            state: State::Waiting,
            helper: None,
        };
        this.start(window, cx);
        this
    }

    /// Starts a helper and, when it ends, acts on how.
    fn start(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.state = State::Waiting;
        cx.notify();
        let started = (self.launch)().and_then(signin_proc::start);
        let running = match started {
            Ok(running) => running,
            Err(error) => {
                let outcome = signin_proc::outcome(Err(error.kind()));
                return self.settle(outcome, window, cx);
            }
        };
        let ended = running.ended();
        self.helper = Some(running);
        cx.spawn_in(window, async move |this, cx| {
            let outcome =
                signin_proc::outcome(ended.recv().await.map_err(|_| io::ErrorKind::Other));
            let _ = this.update_in(cx, |this, window, cx| this.settle(outcome, window, cx));
        })
        .detach();
    }

    fn settle(&mut self, outcome: Outcome, window: &Window, cx: &mut Context<Self>) {
        // The helper has ended, or is not wanted any more.
        self.helper = None;
        match outcome {
            Outcome::Closed => self.quit(cx),
            Outcome::Unavailable(failure) => {
                self.state = State::Failed(failure);
                cx.notify();
            }
            Outcome::Cookies(cookies) => {
                self.state = State::Verifying;
                cx.notify();
                let verified =
                    crate::verify(cookies.into_iter().map(crate::session_cookie).collect());
                cx.spawn_in(window, async move |this, cx| {
                    let reply = verified.recv().await;
                    let _ = this.update_in(cx, |this, window, cx| match reply {
                        Ok((cookies, result)) => {
                            match crate::store_session(&this.runtime, cookies, result) {
                                Ok(session) => {
                                    tracing::info!("signed in");
                                    // Open the next window first: closing the last one quits the app.
                                    crate::open_chat_window(this.runtime.clone(), session, cx);
                                    window.remove_window();
                                }
                                Err(error) => {
                                    // As on macOS: back to waiting for a sign-in. The helper's
                                    // store is fresh each time, so the user signs in again.
                                    tracing::warn!(%error, "sign-in verification failed");
                                    this.start(window, cx);
                                }
                            }
                        }
                        Err(_) => {
                            tracing::warn!("sign-in verification did not answer");
                            this.state = State::Failed(Failure::Other);
                            cx.notify();
                        }
                    });
                })
                .detach();
            }
        }
    }

    /// Отмена, Закрыть and a closed helper window: nothing is stored.
    fn quit(&mut self, cx: &mut Context<Self>) {
        // `cx.quit()` may end the process before the entity is dropped.
        self.helper = None;
        cx.quit();
    }
}

impl Render for SignInWait {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (title, note, action) = match self.state {
            State::Waiting => (
                "Ожидание входа в браузере…",
                "Окно входа открыто отдельно. Это окно закроется, когда вход будет завершён.",
                "Отмена",
            ),
            State::Verifying => ("Проверяем вход…", "", "Отмена"),
            State::Failed(failure) => (failure.text(), "", "Закрыть"),
        };
        div()
            .size_full()
            .bg(rgb(BG))
            .text_color(rgb(INK))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_4()
            .p_6()
            .child(div().text_size(px(17.)).text_center().child(title))
            .when(!note.is_empty(), |d| {
                d.child(
                    div()
                        .text_size(px(13.))
                        .text_color(rgb(MUTED))
                        .text_center()
                        .child(note),
                )
            })
            .child(
                button("sign-in-wait-action", action)
                    .on_click(cx.listener(|this, _, _, cx| this.quit(cx))),
            )
    }
}

#[cfg(test)]
mod tests {
    // Not `use super::*`: it would bring `gpui::test` in and `#[gpui::test]` would expand into
    // itself.
    use super::{SignInWait, State};
    use crate::signin_proc::Failure;
    use gpui::{TestAppContext, WindowHandle};
    use std::io;
    use std::process::Command;
    use std::time::{Duration, Instant};
    use yandex_proto::runtime::RuntimeDir;

    fn runtime() -> (tempfile::TempDir, RuntimeDir) {
        let dir = tempfile::tempdir().unwrap();
        let runtime = RuntimeDir::new(dir.path());
        (dir, runtime)
    }

    fn open(
        cx: &mut TestAppContext,
        launch: fn() -> io::Result<Command>,
    ) -> (tempfile::TempDir, WindowHandle<SignInWait>) {
        let (dir, runtime) = runtime();
        // The helper is a real process: its end arrives from another thread.
        cx.executor().allow_parking();
        let window = cx.add_window(|window, cx| SignInWait::new(runtime, launch, window, cx));
        (dir, window)
    }

    fn state(cx: &mut TestAppContext, window: &WindowHandle<SignInWait>) -> State {
        window.read_with(cx, |view, _| view.state).unwrap()
    }

    /// Lets the executor run until the view leaves `Waiting`.
    fn settled(cx: &mut TestAppContext, window: &WindowHandle<SignInWait>) -> State {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            cx.run_until_parked();
            let now = state(cx, window);
            if now != State::Waiting || Instant::now() > deadline {
                return now;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn sh(script: &'static str) -> io::Result<Command> {
        let mut command = Command::new("sh");
        command.args(["-c", script]);
        Ok(command)
    }

    #[gpui::test]
    fn a_helper_that_says_gtk_unavailable_shows_the_fixed_text(cx: &mut TestAppContext) {
        let (dir, window) = open(cx, || {
            sh("echo libEGL warning >&2; echo gtk-unavailable >&2; exit 4")
        });
        assert_eq!(settled(cx, &window), State::Failed(Failure::NoDisplay));
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[gpui::test]
    fn a_helper_that_cannot_be_started_shows_the_generic_text(cx: &mut TestAppContext) {
        let (_dir, window) = open(cx, || {
            Err(io::Error::new(
                io::ErrorKind::NotFound,
                "/home/someone/secret-path",
            ))
        });
        assert_eq!(state(cx, &window), State::Failed(Failure::Other));
    }

    #[gpui::test]
    fn a_closed_helper_window_quits_and_stores_nothing(cx: &mut TestAppContext) {
        let (dir, window) = open(cx, || sh("exit 3"));
        // `settled` would wait for a state change that never comes: wait for the helper to go.
        let deadline = Instant::now() + Duration::from_secs(10);
        while window
            .read_with(cx, |view, _| view.helper.is_some())
            .unwrap()
        {
            assert!(Instant::now() < deadline, "the helper's end was not seen");
            cx.run_until_parked();
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[gpui::test]
    fn cancel_kills_the_helper_and_stores_nothing(cx: &mut TestAppContext) {
        let (dir, window) = open(cx, || sh("sleep 30"));
        assert_eq!(state(cx, &window), State::Waiting);
        let ended = window
            .read_with(cx, |view, _| view.helper.as_ref().unwrap().ended())
            .unwrap();
        window.update(cx, |view, _, cx| view.quit(cx)).unwrap();
        assert!(
            window
                .read_with(cx, |view, _| view.helper.is_none())
                .unwrap()
        );
        // A process a signal killed has no exit code; the watcher thread reports it.
        let finished = ended.recv_blocking().expect("the watcher ends");
        assert!(format!("{finished:?}").contains("code: None"));
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}
