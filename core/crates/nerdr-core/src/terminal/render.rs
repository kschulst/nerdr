use super::vt::{Effects, Vt};
use crate::screen::{self, Cell, Frame, Wide};
use ghostty_sys::*;
use nerdr_core_protocol::display::Rgb;
use nerdr_core_protocol::screen::{
    Color, ColorOverrides, Cursor, CursorShape, Modes, Row, Style, Underline,
};
use std::ffi::c_void;
use std::ptr;
use std::sync::Arc;
use std::time::{Duration, Instant};

const SYNCHRONIZED_OUTPUT: GhosttyMode = 2026;
const BRACKETED_PASTE: GhosttyMode = 2004;
const FOCUS_EVENT: GhosttyMode = 1004;
const REVERSE_VIDEO: GhosttyMode = 5;

/// A program that never ends its synchronized output must not freeze the screen.
const HOLD_LIMIT: Duration = Duration::from_secs(1);

/// A program draws between `CSI ? 2026 h` and `l` in steps. The frame taken when the hold
/// starts is what clients see until it ends.
struct Held {
    since: Instant,
    frame: Option<Arc<Frame>>,
}

pub(super) struct Renderer {
    state: GhosttyRenderState,
    iterator: GhosttyRenderStateRowIterator,
    cells: GhosttyRenderStateRowCells,
    lines: Vec<Arc<Row>>,
    last: Option<Arc<Frame>>,
    /// Frames are only taken at the start of a hold once someone has asked for one.
    armed: bool,
    held: Option<Held>,
    text: String,
}

impl Renderer {
    pub(super) fn new() -> Renderer {
        let mut r = Renderer {
            state: ptr::null_mut(),
            iterator: ptr::null_mut(),
            cells: ptr::null_mut(),
            lines: Vec::new(),
            last: None,
            armed: false,
            held: None,
            text: String::new(),
        };
        unsafe {
            let ok = [
                ghostty_render_state_new(ptr::null(), &mut r.state),
                ghostty_render_state_row_iterator_new(ptr::null(), &mut r.iterator),
                ghostty_render_state_row_cells_new(ptr::null(), &mut r.cells),
            ];
            assert!(ok.iter().all(|r| *r == GHOSTTY_SUCCESS), "render state");
        }
        r
    }

    /// Reads what changed since the last capture, and consumes the terminal's dirty state.
    fn capture(&mut self, term: GhosttyTerminal, top: u64) -> Arc<Frame> {
        unsafe {
            let r = ghostty_render_state_update(self.state, term);
            assert_eq!(r, GHOSTTY_SUCCESS, "render state update");
            let cols: u16 = get(self.state, GHOSTTY_RENDER_STATE_DATA_COLS);
            let rows: u16 = get(self.state, GHOSTTY_RENDER_STATE_DATA_ROWS);
            let resized = self.lines.len() != rows as usize
                || self.last.as_ref().is_none_or(|f| f.cols != cols);
            if resized {
                let empty = Arc::new(Row::default());
                self.lines = vec![empty; rows as usize];
            }
            let r = ghostty_render_state_get(
                self.state,
                GHOSTTY_RENDER_STATE_DATA_ROW_ITERATOR,
                &mut self.iterator as *mut _ as *mut c_void,
            );
            assert_eq!(r, GHOSTTY_SUCCESS, "row iterator");

            let mut changed = resized;
            let mut y = 0u16;
            loop {
                let more = if resized {
                    let more = ghostty_render_state_row_iterator_next(self.iterator);
                    y = y.wrapping_add(more as u16);
                    more
                } else {
                    ghostty_render_state_row_iterator_next_dirty(self.iterator, &mut y)
                };
                if !more {
                    break;
                }
                let at = if resized { y - 1 } else { y };
                let row = self.read_row(term, at);
                if *self.lines[at as usize] != row {
                    self.lines[at as usize] = Arc::new(row);
                    changed = true;
                }
            }
            let r = ghostty_render_state_clean(self.state);
            assert_eq!(r, GHOSTTY_SUCCESS, "render state clean");

            let cursor = read_cursor(self.state);
            let modes = read_modes(term);
            let colors = read_colors(term);
            if let Some(last) = &self.last {
                if !changed
                    && last.top == top
                    && last.cursor == cursor
                    && last.modes == modes
                    && last.colors == colors
                {
                    return last.clone();
                }
            }
            let frame = Arc::new(Frame {
                cols,
                top,
                lines: self.lines.clone(),
                cursor,
                modes,
                colors,
            });
            self.last = Some(frame.clone());
            frame
        }
    }

