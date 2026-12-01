//! Small shared elements.

use crate::format::{avatar_color, initials, one_line};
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

/// One row of text that ends with `…` when it does not fit its box: `div().flex_1().min_w_0().ellipsis(text)`
/// (`overflow_hidden()` and the one text child) instead of `truncate()` or `text_ellipsis()`, which fail
/// `cargo clippy` (see `clippy.toml`).
///
/// The constraint the name does not carry: gpui 0.2.2's text element cuts again with the runs its previous
/// cut shrank (`LineWrapper::truncate_line` takes them by `&mut` and the measure closure keeps them for the
/// frame), and a flex item is measured at several widths in one frame. The text is then shaped with runs
/// shorter than itself: the macOS text system slices it by them and aborts inside a multi-byte character,
/// the others lose the tail. `EllipsisLine` keeps nothing between two measures, a measure and the paint, or
/// two frames: each of them cuts the original text for the width it is given and shapes the kept text with
/// runs built from the kept text's own length. A line break in `text` reads as a space (the element shows
/// one row). No alignment, selection or hit-testing: a label only. Re-check the `widgets` tests when gpui
/// is upgraded.
pub trait Ellipsis: Styled + ParentElement + Sized {
    fn ellipsis(self, text: impl Into<SharedString>) -> Self {
        self.overflow_hidden().child(EllipsisLine::new(text))
    }
}

impl<T: Styled + ParentElement> Ellipsis for T {}

/// What `fit` returned: the shaped line (its `text` is what is kept).
struct Fit {
    line: ShapedLine,
    /// The byte length of the runs handed to the shaper, for the test record.
    #[cfg(test)]
    runs_len: usize,
}

/// `text` shaped as one row with runs built for it alone.
fn shape(window: &Window, text: SharedString, style: &TextStyle, font_size: Pixels) -> Fit {
    let runs = [style.to_run(text.len())];
    Fit {
        #[cfg(test)]
        runs_len: runs.iter().map(|run| run.len).sum(),
        line: window.text_system().shape_line(text, font_size, &runs, None),
    }
}

/// The one function the measure closure and `paint` both call. `None`: the whole text. `Some(room)`: the
/// whole text when its shaped width is at most `room`, otherwise the original cut with `…` so that the
/// shaped result is not wider than `room`. The shaped width is the judge, never the sum of character
/// widths that `truncate_line` compares (it floors it and lets a text less than a pixel over stay whole):
/// when the cut is the whole text again or its shaped width is over `room`, it is cut again from the
/// original for a width lowered by the overshoot (at least a pixel). At no room left the result is `…`
/// alone, wider than `room` only in a box narrower than `…` (the parent's clip applies).
fn fit(
    window: &Window,
    cx: &App,
    text: &SharedString,
    style: &TextStyle,
    font_size: Pixels,
    room: Option<Pixels>,
) -> Fit {
    let whole = shape(window, text.clone(), style, font_size);
    let Some(room) = room else {
        return whole;
    };
    if whole.line.width <= room {
        return whole;
    }
    let mut wrapper = cx.text_system().line_wrapper(style.font(), font_size);
    let mut cut_for = room;
    while cut_for > px(0.) {
        // `truncate_line` shrinks the runs it is given: this scratch is never shaped with.
        let mut scratch = vec![style.to_run(text.len())];
        let cut = wrapper.truncate_line(text.clone(), cut_for, "…", &mut scratch);
        let whole_again = cut == *text;
        let shaped = shape(window, cut, style, font_size);
        let overshoot = shaped.line.width - room;
        if !whole_again && overshoot <= px(0.) {
            return shaped;
        }
        cut_for -= overshoot.max(px(1.));
    }
    shape(window, "…".into(), style, font_size)
}

/// What `EllipsisLine` measured and painted, recorded in test builds: at each measure the width asked
/// (`None`: a content measure), the text kept and the byte length of the runs handed to the shaper; at each
/// paint the text kept, the box, the clip the line is painted through, the painted width and the runs'
/// length. `of` is the text the element was given (a line break already read as a space), so a test tells
/// the texts of one frame apart. A test clears the record before the frame it reads.
#[cfg(test)]
pub(crate) mod painted {
    use gpui::{Bounds, Pixels};
    use std::cell::RefCell;

