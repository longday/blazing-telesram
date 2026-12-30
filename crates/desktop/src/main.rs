mod alerts;
#[cfg(target_os = "macos")]
mod audio;
#[cfg(any(not(target_os = "macos"), test))]
mod audio_pcm;
#[cfg(any(windows, test))]
mod badge_windows;
mod chat_dialog;
mod desktop;
#[cfg(target_os = "macos")]
mod dock;
mod format;
mod info_panel;
mod input;
mod keys;
mod logging;
#[cfg(target_os = "macos")]
mod login;
mod login_cookies;
mod media_view;
mod new_chat;
#[cfg(target_os = "macos")]
mod notifier;
#[cfg(target_os = "linux")]
mod notifier_linux;
#[cfg(any(windows, test))]
mod notifier_windows;
mod player;
mod popover;
mod profile;
mod reactors;
mod search_results;
mod selection;
#[cfg(not(target_os = "macos"))]
mod signin_helper;
#[cfg(any(not(target_os = "macos"), test))]
mod signin_proc;
#[cfg(any(not(target_os = "macos"), test))]
mod signin_proto;
#[cfg(not(target_os = "macos"))]
mod signin_wait;
mod status_form;
mod store;
#[cfg(test)]
mod tests;
mod text_lines;
mod theme;
mod threads;
mod timeline;
mod user_card;
mod viewer;
mod widgets;
mod window_chrome;
mod yandex_backend;

use bt_chat_core::model::{ChatId, UserId};
use bt_chat_core::{ChatClient, ClientConfig};
use desktop::{
    CopySelection, Desktop, Dismiss, Quit, Search, SelectAllText, ToggleLog, ViewerNext, ViewerPrev,
};
use format::Clock;
use gpui::{prelude::*, *};
use keys::Shortcut;
#[cfg(target_os = "macos")]
use login::SignInWindow;
use login_cookies::LoginCookie;
use player::PlayerEvent;
use store::{ChatStore, SessionState, StoreEvent};
use yandex_backend::{YandexBackend, parse_write_only};
use yandex_proto::bootstrap::{BootstrapError, RegistryEndpoints, bootstrap};
use yandex_proto::runtime::RuntimeDir;
use yandex_proto::session::{Identity, Session, SessionCookie};

/// The title of the chat window and of the sign-in waiting window.
const WINDOW_TITLE: &str = "Blazing Telesram";

/// `BT_WRITE_ONLY_CHAT`, read once at startup.
struct WriteOnly(Option<ChatId>);

impl Global for WriteOnly {}

fn main() {
    // The sign-in helper is this executable started with one argument; it must run before anything
    // else, GPUI included (design D7).
    #[cfg(not(target_os = "macos"))]
    if signin_proto::is_helper(std::env::args()) {
        signin_helper::run();
    }
    // Nothing can be logged before the runtime directory and filter are known.
    let runtime = RuntimeDir::from_env().map_err(|e| e.to_string());
    let started = runtime.and_then(|runtime| {
        let write_only = parse_write_only(std::env::var("BT_WRITE_ONLY_CHAT").ok())?;
        logging::init(runtime.path()).map(|log| (runtime, log, write_only))
    });
    let (runtime, log, write_only) = match started {
        Ok(started) => started,
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(2);
        }
    };
    tracing::info!(version = env!("CARGO_PKG_VERSION"), write_only = ?write_only.as_ref().map(|c| &c.0), "starting");
    Application::new().run(move |cx: &mut App| {
        cx.set_global(log);
        cx.set_global(WriteOnly(write_only));
        // Before any window: the player reads it when the first voice message is clicked.
        #[cfg(target_os = "macos")]
        cx.set_global(player::AudioFactory(audio::output));
        #[cfg(not(target_os = "macos"))]
        cx.set_global(player::AudioFactory(audio_pcm::output));
        // Before any window: `Desktop` creates its `Alerts` from it. Linux has a notifier and no
        // badge (design D10); Windows has both (the badge is XP-B 7.1).
        #[cfg(target_os = "macos")]
        cx.set_global(alerts::AlertsFactory(|| alerts::Platform {
            badge: dock::badge(),
            notifier: notifier::create(),
        }));
        #[cfg(target_os = "linux")]
        cx.set_global(alerts::AlertsFactory(|| alerts::Platform {
            badge: None,
            notifier: notifier_linux::create(),
        }));
        #[cfg(windows)]
        cx.set_global(alerts::AlertsFactory(|| alerts::Platform {
            badge: badge_windows::badge(),
            notifier: notifier_windows::create(),
        }));
        input::bind(cx);
        let app = Some("BlazingTelesram");
        cx.bind_keys(
            keys::bindings(Shortcut::Search, Search, app)
                .into_iter()
                .chain(keys::bindings(Shortcut::ToggleLog, ToggleLog, app))
                .chain([
                    KeyBinding::new("escape", Dismiss, app),
                    KeyBinding::new("secondary-c", CopySelection, app),
                    KeyBinding::new("secondary-a", SelectAllText, app),
                    KeyBinding::new("left", ViewerPrev, app),
                    KeyBinding::new("right", ViewerNext, app),
                ]),
        );
        cx.bind_keys(keys::bindings(Shortcut::Quit, Quit, None));
        cx.on_action(|_: &Quit, cx| cx.quit());
        quit_when_no_window_is_left(cx, |cx| cx.quit());
        match Session::load(&runtime) {
            Ok(Some(session)) => open_chat_window(runtime, session, cx),
            Ok(None) => open_sign_in(runtime, cx),
            Err(error) => {
                tracing::error!(%error, "cannot read the stored session");
                cx.quit();
            }
        }
        cx.activate(true);
    });
}