    unsafe fn read_row(&mut self, term: GhosttyTerminal, y: u16) -> Row {
        let raw: GhosttyRow = get_row(self.iterator, GHOSTTY_RENDER_STATE_ROW_DATA_RAW);
        let mut wrapped = false;
        ghostty_row_get(
            raw,
            GHOSTTY_ROW_DATA_WRAP,
            &mut wrapped as *mut bool as *mut c_void,
        );
        let r = ghostty_render_state_row_get(
            self.iterator,
            GHOSTTY_RENDER_STATE_ROW_DATA_CELLS,
            &mut self.cells as *mut _ as *mut c_void,
        );
        assert_eq!(r, GHOSTTY_SUCCESS, "row cells");

        self.text.clear();
        let mut spans: Vec<(usize, usize, Wide, Style)> = Vec::new();
        let mut x = 0u16;
        while ghostty_render_state_row_cells_next(self.cells) {
            let start = self.text.len();
            let (wide, style) = self.read_cell(term, x, y);
            spans.push((start, self.text.len(), wide, style));
            x += 1;
        }
        let text = &self.text;
        screen::row(
            spans.into_iter().map(|(a, b, wide, style)| Cell {
                text: &text[a..b],
                wide,
                style,
            }),
            wrapped,
        )
    }

    unsafe fn read_cell(&mut self, term: GhosttyTerminal, x: u16, y: u16) -> (Wide, Style) {
        let raw: GhosttyCell = get_cell(self.cells, GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_RAW);
        let gstyle =
            get_cell::<GhosttyStyle>(self.cells, GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_STYLE);
        let (wide, mut style, has_text) = cell_parts(raw, &gstyle);
        if has_text {
            self.push_text();
        }
        if has_hyperlink(raw) {
            let mut at = GhosttyGridRef::default();
            let point = GhosttyPoint {
                tag: GHOSTTY_POINT_TAG_VIEWPORT,
                value: GhosttyPointValue {
                    coordinate: GhosttyPointCoordinate { x, y: y as u32 },
                },
            };
            if ghostty_terminal_grid_ref(term, point, &mut at) == GHOSTTY_SUCCESS {
                style.link = hyperlink(&at);
            }
        }
        (wide, style)
    }

    unsafe fn push_text(&mut self) {
        let mut buf = [0u8; 32];
        let mut out = GhosttyBuffer {
            ptr: buf.as_mut_ptr(),
            cap: buf.len(),
            len: 0,
        };
        let r = ghostty_render_state_row_cells_get(
            self.cells,
            GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_GRAPHEMES_UTF8,
            &mut out as *mut _ as *mut c_void,
        );
        if r == GHOSTTY_SUCCESS {
            self.text
                .push_str(&String::from_utf8_lossy(&buf[..out.len]));
        } else if r == GHOSTTY_OUT_OF_SPACE {
            let mut big = vec![0u8; out.len];
            out.ptr = big.as_mut_ptr();
            out.cap = big.len();
            ghostty_render_state_row_cells_get(
                self.cells,
                GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_GRAPHEMES_UTF8,
                &mut out as *mut _ as *mut c_void,
            );
            self.text
                .push_str(&String::from_utf8_lossy(&big[..out.len]));
        }
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        unsafe {
            ghostty_render_state_row_cells_free(self.cells);
            ghostty_render_state_row_iterator_free(self.iterator);
            ghostty_render_state_free(self.state);
        }
    }
}

