//! One terminal on the screen, next to the others in the session that are shown.

use std::rc::Rc;

use gpui::{Bounds, Pixels, Point};
use nerdr_core_protocol::display::Rgb;
use nerdr_core_protocol::screen::{Screen, ScreenParams};

use crate::theme::Theme;

use super::paint::{Metrics, RowPaint};

pub struct Pane {
    pub id: String,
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
    pub fn new(id: String) -> Pane {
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
        }
    }

    pub fn apply(&mut self, update: ScreenParams) {
        let redo_all = update.full
            || update.colors.is_some()
            || update.cols != self.screen.cols
            || update.modes.is_some_and(|m| m.reverse_video != self.screen.modes.reverse_video);
        if redo_all {
            self.cache.clear();
        } else {
            for line in &update.lines {
                if let Some(slot) = self.cache.get_mut(line.y as usize) {
                    *slot = None;
                }
            }
        }
        self.screen.apply(update);
        self.cache.resize(self.screen.rows.len(), None);
    }

    pub fn forget_paint(&mut self) {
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

    /// The nearest cell, also for a point outside the screen, as a drag can go there.
    pub fn cell_at(&self, metrics: &Metrics, p: Point<Pixels>) -> (u16, u16) {
        let (x, y) = metrics.cells_at(p - self.bounds.origin);
        let (col, row) = (x.floor().max(0.0) as u16, y.floor().max(0.0) as u16);
        (col.min(self.screen.cols.saturating_sub(1)), row.min((self.screen.rows.len() as u16).saturating_sub(1)))
    }
}
