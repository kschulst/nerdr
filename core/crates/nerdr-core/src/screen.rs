use nerdr_core_protocol::screen::{
    ColorOverrides, Cursor, Line, Modes, Row, Run, ScreenParams, Style,
};
use std::sync::Arc;

/// A terminal's screen at one moment. Rows are shared between frames, so a frame where little
/// changed costs a vector of pointers, and `diff` finds the unchanged rows by pointer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub cols: u16,
    /// Number of screen row 0 when it enters history.
    pub top: u64,
    pub lines: Vec<Arc<Row>>,
    pub cursor: Cursor,
    pub modes: Modes,
    pub colors: ColorOverrides,
}

/// What a client that has `old` needs to get to `new`. `None` when it has `new` already.
/// Without `old`, or after a resize, it is the whole screen.
pub fn diff(id: &str, old: Option<&Frame>, new: &Frame) -> Option<ScreenParams> {
    let old = old.filter(|o| (o.cols, o.lines.len()) == (new.cols, new.lines.len()));
    let changed = |y: usize, row: &Arc<Row>| match old {
        Some(o) => !Arc::ptr_eq(&o.lines[y], row) && *o.lines[y] != **row,
        None => **row != Row::default(),
    };
    let lines: Vec<Line> = new
        .lines
        .iter()
        .enumerate()
        .filter(|(y, row)| changed(*y, row))
        .map(|(y, row)| Line {
            y: y as u16,
            row: (**row).clone(),
        })
        .collect();
    let top_changed = old.is_some_and(|o| o.top != new.top);
    let part = |same: bool| old.is_none() || !same;
    let cursor = part(old.is_some_and(|o| o.cursor == new.cursor)).then_some(new.cursor);
    let modes = part(old.is_some_and(|o| o.modes == new.modes)).then_some(new.modes);
    let colors = part(old.is_some_and(|o| o.colors == new.colors)).then(|| new.colors.clone());
    if old.is_some()
        && !top_changed
        && lines.is_empty()
        && cursor.is_none()
        && modes.is_none()
        && colors.is_none()
    {
        return None;
    }
    Some(ScreenParams {
        id: id.into(),
        full: old.is_none(),
        cols: new.cols,
        rows: new.lines.len() as u16,
        top: new.top,
        lines,
        cursor,
        modes,
        colors,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wide {
    Narrow,
    Wide,
    /// The right half of a wide character, or the blank before one that did not fit.
    Spacer,
}

pub struct Cell<'a> {
    pub text: &'a str,
    pub wide: Wide,
    pub style: Style,
}

/// A row whose cells are ranges of one shared `text`, as the terminal readers collect them.
pub fn row_from_spans(text: &str, spans: Vec<(usize, usize, Wide, Style)>, wrapped: bool) -> Row {
    row(
        spans.into_iter().map(|(a, b, wide, style)| Cell {
            text: &text[a..b],
            wide,
            style,
        }),
        wrapped,
    )
}

/// Merges cells into runs. A cell with several characters stays alone: the client cannot tell
/// where a cluster ends, and the core can.
pub fn row<'a>(cells: impl Iterator<Item = Cell<'a>>, wrapped: bool) -> Row {
    let mut runs: Vec<Run> = Vec::new();
    for cell in cells.filter(|c| c.wide != Wide::Spacer) {
        let width = if cell.wide == Wide::Wide { 2 } else { 1 };
        let text = if cell.text.is_empty() { " " } else { cell.text };
        let cluster = text.chars().nth(1).is_some();
        if let Some(last) = runs.last_mut() {
            if !cluster && !last.cluster && last.width == width && last.style == cell.style {
                last.text.push_str(text);
                continue;
            }
        }
        runs.push(Run {
            text: text.into(),
            width,
            cluster,
            style: cell.style,
        });
    }
    while let Some(last) = runs.last_mut() {
        if last.style != Style::default() || last.cluster {
            break;
        }
        last.text.truncate(last.text.trim_end_matches(' ').len());
        if !last.text.is_empty() {
            break;
        }
        runs.pop();
    }
    Row { runs, wrapped }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nerdr_core_protocol::display::Rgb;
    use nerdr_core_protocol::screen::{Color, Screen};

    fn plain(text: &str) -> Cell<'_> {
        Cell {
            text,
            wide: Wide::Narrow,
            style: Style::default(),
        }
    }

    fn red(text: &str) -> Cell<'_> {
        Cell {
            style: Style {
                fg: Some(Color::Palette(1)),
                ..Style::default()
            },
            ..plain(text)
        }
    }

    fn texts(row: &Row) -> Vec<&str> {
        row.runs.iter().map(|r| r.text.as_str()).collect()
    }

    #[test]
    fn cells_with_the_same_style_become_one_run() {
        let r = row(
            [plain("a"), plain("b"), red("c"), red("d"), plain("e")].into_iter(),
            false,
        );
        assert_eq!(texts(&r), ["ab", "cd", "e"]);
    }

    #[test]
    fn a_wide_character_is_two_columns_and_its_tail_is_skipped() {
        let wide = |t| Cell {
            wide: Wide::Wide,
            ..plain(t)
        };
        let spacer = Cell {
            wide: Wide::Spacer,
            ..plain("")
        };
        let r = row(
            [plain("a"), wide("漢"), spacer, wide("字"), plain("b")].into_iter(),
            false,
        );
        let widths: Vec<(&str, u8)> = r.runs.iter().map(|r| (&*r.text, r.width)).collect();
        assert_eq!(widths, [("a", 1), ("漢字", 2), ("b", 1)]);
        assert_eq!(r.runs.iter().map(Run::columns).sum::<usize>(), 6);
    }

    #[test]
    fn a_cell_with_several_characters_is_a_cluster_of_its_own() {
        let family = Cell {
            wide: Wide::Wide,
            ..plain("👨‍👩‍👧")
        };
        let r = row(
            [plain("a"), family, plain("b"), plain("c")].into_iter(),
            false,
        );
        assert_eq!(texts(&r), ["a", "👨‍👩‍👧", "bc"]);
        assert!(r.runs[1].cluster);
        assert_eq!(r.runs[1].columns(), 2);
    }

    #[test]
    fn default_blanks_at_the_end_are_left_out_but_styled_ones_stay() {
        let blank_red = Cell {
            style: Style {
                bg: Some(Color::Rgb(Rgb { r: 1, g: 2, b: 3 })),
                ..Style::default()
            },
            ..plain("")
        };
        let r = row(
            [
                plain("a"),
                plain(""),
                plain(""),
                blank_red,
                plain(""),
                plain(""),
            ]
            .into_iter(),
            false,
        );
        assert_eq!(texts(&r), ["a  ", " "]);
        assert!(row([plain(""), plain("")].into_iter(), false)
            .runs
            .is_empty());
    }

    fn frame(rows: &[&str]) -> Frame {
        Frame {
            cols: 10,
            top: 0,
            lines: rows
                .iter()
                .map(|t| Arc::new(row([plain(t)].into_iter(), false)))
                .collect(),
            cursor: Cursor::default(),
            modes: Modes::default(),
            colors: ColorOverrides::default(),
        }
    }

    #[test]
    fn a_client_without_a_frame_gets_the_whole_screen_without_the_empty_rows() {
        let update = diff("t1", None, &frame(&["a", "", "c"])).unwrap();
        assert!(update.full);
        let ys: Vec<u16> = update.lines.iter().map(|l| l.y).collect();
        assert_eq!(ys, [0, 2]);
        assert!(update.cursor.is_some() && update.modes.is_some() && update.colors.is_some());
    }

    #[test]
    fn the_same_frame_is_nothing_to_send() {
        let f = frame(&["a", "b"]);
        assert_eq!(diff("t1", Some(&f), &f.clone()), None);
    }

    #[test]
    fn only_the_changed_row_and_the_changed_cursor_are_sent() {
        let old = frame(&["a", "b", "c"]);
        let mut new = old.clone();
        new.lines[1] = Arc::new(row([plain("B")].into_iter(), false));
        new.cursor.x = 3;
        let update = diff("t1", Some(&old), &new).unwrap();
        assert!(!update.full);
        assert_eq!(update.lines.len(), 1);
        assert_eq!(update.lines[0].y, 1);
        assert_eq!(update.cursor.map(|c| c.x), Some(3));
        assert_eq!((update.modes, update.colors), (None, None));
    }

    #[test]
    fn a_new_size_is_a_full_screen() {
        let old = frame(&["a", "b"]);
        let update = diff("t1", Some(&old), &frame(&["a", "b", "c"])).unwrap();
        assert!(update.full);
        assert_eq!(update.rows, 3);
    }

    #[test]
    fn a_client_that_skipped_frames_ends_up_where_one_that_saw_them_all_does() {
        let frames = [
            frame(&["a", "b", "c"]),
            frame(&["x", "b", "c"]),
            frame(&["x", "y", "c"]),
            frame(&["x", "y", "z"]),
        ];
        let (mut every, mut slow) = (Screen::default(), Screen::default());
        let mut before = None;
        for f in &frames {
            every.apply(diff("t1", before, f).unwrap());
            before = Some(f);
        }
        slow.apply(diff("t1", None, &frames[0]).unwrap());
        slow.apply(diff("t1", Some(&frames[0]), &frames[3]).unwrap());
        assert_eq!(every, slow);
    }
}
