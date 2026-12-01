//! From the screen to what is painted: font metrics, rows shaped and cached, and the cursor.

use std::rc::Rc;

use gpui::{Bounds, Font, FontStyle, FontWeight, Pixels, Point, ShapedLine, SharedString, Size, StrikethroughStyle, TextRun, UnderlineStyle, Window, font, px, size};
use nerdr_core_protocol::display::{CellPx, DisplaySetParams};
use nerdr_core_protocol::methods::TerminalResize;
use nerdr_core_protocol::screen::{Row, Style, Underline};
use nerdr_core_protocol::terminal::ResizeParams;

use crate::glyphs::Glyph;
use crate::grid::{self, Piece};
use crate::theme::{Theme, hsla};

use super::TerminalView;

pub struct Metrics {
    pub regular: Font,
    pub bold: Font,
    pub italic: Font,
    pub bold_italic: Font,
    pub size: Pixels,
    pub cell: Size<Pixels>,
}

impl Metrics {
    pub fn new(family: SharedString, font_size: f32, window: &Window) -> Metrics {
        let regular = font(family);
        let with = |weight: FontWeight, style: FontStyle| Font { weight, style, ..regular.clone() };
        let bold = with(FontWeight::SEMIBOLD, FontStyle::Normal);
        let italic = with(FontWeight::NORMAL, FontStyle::Italic);
        let bold_italic = with(FontWeight::SEMIBOLD, FontStyle::Italic);
        let font_px = px(font_size);
        let text = window.text_system();
        let id = text.resolve_font(&regular);
        let width = text.advance(id, font_px, 'm').map(|a| a.width).unwrap_or(font_px * 0.6);
        // Whole device pixels in height, so rows never land between them. The width stays
        // exact, or the glyphs of a long run would drift from the grid.
        let scale = window.scale_factor();
        let height = px((font_size * 1.2 * scale).round() / scale);
        Metrics { regular, bold, italic, bold_italic, size: font_px, cell: size(width, height) }
    }

    /// Fractional column and row of a point relative to the top left of the screen.
    pub(super) fn cells_at(&self, rel: Point<Pixels>) -> (f32, f32) {
        (f32::from(rel.x) / f32::from(self.cell.width), f32::from(rel.y) / f32::from(self.cell.height))
    }

    /// Whole columns and rows that fit in a size given in pixels.
    pub(super) fn cells_in(&self, width: f32, height: f32) -> (u16, u16) {
        let fit = |px: f32, cell: Pixels| (px / f32::from(cell)).floor().clamp(1.0, 1000.0) as u16;
        (fit(width, self.cell.width), fit(height, self.cell.height))
    }

    fn font(&self, style: &Style) -> Font {
        match (style.bold, style.italic) {
            (false, false) => self.regular.clone(),
            (true, false) => self.bold.clone(),
            (false, true) => self.italic.clone(),
            (true, true) => self.bold_italic.clone(),
        }
    }
}

/// One row, shaped and with its colors looked up. Rebuilt only when the core says the row
/// changed, or when colors or size change.
pub struct RowPaint {
    pub backgrounds: Vec<(usize, usize, gpui::Hsla)>,
    pub texts: Vec<(usize, ShapedLine)>,
    pub glyphs: Vec<(usize, Glyph, gpui::Hsla)>,
}

pub struct CursorPaint {
    pub at: Point<f32>,
    pub shape: nerdr_core_protocol::screen::CursorShape,
    pub under: Option<(ShapedLine, usize)>,
}

pub struct Frame {
    pub rows: Vec<Rc<RowPaint>>,
    pub cursor: Option<CursorPaint>,
    pub marked: Option<ShapedLine>,
    pub background: gpui::Hsla,
    pub cursor_color: gpui::Hsla,
    pub cell: Size<Pixels>,
    /// Row, first and last column of each part of the link under the mouse.
    pub link: Vec<(usize, usize, usize)>,
    pub link_color: gpui::Hsla,
    pub focused: bool,
}

pub(super) fn display(theme: &Theme, metrics: &Metrics, window: &Window) -> DisplaySetParams {
    let scale = window.scale_factor();
    let cell_px = CellPx {
        width: (f32::from(metrics.cell.width) * scale).round() as u32,
        height: (f32::from(metrics.cell.height) * scale).round() as u32,
    };
    DisplaySetParams { colors: theme.display_colors(), cell_px: Some(cell_px) }
}