/// Quits once the last window is gone. gpui 0.2.2's X11 client runs the close callbacks with its
/// state borrowed, and `quit` borrows it again (`RefCell already borrowed`, exit 101), so off
/// macOS the quit runs from a task, after the event handler has returned. macOS quits at once.
fn quit_when_no_window_is_left(cx: &mut App, quit: impl Fn(&mut App) + Clone + 'static) {
    cx.on_window_closed(move |cx| {
        if !cx.windows().is_empty() {
            return;
        }
        #[cfg(target_os = "macos")]
        quit(cx);
        #[cfg(not(target_os = "macos"))]
        {
            let quit = quit.clone();
            cx.spawn(async move |cx| {
                let _ = cx.update(|cx| quit(cx));
            })
            .detach();
        }
    })
    .detach();
}

fn session_cookie(cookie: LoginCookie) -> SessionCookie {
    SessionCookie {
        name: cookie.name,
        value: cookie.value,
        domain: cookie.domain,
        path: cookie.path,
        expires_unix: cookie.expires_unix,
        secure: cookie.secure,
        http_only: cookie.http_only,
    }
}

/// Runs the HTTP bootstrap on a throwaway Tokio runtime: reqwest needs one, GPUI has none.
fn verify(
    cookies: Vec<SessionCookie>,
) -> async_channel::Receiver<(Vec<SessionCookie>, Result<Identity, BootstrapError>)> {
    let (tx, rx) = async_channel::bounded(1);
    std::thread::spawn(move || {
        let result = match tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            Ok(runtime) => runtime.block_on(bootstrap(&RegistryEndpoints::production(), &cookies)),
            Err(error) => Err(BootstrapError::Network(error.to_string())),
        };
        let _ = tx.send_blocking((cookies, result));
    });
    rx
}

/// What a finished verification becomes: the session on disk, or the reason it is not.
fn store_session(
    runtime: &RuntimeDir,
    cookies: Vec<SessionCookie>,
    verified: Result<Identity, BootstrapError>,
) -> Result<Session, String> {
    match verified {
        Ok(identity) => {
            let session = Session { cookies, identity };
            session
                .save(runtime)
                .map(|()| session)
                .map_err(|e| e.to_string())
        }
        Err(error) => Err(error.to_string()),
    }
}

/// Closing this window before sign-in completes quits the app without writing anything.
#[cfg(target_os = "macos")]
fn open_sign_in(runtime: RuntimeDir, cx: &mut App) {
    let opened = login::open_sign_in_window(cx, move |cookies, window, cx| {
        let Some(handle) = window.window_handle().downcast::<SignInWindow>() else {
            return;
        };
        let verified = verify(cookies.into_iter().map(session_cookie).collect());
        let runtime = runtime.clone();
        cx.spawn(async move |cx| {
            let Ok((cookies, result)) = verified.recv().await else {
                return;
            };
            let _ = cx.update(|cx| {
                match store_session(&runtime, cookies, result) {
                    Ok(session) => {
                        tracing::info!("signed in");
                        // Open the next window first: closing the last one quits the app.
                        open_chat_window(runtime, session, cx);
                        let _ = handle.update(cx, |_, window, _| window.remove_window());
                    }
                    Err(error) => {
                        tracing::warn!(%error, "sign-in verification failed");
                        let _ = handle.update(cx, |view, _, _| view.resume_polling());
                    }
                }
            });
        })
        .detach();
    });
    if let Err(error) = opened {
        tracing::error!(%error, "cannot open the sign-in window");
        cx.quit();
    }
}

