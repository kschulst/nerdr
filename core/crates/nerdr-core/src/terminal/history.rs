use super::render::{cell_parts, has_hyperlink, hyperlink};
use super::vt::Vt;
use crate::screen::{self, Cell};
use crate::scrollback::{self, Span};
use ghostty_sys::*;
use nerdr_core_protocol::screen::{Row, ScrollbackResult};
use std::ffi::c_void;
use std::ptr;

/// Numbers the rows that enter history. libghostty does not count rows going in or out, and a
/// row count alone cannot tell, since pruning an old row as a new one arrives leaves it
/// unchanged. So one tracked reference sits on the newest history row: where it is now says
/// how many rows were dropped, and how many came after it.
pub(super) struct History {
    anchor: GhosttyTrackedGridRef,
    number: u64,
    span: Span,
    /// Rows that reflow changed have no number to keep.
    renumber: bool,
}

/// The alternate screen has no history, and a history point there is an error.
unsafe fn on_primary_screen(term: GhosttyTerminal) -> bool {
    let mut screen: GhosttyTerminalScreen = 0;
    ghostty_terminal_get(
        term,
        GHOSTTY_TERMINAL_DATA_ACTIVE_SCREEN,
        &mut screen as *mut GhosttyTerminalScreen as *mut c_void,
    );
    screen == GHOSTTY_TERMINAL_SCREEN_PRIMARY
}

fn history_point(x: u16, y: u32) -> GhosttyPoint {
    GhosttyPoint {
        tag: GHOSTTY_POINT_TAG_HISTORY,
        value: GhosttyPointValue {
            coordinate: GhosttyPointCoordinate { x, y },
        },
    }
}

impl History {
    pub(super) fn new() -> History {
        History {
            anchor: ptr::null_mut(),
            number: 0,
            span: Span::default(),
            renumber: false,
        }
    }

    pub(super) fn top(&self) -> u64 {
        self.span.end
    }

    /// Numbers coming from before a resize mean other rows after it.
    pub(super) fn renumber_on_next_update(&mut self) {
        self.renumber = true;
    }

    /// Call after every write to the terminal, so the anchor is never far from the newest row.
    pub(super) fn update(&mut self, term: GhosttyTerminal) {
        unsafe {
            // A tracked reference moved to the alternate screen would leave the primary one.
            if !on_primary_screen(term) {
                return;
            }
            let mut rows = 0usize;
            let r = ghostty_terminal_get(
                term,
                GHOSTTY_TERMINAL_DATA_SCROLLBACK_ROWS,
                &mut rows as *mut usize as *mut c_void,
            );
            assert_eq!(r, GHOSTTY_SUCCESS, "scrollback rows");

            let mut at = GhosttyPointCoordinate::default();
            let found = !self.renumber
                && !self.anchor.is_null()
                && ghostty_tracked_grid_ref_has_value(self.anchor)
                && ghostty_tracked_grid_ref_point(self.anchor, GHOSTTY_POINT_TAG_HISTORY, &mut at)
                    == GHOSTTY_SUCCESS;
            let anchor = found.then_some((self.number, at.y));
            self.span = scrollback::span(anchor, rows as u64, self.span);
            self.renumber = false;
            if rows == 0 {
                return;
            }
            let newest = history_point(0, rows as u32 - 1);
            let moved = if self.anchor.is_null() {
                ghostty_terminal_grid_ref_track(term, newest, &mut self.anchor)
            } else {
                ghostty_tracked_grid_ref_set(self.anchor, term, newest)
            };
            assert_eq!(moved, GHOSTTY_SUCCESS, "history anchor");
            self.number = self.span.end - 1;
        }
    }

