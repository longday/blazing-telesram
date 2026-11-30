//! Small shared elements.

use crate::format::{avatar_color, initials};
use crate::store::ChatStore;
use crate::theme::*;
use bt_chat_core::model::MediaRef;
use gpui::{prelude::*, *};

/// Round avatar: the downloaded image when ready, otherwise initials on a color derived from `key`.
/// Debug selectors: `tag`, plus `tag-image` or `tag-initials` for what is shown.
pub fn avatar(
    store: &ChatStore,
    media: Option<&MediaRef>,
    key: &str,
    label: &str,
    size: f32,
    tag: String,
) -> Div {
    let base = div()
        .size(px(size))
        .flex_none()
        .rounded_full()
        .bg(rgb(avatar_color(key)))
        .flex()
        .items_center()
        .justify_center()
        .text_color(rgb(0xffffff))
        .text_size(px(size * 0.38))
        .font_weight(FontWeight::MEDIUM);
    match media.and_then(|m| store.media_path(m)) {
        Some(path) => base.child(
            img(path.to_path_buf())
                .object_fit(ObjectFit::Cover)
                .size(px(size))
                .rounded_full()
                .debug_selector({
                    let tag = tag.clone();
                    move || format!("{tag}-image")
                }),
        ),
        None => base.child(
            div()
                .debug_selector({
                    let tag = tag.clone();
                    move || format!("{tag}-initials")
                })
                .child(initials(label)),
        ),
    }
    .debug_selector(move || tag)
}

pub fn button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
    div()
        .id(id)
        .px(px(14.))
        .py(px(8.))
        .rounded(px(8.))
        .text_size(px(14.))
        .cursor_pointer()
        .bg(rgb(FIELD))
        .hover(|s| s.bg(rgb(ROW_HOVER)))
        .child(label.into())
}

/// One text row that ends with `…` when it does not fit its box: `text_ellipsis()` on a one-line clamp.
///
/// Use it instead of `truncate()` on the element that holds a single text child (a raw `truncate()` fails
/// `cargo clippy`, see `clippy.toml`). The constraint the name does not carry: gpui 0.2.2 keeps the first
/// measure of a text that does not wrap, and a flex item is measured at its minimum content first, so
/// `truncate()` (which sets `whitespace_nowrap`) clips the whole text with no `…` there. This form has no
/// `whitespace_nowrap`, so the text is measured again when its width is given and is cut for that width.
/// It does not fold line breaks (a text with `'\n'` paints as several rows): fold the text at its source
/// (`format::one_line`). Re-check the tests below when gpui is upgraded.
pub trait Ellipsized: Styled + Sized {
    fn ellipsized(self) -> Self {
        self.text_ellipsis().line_clamp(1)
    }
}

impl<T: Styled> Ellipsized for T {}

#[derive(Clone, Copy, Debug)]
pub enum Icon {
    Reply,
    Copy,
    Edit,
    Trash,
}

/// A polyline on the icon grid; `closed` joins the last point to the first.
type Stroke = (bool, &'static [(f32, f32)]);

impl Icon {
    /// Strokes on a 16×16 grid. The reply arrow's curved tail is added separately.
    fn strokes(self) -> &'static [Stroke] {
        match self {
            Self::Reply => &[(false, &[(6.5, 3.5), (2.5, 7.5), (6.5, 11.5)])],
            Self::Copy => &[
                (true, &[(5.5, 5.5), (13., 5.5), (13., 13.), (5.5, 13.)]),
                (false, &[(10.5, 3.), (3., 3.), (3., 10.5)]),
            ],
            Self::Edit => &[
                (
                    true,
                    &[
                        (2.5, 13.5),
                        (3.2, 10.),
                        (10.8, 2.4),
                        (13.6, 5.2),
                        (6., 12.8),
                    ],
                ),
                (false, &[(9.2, 4.), (12., 6.8)]),
            ],
            Self::Trash => &[
                (false, &[(2.5, 4.5), (13.5, 4.5)]),
                (false, &[(6., 4.5), (6., 2.5), (10., 2.5), (10., 4.5)]),
                (false, &[(4., 4.5), (4.8, 13.5), (11.2, 13.5), (12., 4.5)]),
            ],
        }
    }
}

