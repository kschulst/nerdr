//! One terminal on the screen, next to the others in the session that are shown.

use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{Bounds, Pixels, Point};
use nerdr_client::agent::Badge;
use nerdr_client::id::TerminalId;
use nerdr_core_protocol::display::Rgb;
use std::collections::HashMap;

use nerdr_core_protocol::screen::{Row, Screen, ScreenParams};

use crate::theme::Theme;

use super::history::History;
use super::paint::{Metrics, RowPaint};
use super::selection::{self, Selection};

pub struct Pane {
    pub id: TerminalId,
    pub attached: bool,
    pub screen: Screen,
    pub cache: Vec<Option<Rc<RowPaint>>>,
    pub sent_size: Option<(u16, u16)>,
    /// Where the screen was painted last, for the mouse.
    pub bounds: Bounds<Pixels>,
    pub title: String,
    /// Under the one before it, in the same column, instead of in a column of its own.
    pub stacked: bool,
    /// Since when you have been looking at it, as it counts as read only after a while.
    pub since: std::time::Instant,
    /// The read label has been sent for this visit; leaving sends it again.
    pub seen_sent: bool,
    pub history: History,
    /// By line number, as history rows never change.
    pub history_cache: HashMap<i64, Rc<RowPaint>>,
    /// Rows scrolled up from the bottom.
    pub scroll: u32,
    /// What a trackpad has moved short of a whole row.
    pub wheel: f32,
    pub selection: Option<Selection>,
    /// The mouse button that made the selection is still down.
    pub selecting: bool,
    /// Since when the program has drawn on the main screen instead of the alternate one.
    pub main_screen_since: Option<Instant>,
}

/// Claude Code starts on the main screen and moves to the alternate one when it is up.
const FULLSCREEN_GRACE: Duration = Duration::from_secs(5);

/// A Claude on the main screen uses the classic renderer, which leaves its redraws in the
/// history, and nerdr resizes terminals more than most.
pub fn wants_fullscreen(badge: Option<Badge>, main_screen_since: Option<Instant>, now: Instant) -> bool {
    let claude = badge.is_some_and(|b| b != Badge::Starting);
    claude && main_screen_since.is_some_and(|since| now.duration_since(since) >= FULLSCREEN_GRACE)
}

/// The part of a card another card is dropped on.
#[derive(Clone, Copy)]
pub enum Edge {
    Left,
    Right,
    Top,
    Bottom,
}

impl Edge {
    pub fn name(self) -> &'static str {
        match self {
            Edge::Left => "drop-left",
            Edge::Right => "drop-right",
            Edge::Top => "drop-top",
            Edge::Bottom => "drop-bottom",
        }
    }
}

impl Pane {
    pub fn new(id: TerminalId) -> Pane {
        Pane {
            id,
            attached: false,
            screen: Screen::default(),
            cache: Vec::new(),
            sent_size: None,
            bounds: Bounds::default(),
            title: String::new(),
            stacked: false,
            since: std::time::Instant::now(),
            seen_sent: false,
            history: History::default(),
            history_cache: HashMap::new(),
            scroll: 0,
            wheel: 0.0,
            selection: None,
            selecting: false,
            main_screen_since: None,
        }
    }

    /// Line numbers hold until the core numbers again, after a resize or `CSI 3J`. New output
    /// pushes the screen down in the numbers, so a view scrolled up is scrolled as much and
    /// stays on the same text.
    pub fn apply(&mut self, update: ScreenParams) {
        let (top, cols) = (self.screen.top, self.screen.cols);
        self.paint(update);
        if (cols != 0 && self.screen.cols != cols) || self.screen.top < top {
            self.history = History::default();
            self.history_cache.clear();
            self.scroll = 0;
            self.selection = None;
        } else if self.scroll > 0 {
            let grown = u32::try_from(self.screen.top - top).unwrap_or(u32::MAX);
            self.scroll = self.scroll.saturating_add(grown).min(self.max_scroll());
        }
    }

    fn paint(&mut self, update: ScreenParams) {
        let redo_all = update.full
            || update.colors.is_some()
            || update.cols != self.screen.cols
            || update.modes.is_some_and(|m| m.reverse_video != self.screen.modes.reverse_video);
        if redo_all {
            self.cache.clear();
            self.history_cache.clear();
        } else {
            for line in &update.lines {
                if let Some(slot) = self.cache.get_mut(line.y as usize) {
                    *slot = None;
                }
            }
        }
        self.screen.apply(update);
        self.cache.resize(self.screen.rows.len(), None);
        self.main_screen_since = match self.screen.modes.alternate_screen {
            true => None,
            false => self.main_screen_since.or_else(|| Some(Instant::now())),
        };
    }