    #[derive(Clone, Debug)]
    pub(crate) enum Entry {
        Measured {
            of: String,
            width: Option<Pixels>,
            kept: String,
            runs_len: usize,
        },
        Painted {
            of: String,
            bounds: Bounds<Pixels>,
            clip: Bounds<Pixels>,
            kept: String,
            width: Pixels,
            runs_len: usize,
        },
    }

    thread_local! {
        pub(crate) static ELLIPSIS: RefCell<Vec<Entry>> = const { RefCell::new(Vec::new()) };
    }

    pub(crate) fn clear() {
        ELLIPSIS.with(|all| all.borrow_mut().clear());
    }

    pub(crate) fn take() -> Vec<Entry> {
        ELLIPSIS.with(|all| std::mem::take(&mut *all.borrow_mut()))
    }

    pub(crate) fn record(entry: Entry) {
        ELLIPSIS.with(|all| all.borrow_mut().push(entry));
    }

    impl Entry {
        pub(crate) fn of(&self) -> &str {
            let (Self::Measured { of, .. } | Self::Painted { of, .. }) = self;
            of
        }

        pub(crate) fn kept(&self) -> &str {
            let (Self::Measured { kept, .. } | Self::Painted { kept, .. }) = self;
            kept
        }

        pub(crate) fn runs_len(&self) -> usize {
            let (Self::Measured { runs_len, .. } | Self::Painted { runs_len, .. }) = self;
            *runs_len
        }
    }

    /// The record split into the frames that drew it: a measure after a paint starts the next frame (a
    /// frame measures first, then paints).
    pub(crate) fn frames(entries: Vec<Entry>) -> Vec<Vec<Entry>> {
        let mut frames: Vec<Vec<Entry>> = Vec::new();
        let mut painting = false;
        for entry in entries {
            let paint = matches!(entry, Entry::Painted { .. });
            if frames.is_empty() || (painting && !paint) {
                frames.push(Vec::new());
                painting = false;
            }
            painting |= paint;
            frames.last_mut().expect("a frame").push(entry);
        }
        frames
    }

    /// `kept` is the text or a prefix of it and `…`.
    pub(crate) fn is_cut_of(kept: &str, of: &str) -> bool {
        kept == of || kept.strip_suffix('…').is_some_and(|prefix| of.starts_with(prefix))
    }
}

/// The element of `Ellipsis::ellipsis`: one text, measured and painted with `fit`.
struct EllipsisLine {
    text: SharedString,
}

impl EllipsisLine {
    fn new(text: impl Into<SharedString>) -> Self {
        let text = text.into();
        // `shape_line` takes one row; a break reads as a space (a borrowed text when there is none).
        let text = if text.contains(['\n', '\r']) {
            one_line(&text).into()
        } else {
            text
        };
        Self { text }
    }
}

