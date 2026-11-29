//! The sign-in helper process (design D7), the half that touches a window: a `tao` window with an
//! incognito `wry` view on the Telemost page. The app starts it as `--sign-in-helper` and reads its
//! exit code and one stdout line (`signin_proto`). GPUI has no web view off macOS, and a GTK web
//! view needs the GTK main loop that GPUI does not run, so the view lives in this process.
//!
//! The loop is `ControlFlow::Wait` and nothing else: `WaitUntil` wakes only after 16 to 31 s on
//! Linux (research 0.3 H5/H6). A thread sends a user event every second to poll the cookies, and a
//! second thread watches stdin. Nothing is logged or printed except the cookie line and, when no
//! window could be made, one fixed word.

use crate::login_cookies::convert_cookie;
use crate::signin_proto::{Exit, Signal, Step, Word, step};
use gpui::{Bounds, point, px, size};
use std::cell::RefCell;
use std::io::{Read, Write};
use std::rc::{Rc, Weak};
use std::time::Duration;
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoop, EventLoopBuilder};
use tao::window::WindowBuilder;
use wry::{NewWindowResponse, WebView, WebViewBuilder};

const SIGN_IN_URL: &str = "https://telemost.yandex.ru/";
const POLL_INTERVAL: Duration = Duration::from_secs(1);
const PREFERRED: (f32, f32) = (480., 720.);

/// What the helper's threads send to its event loop.
enum Wake {
    Poll,
    StdinClosed,
}

/// Runs the helper and never returns: every way out is `process::exit` with an `Exit` code.
pub fn run() -> ! {
    // Before the event loop: without a display `tao` panics instead of failing (research 0.3 H10).
    #[cfg(target_os = "linux")]
    if gtk::init().is_err() {
        unavailable(Word::GtkUnavailable);
    }
    let event_loop = EventLoopBuilder::<Wake>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    let ticker = proxy.clone();
    std::thread::spawn(move || {
        while {
            std::thread::sleep(POLL_INTERVAL);
            ticker.send_event(Wake::Poll).is_ok()
        } {}
    });
    std::thread::spawn(move || {
        let mut sink = [0u8; 64];
        while matches!(std::io::stdin().read(&mut sink), Ok(n) if n > 0) {}
        let _ = proxy.send_event(Wake::StdinClosed);
    });

    let (width, height) = window_size(&event_loop);
    let Ok(window) = WindowBuilder::new()
        .with_title("Вход в Яндекс")
        .with_inner_size(LogicalSize::new(width, height))
        .build(&event_loop)
    else {
        unavailable(Word::WebviewUnavailable);
    };
    // Weak: the handler lives inside the web view it points at.
    let this_view = Rc::new(RefCell::new(Weak::<WebView>::new()));
    let popup_target = this_view.clone();
    let builder = WebViewBuilder::new()
        .with_incognito(true)
        .with_url(SIGN_IN_URL)
        // The Telemost "Войти" button opens Passport as a new window; the cookies are polled, so
        // the whole flow runs in this one view (as in `login.rs`).
        .with_new_window_req_handler(move |url, _| {
            if let Some(view) = popup_target.borrow().upgrade() {
                let _ = view.load_url(&url);
            }
            NewWindowResponse::Deny
        });
    #[cfg(target_os = "linux")]
    let built = {
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        match window.default_vbox() {
            Some(vbox) => builder.build_gtk(vbox),
            None => unavailable(Word::WebviewUnavailable),
        }
    };
    #[cfg(not(target_os = "linux"))]
    let built = builder.build(&window);
    let Ok(webview) = built.map(Rc::new) else {
        unavailable(Word::WebviewUnavailable);
    };
    *this_view.borrow_mut() = Rc::downgrade(&webview);

    event_loop.run(move |event, _, flow| {
        // The window is kept alive by this closure with the view.
        let _ = &window;
        *flow = ControlFlow::Wait;
        let signal = match event {
            Event::UserEvent(Wake::Poll) => Signal::Poll(
                webview
                    .cookies()
                    .ok()
                    .map(|c| c.iter().map(convert_cookie).collect()),
            ),
            Event::UserEvent(Wake::StdinClosed) => Signal::StdinClosed,
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => Signal::WindowClosed,
            _ => return,
        };
        if let Step::Done { line, exit } = step(signal) {
            finish(line, exit);
        }
    })
}

/// The window size in logical pixels: the preferred one, clamped to the primary monitor.
fn window_size(event_loop: &EventLoop<Wake>) -> (f64, f64) {
    let preferred = size(px(PREFERRED.0), px(PREFERRED.1));
    let Some(monitor) = event_loop.primary_monitor() else {
        return (f64::from(PREFERRED.0), f64::from(PREFERRED.1));
    };
    let logical = monitor.size().to_logical::<f32>(monitor.scale_factor());
    let display = Bounds::new(
        point(px(0.), px(0.)),
        size(px(logical.width), px(logical.height)),
    );
    let fitted = crate::fit_in(preferred, display).size;
    (
        f64::from(f32::from(fitted.width)),
        f64::from(f32::from(fitted.height)),
    )
}

/// Prints the cookie line, if there is one, and exits with the code of `exit`.
fn finish(line: Option<String>, exit: Exit) -> ! {
    if let Some(line) = line {
        let mut out = std::io::stdout().lock();
        let _ = writeln!(out, "{line}");
        let _ = out.flush();
    }
    std::process::exit(exit.code())
}

/// No window can be made: one fixed word on stderr, exit 4.
fn unavailable(word: Word) -> ! {
    eprintln!("{}", word.text());
    std::process::exit(Exit::Unavailable.code())
}