/// Off macOS the web sign-in is a helper process (design D7); this window waits for it. Closing
/// the window before sign-in completes quits the app without writing anything.
#[cfg(not(target_os = "macos"))]
fn open_sign_in(runtime: RuntimeDir, cx: &mut App) {
    if let Err(error) = signin_wait::open(runtime, cx) {
        tracing::error!(%error, "cannot open the sign-in window");
        cx.quit();
    }
}

/// `$HOME/Downloads`, the one place saved originals go on macOS. A missing, empty or relative
/// `HOME` gives `None`, and every download then fails with a destination error.
#[cfg(target_os = "macos")]
fn downloads_dir(home: Option<std::ffi::OsString>) -> Option<std::path::PathBuf> {
    let home = std::path::PathBuf::from(home?);
    home.is_absolute().then(|| home.join("Downloads"))
}

/// The user's Downloads folder, absolute or `None` (every download then fails with a destination
/// error): on macOS `$HOME/Downloads`; on Windows the known folder (it follows a redirected
/// one) and on Linux `XDG_DOWNLOAD_DIR` of `user-dirs.dirs`, both through `dirs`.
fn user_downloads_dir() -> Option<std::path::PathBuf> {
    #[cfg(target_os = "macos")]
    {
        downloads_dir(std::env::var_os("HOME"))
    }
    #[cfg(not(target_os = "macos"))]
    {
        dirs::download_dir().filter(|dir| dir.is_absolute())
    }
}

fn open_chat_window(runtime: RuntimeDir, session: Session, cx: &mut App) {
    let account = UserId(session.identity.xiva_user().to_owned());
    let mut config = ClientConfig::new(runtime.path(), runtime.session_file(), account);
    config.downloads_dir = user_downloads_dir();
    let write_only = cx.global::<WriteOnly>().0.clone();
    let client = match ChatClient::spawn(YandexBackend::new(session, write_only), config) {
        Ok(client) => client,
        Err(error) => {
            tracing::error!(%error, "cannot start the chat client");
            return cx.quit();
        }
    };
    let events = client.events();
    // The forwarder owns the client: it stops once the store drops its command sender.
    let (commands, command_rx) = async_channel::unbounded();
    std::thread::spawn(move || {
        while let Ok(command) = command_rx.recv_blocking() {
            client.send(command);
        }
    });
    let store = cx.new(|cx| ChatStore::new(events, commands, cx));
    // The sidebar badge counts unread threads from the first frame: nothing waits for a chat list.
    store.update(cx, |store, _| store.ask_threads());
    let bounds = fitted_window_bounds(size(px(1180.), px(800.)), cx);
    let window_store = store.clone();
    let opened = cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(850.), px(560.))),
            titlebar: Some(TitlebarOptions {
                title: Some(WINDOW_TITLE.into()),
                ..Default::default()
            }),
            window_decorations: window_chrome::REQUESTED,
            ..Default::default()
        },
        |window, cx| {
            // The title of the options alone left the title empty under sway (Wayland).
            window.set_window_title(WINDOW_TITLE);
            cx.new(|cx| Desktop::new(window_store, Clock::system(), window, cx))
        },
    );
    let handle = match opened {
        Ok(handle) => handle,
        Err(error) => {
            tracing::error!(%error, "cannot open the chat window");
            return cx.quit();
        }
    };
    // The video hand-off (design D8): the system opens the copy the player checked. The arm is not
    // run by any test (the test platform's `open_with_system` is `unimplemented!()`).
    match handle.read(cx).map(|desktop| desktop.player.clone()) {
        Ok(player) => cx
            .subscribe(&player, |_, event: &PlayerEvent, cx| {
                let PlayerEvent::OpenExternal(path) = event;
                cx.open_with_system(path);
            })
            .detach(),
        Err(error) => {
            tracing::error!(%error, "cannot reach the chat window");
            return cx.quit();
        }
    }
    // Expiry and sign-out both lead back to the sign-in window.
    cx.subscribe(&store, move |store, event, cx| {
        if *event == StoreEvent::Session && store.read(cx).session() != SessionState::Active {
            open_sign_in(runtime.clone(), cx);
            let _ = handle.update(cx, |_, window, _| window.remove_window());
        } else if let StoreEvent::Reveal(path) = event {
            cx.reveal_path(path);
        }
    })
    .detach();
}