impl IntoElement for EllipsisLine {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for EllipsisLine {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        _cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let style = window.text_style();
        let font_size = style.font_size.to_pixels(window.rem_size());
        let line_height = style.line_height_in_pixels(window.rem_size());
        let text = self.text.clone();
        let layout =
            window.request_measured_layout(Style::default(), move |known, available, window, cx| {
                let room = known.width.or(match available.width {
                    AvailableSpace::Definite(width) => Some(width),
                    _ => None,
                });
                let fit = fit(window, cx, &text, &style, font_size, room);
                #[cfg(test)]
                painted::record(painted::Entry::Measured {
                    of: text.to_string(),
                    width: room,
                    kept: fit.line.text.to_string(),
                    runs_len: fit.runs_len,
                });
                let natural = fit.line.width.ceil();
                size(
                    known
                        .width
                        .unwrap_or(room.map_or(natural, |room| natural.min(room))),
                    known.height.unwrap_or(line_height),
                )
            });
        (layout, ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Self::PrepaintState {
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let style = window.text_style();
        let font_size = style.font_size.to_pixels(window.rem_size());
        let line_height = style.line_height_in_pixels(window.rem_size());
        let fit = fit(
            window,
            cx,
            &self.text,
            &style,
            font_size,
            Some(bounds.size.width),
        );
        #[cfg(test)]
        painted::record(painted::Entry::Painted {
            of: self.text.to_string(),
            bounds,
            clip: window.content_mask().bounds,
            kept: fit.line.text.to_string(),
            width: fit.line.width,
            runs_len: fit.runs_len,
        });
        fit.line.paint(bounds.origin, line_height, window, cx).ok();
    }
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
    //! What `EllipsisLine` measured and painted in the shapes the app uses, read from its own record
    //! (`painted`). The test platform shapes text with one fixed advance per character (7.8 px at 13 px),
    //! so the assertions are relative (against the box measured in the same frame), never absolute pixels.

    // No `gpui::*` glob here: it brings gpui's `test` attribute in, which then expands itself.
    use super::Ellipsis;
    use super::painted::{self, Entry, frames, is_cut_of};
    use gpui::{
        AnyElement, Bounds, Context, IntoElement, Pixels, Render, SharedString, StyledText,
        TestAppContext, TextLayout, VisualTestContext, Window, div, prelude::*, px, relative, size,
    };
    use std::{cell::RefCell, collections::HashMap, rc::Rc};

    const LONG: &str = "Очень длинное название, которое не поместится в строку ни при каком размере окна приложения. \
                        Очень длинное название, которое не поместится в строку ни при каком размере окна приложения. \
                        Очень длинное название, которое не поместится в строку ни при каком размере окна.";
    const SHORT: &str = "Привет";
    /// One-, two-, three- and four-byte characters and a combining mark, in groups.
    const MIXED: &str = "Aб日😀e\u{301} Bг月🎉n\u{303} Cд火🚀o\u{308} Dе水🌟u\u{308} Eж木🍀a\u{30a} Fз金🔥i\u{302}";
    /// The window's width over one run: a narrowing, a widening and the return to the first size.
    const WIDTHS: [f32; 6] = [1200., 1100., 800., 560., 400., 1200.];

    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Shape {
        /// `w_full` row: a 36 px `flex_none` avatar and a `flex_1 min_w_0` cell.
        FlexRow,
        /// The chat row: a `flex_1 min_w_0 flex_col` of a row of a `flex_1 min_w_0` title and a `flex_none` time.
        ChatRow,
        /// A `w(n) flex_none` cell in a flex row: its width does not follow the window.
        Fixed(f32),
        /// A `flex_col items_center` column with a `max_w_full` cell.
        Centered,
        /// The reply quote: a `max_w(300)` block in a bubble (a shrinking flex item) in a row half the window wide.
        ReplyQuote,
        /// A search result row: a `flex_1 min_w_0` column of a title row (title, time) and a second line.
        SearchRow,
        /// The quote bar over the composer: a `flex_1 min_w_0` column with a title and a quote, a close box.
        QuoteBar,
    }

    const ALL: [Shape; 7] = [
        Shape::FlexRow,
        Shape::ChatRow,
        Shape::Fixed(250.),
        Shape::Centered,
        Shape::ReplyQuote,
        Shape::SearchRow,
        Shape::QuoteBar,
    ];

    /// A line break reads as a space.
    fn plain(text: &str) -> String {
        text.replace(['\n', '\r'], " ")
    }

    /// The text of the second element of the shapes that have two (distinct from `text`).
    fn second(text: &str) -> String {
        format!("{text} ·")
    }

    type Slot = Rc<RefCell<Option<TextLayout>>>;

    /// The layouts of the latest frame: the text unclipped, and `…`.
    #[derive(Clone, Default)]
    struct Layouts {
        full: Slot,
        ellipsis: Slot,
    }

    struct Probe {
        shape: Shape,
        texts: [SharedString; 2],
        layouts: Layouts,
    }

    fn keep(slot: &Slot, text: &StyledText) {
        *slot.borrow_mut() = Some(text.layout().clone());
    }

    impl Render for Probe {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let full = StyledText::new(plain(&self.texts[0]));
            let ellipsis = StyledText::new("…");
            keep(&self.layouts.full, &full);
            keep(&self.layouts.ellipsis, &ellipsis);
            div()
                .relative()
                .size_full()
                .text_size(px(13.))
                .child(shape_of(self.shape, &self.texts))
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

    /// The shape's tree: `texts[0]` in the cell, `texts[1]` in the second element of the shapes that have one.
    fn shape_of(shape: Shape, texts: &[SharedString; 2]) -> AnyElement {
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
        let (first, other) = (texts[0].clone(), texts[1].clone());
        match shape {
            Shape::FlexRow => row()
                .child(avatar())
                .child(cell().flex_1().min_w_0().ellipsis(first))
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
                                .child(cell().flex_1().min_w_0().ellipsis(first))
                                .child(div().flex_none().child("12:00")),
                        )
                        .child(div().child("preview")),
                )
                .into_any_element(),
            Shape::Fixed(width) => row()
                .child(avatar())
                .child(cell().w(px(width)).flex_none().ellipsis(first))
                .into_any_element(),
            Shape::Centered => div()
                .debug_selector(|| "parent".into())
                .flex()
                .flex_col()
                .items_center()
                .w_full()
                .child(cell().max_w_full().ellipsis(first))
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
                                .child(cell().ellipsis(first)),
                        ),
                )
                .into_any_element(),
            Shape::SearchRow => row()
                .px(px(10.))
                .gap(px(12.))
                .child(avatar())
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(3.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .child(cell().flex_1().min_w_0().ellipsis(first))
                                .child(div().flex_none().child("12:00")),
                        )
                        .child(div().min_w_0().ellipsis(other)),
                )
                .into_any_element(),
            Shape::QuoteBar => div()
                .flex_none()
                .flex()
                .flex_col()
                .child(
                    div()
                        .debug_selector(|| "parent".into())
                        .flex()
                        .items_center()
                        .px(px(16.))
                        .gap(px(12.))
                        .child(div().size(px(16.)).flex_none())
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .pl(px(8.))
                                .border_l(px(3.))
                                .child(cell().ellipsis(first))
                                .child(div().ellipsis(other)),
                        )
                        .child(div().flex_none().size(px(28.))),
                )
                .into_any_element(),
        }
    }

    /// On every entry the runs handed to the shaper were built for the kept text, not for another one.
    #[track_caller]
    fn assert_runs(entries: &[Entry]) {
        for entry in entries {
            assert_eq!(
                entry.runs_len(),
                entry.kept().len(),
                "the runs belong to the kept text: {entry:?}"
            );
        }
    }

    /// What one resize painted, in px.
    #[derive(Debug)]
    struct Frame {
        /// Every entry the resize recorded.
        entries: Vec<Entry>,
        /// What the element of the text under test kept and painted in the last frame.
        kept: String,
        painted: f32,
        bounds: Bounds<Pixels>,
        clip: Bounds<Pixels>,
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
            let texts = [text.to_string().into(), second(text).into()];
            move |_, _| Probe {
                shape,
                texts,
                layouts,
            }
        });
        (layouts, vcx)
    }

    /// Resize the window to `width` and read what the frame painted for `text`.
    fn at(vcx: &mut VisualTestContext, layouts: &Layouts, text: &str, width: f32) -> Frame {
        painted::clear();
        vcx.simulate_resize(size(px(width), px(800.)));
        let entries = painted::take();
        let of = plain(text);
        let last = frames(entries.clone()).pop().expect("a frame was drawn");
        let (bounds, clip, kept, shaped) = last
            .iter()
            .rev()
            .find_map(|entry| match entry {
                Entry::Painted {
                    of: o,
                    bounds,
                    clip,
                    kept,
                    width,
                    ..
                } if *o == of => Some((*bounds, *clip, kept.clone(), f32::from(*width))),
                _ => None,
            })
            .unwrap_or_else(|| panic!("{of:?} was not painted: {entries:?}"));
        let mut selector = |selector: &'static str| {
            vcx.debug_bounds(selector)
                .unwrap_or_else(|| panic!("{selector} is not on screen"))
        };
        let cell = selector("cell");
        let parent = selector("parent");
        let line_height = layouts
            .full
            .borrow()
            .as_ref()
            .map_or(0., |layout| f32::from(layout.line_height()));
        Frame {
            entries,
            kept,
            painted: shaped,
            bounds,
            clip,
            cell,
            parent,
            full: width_of(&layouts.full),
            ellipsis: width_of(&layouts.ellipsis),
            line_height,
        }
    }

    /// The room rule (design Goals), against the measured cell: a text that fits is whole; one that does
    /// not, in a cell at least as wide as `…`, ends with `…` wholly inside the cell (no tolerance: the
    /// element judges the shaped width); in a narrower cell only that it is a cut of the text.
    #[track_caller]
    fn assert_room_rule(f: &Frame, text: &str) {
        let text = plain(text);
        let width = f.cell_width();
        let contained = f.cell.left() >= f.parent.left() - px(0.5)
            && f.cell.right() <= f.parent.right() + px(0.5);
        assert!(contained, "the cell is inside its parent: {f:?}");
        assert_runs(&f.entries);
        assert!(is_cut_of(&f.kept, &text), "a cut of the text: {f:?}");
        assert!(!f.kept.contains('\n'), "one row: {f:?}");
        if f.full <= width {
            assert_eq!(f.kept, text, "a text that fits stays whole: {f:?}");
        } else if width >= f.ellipsis {
            assert!(f.kept.ends_with('…'), "the text does not end with `…`: {f:?}");
            assert!(f.painted <= width, "painted inside the box: {f:?}");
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
                    assert_eq!(a.kept, b.kept, "equal boxes, equal text: {a:?} / {b:?}");
                } else if wa < wb {
                    assert!(
                        a.kept.chars().count() <= b.kept.chars().count(),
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
                        a.kept.chars().count() < b.kept.chars().count(),
                        "the cut follows the box: {a:?} / {b:?}"
                    );
                }
            }
        }
        assert!(compared > 0, "the shape narrows by 100 px or more");
    }

    fn run(cx: &mut TestAppContext, shape: Shape, text: &str, widths: &[f32]) -> Vec<Frame> {
        let (layouts, vcx) = open(cx, shape, text);
        widths
            .iter()
            .map(|w| at(vcx, &layouts, text, *w))
            .collect()
    }

    #[track_caller]
    fn check_shape(cx: &mut TestAppContext, shape: Shape, follows_the_window: bool) {
        let long = run(cx, shape, LONG, &WIDTHS);
        for f in &long {
            assert_room_rule(f, LONG);
            assert!(f.kept.ends_with('…'), "the long text is cut: {f:?}");
        }
        assert_follows_the_box(&long);
        assert_eq!(
            long[0].kept, long[5].kept,
            "the return to 1200 gives the first cut"
        );
        if follows_the_window {
            assert_cut_again(&long);
        } else {
            assert!(long.iter().all(|f| f.kept == long[0].kept));
        }
        for f in run(cx, shape, SHORT, &WIDTHS) {
            assert_room_rule(&f, SHORT);
            assert_eq!(f.kept, SHORT, "a short text is whole: {f:?}");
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
            whole[0].kept,
            "m".repeat(fits),
            "just fits: {:?}",
            whole[0]
        );
        let over = run(cx, shape, &"m".repeat(fits + 1), &[1200.]);
        assert_room_rule(&over[0], &"m".repeat(fits + 1));
        assert!(over[0].kept.ends_with('…'), "one over: {:?}", over[0]);
    }

    // Group 1 of design D7: the room rule in each shape.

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
        check_shape(cx, Shape::Fixed(250.), false);
        check_boundary(cx, Shape::Fixed(250.));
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
    fn the_texts_of_a_search_row_and_of_the_quote_bar_follow_their_boxes(cx: &mut TestAppContext) {
        check_shape(cx, Shape::SearchRow, true);
        check_shape(cx, Shape::QuoteBar, true);
    }

    /// Group 2 of design D7: a text alone in a block cell, the reference for the cut at its width.
    struct Lone {
        text: SharedString,
        width: f32,
    }

    impl Render for Lone {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .size_full()
                .text_size(px(13.))
                .child(div().w(px(self.width)).ellipsis(self.text.clone()))
        }
    }

    /// What the text kept when it was alone in a block cell of exactly `width` px: one definite measure,
    /// nothing before it.
    fn reference_cut(cx: &mut TestAppContext, of: &str, width: f32) -> String {
        let (_, vcx) = cx.add_window_view({
            let text: SharedString = of.to_string().into();
            move |_, _| Lone { text, width }
        });
        painted::clear();
        vcx.simulate_resize(size(px(1200.), px(800.)));
        let kept: Vec<String> = painted::take()
            .into_iter()
            .filter_map(|entry| match entry {
                Entry::Measured {
                    of: o,
                    width: Some(w),
                    kept,
                    ..
                } if o == of && f32::from(w) == width => Some(kept),
                _ => None,
            })
            .collect();
        assert!(
            !kept.is_empty(),
            "the lone cell of {width} px measured the text at that width"
        );
        assert!(
            kept.iter().all(|k| *k == kept[0]),
            "one width, one cut: {kept:?}"
        );
        kept[0].clone()
    }

    #[gpui::test]
    fn a_cut_does_not_depend_on_an_earlier_measure(cx: &mut TestAppContext) {
        // Per frame, the measures of every text: (text, width asked, kept, runs' length).
        type Measure = (String, Option<f32>, String, usize);
        let mut measures: Vec<(Shape, Vec<Measure>)> = Vec::new();
        for text in [LONG, SHORT] {
            for shape in ALL {
                let (layouts, vcx) = open(cx, shape, text);
                for width in WIDTHS {
                    let f = at(vcx, &layouts, text, width);
                    for frame in frames(f.entries) {
                        measures.push((
                            shape,
                            frame
                                .into_iter()
                                .filter_map(|entry| match entry {
                                    Entry::Measured {
                                        of,
                                        width,
                                        kept,
                                        runs_len,
                                    } => Some((of, width.map(f32::from), kept, runs_len)),
                                    Entry::Painted { .. } => None,
                                })
                                .collect(),
                        ));
                    }
                }
            }
        }
        let mut reference: HashMap<(String, u32), String> = HashMap::new();
        // The premise: some text is measured at a definite width and then at a wider one in one frame.
        let mut widened_in_a_frame = false;
        let mut problems: Vec<String> = Vec::new();
        for (shape, frame) in &measures {
            let mut seen: HashMap<&str, Vec<f32>> = HashMap::new();
            for (of, width, kept, runs_len) in frame {
                let short: String = of.chars().take(12).collect();
                if *runs_len != kept.len() {
                    problems.push(format!(
                        "{shape:?}: the runs of {short:?}… at {width:?} are {runs_len} bytes for a kept text of {} bytes",
                        kept.len()
                    ));
                }
                assert!(is_cut_of(kept, of), "a cut of the text: {kept:?} of {of:?}");
                let Some(w) = *width else {
                    if kept != of {
                        problems.push(format!(
                            "{shape:?}: {short:?}… at a content measure kept {} chars of {}",
                            kept.chars().count(),
                            of.chars().count()
                        ));
                    }
                    continue;
                };
                let want = reference
                    .entry((of.clone(), w.to_bits()))
                    .or_insert_with(|| reference_cut(cx, of, w));
                if kept != want {
                    problems.push(format!(
                        "{shape:?}: {short:?}… at {w} px kept {} chars, a lone measure at {w} px keeps {} (widths of the frame: {:?})",
                        kept.chars().count(),
                        want.chars().count(),
                        frame.iter().filter(|m| m.0 == *of).map(|m| m.1).collect::<Vec<_>>()
                    ));
                }
                let earlier = seen.entry(of).or_default();
                widened_in_a_frame |= earlier.iter().any(|e| *e < w);
                earlier.push(w);
            }
        }
        problems.sort();
        problems.dedup();
        assert!(
            problems.is_empty(),
            "a cut that depends on an earlier measure:\n{}",
            problems.join("\n")
        );
        assert!(
            widened_in_a_frame,
            "no text was measured at two definite widths, the first narrower: nothing was exercised"
        );
        // Sorted by the width asked, the kept length never decreases.
        let mut by_text: HashMap<&str, Vec<(f32, usize)>> = HashMap::new();
        for ((of, bits), kept) in &reference {
            by_text
                .entry(of)
                .or_default()
                .push((f32::from_bits(*bits), kept.chars().count()));
        }
        for (of, mut cuts) in by_text {
            cuts.sort_by(|a, b| a.partial_cmp(b).unwrap());
            assert!(
                cuts.windows(2).all(|p| p[0].1 <= p[1].1),
                "the kept length never decreases with the width: {of:?} {cuts:?}"
            );
        }
    }

    // Group 3: multi-byte text and line breaks.

    #[gpui::test]
    fn multi_byte_text_is_cut_on_character_boundaries_at_every_width(cx: &mut TestAppContext) {
        let (layouts, vcx) = open(cx, Shape::FlexRow, MIXED);
        let wide = at(vcx, &layouts, MIXED, 1200.);
        assert_eq!(wide.kept, MIXED, "the whole text fits at 1200");
        let offset = f32::from(wide.parent.size.width - wide.cell.size.width);
        for step in 0..24 {
            let cell = wide.full * step as f32 / 23.;
            let f = at(vcx, &layouts, MIXED, cell + offset);
            assert_room_rule(&f, MIXED);
            assert!(
                f.kept == MIXED || f.kept.ends_with('…'),
                "whole or ending with `…` at {cell} px: {f:?}"
            );
        }
    }

    #[gpui::test]
    fn a_line_break_reads_as_a_space_and_the_text_is_one_row(cx: &mut TestAppContext) {
        let text = "short\nmore text";
        let (layouts, vcx) = open(cx, Shape::FlexRow, text);
        let f = at(vcx, &layouts, text, 1200.);
        assert_eq!(f.kept, "short more text");
        assert!(
            f.entries.iter().all(|entry| match entry {
                Entry::Measured { of, kept, .. } | Entry::Painted { of, kept, .. } =>
                    !of.contains('\n') && !kept.contains('\n'),
            }),
            "no line break reaches the shaper: {:?}",
            f.entries
        );
        assert_room_rule(&f, text);
        assert!(
            f32::from(f.cell.size.height) <= f.line_height + 0.5,
            "one row high: {f:?}"
        );
    }

    // Group 4: a box narrower than `…`.

    #[gpui::test]
    fn a_box_narrower_than_the_ellipsis_paints_nothing_outside_and_does_not_grow(
        cx: &mut TestAppContext,
    ) {
        let (layouts, vcx) = open(cx, Shape::ReplyQuote, LONG);
        let wide = at(vcx, &layouts, LONG, 400.);
        assert_room_rule(&wide, LONG);
        let first_cut = wide.kept.clone();
        // The row is half the window; the bubble takes 24 px of padding and the block 10 px of border and padding.
        let just_narrower = 2. * (wide.ellipsis + 34.) - 2.;
        let mut before = wide;
        for window in [just_narrower, 68.] {
            let f = at(vcx, &layouts, LONG, window);
            println!(
                "window {window}: cell {} px, kept {:?}, painted {} px",
                f.cell_width(),
                f.kept,
                f.painted
            );
            assert!(
                f.cell_width() < f.ellipsis,
                "the box is narrower than `…`: {f:?}"
            );
            assert_runs(&f.entries);
            assert!(is_cut_of(&f.kept, LONG), "a cut of the text: {f:?}");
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
            // The line may be wider than the box (`…` is); what is painted is what the clip lets through.
            let visible = f.bounds.intersect(&f.clip);
            assert!(
                visible.left() >= f.cell.left() - px(0.5)
                    && visible.right() <= f.cell.right() + px(0.5),
                "nothing is painted outside the cell: {f:?}"
            );
            before = f;
        }
        let back = at(vcx, &layouts, LONG, 400.);
        assert_room_rule(&back, LONG);
        assert_eq!(back.kept, first_cut, "back to the first cut");
    }

    // Group 5: fractional and sub-pixel boxes.

    #[gpui::test]
    fn a_box_a_fraction_of_a_pixel_under_the_text_ends_with_an_ellipsis(cx: &mut TestAppContext) {
        for text in ["ab", SHORT, LONG] {
            let probe = run(cx, Shape::Fixed(10_000.), text, &[10_200.]);
            let full = probe[0].full;
            let mut widths = vec![full, full - 1., full + 0.3, full - 0.4, 15.0];
            widths.extend((0..23).map(|i| 8. + i as f32 * 2.3));
            for width in widths.into_iter().filter(|w| *w > 0.) {
                let (layouts, vcx) = open(cx, Shape::Fixed(width), text);
                let f = at(vcx, &layouts, text, width + 100.);
                // The layout rounds a box to the device pixel (half a pixel in the test window): the room is
                // the cell as laid out, which `assert_room_rule` reads.
                assert!(
                    (f.cell_width() - width).abs() <= 0.5,
                    "the cell is about {width} px: {f:?}"
                );
                assert_room_rule(&f, text);
            }
        }
    }
}