    pub fn forget_paint(&mut self) {
        self.history_cache.clear();
        self.cache.clear();
        self.cache.resize(self.screen.rows.len(), None);
    }

    pub fn background(&self, theme: &Theme) -> Rgb {
        theme.default_bg(&self.screen.colors, self.screen.modes.reverse_video)
    }

    /// The cell under `p`, when it is on the screen.
    pub fn cell_under(&self, metrics: &Metrics, p: Point<Pixels>) -> Option<(usize, usize)> {
        let (x, y) = metrics.cells_at(p - self.bounds.origin);
        let inside = x >= 0.0 && y >= 0.0 && x < f32::from(self.screen.cols) && y < self.screen.rows.len() as f32;
        inside.then_some((x as usize, y as usize))
    }

    pub fn max_scroll(&self) -> u32 {
        u32::try_from(self.screen.top.saturating_sub(self.history.start)).unwrap_or(u32::MAX)
    }

    /// The number of the row at the top of the view.
    pub fn top_line(&self) -> i64 {
        self.screen.top as i64 - i64::from(self.scroll)
    }

    /// The row with this number, from the screen or from history.
    pub fn line(&self, line: i64) -> Option<&Row> {
        match usize::try_from(line - self.screen.top as i64) {
            Ok(i) => self.screen.rows.get(i),
            Err(_) => self.history.row(line),
        }
    }

    /// The rows in view, top first.
    pub fn shown(&self) -> std::ops::Range<i64> {
        let top = self.top_line();
        top..top + self.screen.rows.len() as i64
    }

    /// The line and column under `p`, the nearest for a point outside the view.
    pub fn point_at(&self, metrics: &Metrics, p: Point<Pixels>) -> selection::Point {
        let (col, row) = self.cell_at(metrics, p);
        (self.top_line() + i64::from(row), col)
    }

    pub fn selected_text(&self) -> Option<String> {
        let text = self.selection.as_ref()?.text(|l| self.line(l), self.screen.cols);
        (!text.is_empty()).then_some(text)
    }

    /// Back to the bottom, as when you type.
    pub fn follow(&mut self) {
        self.scroll = 0;
        self.selection = None;
        self.selecting = false;
    }

    /// The nearest cell, also for a point outside the screen, as a drag can go there.
    pub fn cell_at(&self, metrics: &Metrics, p: Point<Pixels>) -> (u16, u16) {
        let (x, y) = metrics.cells_at(p - self.bounds.origin);
        let (col, row) = (x.floor().max(0.0) as u16, y.floor().max(0.0) as u16);
        (col.min(self.screen.cols.saturating_sub(1)), row.min((self.screen.rows.len() as u16).saturating_sub(1)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nerdr_core_protocol::screen::Modes;

    #[test]
    fn a_claude_on_the_main_screen_wants_fullscreen_after_a_while() {
        let now = Instant::now();
        let since = Some(now - FULLSCREEN_GRACE);
        assert!(wants_fullscreen(Some(Badge::Working), since, now));
        assert!(!wants_fullscreen(Some(Badge::Working), Some(now), now), "just started");
        assert!(!wants_fullscreen(Some(Badge::Working), None, now), "on the alternate screen");
        assert!(!wants_fullscreen(Some(Badge::Starting), since, now), "not up yet");
        assert!(!wants_fullscreen(None, since, now), "a shell");
    }

    fn update(modes: Option<Modes>) -> ScreenParams {
        ScreenParams { id: "t1".into(), full: false, cols: 80, rows: 24, top: 0, lines: Vec::new(), cursor: None, modes, colors: None }
    }

    #[test]
    fn the_main_screen_counts_from_when_it_came_back() {
        let mut pane = Pane::new(TerminalId::from("t1"));
        pane.apply(update(Some(Modes { alternate_screen: true, ..Modes::default() })));
        assert_eq!(pane.main_screen_since, None);
        pane.apply(update(Some(Modes::default())));
        let since = pane.main_screen_since.expect("on the main screen");
        pane.apply(update(None));
        assert_eq!(pane.main_screen_since, Some(since), "kept while it stays there");
    }
}