unsafe fn get<T: Default>(state: GhosttyRenderState, data: GhosttyRenderStateData) -> T {
    let mut out = T::default();
    let r = ghostty_render_state_get(state, data, &mut out as *mut T as *mut c_void);
    assert_eq!(r, GHOSTTY_SUCCESS, "render state data {data}");
    out
}

unsafe fn get_row<T: Default>(
    iterator: GhosttyRenderStateRowIterator,
    data: GhosttyRenderStateRowData,
) -> T {
    let mut out = T::default();
    let r = ghostty_render_state_row_get(iterator, data, &mut out as *mut T as *mut c_void);
    assert_eq!(r, GHOSTTY_SUCCESS, "row data {data}");
    out
}

unsafe fn get_cell<T: Default>(
    cells: GhosttyRenderStateRowCells,
    data: GhosttyRenderStateRowCellsData,
) -> T {
    let mut out = T::default();
    let r = ghostty_render_state_row_cells_get(cells, data, &mut out as *mut T as *mut c_void);
    assert_eq!(r, GHOSTTY_SUCCESS, "cell data {data}");
    out
}

unsafe fn cell_data<T: Default>(cell: GhosttyCell, data: GhosttyCellData) -> T {
    let mut out = T::default();
    let r = ghostty_cell_get(cell, data, &mut out as *mut T as *mut c_void);
    assert_eq!(r, GHOSTTY_SUCCESS, "cell data {data}");
    out
}

fn rgb(c: GhosttyColorRgb) -> Rgb {
    Rgb {
        r: c.r,
        g: c.g,
        b: c.b,
    }
}

fn color(c: &GhosttyStyleColor) -> Option<Color> {
    match c.tag as u32 {
        GHOSTTY_STYLE_COLOR_PALETTE => Some(Color::Palette(unsafe { c.value.palette })),
        GHOSTTY_STYLE_COLOR_RGB => Some(Color::Rgb(rgb(unsafe { c.value.rgb }))),
        _ => None,
    }
}

fn style_of(s: &GhosttyStyle) -> Style {
    let flags = s.flags as u32;
    let has = |flag: u32| flags & flag != 0;
    Style {
        fg: color(&s.fg_color),
        bg: color(&s.bg_color),
        underline_color: color(&s.underline_color),
        inverse: has(GHOSTTY_STYLE_FLAG_INVERSE),
        bold: has(GHOSTTY_STYLE_FLAG_BOLD),
        italic: has(GHOSTTY_STYLE_FLAG_ITALIC),
        faint: has(GHOSTTY_STYLE_FLAG_FAINT),
        blink: has(GHOSTTY_STYLE_FLAG_BLINK),
        invisible: has(GHOSTTY_STYLE_FLAG_INVISIBLE),
        strikethrough: has(GHOSTTY_STYLE_FLAG_STRIKETHROUGH),
        overline: has(GHOSTTY_STYLE_FLAG_OVERLINE),
        underline: match (flags & GHOSTTY_STYLE_UNDERLINE_MASK) >> GHOSTTY_STYLE_UNDERLINE_SHIFT {
            1 => Some(Underline::Single),
            2 => Some(Underline::Double),
            3 => Some(Underline::Curly),
            4 => Some(Underline::Dotted),
            5 => Some(Underline::Dashed),
            _ => None,
        },
        link: None,
    }
}