/// The size and place of the first window on macOS: `preferred` centred in the primary screen
/// area left by the menu bar and Dock, shrunk so that the window, title bar included, fits it.
#[cfg(target_os = "macos")]
pub(crate) fn fitted_window_bounds(preferred: Size<Pixels>, cx: &App) -> Bounds<Pixels> {
    use objc2_app_kit::{NSScreen, NSWindow, NSWindowStyleMask};
    let Some(mtm) = objc2::MainThreadMarker::new() else {
        return Bounds::centered(None, preferred, cx);
    };
    let (Some(screen), Some(primary)) = (NSScreen::mainScreen(mtm), cx.primary_display()) else {
        return Bounds::centered(None, preferred, cx);
    };
    let visible = screen.visibleFrame();
    let content =
        NSWindow::contentRectForFrameRect_styleMask(visible, NSWindowStyleMask::Titled, mtm);
    let fitted = preferred.min(&size(
        px(content.size.width as f32),
        px(content.size.height as f32),
    ));
    // gpui takes the frame's top-left corner with the content size. AppKit measures y up from the primary
    // screen's bottom edge; gpui measures it down from its top edge.
    let top = primary.bounds().size.height - px((visible.origin.y + visible.size.height) as f32);
    let frame_height = fitted.height + px((visible.size.height - content.size.height) as f32);
    let origin = point(
        px(visible.origin.x as f32) + (px(visible.size.width as f32) - fitted.width) / 2.,
        top + (px(visible.size.height as f32) - frame_height) / 2.,
    );
    Bounds::new(origin, fitted)
}

/// The same elsewhere: `preferred` centred on the primary display, which has no menu bar. The
/// task bar and the title bar are not in `bounds()`, so a fixed margin stays free (design D6).
#[cfg(not(target_os = "macos"))]
pub(crate) fn fitted_window_bounds(preferred: Size<Pixels>, cx: &App) -> Bounds<Pixels> {
    match cx.primary_display() {
        Some(display) => fit_in(preferred, display.bounds()),
        None => Bounds::centered(None, preferred, cx),
    }
}

/// Space off the display that the window never takes: a title bar and a task bar of height, and
/// the frame and some air of width.
#[cfg(any(not(target_os = "macos"), test))]
const DISPLAY_MARGIN: Size<Pixels> = Size {
    width: px(32.),
    height: px(96.),
};

/// `preferred` clamped to `display` minus the margin (never below zero) and centred on it.
#[cfg(any(not(target_os = "macos"), test))]
fn fit_in(preferred: Size<Pixels>, display: Bounds<Pixels>) -> Bounds<Pixels> {
    let width = preferred
        .width
        .min(display.size.width - DISPLAY_MARGIN.width)
        .max(px(0.));
    let height = preferred
        .height
        .min(display.size.height - DISPLAY_MARGIN.height)
        .max(px(0.));
    let origin = point(
        display.origin.x + (display.size.width - width) / 2.,
        display.origin.y + (display.size.height - height) / 2.,
    );
    Bounds::new(origin, size(width, height))
}

#[cfg(test)]
mod session_tests {
    use super::session_cookie;
    use crate::login_cookies::LoginCookie;

    #[test]
    fn login_cookie_becomes_session_cookie_unchanged() {
        let cookie = LoginCookie {
            name: "Session_id".into(),
            value: "v".into(),
            domain: "yandex.ru".into(),
            path: "/".into(),
            expires_unix: Some(1_900_000_000),
            secure: true,
            http_only: true,
        };
        let converted = session_cookie(cookie);
        assert_eq!(
            (
                converted.name.as_str(),
                converted.value.as_str(),
                converted.domain.as_str(),
                converted.path.as_str()
            ),
            ("Session_id", "v", "yandex.ru", "/")
        );
        assert_eq!(
            (
                converted.expires_unix,
                converted.secure,
                converted.http_only
            ),
            (Some(1_900_000_000), true, true)
        );
        assert_eq!(
            yandex_proto::session::cookie_header(&[converted], "yandex.ru"),
            "Session_id=v"
        );
    }
}

#[cfg(test)]
mod fit_tests {
    use super::fit_in;
    use gpui::{Bounds, point, px, size};