/// A square line icon drawn as a stroked path, so it does not depend on an emoji font.
pub fn icon(kind: Icon, size: f32, color: u32) -> Canvas<()> {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let unit = size / 16.;
            let at = |(x, y): (f32, f32)| {
                point(
                    bounds.origin.x + px(x * unit),
                    bounds.origin.y + px(y * unit),
                )
            };
            let mut builder = PathBuilder::stroke(px(1.5 * unit));
            for &(closed, stroke) in kind.strokes() {
                let points: Vec<_> = stroke.iter().copied().map(at).collect();
                builder.add_polygon(&points, closed);
            }
            if matches!(kind, Icon::Reply) {
                builder.move_to(at((2.5, 7.5)));
                builder.line_to(at((9., 7.5)));
                builder.curve_to(at((13.5, 12.)), at((13.5, 7.5)));
            }
            if let Ok(path) = builder.build() {
                window.paint_path(path, Hsla::from(rgb(color)));
            }
        },
    )
    .size(px(size))
    .flex_none()
}

#[cfg(test)]
mod tests {
    //! What gpui painted for a one-row text in the shapes the app uses, read from the text's own layout.
    //! The test platform shapes text with one fixed advance per character, so the assertions are relative
    //! (against the box measured in the same frame), never absolute pixels.

    // No `gpui::*` glob here: it brings gpui's `test` attribute in, which then expands itself.
    use super::Ellipsized;
    use gpui::{
        Bounds, Context, IntoElement, Pixels, Render, SharedString, StyledText, TestAppContext,
        TextLayout, VisualTestContext, Window, div, prelude::*, px, relative, size,
    };
    use std::{cell::RefCell, rc::Rc};

    const LONG: &str = "Очень длинное название, которое не поместится в строку ни при каком размере окна приложения. \
                        Очень длинное название, которое не поместится в строку ни при каком размере окна приложения. \
                        Очень длинное название, которое не поместится в строку ни при каком размере окна.";
    const SHORT: &str = "Привет";
    /// The window's width over one run: a narrowing, a widening and the return to the first size.
    const WIDTHS: [f32; 6] = [1200., 1100., 800., 560., 400., 1200.];

    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Shape {
        /// `w_full` row: a 36 px `flex_none` avatar and a `flex_1 min_w_0` cell.
        FlexRow,
        /// The chat row: a `flex_1 min_w_0 flex_col` of a row of a `flex_1 min_w_0` title and a `flex_none` time.
        ChatRow,
        /// A `w(250) flex_none` cell in a flex row: its width does not follow the window.
        Fixed,
        /// A `flex_col items_center` column with a `max_w_full` cell (a control: `truncate()` passes it too).
        Centered,
        /// The reply quote: a `max_w(300)` block in a bubble (a shrinking flex item) in a row half the window wide.
        ReplyQuote,
    }

    type Slot = Rc<RefCell<Option<TextLayout>>>;

    /// The layouts of the latest frame: the text under test, the same text unclipped, and `…`.
    #[derive(Clone, Default)]
    struct Layouts {
        subject: Slot,
        full: Slot,
        ellipsis: Slot,
    }

    struct Probe {
        shape: Shape,
        text: SharedString,
        layouts: Layouts,
    }

    fn keep(slot: &Slot, text: &StyledText) {
        *slot.borrow_mut() = Some(text.layout().clone());
    }

