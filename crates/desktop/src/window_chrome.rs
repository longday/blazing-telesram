//! The title bar and the resize bands of a window the compositor does not decorate (design D6).
//!
//! GNOME's compositor has no xdg-decoration server and never draws a frame around a window. A
//! window that asks for server-side decorations (GPUI's default) is then left bare: it could not be
//! moved, resized or closed. So on Linux both windows ask for `WindowDecorations::Client`
//! ([`REQUESTED`]), as Zed does: a compositor with a decoration server may still answer
//! server-side, and X11 without a compositor falls back to server-side itself. When the window ends
//! up with `Decorations::Client`, this draws a 32 px title bar in the theme (title, minimise,
//! maximise/restore, close), starts a move on a drag of the bar and a maximise on a double click,
//! and lays an invisible 6 px resize band along the edges and corners. With `Decorations::Server`
//! (X11 without a compositor, a tiled window under sway, macOS) nothing is drawn and the content is
//! returned as it is.
//!
//! The geometry is the pure `layout`, tested on every OS. macOS always reports `Server`, so the
//! view compiles there too and returns the content untouched.

use gpui::{
    Bounds, Decorations, Pixels, ResizeEdge, Size, Tiling, WindowControls, WindowDecorations,
    point, px, size,
};

/// The decorations the windows ask for: the client's own on Linux, the platform's default
/// elsewhere (macOS and Windows draw the frame themselves).
pub const REQUESTED: Option<WindowDecorations> = if cfg!(target_os = "linux") {
    Some(WindowDecorations::Client)
} else {
    None
};

/// The height of the title bar.
pub const TITLE_BAR_HEIGHT: f32 = 32.;
/// The thickness of the resize band inside the window's edge.
pub const RESIZE_BAND: f32 = 6.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Minimize,
    /// Maximise, or restore when the window is maximised.
    Maximize,
    Close,
}

/// Where the chrome goes in a window of a given size, relative to its top-left corner.
#[derive(Clone, Debug, PartialEq)]
pub struct ChromeLayout {
    /// The height of the title bar; zero when the server draws it.
    pub title_bar: Pixels,
    /// The buttons at the right end of the bar, left to right; `Close` is always last.
    pub buttons: Vec<Button>,
    /// The hit areas that start a resize: the edges, and the corners (twice the band wide).
    pub bands: Vec<(ResizeEdge, Bounds<Pixels>)>,
}

/// `controls` is what the compositor allows: a button it does not allow is not drawn. A tiled side
/// cannot be resized from there, so it gets no band; the backends report every side tiled for a
/// maximised or full-screen window, which is why that one gets no band either. Close is always
/// drawn.
pub fn layout(
    decorations: Decorations,
    controls: WindowControls,
    viewport: Size<Pixels>,
) -> ChromeLayout {
    let Decorations::Client { tiling } = decorations else {
        return ChromeLayout {
            title_bar: px(0.),
            buttons: Vec::new(),
            bands: Vec::new(),
        };
    };
    let mut buttons = Vec::new();
    if controls.minimize {
        buttons.push(Button::Minimize);
    }
    if controls.maximize {
        buttons.push(Button::Maximize);
    }
    buttons.push(Button::Close);
    ChromeLayout {
        title_bar: px(TITLE_BAR_HEIGHT),
        buttons,
        bands: bands(tiling, viewport),
    }
}

/// A corner exists when both sides that meet in it can be resized; an edge strip runs between the
/// corners, and up to the window's edge where the side at its end is tiled (no corner there).
fn bands(tiling: Tiling, viewport: Size<Pixels>) -> Vec<(ResizeEdge, Bounds<Pixels>)> {
    let (width, height) = (viewport.width, viewport.height);
    // Never more than half the window, so a tiny window gets no negative rectangle.
    let band = px(RESIZE_BAND).min(width / 2.).min(height / 2.);
    let corner = (band * 2.).min(width / 2.).min(height / 2.);
    let rect = |x: Pixels, y: Pixels, w: Pixels, h: Pixels| Bounds::new(point(x, y), size(w, h));
    // `(start, length)` of a strip along an axis: it starts at the window's edge where the side
    // at that end is tiled (no corner), otherwise after the corner; likewise at its far end.
    let run = |length: Pixels, start_tiled: bool, end_tiled: bool| {
        let start = if start_tiled { px(0.) } else { corner };
        let end = if end_tiled { length } else { length - corner };
        (start, end - start)
    };
    let mut bands = Vec::new();
    if !tiling.top {
        let (x, w) = run(width, tiling.left, tiling.right);
        bands.push((ResizeEdge::Top, rect(x, px(0.), w, band)));
    }
    if !tiling.bottom {
        let (x, w) = run(width, tiling.left, tiling.right);
        bands.push((ResizeEdge::Bottom, rect(x, height - band, w, band)));
    }
    if !tiling.left {
        let (y, h) = run(height, tiling.top, tiling.bottom);
        bands.push((ResizeEdge::Left, rect(px(0.), y, band, h)));
    }
    if !tiling.right {
        let (y, h) = run(height, tiling.top, tiling.bottom);
        bands.push((ResizeEdge::Right, rect(width - band, y, band, h)));
    }
    if !tiling.top && !tiling.left {
        bands.push((ResizeEdge::TopLeft, rect(px(0.), px(0.), corner, corner)));
    }
    if !tiling.top && !tiling.right {
        bands.push((
            ResizeEdge::TopRight,
            rect(width - corner, px(0.), corner, corner),
        ));
    }
    if !tiling.bottom && !tiling.left {
        bands.push((
            ResizeEdge::BottomLeft,
            rect(px(0.), height - corner, corner, corner),
        ));
    }
    if !tiling.bottom && !tiling.right {
        bands.push((
            ResizeEdge::BottomRight,
            rect(width - corner, height - corner, corner, corner),
        ));
    }
    bands
}