    pub(super) fn read(
        &self,
        term: GhosttyTerminal,
        cols: u16,
        from: u64,
        count: u32,
    ) -> ScrollbackResult {
        let wanted = scrollback::window(self.span, from, count);
        let primary = unsafe { on_primary_screen(term) };
        let rows = wanted
            .clone()
            .filter(|_| primary)
            .map(|n| unsafe { read_row(term, cols, (n - self.span.start) as u32) })
            .collect();
        ScrollbackResult {
            from: wanted.start,
            rows,
            start: self.span.start,
            end: self.span.end,
        }
    }
}

impl Drop for History {
    fn drop(&mut self) {
        if !self.anchor.is_null() {
            unsafe { ghostty_tracked_grid_ref_free(self.anchor) };
        }
    }
}

unsafe fn read_row(term: GhosttyTerminal, cols: u16, y: u32) -> Row {
    let mut text = String::new();
    let mut spans = Vec::with_capacity(cols as usize);
    let mut wrapped = false;
    for x in 0..cols {
        let mut at = GhosttyGridRef::default();
        let r = ghostty_terminal_grid_ref(term, history_point(x, y), &mut at);
        assert_eq!(r, GHOSTTY_SUCCESS, "history row {y}");
        let mut raw = GhosttyCell::default();
        ghostty_grid_ref_cell(&at, &mut raw);
        let mut gstyle = GhosttyStyle::default();
        ghostty_grid_ref_style(&at, &mut gstyle);
        let (wide, mut style, has_text) = cell_parts(raw, &gstyle);
        let start = text.len();
        if has_text {
            push_graphemes(&at, &mut text);
        }
        if has_hyperlink(raw) {
            style.link = hyperlink(&at);
        }
        spans.push((start, text.len(), wide, style));
        if x == 0 {
            let mut row = GhosttyRow::default();
            ghostty_grid_ref_row(&at, &mut row);
            ghostty_row_get(
                row,
                GHOSTTY_ROW_DATA_WRAP,
                &mut wrapped as *mut bool as *mut c_void,
            );
        }
    }
    screen::row(
        spans.into_iter().map(|(a, b, wide, style)| Cell {
            text: &text[a..b],
            wide,
            style,
        }),
        wrapped,
    )
}

unsafe fn push_graphemes(at: &GhosttyGridRef, out: &mut String) {
    let mut buf = [0u32; 8];
    let mut written = 0usize;
    let mut r = ghostty_grid_ref_graphemes(at, buf.as_mut_ptr(), buf.len(), &mut written);
    let big;
    let codepoints: &[u32] = if r == GHOSTTY_OUT_OF_SPACE {
        let mut v = vec![0u32; written];
        r = ghostty_grid_ref_graphemes(at, v.as_mut_ptr(), v.len(), &mut written);
        big = v;
        &big
    } else {
        &buf
    };
    if r == GHOSTTY_SUCCESS {
        out.extend(
            codepoints[..written]
                .iter()
                .filter_map(|c| char::from_u32(*c)),
        );
    }
}