/// Width, style and whether the cell has text. Erasing with a color leaves a cell whose only
/// content is the background, so that color goes into the style. The render state and a grid
/// reference both hand out the same raw cell and style, so the screen and history read alike.
pub(super) unsafe fn cell_parts(raw: GhosttyCell, gstyle: &GhosttyStyle) -> (Wide, Style, bool) {
    let wide = match cell_data::<u32>(raw, GHOSTTY_CELL_DATA_WIDE) {
        GHOSTTY_CELL_WIDE_WIDE => Wide::Wide,
        GHOSTTY_CELL_WIDE_SPACER_TAIL | GHOSTTY_CELL_WIDE_SPACER_HEAD => Wide::Spacer,
        _ => Wide::Narrow,
    };
    let mut style = style_of(gstyle);
    let mut has_text = false;
    match cell_data::<u32>(raw, GHOSTTY_CELL_DATA_CONTENT_TAG) {
        GHOSTTY_CELL_CONTENT_BG_COLOR_PALETTE => {
            style.bg = Some(Color::Palette(cell_data(
                raw,
                GHOSTTY_CELL_DATA_COLOR_PALETTE,
            )));
        }
        GHOSTTY_CELL_CONTENT_BG_COLOR_RGB => {
            style.bg = Some(Color::Rgb(rgb(cell_data(raw, GHOSTTY_CELL_DATA_COLOR_RGB))));
        }
        _ => has_text = true,
    }
    (wide, style, has_text)
}

pub(super) unsafe fn has_hyperlink(raw: GhosttyCell) -> bool {
    cell_data::<bool>(raw, GHOSTTY_CELL_DATA_HAS_HYPERLINK)
}

/// The render state has no link text, only a reference into the terminal does.
pub(super) unsafe fn hyperlink(at: &GhosttyGridRef) -> Option<String> {
    let mut needed = 0usize;
    ghostty_grid_ref_hyperlink_uri(at, ptr::null_mut(), 0, &mut needed);
    if needed == 0 {
        return None;
    }
    let mut uri = vec![0u8; needed];
    let mut written = 0usize;
    let r = ghostty_grid_ref_hyperlink_uri(at, uri.as_mut_ptr(), uri.len(), &mut written);
    (r == GHOSTTY_SUCCESS).then(|| String::from_utf8_lossy(&uri[..written]).into_owned())
}

unsafe fn read_cursor(state: GhosttyRenderState) -> Cursor {
    let mut c = GhosttyRenderStateCursor {
        size: std::mem::size_of::<GhosttyRenderStateCursor>(),
        ..Default::default()
    };
    let r = ghostty_render_state_get(
        state,
        GHOSTTY_RENDER_STATE_DATA_CURSOR,
        &mut c as *mut _ as *mut c_void,
    );
    assert_eq!(r, GHOSTTY_SUCCESS, "cursor");
    let on_screen = c.viewport_has_value;
    Cursor {
        x: if on_screen { c.viewport_x } else { 0 },
        y: if on_screen { c.viewport_y } else { 0 },
        visible: c.visible && on_screen,
        shape: match c.visual_style {
            GHOSTTY_CURSOR_STYLE_BAR => CursorShape::Bar,
            GHOSTTY_CURSOR_STYLE_UNDERLINE => CursorShape::Underline,
            GHOSTTY_CURSOR_STYLE_BLOCK_HOLLOW => CursorShape::BlockHollow,
            _ => CursorShape::Block,
        },
        blinking: c.blinking,
    }
}

unsafe fn mode(term: GhosttyTerminal, mode: GhosttyMode) -> bool {
    let mut config = GhosttyTerminalModeConfig { mode, value: false };
    let r = ghostty_terminal_get(
        term,
        GHOSTTY_TERMINAL_DATA_MODE,
        &mut config as *mut _ as *mut c_void,
    );
    r == GHOSTTY_SUCCESS && config.value
}

unsafe fn read_modes(term: GhosttyTerminal) -> Modes {
    let mut screen: u32 = 0;
    ghostty_terminal_get(
        term,
        GHOSTTY_TERMINAL_DATA_ACTIVE_SCREEN,
        &mut screen as *mut u32 as *mut c_void,
    );
    let mut mouse = false;
    ghostty_terminal_get(
        term,
        GHOSTTY_TERMINAL_DATA_MOUSE_TRACKING,
        &mut mouse as *mut bool as *mut c_void,
    );
    Modes {
        alternate_screen: screen == GHOSTTY_TERMINAL_SCREEN_ALTERNATE,
        mouse,
        bracketed_paste: mode(term, BRACKETED_PASTE),
        focus: mode(term, FOCUS_EVENT),
        reverse_video: mode(term, REVERSE_VIDEO),
    }
}

