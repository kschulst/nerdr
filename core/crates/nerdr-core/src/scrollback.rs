use std::ops::Range;

/// The numbers of the history rows that are kept: `start` is the oldest, `end` is one past the newest.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Span {
    pub start: u64,
    pub end: u64,
}

/// `anchor` is the number given to a tracked row and where that row is now, counted from the
/// oldest kept row. Without one, the kept rows get new numbers after `last.end`, so a number
/// never means two rows.
pub fn span(anchor: Option<(u64, u32)>, history_rows: u64, last: Span) -> Span {
    if history_rows == 0 {
        return Span {
            start: last.end,
            end: last.end,
        };
    }
    let start = match anchor {
        Some((number, y)) => number.saturating_sub(y as u64),
        None => last.end,
    };
    Span {
        start,
        end: start + history_rows,
    }
}

/// What `from` and `count` ask for, cut to what is kept.
pub fn window(span: Span, from: u64, count: u32) -> Range<u64> {
    let first = from.clamp(span.start, span.end);
    first..first.saturating_add(count as u64).min(span.end)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Span = Span { start: 0, end: 0 };

    #[test]
    fn rows_keep_their_numbers_when_more_output_arrives() {
        let before = span(None, 100, NONE);
        assert_eq!(before, Span { start: 0, end: 100 });
        let anchor = (before.end - 1, 99);
        assert_eq!(span(Some(anchor), 110, before), Span { start: 0, end: 110 });
    }

    #[test]
    fn pruned_rows_are_gone_and_the_rest_keep_their_numbers() {
        let anchor = (99, 59);
        let now = span(Some(anchor), 70, Span { start: 0, end: 100 });
        assert_eq!(
            now,
            Span {
                start: 40,
                end: 110
            }
        );
    }

    #[test]
    fn without_an_anchor_the_numbers_continue_after_the_last_end() {
        let last = Span { start: 10, end: 50 };
        assert_eq!(span(None, 20, last), Span { start: 50, end: 70 });
        assert_eq!(span(None, 0, last), Span { start: 50, end: 50 });
    }

    #[test]
    fn a_window_is_cut_to_what_is_kept() {
        let kept = Span {
            start: 40,
            end: 110,
        };
        assert_eq!(window(kept, 50, 10), 50..60);
        assert_eq!(window(kept, 0, 10), 40..50);
        assert_eq!(window(kept, 105, 10), 105..110);
        assert_eq!(window(kept, 500, 10), 110..110);
        assert_eq!(window(kept, 50, 0), 50..50);
        assert_eq!(window(kept, u64::MAX, u32::MAX), 110..110);
    }
}
