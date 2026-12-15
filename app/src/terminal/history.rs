//! The rows above the screen, fetched from the core with `terminal.scrollback`. A row keeps
//! its number while new output comes, so the scroll and the selection stay on the same text.

use std::collections::BTreeMap;
use std::ops::Range;

use nerdr_core_protocol::screen::{MAX_SCROLLBACK_ROWS, Row, ScrollbackResult};

/// Above this only the latest reply is kept, so a long session does not grow without bound.
const MAX_ROWS: usize = 5000;

#[derive(Default)]
pub struct History {
    /// The oldest row the core has, from the latest reply.
    pub start: u64,
    rows: BTreeMap<u64, Row>,
    /// Asked for and not answered yet, so the wheel does not make one call per step.
    ordered: Option<Range<u64>>,
}

impl History {
    pub fn row(&self, line: i64) -> Option<&Row> {
        self.rows.get(&u64::try_from(line).ok()?)
    }

    pub fn receive(&mut self, reply: ScrollbackResult) {
        self.start = reply.start;
        self.ordered = None;
        if self.rows.len() + reply.rows.len() > MAX_ROWS {
            self.rows.clear();
        }
        self.rows.extend((reply.from..).zip(reply.rows));
        self.rows = self.rows.split_off(&self.start);
    }

    /// The call that gives the lines in `shown` when the screen begins at line `top`, as
    /// `(from, count)`, with `extra` rows on each side.
    pub fn order(&mut self, shown: Range<i64>, top: u64, extra: u16) -> Option<(u64, u32)> {
        let start = i64::try_from(self.start).unwrap_or(i64::MAX);
        let end = i64::try_from(top).unwrap_or(i64::MAX);
        let needed = shown.start.max(start)..shown.end.min(end);
        if needed.clone().all(|l| self.rows.contains_key(&(l as u64))) {
            return None;
        }
        let side = i64::from(extra);
        let from = u64::try_from((shown.start - side).max(start)).ok()?;
        let to = u64::try_from((shown.end + side).min(end)).ok()?;
        let count = to.checked_sub(from)?.min(u64::from(MAX_SCROLLBACK_ROWS));
        let covers = |r: &Range<u64>| r.start <= needed.start.max(0) as u64 && needed.end.max(0) as u64 <= r.end;
        if self.ordered.as_ref().is_some_and(covers) {
            return None;
        }
        self.ordered = Some(from..from + count);
        Some((from, count as u32))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nerdr_core_protocol::screen::{Run, Style};

    fn reply(from: u64, start: u64, end: u64, count: usize) -> ScrollbackResult {
        let rows = (0..count)
            .map(|i| Row {
                runs: vec![Run { text: format!("row {}", from + i as u64), width: 1, cluster: false, style: Style::default() }],
                wrapped: false,
            })
            .collect();
        ScrollbackResult { from, rows, start, end }
    }

    #[test]
    fn a_reply_gives_the_rows_by_the_numbers_the_core_gave() {
        let mut h = History::default();
        h.receive(reply(10, 4, 100, 3));
        assert_eq!(h.start, 4);
        assert_eq!(h.row(10).map(|r| r.runs[0].text.as_str()), Some("row 10"));
        assert!(h.row(9).is_none() && h.row(13).is_none() && h.row(-1).is_none());
    }

    #[test]
    fn rows_the_core_has_dropped_go() {
        let mut h = History::default();
        h.receive(reply(0, 0, 100, 5));
        h.receive(reply(5, 3, 100, 2));
        assert!(h.row(2).is_none() && h.row(3).is_some());
    }

    #[test]
    fn what_is_missing_is_ordered_with_extra_rows_and_the_rest_is_not() {
        let mut fetched = History::default();
        fetched.receive(reply(40, 0, 100, 40));
        assert_eq!(fetched.order(50..60, 100, 10), None, "shown and fetched");
        assert_eq!(History::default().order(50..60, 100, 10), Some((40, 30)));
        assert_eq!(History::default().order(100..138, 100, 38), None, "only the screen");
    }

    #[test]
    fn the_same_order_is_not_sent_twice_before_the_reply() {
        let mut h = History::default();
        assert!(h.order(50..60, 100, 10).is_some());
        assert_eq!(h.order(51..61, 100, 10), None, "covered by the one sent");
        assert!(h.order(20..30, 100, 10).is_some());
    }
}