    fn display(x: f32, y: f32, w: f32, h: f32) -> Bounds<gpui::Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(w), px(h)))
    }

    fn fitted(preferred: (f32, f32), display: Bounds<gpui::Pixels>) -> ((f32, f32), (f32, f32)) {
        let b = fit_in(size(px(preferred.0), px(preferred.1)), display);
        (
            (f32::from(b.origin.x), f32::from(b.origin.y)),
            (f32::from(b.size.width), f32::from(b.size.height)),
        )
    }

    #[test]
    fn a_large_display_keeps_the_preferred_size_centred() {
        assert_eq!(
            fitted((1180., 800.), display(0., 0., 2560., 1440.)),
            ((690., 320.), (1180., 800.))
        );
    }

    #[test]
    fn a_small_display_shrinks_the_window_by_the_title_bar_and_task_bar_margin() {
        // 720 - 96 high; the width 1280 - 32 = 1248 is more than 1180.
        assert_eq!(
            fitted((1180., 800.), display(0., 0., 1280., 720.)),
            ((50., 48.), (1180., 624.))
        );
        // Both sides shrink: 1000 - 32 wide, 600 - 96 high.
        assert_eq!(
            fitted((1180., 800.), display(0., 0., 1000., 600.)),
            ((16., 48.), (968., 504.))
        );
    }

    #[test]
    fn a_display_smaller_than_the_margin_gives_an_empty_window_not_a_negative_one() {
        assert_eq!(
            fitted((1180., 800.), display(0., 0., 20., 50.)),
            ((10., 25.), (0., 0.))
        );
    }

    #[test]
    fn the_window_centres_on_a_display_that_does_not_start_at_the_origin() {
        assert_eq!(
            fitted((800., 600.), display(1920., -200., 1920., 1080.)),
            ((2480., 40.), (800., 600.))
        );
    }
}

#[cfg(test)]
mod downloads_dir_tests {
    use super::user_downloads_dir;

    #[cfg(target_os = "macos")]
    mod macos_rule {
        use super::super::downloads_dir;
        use std::path::PathBuf;

        #[test]
        fn the_downloads_folder_is_under_an_absolute_home() {
            assert_eq!(
                downloads_dir(Some("/Users/me".into())),
                Some(PathBuf::from("/Users/me/Downloads"))
            );
        }

        #[test]
        fn no_usable_home_means_no_destination() {
            assert_eq!(downloads_dir(None), None);
            assert_eq!(downloads_dir(Some("".into())), None);
            assert_eq!(downloads_dir(Some("relative/home".into())), None);
        }
    }

    /// Whatever the platform answers is an absolute path or nothing: never a relative one.
    #[test]
    fn the_users_downloads_folder_is_absolute_or_absent() {
        if let Some(dir) = user_downloads_dir() {
            assert!(dir.is_absolute(), "{dir:?}");
        }
    }

    /// The known folder `FOLDERID_Downloads` exists for every Windows account.
    #[cfg(windows)]
    #[test]
    fn windows_has_a_downloads_folder() {
        let dir = user_downloads_dir().expect("the Downloads known folder");
        assert!(dir.is_absolute(), "{dir:?}");
    }
}

#[cfg(test)]
mod quit_tests {
    use super::quit_when_no_window_is_left;
    use gpui::{Context, IntoElement, Render, TestAppContext, Window, WindowHandle, div};
    use std::{cell::Cell, rc::Rc};

    struct Blank;

    impl Render for Blank {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
        }
    }

    fn close(cx: &mut TestAppContext, window: &WindowHandle<Blank>) {
        window
            .update(cx, |_, window, _| window.remove_window())
            .unwrap();
    }

    /// Quits only when the last window goes. Off macOS the quit is not made inside the close
    /// callback (gpui's X11 client has its state borrowed there) but by a task right after.
    #[gpui::test]
    fn only_the_last_window_closing_quits_and_off_macos_not_inside_the_callback(
        cx: &mut TestAppContext,
    ) {
        let quits = Rc::new(Cell::new(0));
        let counted = quits.clone();
        cx.update(|cx| quit_when_no_window_is_left(cx, move |_| counted.set(counted.get() + 1)));
        let first = cx.add_window(|_, _| Blank);
        let second = cx.add_window(|_, _| Blank);

        close(cx, &first);
        cx.run_until_parked();
        assert_eq!(quits.get(), 0, "one window is still open");

        close(cx, &second);
        assert_eq!(
            quits.get(),
            if cfg!(target_os = "macos") { 1 } else { 0 },
            "the quit must not run inside the close callback off macOS"
        );
        cx.run_until_parked();
        assert_eq!(quits.get(), 1);
    }
}