impl TerminalView {
    pub(super) fn row_paint(&self, row: &Row, window: &Window) -> RowPaint {
        let o = &self.screen.colors;
        let reverse = self.screen.modes.reverse_video;
        let mut backgrounds: Vec<(usize, usize, gpui::Hsla)> = Vec::new();
        for (from, to, style) in grid::spans(row) {
            let Some(bg) = self.theme.resolve(style, o, reverse).1 else { continue };
            let bg = hsla(bg);
            match backgrounds.last_mut() {
                Some(last) if last.1 == from && last.2 == bg => last.1 = to,
                _ => backgrounds.push((from, to, bg)),
            }
        }
        let mut texts = Vec::new();
        let mut glyphs = Vec::new();
        for piece in grid::pieces(row) {
            match piece {
                Piece::Text { col, text, style } => texts.push((col, self.shape(text, style, None, window))),
                Piece::Glyph { col, glyph, style } => {
                    glyphs.push((col, glyph, hsla(self.theme.resolve(style, o, reverse).0)));
                }
            }
        }
        RowPaint { backgrounds, texts, glyphs }
    }

    pub(super) fn shape(&self, text: String, style: &Style, color: Option<gpui::Hsla>, window: &Window) -> ShapedLine {
        let o = &self.screen.colors;
        let reverse = self.screen.modes.reverse_video;
        let fg = color.unwrap_or_else(|| hsla(self.theme.resolve(style, o, reverse).0));
        let decoration = style.underline_color.map(|c| {
            let (rgb, _) = self.theme.resolve(&Style { fg: Some(c), ..Style::default() }, o, reverse);
            hsla(rgb)
        });
        let run = TextRun {
            len: text.len(),
            font: self.metrics.font(style),
            color: fg,
            background_color: None,
            underline: style.underline.map(|u| UnderlineStyle {
                thickness: px(1.0),
                color: decoration,
                wavy: u == Underline::Curly,
            }),
            strikethrough: style.strikethrough.then_some(StrikethroughStyle { thickness: px(1.0), color: None }),
        };
        window.text_system().shape_line(text.into(), self.metrics.size, &[run], None)
    }

    /// Called from prepaint with the terminal's bounds: sends the size and builds the
    /// rows that changed.
    pub fn frame(&mut self, bounds: Bounds<Pixels>, window: &mut Window) -> Frame {
        self.origin = bounds.origin;
        let cell = self.metrics.cell;
        let (cols, rows) = self.metrics.cells_in(f32::from(bounds.size.width), f32::from(bounds.size.height));
        if self.attached
            && self.sent_size != Some((cols, rows))
            && let Some(id) = self.id.clone()
        {
            self.core.call::<TerminalResize>(ResizeParams { id, cols, rows }, None);
            self.sent_size = Some((cols, rows));
        }

        for y in 0..self.screen.rows.len() {
            if self.cache[y].is_none() {
                let paint = self.row_paint(&self.screen.rows[y], window);
                self.cache[y] = Some(Rc::new(paint));
            }
        }
        let rows = self.cache.iter().map(|r| r.clone().expect("built above")).collect();

        let c = self.screen.cursor;
        let cursor = (c.visible && self.attached).then(|| {
            let at = Point { x: c.x as f32, y: c.y as f32 };
            let under = self
                .screen
                .rows
                .get(c.y as usize)
                .and_then(|row| grid::cell(row, c.x as usize))
                .filter(|(text, _, _)| text != " ")
                .map(|(text, style, width)| {
                    let bg = self.theme.default_bg(&self.screen.colors, self.screen.modes.reverse_video);
                    (self.shape(text, style, Some(hsla(bg)), window), width)
                });
            CursorPaint { at, shape: c.shape, under }
        });
        let marked = self.marked.clone().filter(|m| !m.is_empty()).map(|m| {
            let style = Style { underline: Some(Underline::Single), ..Style::default() };
            self.shape(m, &style, None, window)
        });
        Frame {
            rows,
            cursor,
            marked,
            background: hsla(self.terminal_bg()),
            cursor_color: hsla(self.screen.colors.cursor.unwrap_or(self.theme.cursor)),
            cell,
            focused: self.focus.is_focused(window),
            link: self.link.as_ref().map(|l| l.spans.clone()).unwrap_or_default(),
            link_color: hsla(self.theme.accent),
        }
    }

    pub fn cursor_bounds(&self) -> Bounds<Pixels> {
        let cell = self.metrics.cell;
        let c = self.screen.cursor;
        Bounds {
            origin: self.origin + Point { x: cell.width * c.x as f32, y: cell.height * c.y as f32 },
            size: cell,
        }
    }
}
