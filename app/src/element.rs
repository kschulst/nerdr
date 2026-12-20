use std::ops::Range;

use gpui::{
    App, BorderStyle, Bounds, ContentMask, Element, ElementId, Entity, FocusHandle, GlobalElementId,
    Hsla, InputHandler, InspectorElementId, IntoElement, LayoutId, PathBuilder, Pixels, Point,
    Style, UTF16Selection, Window, fill, outline, point, px, relative, size,
};
use nerdr_core_protocol::screen::CursorShape;

use crate::glyphs::{Corner, Glyph};
use crate::terminal::{Frame, TerminalView};

pub struct TerminalElement {
    view: Entity<TerminalView>,
    focus: FocusHandle,
    pane: usize,
}

impl TerminalElement {
    pub fn new(view: Entity<TerminalView>, focus: FocusHandle, pane: usize) -> TerminalElement {
        TerminalElement { view, focus, pane }
    }
}

impl IntoElement for TerminalElement {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for TerminalElement {
    type RequestLayoutState = ();
    type PrepaintState = Frame;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Frame {
        let pane = self.pane;
        self.view.update(cx, |view, _| view.frame(pane, bounds, window))
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        frame: &mut Frame,
        window: &mut Window,
        cx: &mut App,
    ) {
        // Typing goes to the pane with focus, so only it takes the platform's text input.
        if self.view.read(cx).focused_pane() == self.pane {
            window.handle_input(&self.focus, Ime { view: self.view.clone() }, cx);
        }
        let scale = window.scale_factor();
        let cell = frame.cell;
        let origin = bounds.origin;
        let x = |col: usize| snap(origin.x + cell.width * col as f32, scale);
        let y = |row: usize| snap(origin.y + cell.height * row as f32, scale);

        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            // Backgrounds of every row go first: a row's text and glyphs may reach into
            // the next row, and a background painted later would cover them.
            for (r, row) in frame.rows.iter().enumerate() {
                for &(from, to, color) in &row.backgrounds {
                    window.paint_quad(fill(Bounds::from_corners(point(x(from), y(r)), point(x(to), y(r + 1))), color));
                }
            }
            for &(r, from, to) in &frame.selection {
                window.paint_quad(fill(Bounds::from_corners(point(x(from), y(r)), point(x(to), y(r + 1))), frame.selection_color));
            }
            let light = px((scale.max(1.0)).round() / scale).max(px(1.0));
            for (r, row) in frame.rows.iter().enumerate() {
                // GPUI orders every quad against those it overlaps, so a line across the
                // terminal as one quad per cell made up most of the time a frame took.
                let mut glyphs = row.glyphs.iter().peekable();
                while let Some(&(col, glyph, color)) = glyphs.next() {
                    let mut last = col;
                    if is_horizontal(glyph) {
                        while let Some(&&(next, g, c)) = glyphs.peek()
                            && next == last + 1
                            && g == glyph
                            && c == color
                        {
                            last = next;
                            glyphs.next();
                        }
                    }
                    let b = Bounds::from_corners(point(x(col), y(r)), point(x(last + 1), y(r + 1)));
                    paint_glyph(glyph, b, color, light, scale, window);
                }
                for (col, line) in &row.texts {
                    let _ = line.paint(point(origin.x + cell.width * *col as f32, y(r)), cell.height, window, cx);
                }
            }

            let thick = px(1.0).max(light);
            for &(r, from, to) in &frame.link {
                let bottom = y(r + 1) - thick;
                window.paint_quad(fill(Bounds::from_corners(point(x(from), bottom), point(x(to), bottom + thick)), frame.link_color));
            }

            if let Some(c) = &frame.cursor {
                let at = point(origin.x + cell.width * c.at.x, origin.y + cell.height * c.at.y);
                let full = Bounds { origin: at, size: cell };
                let width = cell.width * c.under.as_ref().map_or(1, |u| u.1) as f32;
                let color = frame.cursor_color;
                let thin = px(2.0);
                match (frame.focused, c.shape) {
                    (false, _) | (true, CursorShape::BlockHollow) => {
                        window.paint_quad(outline(Bounds { origin: at, size: size(width, cell.height) }, color, BorderStyle::Solid));
                    }
                    (true, CursorShape::Block) => {
                        window.paint_quad(fill(Bounds { origin: at, size: size(width, cell.height) }, color));
                        if let Some((line, _)) = &c.under {
                            let _ = line.paint(at, cell.height, window, cx);
                        }
                    }
                    (true, CursorShape::Bar) => window.paint_quad(fill(Bounds { origin: at, size: size(thin, cell.height) }, color)),
                    (true, CursorShape::Underline) => window.paint_quad(fill(
                        Bounds { origin: point(at.x, full.bottom() - thin), size: size(width, thin) },
                        color,
                    )),
                }
            }

            if let (Some(marked), Some(c)) = (&frame.marked, &frame.cursor) {
                let at = point(origin.x + cell.width * c.at.x, origin.y + cell.height * c.at.y);
                window.paint_quad(fill(Bounds { origin: at, size: size(marked.width, cell.height) }, frame.background));
                let _ = marked.paint(at, cell.height, window, cx);
            }
        });
    }
}