unsafe fn terminal_color(
    term: GhosttyTerminal,
    data: GhosttyTerminalData,
) -> Option<GhosttyColorRgb> {
    let mut out = GhosttyColorRgb::default();
    let r = ghostty_terminal_get(term, data, &mut out as *mut _ as *mut c_void);
    (r == GHOSTTY_SUCCESS).then_some(out)
}

fn same(a: GhosttyColorRgb, b: GhosttyColorRgb) -> bool {
    (a.r, a.g, a.b) == (b.r, b.g, b.b)
}

/// What differs from the defaults is what the program set itself with OSC.
unsafe fn read_colors(term: GhosttyTerminal) -> ColorOverrides {
    let over = |now, default| {
        let now = terminal_color(term, now)?;
        match terminal_color(term, default) {
            Some(d) if same(d, now) => None,
            _ => Some(rgb(now)),
        }
    };
    let mut now = [GhosttyColorRgb::default(); 256];
    let mut default = [GhosttyColorRgb::default(); 256];
    ghostty_terminal_get(
        term,
        GHOSTTY_TERMINAL_DATA_COLOR_PALETTE,
        now.as_mut_ptr() as *mut c_void,
    );
    ghostty_terminal_get(
        term,
        GHOSTTY_TERMINAL_DATA_COLOR_PALETTE_DEFAULT,
        default.as_mut_ptr() as *mut c_void,
    );
    ColorOverrides {
        foreground: over(
            GHOSTTY_TERMINAL_DATA_COLOR_FOREGROUND,
            GHOSTTY_TERMINAL_DATA_COLOR_FOREGROUND_DEFAULT,
        ),
        background: over(
            GHOSTTY_TERMINAL_DATA_COLOR_BACKGROUND,
            GHOSTTY_TERMINAL_DATA_COLOR_BACKGROUND_DEFAULT,
        ),
        cursor: over(
            GHOSTTY_TERMINAL_DATA_COLOR_CURSOR,
            GHOSTTY_TERMINAL_DATA_COLOR_CURSOR_DEFAULT,
        ),
        palette: (0..=255u8)
            .filter(|i| !same(now[*i as usize], default[*i as usize]))
            .map(|i| (i, rgb(now[i as usize])))
            .collect(),
    }
}

pub(super) extern "C" fn render_hold(term: GhosttyTerminal, userdata: *mut c_void, held: bool) {
    let effects = unsafe { &mut *(userdata as *mut Effects) };
    let renderer = &mut effects.renderer;
    effects.history.update(term);
    let top = effects.history.top();
    renderer.held = held.then(|| Held {
        since: Instant::now(),
        frame: renderer.armed.then(|| renderer.capture(term, top)),
    });
}

impl Vt {
    /// A synchronized update is open, so a frame taken later may differ with no new output.
    pub fn holding(&self) -> bool {
        self.effects.renderer.held.is_some()
    }

