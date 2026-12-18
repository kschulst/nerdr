//! From the screen to what is painted: font metrics, rows shaped and cached, and the cursor.

use std::rc::Rc;

use nerdr_client::id::TerminalId;
use gpui::{Bounds, Font, FontStyle, FontWeight, Pixels, Point, ShapedLine, SharedString, Size, StrikethroughStyle, TextRun, UnderlineStyle, Window, font, px, size};
use nerdr_core_protocol::display::{CellPx, DisplaySetParams};
use nerdr_core_protocol::methods::TerminalResize;
use nerdr_core_protocol::screen::{Row, Screen, Style, Underline};
use nerdr_core_protocol::terminal::ResizeParams;

use crate::glyphs::Glyph;
use crate::grid::{self, Piece};
use crate::theme::{Theme, hsla};

use super::TerminalView;
use super::pane::Pane;
use super::selection;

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
#[derive(Default)]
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
    /// Row, first and last column of what is selected on each row.
    pub selection: Vec<(usize, usize, usize)>,
    pub selection_color: gpui::Hsla,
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
    pub(super) fn row_paint(&self, screen: &Screen, row: &Row, window: &Window) -> RowPaint {
        let o = &screen.colors;
        let reverse = screen.modes.reverse_video;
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
                Piece::Text { col, text, style } => texts.push((col, self.shape(screen, text, style, None, window))),
                Piece::Glyph { col, glyph, style } => {
                    glyphs.push((col, glyph, hsla(self.theme.resolve(style, o, reverse).0)));
                }
            }
        }
        RowPaint { backgrounds, texts, glyphs }
    }

    pub(super) fn shape(&self, screen: &Screen, text: String, style: &Style, color: Option<gpui::Hsla>, window: &Window) -> ShapedLine {
        let o = &screen.colors;
        let reverse = screen.modes.reverse_video;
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

    /// Called from prepaint with the bounds of pane `i`: sends its size and builds the rows
    /// that changed. A pane that has gone since the layout gets an empty frame.
    pub fn frame(&mut self, i: usize, bounds: Bounds<Pixels>, window: &mut Window) -> Frame {
        let cell = self.metrics.cell;
        let (cols, rows) = self.metrics.cells_in(f32::from(bounds.size.width), f32::from(bounds.size.height));
        let focused = self.focus.is_focused(window) && i == self.focused && !self.in_list;
        let link = self.link.as_ref().filter(|(at, _)| *at == i).map(|(_, l)| l.spans.clone()).unwrap_or_default();
        let marked = if i == self.focused { self.marked.clone() } else { None };
        let Some(mut pane) = self.panes.get_mut(i).map(|p| std::mem::replace(p, Pane::new(TerminalId::from("")))) else {
            return Frame::empty(cell, hsla(self.theme.background));
        };
        pane.bounds = bounds;
        if pane.attached && pane.sent_size != Some((cols, rows)) {
            self.core.call::<TerminalResize>(ResizeParams { id: pane.id.to_string(), cols, rows }, None);
            pane.sent_size = Some((cols, rows));
        }

        for y in 0..pane.screen.rows.len() {
            if pane.cache[y].is_none() {
                let paint = self.row_paint(&pane.screen, &pane.screen.rows[y], window);
                pane.cache[y] = Some(Rc::new(paint));
            }
        }
        let scroll = pane.scroll as usize;
        let mut rows: Vec<Rc<RowPaint>> = Vec::with_capacity(pane.cache.len());
        for line in pane.shown().filter(|&l| l < pane.screen.top as i64) {
            let paint = match (pane.history_cache.get(&line), pane.history.row(line)) {
                (Some(paint), _) => paint.clone(),
                (None, Some(row)) => {
                    let paint = Rc::new(self.row_paint(&pane.screen, row, window));
                    pane.history_cache.insert(line, paint.clone());
                    paint
                }
                // Not fetched yet.
                (None, None) => Rc::new(RowPaint::default()),
            };
            rows.push(paint);
        }
        let below = pane.cache.len().saturating_sub(scroll);
        rows.extend(pane.cache[..below].iter().map(|r| r.clone().expect("built above")));
        if pane.history_cache.len() > 4 * pane.cache.len().max(100) {
            let shown = pane.shown();
            pane.history_cache.retain(|line, _| shown.contains(line));
        }

        let selection = pane.selection.as_ref().map_or_else(Vec::new, |s| {
            let width = pane.screen.cols;
            pane.shown()
                .enumerate()
                .filter_map(|(y, line)| {
                    let cols = s.columns(line, width)?;
                    let to = cols.end.min(pane.line(line).map_or(0, selection::content));
                    (cols.start < to).then_some((y, cols.start as usize, to as usize))
                })
                .collect()
        });

        let screen = &pane.screen;
        let c = screen.cursor;
        let cursor_row = c.y as usize + scroll;
        let cursor = (c.visible && pane.attached && cursor_row < screen.rows.len()).then(|| {
            let at = Point { x: c.x as f32, y: cursor_row as f32 };
            let under = screen
                .rows
                .get(c.y as usize)
                .and_then(|row| grid::cell(row, c.x as usize))
                .filter(|(text, _, _)| text != " ")
                .map(|(text, style, width)| {
                    let bg = pane.background(self.theme);
                    (self.shape(screen, text, style, Some(hsla(bg)), window), width)
                });
            CursorPaint { at, shape: c.shape, under }
        });
        let marked = marked.filter(|m| !m.is_empty()).map(|m| {
            let style = Style { underline: Some(Underline::Single), ..Style::default() };
            self.shape(screen, m, &style, None, window)
        });
        let frame = Frame {
            rows,
            cursor,
            marked,
            background: hsla(pane.background(self.theme)),
            cursor_color: hsla(screen.colors.cursor.unwrap_or(self.theme.cursor)),
            cell,
            focused,
            link,
            link_color: hsla(self.theme.accent),
            selection,
            selection_color: gpui::Hsla { a: 0.28, ..hsla(self.theme.foreground) },
        };
        self.panes[i] = pane;
        frame
    }

    pub fn cursor_bounds(&self) -> Bounds<Pixels> {
        let cell = self.metrics.cell;
        let Some(pane) = self.pane() else { return Bounds::default() };
        let c = pane.screen.cursor;
        Bounds {
            origin: pane.bounds.origin + Point { x: cell.width * c.x as f32, y: cell.height * c.y as f32 },
            size: cell,
        }
    }
}

impl Frame {
    fn empty(cell: Size<Pixels>, background: gpui::Hsla) -> Frame {
        Frame {
            rows: Vec::new(),
            cursor: None,
            marked: None,
            background,
            cursor_color: background,
            cell,
            focused: false,
            link: Vec::new(),
            link_color: background,
            selection: Vec::new(),
            selection_color: background,
        }
    }
}
