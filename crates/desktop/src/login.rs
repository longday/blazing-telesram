//! Sign-in window: a GPUI window hosting an incognito wry WebView on the Telemost page.
//! The WebView is polled for the Yandex `Session_id` cookie; the caller verifies the cookies.
use crate::login_cookies::{LoginCookie, convert_cookie, has_session, origin};
use gpui::{
    App, Context, IntoElement, Render, Subscription, Task, TitlebarOptions, Window, WindowBounds,
    WindowHandle, WindowOptions, div, prelude::*, px, rgb, size,
};
use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
    time::Duration,
};
use wry::{
    NewWindowResponse, Rect, WebView, WebViewBuilder,
    dpi::{LogicalPosition, LogicalSize},
};

const SIGN_IN_URL: &str = "https://telemost.yandex.ru/";
const POLL_INTERVAL: Duration = Duration::from_secs(1);

pub struct SignInWindow {
    webview: Option<Rc<WebView>>,
    paused: Rc<Cell<bool>>,
    _poll: Task<()>,
    _bounds: Subscription,
}

impl SignInWindow {
    /// Call after a failed verification: polling stays paused while `on_cookies` is being handled.
    pub fn resume_polling(&mut self) {
        self.paused.set(false);
    }

    fn fit_webview(&self, window: &Window) {
        let Some(webview) = &self.webview else { return };
        let view = window.viewport_size();
        let bounds = Rect {
            position: LogicalPosition::new(0.0, 0.0).into(),
            size: LogicalSize::new(
                f64::from(f32::from(view.width)),
                f64::from(f32::from(view.height)),
            )
            .into(),
        };
        if let Err(error) = webview.set_bounds(bounds) {
            tracing::warn!(%error, "sign-in webview resize failed");
        }
    }
}

impl Render for SignInWindow {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        // The WebView is a native child view drawn above this background.
        div().size_full().bg(rgb(0x111c2a))
    }
}

/// Must run on the main thread (wry requirement). `on_cookies` gets every cookie of the incognito
/// store once `Session_id` shows up and polling pauses until `resume_polling`.
pub fn open_sign_in_window(
    cx: &mut App,
    on_cookies: impl Fn(Vec<LoginCookie>, &mut Window, &mut App) + 'static,
) -> Result<WindowHandle<SignInWindow>, String> {
    let bounds = crate::fitted_window_bounds(size(px(480.), px(720.)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some("Вход в Яндекс".into()),
            ..Default::default()
        }),
        ..Default::default()
    };
    let failure = Rc::new(Cell::new(None::<String>));
    let build_failure = failure.clone();
    let handle = cx
        .open_window(options, move |window, cx| {
            let paused = Rc::new(Cell::new(false));
            // Weak: the handler lives inside the WebView it points at.
            let this_view = Rc::new(RefCell::new(Weak::<WebView>::new()));
            let popup_target = this_view.clone();
            let webview = WebViewBuilder::new()
                .with_incognito(true)
                .with_url(SIGN_IN_URL)
                // Without a handler WebKit silently drops `window.open`/`target=_blank`, and the
                // Telemost "Войти" button opens Passport that way. Cookies are polled, so the
                // whole flow can run in this one view.
                .with_new_window_req_handler(move |url, _| {
                    tracing::info!(origin = %origin(&url), "sign-in: opening a page in the sign-in view");
                    if let Some(view) = popup_target.borrow().upgrade()
                        && let Err(error) = view.load_url(&url)
                    {
                        tracing::warn!(%error, "sign-in: cannot open the page");
                    }
                    NewWindowResponse::Deny
                })
                .build_as_child(&*window)
                .map(Rc::new);
            let webview = match webview {
                Ok(webview) => {
                    *this_view.borrow_mut() = Rc::downgrade(&webview);
                    Some(webview)
                }
                Err(error) => {
                    build_failure.set(Some(error.to_string()));
                    None
                }
            };
            let poll = match &webview {
                Some(webview) => {
                    let (webview, paused) = (webview.clone(), paused.clone());
                    window.spawn(cx, async move |cx| {
                        loop {
                            cx.background_executor().timer(POLL_INTERVAL).await;
                            if paused.get() {
                                continue;
                            }
                            let Ok(cookies) = webview.cookies() else { continue };
                            let cookies: Vec<LoginCookie> = cookies.iter().map(convert_cookie).collect();
                            if !has_session(&cookies) {
                                continue;
                            }
                            paused.set(true);
                            if cx.update(|window, cx| on_cookies(cookies, window, cx)).is_err() {
                                return;
                            }
                        }
                    })
                }
                None => Task::ready(()),
            };
            cx.new(|cx| {
                let subscription =
                    cx.observe_window_bounds(window, |this: &mut SignInWindow, window, _| this.fit_webview(window));
                let this = SignInWindow { webview, paused, _poll: poll, _bounds: subscription };
                this.fit_webview(window);
                if let Some(webview) = &this.webview {
                    let _ = webview.focus();
                }
                this
            })
        })
        .map_err(|error| error.to_string())?;
    if let Some(error) = failure.take() {
        let _ = handle.update(cx, |_, window, _| window.remove_window());
        return Err(error);
    }
    Ok(handle)
}