    /// The screen as it is now, or as the program left it when it started synchronized output.
    /// The same `Arc` while nothing changed. Changes pile up in libghostty between calls, so
    /// the first call after a long pause is as right as one a tick after the last.
    pub fn frame(&mut self, now: Instant) -> Arc<Frame> {
        let term = self.term;
        self.effects.renderer.armed = true;
        let overdue = |h: &Held| now.saturating_duration_since(h.since) >= HOLD_LIMIT;
        if self.effects.renderer.held.as_ref().is_some_and(overdue) {
            let off = GhosttyTerminalModeConfig {
                mode: SYNCHRONIZED_OUTPUT,
                value: false,
            };
            unsafe {
                ghostty_terminal_set(
                    term,
                    GHOSTTY_TERMINAL_OPT_MODE,
                    &off as *const _ as *const c_void,
                )
            };
            self.effects.renderer.held = None;
        }
        let renderer = &mut self.effects.renderer;
        if let Some(Held {
            frame: Some(frame), ..
        }) = &renderer.held
        {
            return frame.clone();
        }
        let top = self.effects.history.top();
        self.effects.renderer.capture(term, top)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal::display::Display;
    use nerdr_core_protocol::screen::Screen;

    fn vt() -> Vt {
        Vt::new(20, 5, &Display::default())
    }

    fn frame(vt: &mut Vt) -> Arc<Frame> {
        vt.frame(Instant::now())
    }

    fn first_run(f: &Frame, y: usize) -> nerdr_core_protocol::screen::Run {
        f.lines[y].runs[0].clone()
    }

    #[test]
    fn colors_are_the_programs_choice_not_a_resolved_one() {
        let mut vt = vt();
        vt.feed(b"\x1b[31mred\x1b[0m \x1b[38;2;1;2;3mrgb\x1b[1;4:3mx");
        let f = frame(&mut vt);
        let runs = &f.lines[0].runs;
        assert_eq!(runs[0].style.fg, Some(Color::Palette(1)));
        assert_eq!(runs[2].style.fg, Some(Color::Rgb(Rgb { r: 1, g: 2, b: 3 })));
        assert!(runs[3].style.bold);
        assert_eq!(runs[3].style.underline, Some(Underline::Curly));
    }

    #[test]
    fn the_clients_display_changes_no_cell() {
        let display = Display {
            foreground: Some(GhosttyColorRgb { r: 9, g: 9, b: 9 }),
            background: Some(GhosttyColorRgb { r: 1, g: 1, b: 1 }),
            palette: vec![GhosttyColorRgb { r: 5, g: 5, b: 5 }],
            ..Display::default()
        };
        let mut vt = Vt::new(20, 5, &display);
        vt.feed(b"plain");
        let f = frame(&mut vt);
        assert_eq!(first_run(&f, 0).style, Style::default());
        assert_eq!(f.colors, ColorOverrides::default());
    }

    #[test]
    fn the_programs_own_osc_colors_are_overrides() {
        let mut vt = vt();
        vt.feed(b"\x1b]11;#102030\x07\x1b]4;1;#ff0000\x07");
        let f = frame(&mut vt);
        assert_eq!(
            f.colors.background,
            Some(Rgb {
                r: 16,
                g: 32,
                b: 48
            })
        );
        assert_eq!(f.colors.palette.get(&1), Some(&Rgb { r: 255, g: 0, b: 0 }));
        assert_eq!(f.colors.foreground, None);
    }

    #[test]
    fn a_hyperlink_is_part_of_the_style_also_in_a_whole_new_frame() {
        let mut vt = vt();
        vt.feed(b"a \x1b]8;;https://example.com/x\x1b\\link\x1b]8;;\x1b\\ b");
        let f = frame(&mut vt);
        let runs = &f.lines[0].runs;
        assert_eq!(runs[1].text, "link");
        assert_eq!(runs[1].style.link.as_deref(), Some("https://example.com/x"));
        assert_eq!(runs[2].style.link, None);
        vt.feed(b"\x1b[3;1Hlater");
        let again = diff_full(&mut vt);
        assert_eq!(
            again.rows[0].runs[1].style.link.as_deref(),
            Some("https://example.com/x")
        );
    }

    fn diff_full(vt: &mut Vt) -> Screen {
        let mut client = Screen::default();
        client.apply(screen::diff("t", None, &frame(vt)).unwrap());
        client
    }

    #[test]
    fn erasing_with_a_color_keeps_the_background_to_the_edge() {
        let mut vt = vt();
        vt.feed(b"ab\x1b[41m\x1b[K");
        let f = frame(&mut vt);
        let runs = &f.lines[0].runs;
        assert_eq!(runs[0].text, "ab");
        assert_eq!(runs[1].style.bg, Some(Color::Palette(1)));
        assert_eq!(runs[1].columns(), 18);
    }

    fn cells_of(f: &Frame) -> Vec<(String, u8, bool)> {
        f.lines[0]
            .runs
            .iter()
            .map(|r| (r.text.clone(), r.width, r.cluster))
            .collect()
    }

    #[test]
    fn wide_characters_and_combining_marks_come_out_as_cells() {
        let mut vt = vt();
        vt.feed("a漢字be\u{301}c".as_bytes());
        let cells = cells_of(&frame(&mut vt));
        let expected = [
            ("a", 1, false),
            ("漢字", 2, false),
            ("b", 1, false),
            ("e\u{301}", 1, true),
            ("c", 1, false),
        ];
        assert_eq!(cells, expected.map(|(t, w, c)| (t.to_string(), w, c)));
    }

    #[test]
    fn an_emoji_sequence_is_one_cluster_only_when_the_program_asked_for_grapheme_clusters() {
        let family = "👨\u{200d}👩\u{200d}👧";
        let mut vt = vt();
        vt.feed(format!("\x1b[?2027h{family}").as_bytes());
        let cells = cells_of(&frame(&mut vt));
        assert_eq!(cells, [(family.to_string(), 2, true)]);
    }

    #[test]
    fn a_soft_wrap_is_marked_on_the_row_that_continues() {
        let mut vt = vt();
        vt.feed("x".repeat(25).as_bytes());
        let f = frame(&mut vt);
        assert!(f.lines[0].wrapped && !f.lines[1].wrapped);
    }

    #[test]
    fn the_cursor_and_the_modes_follow_the_program() {
        let mut vt = vt();
        vt.feed(b"\x1b[2;4H\x1b[5 q\x1b[?25l\x1b[?2004h\x1b[?1004h\x1b[?1000h");
        let f = frame(&mut vt);
        let c = f.cursor;
        assert_eq!(
            (c.x, c.y, c.visible, c.shape, c.blinking),
            (3, 1, false, CursorShape::Bar, true)
        );
        assert_eq!(
            f.modes,
            Modes {
                mouse: true,
                bracketed_paste: true,
                focus: true,
                ..Modes::default()
            }
        );
        vt.feed(b"\x1b[?1049h");
        assert!(frame(&mut vt).modes.alternate_screen);
        vt.feed(b"\x1b[?1049l");
        assert!(!frame(&mut vt).modes.alternate_screen);
    }

    #[test]
    fn nothing_new_is_the_same_frame() {
        let mut vt = vt();
        vt.feed(b"hei");
        let a = frame(&mut vt);
        assert!(Arc::ptr_eq(&a, &frame(&mut vt)));
        vt.feed(b"!");
        assert!(!Arc::ptr_eq(&a, &frame(&mut vt)));
    }

    #[test]
    fn rows_that_did_not_change_are_the_same_row() {
        let mut vt = vt();
        vt.feed(b"one\r\ntwo");
        let a = frame(&mut vt);
        vt.feed(b"!");
        let b = frame(&mut vt);
        assert!(Arc::ptr_eq(&a.lines[0], &b.lines[0]));
        assert!(!Arc::ptr_eq(&a.lines[1], &b.lines[1]));
    }

    #[test]
    fn a_program_that_draws_in_steps_shows_the_frame_it_started_from() {
        let mut vt = vt();
        vt.feed(b"old");
        let before = frame(&mut vt);
        vt.feed(b"\x1b[?2026h\x1b[2J\x1b[Hhalf");
        let during = frame(&mut vt);
        assert!(Arc::ptr_eq(&before, &during));
        vt.feed(b" done\x1b[?2026l");
        let after = frame(&mut vt);
        assert_eq!(after.lines[0].runs[0].text, "half done");
    }

    #[test]
    fn a_hold_that_never_ends_is_ended_after_a_second() {
        let mut vt = vt();
        frame(&mut vt);
        vt.feed(b"\x1b[?2026hstuck");
        let start = Instant::now();
        assert_eq!(vt.frame(start).lines[0].runs.len(), 0);
        let late = vt.frame(start + Duration::from_millis(1500));
        assert_eq!(late.lines[0].runs[0].text, "stuck");
    }

    fn text_of(screen: &Screen) -> String {
        let mut text = String::new();
        let mut line = String::new();
        for row in &screen.rows {
            line.extend(row.runs.iter().map(|r| r.text.as_str()));
            if !row.wrapped {
                text.push_str(line.trim_end());
                text.push('\n');
                line.clear();
            }
        }
        text.trim_end().to_string()
    }

    fn read(vt: &Vt) -> String {
        vt.text(None)
            .lines()
            .map(str::trim_end)
            .collect::<Vec<_>>()
            .join("\n")
            .trim_end()
            .to_string()
    }

    fn steps(vt: &mut Vt, client: &mut Screen, before: &mut Option<Arc<Frame>>, bytes: &[u8]) {
        vt.feed(bytes);
        let now = frame(vt);
        if let Some(update) = screen::diff("t", before.as_deref(), &now) {
            client.apply(update);
        }
        *before = Some(now);
        assert_eq!(
            text_of(client),
            read(vt),
            "after {:?}",
            String::from_utf8_lossy(bytes)
        );
    }

    #[test]
    fn a_screen_built_from_changes_reads_the_same_as_terminal_read() {
        let mut vt = Vt::new(30, 8, &Display::default());
        let (mut client, mut before) = (Screen::default(), None);
        let mut go = |vt: &mut Vt, bytes: &[u8]| steps(vt, &mut client, &mut before, bytes);
        go(&mut vt, b"hello\r\nworld");
        for i in 0..200 {
            go(&mut vt, format!("line {i}\r\n").as_bytes());
        }
        go(&mut vt, "en lang linje som brytes ".repeat(4).as_bytes());
        go(&mut vt, "\r\næøå 漢字 👨‍👩‍👧 \x1b[31mrød\x1b[0m".as_bytes());
        go(&mut vt, b"\x1b[3;5H\x1b[1Kmidt\x1b[7;1Hnede");
        go(&mut vt, b"\x1b[?1049h\x1b[2J\x1b[Halt screen\x1b[4;4Hhere");
        go(&mut vt, b"\x1b[?1049l");
        go(&mut vt, b"\x1b[2J\x1b[Hclear");
    }

    #[test]
    fn the_first_frame_after_a_long_silence_covers_everything_that_happened() {
        let mut vt = Vt::new(30, 8, &Display::default());
        frame(&mut vt);
        vt.feed(b"a\r\nb\r\nc");
        for i in 0..50 {
            vt.feed(format!("\r\nrow {i}").as_bytes());
        }
        vt.resize(40, 6);
        vt.feed(b"\x1b[?1049hon the alternate screen");
        vt.resize(25, 9);
        let client = diff_full(&mut vt);
        assert_eq!((client.cols, client.rows.len()), (25, 9));
        assert_eq!(text_of(&client), read(&vt));
        assert!(client.modes.alternate_screen);
    }

    #[test]
    fn a_client_that_has_an_older_frame_is_brought_up_to_date_after_a_resize() {
        let mut vt = Vt::new(30, 8, &Display::default());
        vt.feed(b"before");
        let old = frame(&mut vt);
        let mut client = Screen::default();
        client.apply(screen::diff("t", None, &old).unwrap());
        vt.resize(40, 10);
        vt.feed(b" after");
        let now = frame(&mut vt);
        client.apply(screen::diff("t", Some(&old), &now).unwrap());
        assert_eq!((client.cols, client.rows.len()), (40, 10));
        assert_eq!(text_of(&client), "before after");
    }
}