impl Vt {
    /// Rows that scrolled off the screen, by number. Never moves the viewport: the render state
    /// reads it, so `frame` would show history.
    pub fn scrollback(&mut self, from: u64, count: u32) -> ScrollbackResult {
        self.effects.history.update(self.term);
        self.effects.history.read(self.term, self.cols, from, count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal::display::Display;
    use nerdr_core_protocol::screen::Run;
    use std::time::Instant;

    fn vt(cols: u16, rows: u16) -> Vt {
        Vt::new(cols, rows, &Display::default())
    }

    fn lines(vt: &mut Vt, from: u32, to: u32) {
        for i in from..to {
            vt.feed(format!("line {i}\r\n").as_bytes());
        }
    }

    fn text(row: &Row) -> String {
        row.runs.iter().map(|r| r.text.as_str()).collect()
    }

    fn joined(rows: &[Row]) -> String {
        let mut out = String::new();
        let mut line = String::new();
        for row in rows {
            line.push_str(&text(row));
            if !row.wrapped {
                out.push_str(line.trim_end());
                out.push('\n');
                line.clear();
            }
        }
        out.push_str(line.trim_end());
        out.trim_end().to_string()
    }

    fn page_back(vt: &mut Vt, page: u32) -> Vec<Row> {
        let kept = vt.scrollback(0, 0);
        let mut rows = Vec::new();
        let mut upto = kept.end;
        while upto > kept.start {
            let from = upto.saturating_sub(page as u64).max(kept.start);
            let got = vt.scrollback(from, (upto - from) as u32);
            assert_eq!(got.from, from);
            rows.splice(0..0, got.rows);
            upto = from;
        }
        rows
    }

    fn read_all(vt: &Vt) -> String {
        vt.text(Some(u32::MAX))
            .lines()
            .map(str::trim_end)
            .collect::<Vec<_>>()
            .join("\n")
            .trim_end()
            .to_string()
    }

    fn screen_rows(vt: &mut Vt) -> Vec<Row> {
        vt.frame(Instant::now())
            .lines
            .iter()
            .map(|r| (**r).clone())
            .collect()
    }

    #[test]
    fn history_in_pages_reads_the_same_as_terminal_read() {
        let mut vt = vt(30, 8);
        for i in 0..2000 {
            vt.feed(format!("\x1b[3{}mline {i}\x1b[0m\r\n", i % 8).as_bytes());
            if i % 400 == 0 {
                vt.feed(b"a long line that has to wrap at least once or twice here\r\n");
                vt.feed(
                    "漢字 wide and \x1b]8;;https://example.com/a\x07a link\x1b]8;;\x07\r\n"
                        .as_bytes(),
                );
            }
        }
        let mut all = page_back(&mut vt, 37);
        all.extend(screen_rows(&mut vt));
        assert_eq!(joined(&all), read_all(&vt));
        assert!(all
            .iter()
            .any(|r| r.runs.iter().any(|run| run.style.link.is_some())));
        assert!(all.iter().any(|r| r.runs.iter().any(|run| run.width == 2)));
        assert!(all.iter().any(|r| r.wrapped));
    }

    #[test]
    fn a_number_is_the_order_the_row_entered_history() {
        let mut vt = vt(20, 5);
        lines(&mut vt, 0, 100);
        let got = vt.scrollback(10, 3);
        assert_eq!(got.from, 10);
        let texts: Vec<String> = got.rows.iter().map(text).collect();
        assert_eq!(texts, ["line 10", "line 11", "line 12"]);
        assert_eq!((got.start, got.end), (0, 96));
    }

    #[test]
    fn a_row_keeps_its_number_while_output_scrolls() {
        let mut vt = vt(20, 5);
        lines(&mut vt, 0, 50);
        let before = vt.scrollback(10, 10);
        lines(&mut vt, 50, 600);
        let after = vt.scrollback(10, 10);
        assert_eq!(before.rows, after.rows);
        assert_eq!(text(&after.rows[0]), "line 10");
        assert_eq!(after.end, 596);
    }

    #[test]
    fn the_screens_top_is_where_the_history_ends() {
        let mut vt = vt(20, 5);
        lines(&mut vt, 0, 30);
        let frame = vt.frame(Instant::now());
        assert_eq!(frame.top, vt.scrollback(0, 0).end);
        lines(&mut vt, 30, 40);
        assert_eq!(vt.frame(Instant::now()).top, 36);
    }

    #[test]
    fn scrolling_blank_rows_changes_the_top() {
        let mut vt = vt(20, 3);
        let first = vt.frame(Instant::now());
        vt.feed(b"\r\n\r\n\r\n\r\n");
        let second = vt.frame(Instant::now());
        assert!(second.top > first.top);
        assert!(crate::screen::diff("t", Some(&first), &second).is_some());
    }

    #[test]
    fn a_row_in_history_is_the_row_the_screen_had() {
        let mut vt = vt(20, 3);
        vt.feed(b"\x1b[1;31mred\x1b[0m \x1b]8;;https://example.com\x07link\x1b]8;;\x07\r\n");
        let on_screen: Row = (*vt.frame(Instant::now()).lines[0]).clone();
        assert_eq!(on_screen.runs.len(), 3);
        vt.feed(b"\r\n\r\n\r\n");
        let in_history = vt.scrollback(0, 1);
        assert_eq!(in_history.rows[0], on_screen);
    }

    #[test]
    fn a_background_color_to_the_edge_survives_in_history() {
        let mut vt = vt(10, 3);
        vt.feed(b"\x1b[41m\x1b[Kab\r\n\x1b[0m\r\n\r\n\r\n");
        let on_history = &vt.scrollback(0, 1).rows[0];
        assert_eq!(on_history.runs.iter().map(Run::columns).sum::<usize>(), 10);
    }

    #[test]
    fn pruned_rows_are_gone_and_the_rest_keep_their_numbers() {
        let mut vt = vt(20, 5);
        vt.set_scrollback_limit(1);
        lines(&mut vt, 0, 30_000);
        let kept = vt.scrollback(0, 0);
        assert!(kept.start > 0, "nothing was pruned");
        let got = vt.scrollback(0, 2);
        assert_eq!(got.from, kept.start);
        assert_eq!(text(&got.rows[0]), format!("line {}", kept.start));
        assert_eq!(kept.end, 29_996);
    }

    #[test]
    fn erasing_the_history_keeps_the_numbers_going() {
        let mut vt = vt(20, 5);
        lines(&mut vt, 0, 30);
        let end = vt.scrollback(0, 0).end;
        vt.feed(b"\x1b[3J");
        let erased = vt.scrollback(0, 0);
        assert_eq!((erased.start, erased.end), (end, end));
        lines(&mut vt, 30, 40);
        let after = vt.scrollback(0, 100);
        assert_eq!(after.start, end);
        assert!(after.end > end);
        assert_eq!(after.from, end);
    }

    #[test]
    fn a_resize_gives_the_history_new_numbers() {
        let mut vt = vt(20, 5);
        lines(&mut vt, 0, 50);
        let end = vt.scrollback(0, 0).end;
        vt.resize(10, 5);
        let got = vt.scrollback(0, 0);
        assert!(got.start >= end);
        let mut all = page_back(&mut vt, 37);
        all.extend(screen_rows(&mut vt));
        assert_eq!(joined(&all), read_all(&vt));
    }

    #[test]
    fn the_alternate_screen_has_no_history() {
        let mut vt = vt(20, 5);
        lines(&mut vt, 0, 30);
        let before = vt.scrollback(0, 0);
        vt.feed(b"\x1b[?1049h");
        lines(&mut vt, 100, 140);
        let during = vt.scrollback(0, 10);
        assert_eq!((during.start, during.end), (before.start, before.end));
        assert_eq!(vt.frame(Instant::now()).top, before.end);
        vt.feed(b"\x1b[?1049l");
        lines(&mut vt, 30, 40);
        let after = vt.scrollback(before.end - 1, 1);
        assert_eq!(text(&after.rows[0]), format!("line {}", before.end - 1));
        assert!(after.end > before.end);
    }

    #[test]
    fn a_scroll_region_does_not_move_the_numbers() {
        for region in ["\x1b[2;4r\x1b[4;1H", "\x1b[1;4r\x1b[4;1H"] {
            let mut vt = vt(20, 6);
            lines(&mut vt, 0, 20);
            let end = vt.scrollback(0, 0).end;
            vt.feed(region.as_bytes());
            for i in 0..10 {
                vt.feed(format!("\nregion {i}").as_bytes());
            }
            vt.feed(b"\x1b[r");
            let got = vt.scrollback(0, end as u32);
            for (n, row) in got.rows.iter().enumerate() {
                let number = got.from as usize + n;
                assert_eq!(text(row), format!("line {number}"), "{region:?} row {n}");
            }
            eprintln!("{region:?}: history {end} -> {}", vt.scrollback(0, 0).end);
        }
    }
}