/// Drawn over a run of cells, it looks the same as drawn in each.
fn is_horizontal(glyph: Glyph) -> bool {
    matches!(glyph, Glyph::Lines([0, right, 0, left]) if right > 0 && right == left)
}

fn paint_glyph(glyph: Glyph, b: Bounds<Pixels>, color: Hsla, light: Pixels, scale: f32, window: &mut Window) {
    let s = |v: Pixels| snap(v, scale);
    let cx = s(b.origin.x + b.size.width / 2.0);
    let cy = s(b.origin.y + b.size.height / 2.0);
    match glyph {
        Glyph::Lines(arms) => {
            let thickness = |w: u8| if w == 2 { light * 2.0 } else { light };
            let widest = thickness(*arms.iter().max().unwrap_or(&1));
            let [up, right, down, left] = arms;
            let rect = |x0: Pixels, y0: Pixels, x1: Pixels, y1: Pixels, window: &mut Window| {
                window.paint_quad(fill(Bounds::from_corners(point(x0, y0), point(x1, y1)), color));
            };
            if up > 0 {
                let t = thickness(up) / 2.0;
                rect(s(cx - t), b.top(), s(cx + t), cy + widest / 2.0, window);
            }
            if down > 0 {
                let t = thickness(down) / 2.0;
                rect(s(cx - t), cy - widest / 2.0, s(cx + t), b.bottom(), window);
            }
            if left > 0 {
                let t = thickness(left) / 2.0;
                rect(b.left(), s(cy - t), cx + widest / 2.0, s(cy + t), window);
            }
            if right > 0 {
                let t = thickness(right) / 2.0;
                rect(cx - widest / 2.0, s(cy - t), b.right(), s(cy + t), window);
            }
        }
        Glyph::Arc(corner) => {
            let r = (b.size.width / 2.0).min(b.size.height / 2.0);
            let (edge_y, dir_y) = match corner {
                Corner::DownRight | Corner::DownLeft => (b.bottom(), 1.0),
                Corner::UpLeft | Corner::UpRight => (b.top(), -1.0),
            };
            let (edge_x, dir_x) = match corner {
                Corner::DownRight | Corner::UpRight => (b.right(), 1.0),
                Corner::DownLeft | Corner::UpLeft => (b.left(), -1.0),
            };
            let mut path = PathBuilder::stroke(light);
            path.move_to(point(cx, edge_y));
            path.line_to(point(cx, cy + r * dir_y));
            path.curve_to(point(cx + r * dir_x, cy), point(cx, cy));
            path.line_to(point(edge_x, cy));
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
        }
        Glyph::Blocks(parts, opacity) => {
            let color = Hsla { a: color.a * opacity, ..color };
            for &(x0, y0, x1, y1) in parts {
                let p = |fx: f32, fy: f32| point(s(b.origin.x + b.size.width * fx), s(b.origin.y + b.size.height * fy));
                window.paint_quad(fill(Bounds::from_corners(p(x0, y0), p(x1, y1)), color));
            }
        }
    }
}

/// The platform's text input: typed text, dead keys and IME. The terminal has no text to
/// edit, so ranges are empty except for what is being composed.
struct Ime {
    view: Entity<TerminalView>,
}

fn utf16_len(s: &str) -> usize {
    s.encode_utf16().count()
}

impl InputHandler for Ime {
    fn selected_text_range(&mut self, _: bool, _: &mut Window, cx: &mut App) -> Option<UTF16Selection> {
        let len = self.view.read(cx).marked.as_deref().map_or(0, utf16_len);
        Some(UTF16Selection { range: len..len, reversed: false })
    }

    fn marked_text_range(&mut self, _: &mut Window, cx: &mut App) -> Option<Range<usize>> {
        self.view.read(cx).marked.as_deref().map(|m| 0..utf16_len(m))
    }

    fn text_for_range(&mut self, _: Range<usize>, _: &mut Option<Range<usize>>, _: &mut Window, _: &mut App) -> Option<String> {
        None
    }

    fn replace_text_in_range(&mut self, _: Option<Range<usize>>, text: &str, _: &mut Window, cx: &mut App) {
        self.view.update(cx, |view, cx| view.commit_text(text, cx));
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut App,
    ) {
        self.view.update(cx, |view, cx| {
            view.marked = (!text.is_empty()).then(|| text.to_string());
            cx.notify();
        });
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut App) {
        self.view.update(cx, |view, cx| {
            view.marked = None;
            cx.notify();
        });
    }

    fn bounds_for_range(&mut self, _: Range<usize>, _: &mut Window, cx: &mut App) -> Option<Bounds<Pixels>> {
        Some(self.view.read(cx).cursor_bounds())
    }

    fn character_index_for_point(&mut self, _: Point<Pixels>, _: &mut Window, _: &mut App) -> Option<usize> {
        None
    }

    fn apple_press_and_hold_enabled(&mut self) -> bool {
        false
    }
}

fn snap(v: Pixels, scale: f32) -> Pixels {
    px((f32::from(v) * scale).round() / scale)
}