pub use view::frame;

mod view {
    use super::{Button, ChromeLayout, layout};
    use crate::theme::{BG, DANGER, INK, MUTED, PANEL, ROW_HOVER};
    use gpui::{prelude::*, *};

    const BUTTON_WIDTH: f32 = 42.;

    /// `content` as it is when the server draws the window's frame; otherwise `content` under a
    /// title bar, with the resize bands above it.
    pub fn frame(window: &mut Window, title: &str, content: impl IntoElement) -> AnyElement {
        let decorations = window.window_decorations();
        if !matches!(decorations, Decorations::Client { .. }) {
            return content.into_any_element();
        }
        // The bands lie inside the window, so there is no invisible border outside it.
        if window.client_inset() != Some(px(0.)) {
            window.set_client_inset(px(0.));
        }
        let controls = window.window_controls();
        let maximized = window.is_maximized();
        let chrome = layout(decorations, controls, window.viewport_size());
        let bar = title_bar(&chrome, title, controls, maximized);
        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(BG))
            .child(bar)
            .child(div().flex_1().min_h_0().w_full().child(content))
            .children(
                chrome
                    .bands
                    .into_iter()
                    .map(|(edge, bounds)| band(edge, bounds)),
            )
            .into_any_element()
    }

    fn title_bar(
        chrome: &ChromeLayout,
        title: &str,
        controls: WindowControls,
        maximized: bool,
    ) -> Div {
        // The drag area: a drag moves the window, a double click maximises it, a right click opens
        // the compositor's window menu.
        let drag = div()
            .flex_1()
            .h_full()
            .flex()
            .items_center()
            .px(px(12.))
            .text_size(px(13.))
            .text_color(rgb(MUTED))
            .on_mouse_down(MouseButton::Left, move |event, window, _| {
                if event.click_count == 2 && controls.maximize {
                    window.zoom_window();
                } else {
                    window.start_window_move();
                }
            })
            .on_mouse_down(MouseButton::Right, move |event, window, _| {
                if controls.window_menu {
                    window.show_window_menu(event.position);
                }
            })
            .child(title.to_owned());
        div()
            .h(chrome.title_bar)
            .w_full()
            .flex_none()
            .flex()
            .items_center()
            .bg(rgb(PANEL))
            .child(drag)
            .children(
                chrome
                    .buttons
                    .iter()
                    .map(|button| control(*button, maximized)),
            )
    }

    fn control(button: Button, maximized: bool) -> Stateful<Div> {
        let (id, hover) = match button {
            Button::Minimize => ("chrome-minimize", ROW_HOVER),
            Button::Maximize => ("chrome-maximize", ROW_HOVER),
            Button::Close => ("chrome-close", DANGER),
        };
        let base = div()
            .id(id)
            .w(px(BUTTON_WIDTH))
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(move |style| style.bg(rgb(hover)));
        match button {
            Button::Minimize => base
                .child(div().w(px(10.)).h(px(1.)).bg(rgb(INK)))
                .on_click(|_, window, _| window.minimize_window()),
            Button::Maximize => base
                .child(maximize_glyph(maximized))
                .on_click(|_, window, _| window.zoom_window()),
            Button::Close => base
                .child(div().text_size(px(20.)).text_color(rgb(INK)).child("×"))
                .on_click(|_, window, _| window.remove_window()),
        }
    }

    /// A square; when maximised, two squares, the front one over the back one.
    fn maximize_glyph(maximized: bool) -> Div {
        let square = |left: f32, top: f32, side: f32| {
            div()
                .absolute()
                .left(px(left))
                .top(px(top))
                .size(px(side))
                .border_1()
                .border_color(rgb(INK))
        };
        let glyph = div().relative().size(px(10.));
        if maximized {
            glyph
                .child(square(3., 0., 7.))
                .child(square(0., 3., 7.).bg(rgb(PANEL)))
        } else {
            glyph.child(square(0., 0., 10.))
        }
    }

    fn band(edge: ResizeEdge, bounds: Bounds<Pixels>) -> Div {
        let cursor = match edge {
            ResizeEdge::Top | ResizeEdge::Bottom => CursorStyle::ResizeUpDown,
            ResizeEdge::Left | ResizeEdge::Right => CursorStyle::ResizeLeftRight,
            ResizeEdge::TopLeft | ResizeEdge::BottomRight => CursorStyle::ResizeUpLeftDownRight,
            ResizeEdge::TopRight | ResizeEdge::BottomLeft => CursorStyle::ResizeUpRightDownLeft,
        };
        div()
            .absolute()
            .left(bounds.origin.x)
            .top(bounds.origin.y)
            .w(bounds.size.width)
            .h(bounds.size.height)
            .cursor(cursor)
            .occlude()
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                window.start_window_resize(edge);
                cx.stop_propagation();
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{Button, frame, layout};
    use gpui::{
        Bounds, Context, Decorations, IntoElement, Pixels, Render, ResizeEdge, Size,
        TestAppContext, Tiling, Window, WindowControls, div, point, prelude::*, px, size,
    };

    fn view(width: f32, height: f32) -> Size<Pixels> {
        size(px(width), px(height))
    }

    fn client(tiling: Tiling) -> Decorations {
        Decorations::Client { tiling }
    }

    fn all_controls() -> WindowControls {
        WindowControls::default()
    }

    /// `(x, y, width, height)` of a band.
    fn rect(bounds: Bounds<Pixels>) -> (f32, f32, f32, f32) {
        (
            f32::from(bounds.origin.x),
            f32::from(bounds.origin.y),
            f32::from(bounds.size.width),
            f32::from(bounds.size.height),
        )
    }

    fn band(layout: &super::ChromeLayout, edge: ResizeEdge) -> Option<(f32, f32, f32, f32)> {
        layout
            .bands
            .iter()
            .find(|(candidate, _)| *candidate == edge)
            .map(|(_, bounds)| rect(*bounds))
    }

    #[test]
    fn server_decorations_get_nothing_drawn() {
        let chrome = layout(Decorations::Server, all_controls(), view(1180., 800.));
        assert_eq!(chrome.title_bar, px(0.));
        assert!(chrome.buttons.is_empty());
        assert!(chrome.bands.is_empty());
    }

    #[test]
    fn client_decorations_get_a_32_px_bar_with_every_allowed_button() {
        let chrome = layout(client(Tiling::default()), all_controls(), view(1180., 800.));
        assert_eq!(chrome.title_bar, px(32.));
        assert_eq!(
            chrome.buttons,
            [Button::Minimize, Button::Maximize, Button::Close]
        );
    }

    #[test]
    fn a_button_the_compositor_does_not_allow_is_not_drawn_but_close_always_is() {
        let controls = |minimize, maximize| WindowControls {
            minimize,
            maximize,
            ..all_controls()
        };
        let buttons = |minimize, maximize| {
            layout(
                client(Tiling::default()),
                controls(minimize, maximize),
                view(800., 600.),
            )
            .buttons
        };
        assert_eq!(buttons(false, true), [Button::Maximize, Button::Close]);
        assert_eq!(buttons(true, false), [Button::Minimize, Button::Close]);
        assert_eq!(buttons(false, false), [Button::Close]);
    }

    #[test]
    fn the_resize_bands_are_six_pixels_along_the_edges_and_twelve_square_in_the_corners() {
        let chrome = layout(client(Tiling::default()), all_controls(), view(1000., 700.));
        assert_eq!(chrome.bands.len(), 8);
        assert_eq!(band(&chrome, ResizeEdge::Top), Some((12., 0., 976., 6.)));
        assert_eq!(
            band(&chrome, ResizeEdge::Bottom),
            Some((12., 694., 976., 6.))
        );
        assert_eq!(band(&chrome, ResizeEdge::Left), Some((0., 12., 6., 676.)));
        assert_eq!(
            band(&chrome, ResizeEdge::Right),
            Some((994., 12., 6., 676.))
        );
        assert_eq!(band(&chrome, ResizeEdge::TopLeft), Some((0., 0., 12., 12.)));
        assert_eq!(
            band(&chrome, ResizeEdge::TopRight),
            Some((988., 0., 12., 12.))
        );
        assert_eq!(
            band(&chrome, ResizeEdge::BottomLeft),
            Some((0., 688., 12., 12.))
        );
        assert_eq!(
            band(&chrome, ResizeEdge::BottomRight),
            Some((988., 688., 12., 12.))
        );
    }

    #[test]
    fn a_tiled_side_and_the_corners_on_it_are_not_resizable_and_the_strips_reach_its_edge() {
        let tiling = Tiling {
            left: true,
            ..Tiling::default()
        };
        let chrome = layout(client(tiling), all_controls(), view(1000., 700.));
        let edges: Vec<_> = chrome.bands.iter().map(|(edge, _)| *edge).collect();
        assert_eq!(chrome.bands.len(), 5);
        for gone in [
            ResizeEdge::Left,
            ResizeEdge::TopLeft,
            ResizeEdge::BottomLeft,
        ] {
            assert!(!edges.contains(&gone), "{gone:?}");
        }
        for kept in [
            ResizeEdge::Top,
            ResizeEdge::Bottom,
            ResizeEdge::Right,
            ResizeEdge::TopRight,
            ResizeEdge::BottomRight,
        ] {
            assert!(edges.contains(&kept), "{kept:?}");
        }
        // No corner on the tiled left: the top and bottom strips start at the window's edge, no
        // 12 x 6 hole is left there; on the right they stop at the corner as before.
        assert_eq!(band(&chrome, ResizeEdge::Top), Some((0., 0., 988., 6.)));
        assert_eq!(
            band(&chrome, ResizeEdge::Bottom),
            Some((0., 694., 988., 6.))
        );
        assert_eq!(
            band(&chrome, ResizeEdge::Right),
            Some((994., 12., 6., 676.))
        );
    }

    #[test]
    fn a_tiled_top_lets_the_side_strips_run_up_to_the_edge() {
        let tiling = Tiling {
            top: true,
            ..Tiling::default()
        };
        let chrome = layout(client(tiling), all_controls(), view(1000., 700.));
        assert_eq!(band(&chrome, ResizeEdge::Left), Some((0., 0., 6., 688.)));
        assert_eq!(band(&chrome, ResizeEdge::Right), Some((994., 0., 6., 688.)));
        assert_eq!(band(&chrome, ResizeEdge::Top), None);
    }

    #[test]
    fn every_side_tiled_as_the_backends_report_a_maximised_window_leaves_no_band() {
        let chrome = layout(client(Tiling::tiled()), all_controls(), view(1920., 1080.));
        assert_eq!(chrome.title_bar, px(32.));
        assert!(chrome.bands.is_empty());
    }

    #[test]
    fn a_window_smaller_than_its_bands_never_gets_a_negative_rectangle() {
        for (width, height) in [(10., 10.), (0., 0.), (20., 3.), (3., 20.)] {
            for tiling in [
                Tiling::default(),
                Tiling {
                    left: true,
                    ..Tiling::default()
                },
                Tiling {
                    top: true,
                    right: true,
                    ..Tiling::default()
                },
            ] {
                let chrome = layout(client(tiling), all_controls(), view(width, height));
                for (edge, bounds) in &chrome.bands {
                    let (x, y, w, h) = rect(*bounds);
                    assert!(
                        x >= 0. && y >= 0. && w >= 0. && h >= 0.,
                        "{edge:?} of {width}x{height}: {:?}",
                        (x, y, w, h)
                    );
                    assert!(
                        x + w <= width && y + h <= height,
                        "{edge:?} of {width}x{height}"
                    );
                }
            }
        }
    }

    /// A window whose whole content is what `frame` is given.
    struct Framed;

    impl Render for Framed {
        fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            frame(
                window,
                "title",
                div().debug_selector(|| "framed-content".into()).size_full(),
            )
        }
    }

    #[gpui::test]
    fn under_server_decorations_the_content_is_returned_untouched(cx: &mut TestAppContext) {
        // The test platform reports `Decorations::Server`, as macOS and an X11 window without a
        // compositor do.
        let (_, vcx) = cx.add_window_view(|_, _| Framed);
        vcx.simulate_resize(size(px(640.), px(480.)));
        assert_eq!(
            vcx.update(|window, _| window.window_decorations()),
            Decorations::Server
        );
        // No bar above it and no frame around it: it is the whole window.
        assert_eq!(
            vcx.debug_bounds("framed-content"),
            Some(Bounds::new(point(px(0.), px(0.)), size(px(640.), px(480.))))
        );
    }
}