    impl Render for Probe {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let subject = StyledText::new(self.text.clone());
            let full = StyledText::new(self.text.clone());
            let ellipsis = StyledText::new("…");
            keep(&self.layouts.subject, &subject);
            keep(&self.layouts.full, &full);
            keep(&self.layouts.ellipsis, &ellipsis);
            let cell = || div().debug_selector(|| "cell".into());
            let row = || {
                div()
                    .debug_selector(|| "parent".into())
                    .flex()
                    .items_center()
                    .w_full()
                    .px(px(8.))
                    .gap(px(8.))
            };
            let avatar = || div().size(px(36.)).flex_none();
            let shape = match self.shape {
                Shape::FlexRow => row()
                    .child(avatar())
                    .child(cell().flex_1().min_w_0().ellipsized().child(subject))
                    .into_any_element(),
                Shape::ChatRow => row()
                    .child(avatar())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.))
                                    .child(cell().flex_1().min_w_0().ellipsized().child(subject))
                                    .child(div().flex_none().child("12:00")),
                            )
                            .child(div().child("preview")),
                    )
                    .into_any_element(),
                Shape::Fixed => row()
                    .child(avatar())
                    .child(cell().w(px(250.)).flex_none().ellipsized().child(subject))
                    .into_any_element(),
                Shape::Centered => div()
                    .debug_selector(|| "parent".into())
                    .flex()
                    .flex_col()
                    .items_center()
                    .w_full()
                    .child(cell().max_w_full().ellipsized().child(subject))
                    .into_any_element(),
                Shape::ReplyQuote => div()
                    .debug_selector(|| "parent".into())
                    .flex()
                    .w(relative(0.5))
                    .child(
                        div()
                            .max_w(px(560.))
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .px(px(12.))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .max_w(px(300.))
                                    .pl(px(8.))
                                    .border_l_2()
                                    .child(cell().ellipsized().child(subject)),
                            ),
                    )
                    .into_any_element(),
            };
            div()
                .relative()
                .size_full()
                .text_size(px(13.))
                .child(shape)
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .whitespace_nowrap()
                        .child(full),
                )
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .whitespace_nowrap()
                        .child(ellipsis),
                )
        }
    }

    /// What one frame painted, in px.
    #[derive(Debug)]
    struct Frame {
        /// The text gpui kept (`TextLayout::text`).
        shown: String,
        /// The width of the painted line.
        painted: f32,
        cell: Bounds<Pixels>,
        parent: Bounds<Pixels>,
        /// The width of the whole text on one row, and of `…`.
        full: f32,
        ellipsis: f32,
        line_height: f32,
    }

    impl Frame {
        fn cell_width(&self) -> f32 {
            f32::from(self.cell.size.width)
        }
    }

    fn width_of(layout: &Slot) -> f32 {
        let layout = layout.borrow();
        let line = layout.as_ref().unwrap().line_layout_for_index(0);
        line.map_or(0., |l| f32::from(l.width()))
    }

    fn open<'a>(
        cx: &'a mut TestAppContext,
        shape: Shape,
        text: &str,
    ) -> (Layouts, &'a mut VisualTestContext) {
        let layouts = Layouts::default();
        let (_, vcx) = cx.add_window_view({
            let layouts = layouts.clone();
            let text: SharedString = text.to_string().into();
            move |_, _| Probe {
                shape,
                text,
                layouts,
            }
        });
        (layouts, vcx)
    }

    /// Resize the window to `width` and read what the frame painted.
    fn at(vcx: &mut VisualTestContext, layouts: &Layouts, width: f32) -> Frame {
        vcx.simulate_resize(size(px(width), px(800.)));
        let mut bounds = |selector: &'static str| {
            vcx.debug_bounds(selector)
                .unwrap_or_else(|| panic!("{selector} is not on screen"))
        };
        let cell = bounds("cell");
        let parent = bounds("parent");
        let subject = layouts.subject.borrow();
        let subject = subject.as_ref().unwrap();
        Frame {
            shown: subject.text(),
            painted: subject
                .line_layout_for_index(0)
                .map_or(0., |l| f32::from(l.width())),
            cell,
            parent,
            full: width_of(&layouts.full),
            ellipsis: width_of(&layouts.ellipsis),
            line_height: f32::from(subject.line_height()),
        }
    }

    /// The room rule (design Goals) for a box at least as wide as `…`; a text over the box by a pixel or
    /// less is not asserted either way (gpui cuts when the floor of the width exceeds the room).
    #[track_caller]
    fn assert_room_rule(f: &Frame, text: &str) {
        let width = f.cell_width();
        let contained = f.cell.left() >= f.parent.left() - px(0.5)
            && f.cell.right() <= f.parent.right() + px(0.5);
        assert!(contained, "the cell is inside its parent: {f:?}");
        if f.full <= width {
            assert_eq!(f.shown, text, "a text that fits stays whole: {f:?}");
        } else if f.full > width + 1. && width >= f.ellipsis {
            let Some(kept) = f.shown.strip_suffix('…') else {
                panic!("the text does not end with `…`: {f:?}");
            };
            assert!(text.starts_with(kept), "the kept text is a prefix: {f:?}");
            assert!(!f.shown.contains('\n'), "one row: {f:?}");
            assert!(f.painted <= width + 0.5, "painted inside the box: {f:?}");
            assert!(
                f32::from(f.cell.size.height) <= f.line_height + 0.5,
                "one row high: {f:?}"
            );
        }
    }

    /// The kept text is never shorter in a wider box and equal in an equal one.
    #[track_caller]
    fn assert_follows_the_box(frames: &[Frame]) {
        for a in frames {
            for b in frames {
                let (wa, wb) = (a.cell_width(), b.cell_width());
                if wa == wb {
                    assert_eq!(a.shown, b.shown, "equal boxes, equal text: {a:?} / {b:?}");
                } else if wa < wb {
                    assert!(
                        a.shown.chars().count() <= b.shown.chars().count(),
                        "a wider box never shows less: {a:?} / {b:?}"
                    );
                }
            }
        }
    }

    /// Between two sizes whose boxes differ by 100 px or more the long text changes with the box.
    #[track_caller]
    fn assert_cut_again(frames: &[Frame]) {
        let mut compared = 0;
        for a in frames {
            for b in frames {
                if b.cell_width() - a.cell_width() >= 99.5 {
                    compared += 1;
                    assert!(
                        a.shown.chars().count() < b.shown.chars().count(),
                        "the cut follows the box: {a:?} / {b:?}"
                    );
                }
            }
        }
        assert!(compared > 0, "the shape narrows by 100 px or more");
    }

    fn run(cx: &mut TestAppContext, shape: Shape, text: &str, widths: &[f32]) -> Vec<Frame> {
        let (layouts, vcx) = open(cx, shape, text);
        widths.iter().map(|w| at(vcx, &layouts, *w)).collect()
    }

    #[track_caller]
    fn check_shape(cx: &mut TestAppContext, shape: Shape, follows_the_window: bool) {
        let long = run(cx, shape, LONG, &WIDTHS);
        for f in &long {
            assert_room_rule(f, LONG);
            assert!(f.shown.ends_with('…'), "the long text is cut: {f:?}");
        }
        assert_follows_the_box(&long);
        assert_eq!(
            long[0].shown, long[5].shown,
            "the return to 1200 gives the first cut"
        );
        if follows_the_window {
            assert_cut_again(&long);
        } else {
            assert!(long.iter().all(|f| f.shown == long[0].shown));
        }
        for f in run(cx, shape, SHORT, &WIDTHS) {
            assert_room_rule(&f, SHORT);
            assert_eq!(f.shown, SHORT, "a short text is whole: {f:?}");
        }
    }

    /// One character longer than the room is cut, the longest that fits is not.
    #[track_caller]
    fn check_boundary(cx: &mut TestAppContext, shape: Shape) {
        let probe = run(cx, shape, "mmmmmmmmmm", &[1200.]);
        let advance = probe[0].full / 10.;
        let fits = (probe[0].cell_width() / advance).floor() as usize;
        let whole = run(cx, shape, &"m".repeat(fits), &[1200.]);
        assert_eq!(
            whole[0].shown,
            "m".repeat(fits),
            "just fits: {:?}",
            whole[0]
        );
        let over = run(cx, shape, &"m".repeat(fits + 1), &[1200.]);
        assert_room_rule(&over[0], &"m".repeat(fits + 1));
        assert!(over[0].shown.ends_with('…'), "one over: {:?}", over[0]);
    }

    #[gpui::test]
    fn a_flex_cell_in_a_row_ends_with_an_ellipsis_and_follows_the_window(cx: &mut TestAppContext) {
        check_shape(cx, Shape::FlexRow, true);
        check_boundary(cx, Shape::FlexRow);
    }

    #[gpui::test]
    fn the_title_of_a_chat_row_ends_with_an_ellipsis_and_follows_the_window(
        cx: &mut TestAppContext,
    ) {
        check_shape(cx, Shape::ChatRow, true);
        check_boundary(cx, Shape::ChatRow);
    }

    #[gpui::test]
    fn a_fixed_width_cell_in_a_row_ends_with_an_ellipsis(cx: &mut TestAppContext) {
        check_shape(cx, Shape::Fixed, false);
        check_boundary(cx, Shape::Fixed);
    }

    #[gpui::test]
    fn a_centered_cell_ends_with_an_ellipsis(cx: &mut TestAppContext) {
        check_shape(cx, Shape::Centered, true);
    }

    #[gpui::test]
    fn a_reply_quote_is_cut_again_when_its_block_narrows(cx: &mut TestAppContext) {
        check_shape(cx, Shape::ReplyQuote, true);
    }

    #[gpui::test]
    fn a_box_narrower_than_the_ellipsis_paints_nothing_outside_and_does_not_grow(
        cx: &mut TestAppContext,
    ) {
        let (layouts, vcx) = open(cx, Shape::ReplyQuote, LONG);
        let wide = at(vcx, &layouts, 400.);
        assert_room_rule(&wide, LONG);
        let first_cut = wide.shown.clone();
        // The row is half the window; the bubble takes 24 px of padding and the block 10 px of border and padding.
        let just_narrower = 2. * (wide.ellipsis + 34.) - 2.;
        let mut before = wide;
        for window in [just_narrower, 68.] {
            let f = at(vcx, &layouts, window);
            println!(
                "window {window}: cell {} px, kept {:?}, painted {} px",
                f.cell_width(),
                f.shown,
                f.painted
            );
            assert!(
                f.cell_width() < f.ellipsis,
                "the box is narrower than `…`: {f:?}"
            );
            assert!(
                f.parent.size.width <= before.parent.size.width
                    && f.cell.size.width <= before.cell.size.width
                    && f.parent.size.height <= before.parent.size.height,
                "nothing grows: {f:?} after {before:?}"
            );
            assert!(
                f32::from(f.cell.size.height) <= f.line_height + 0.5,
                "at most one row: {f:?}"
            );
            before = f;
        }
        let back = at(vcx, &layouts, 400.);
        assert_room_rule(&back, LONG);
        assert_eq!(back.shown, first_cut, "back to the first cut");
    }
}
