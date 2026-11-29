//! Placing an overlay box at a point so that it stays inside an area of the window.
//!
//! gpui's `Anchored` fits a box to the window only, and its margin counts only once the box has
//! crossed the window edge, so it cannot keep a box off the composer. `Placed` is the same element
//! with our rule: vertically the box stays inside an area (the timeline) with a margin, horizontally
//! inside the window with a margin.

use gpui::{
    AnyElement, App, Bounds, Display, Element, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, Pixels, Point, Position, Size, Style, Window, point, px,
};
use std::cell::Cell;
use std::rc::Rc;

/// The distance a placed box keeps from the edges it is limited by.
pub const MARGIN: Pixels = px(8.);

/// Where the box of `size` goes when it is wanted at `anchor`.
///
/// Vertically it stays inside `area` with `margin` at the top and the bottom: a box that would end
/// below `area.bottom - margin` moves up just enough, and one that then starts above `area.top +
/// margin` (or an anchor above the area) goes to `area.top + margin`, so a box taller than the area
/// starts at its top and the caller caps its height. A box that fits is exactly at the anchor.
/// Horizontally the rule is the window's: a box that would end right of `window` is moved left to end
/// `margin` inside it, then one that starts left of it goes to `window.left + margin`.
pub fn place(
    anchor: Point<Pixels>,
    size: Size<Pixels>,
    area: Bounds<Pixels>,
    window: Bounds<Pixels>,
    margin: Pixels,
) -> Point<Pixels> {
    let mut at = anchor;
    if at.x + size.width > window.right() {
        at.x = window.right() - size.width - margin;
    }
    if at.x < window.left() {
        at.x = window.left() + margin;
    }
    let bottom = area.bottom() - margin;
    if at.y + size.height > bottom {
        at.y = bottom - size.height;
    }
    let top = area.top() + margin;
    if at.y < top {
        at.y = top;
    }
    at
}

/// An element that draws its child at the place `place` gives for `anchor`. `area` is the cell the
/// area is recorded in (the window when it holds nothing yet); it is read in this element's prepaint,
/// so whatever an earlier element wrote in the same frame counts.
pub struct Placed {
    anchor: Point<Pixels>,
    area: Rc<Cell<Option<Bounds<Pixels>>>>,
    child: AnyElement,
}

impl Placed {
    pub fn new(
        anchor: Point<Pixels>,
        area: Rc<Cell<Option<Bounds<Pixels>>>>,
        child: impl IntoElement,
    ) -> Self {
        Self {
            anchor,
            area,
            child: child.into_any_element(),
        }
    }
}

impl Element for Placed {
    type RequestLayoutState = LayoutId;
    type PrepaintState = ();

    fn id(&self) -> Option<gpui::ElementId> {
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
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let child = self.child.request_layout(window, cx);
        let style = Style {
            position: Position::Absolute,
            display: Display::Flex,
            ..Style::default()
        };
        (window.request_layout(style, [child], cx), child)
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        child: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let size = window.layout_bounds(*child).size;
        let viewport = Bounds {
            origin: Point::default(),
            size: window.viewport_size(),
        };
        let area = self.area.get().unwrap_or(viewport);
        let at = place(self.anchor, size, area, viewport, MARGIN);
        let offset = at - bounds.origin;
        let offset = point(offset.x.round(), offset.y.round());
        window.with_element_offset(offset, |window| self.child.prepaint(window, cx));
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _child: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
    }
}

impl IntoElement for Placed {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}
