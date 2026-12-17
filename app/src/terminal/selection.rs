//! Text marked with the mouse, by line number so it stays on the text while you scroll and
//! while new output pushes it up.

use std::ops::Range;

use nerdr_core_protocol::screen::Row;

/// The line counted from the start of history, and the column.
pub type Point = (i64, u16);

pub struct Selection {
    /// What the click took, which the selection always keeps while you drag.
    anchor: (Point, Point),
    from: Point,
    to: Point,
    /// Whole lines, from a triple click.
    lines: bool,
}

impl Selection {
    pub fn new(at: Point) -> Selection {
        Selection { anchor: (at, at), from: at, to: at, lines: false }
    }

    /// The word under `at` on `row`, or the cell when it is a space.
    pub fn word(at: Point, row: Option<&Row>, width: u16) -> Selection {
        let Some(row) = row else { return Selection::new(at) };
        let cells = cells(row, width);
        let col = at.1 as usize;
        let part = |c: &str| !c.trim().is_empty() && !c.chars().all(|ch| SEPARATORS.contains(ch));
        if !cells.get(col).is_some_and(|c| part(c)) {
            return Selection::new(at);
        }
        let first = cells[..col].iter().rposition(|c| !part(c) && !c.is_empty()).map_or(0, |p| p + 1);
        let last = cells[col..].iter().position(|c| !part(c) && !c.is_empty()).map_or(cells.len(), |p| col + p) - 1;
        let (from, to) = ((at.0, first as u16), (at.0, last as u16));
        Selection { anchor: (from, to), from, to, lines: false }
    }

    pub fn line(at: Point) -> Selection {
        Selection { anchor: (at, at), from: at, to: at, lines: true }
    }

    pub fn drag(&mut self, at: Point) {
        let (first, last) = self.anchor;
        (self.from, self.to) = if at < first { (last, at) } else { (first, at.max(last)) };
    }

    /// A click without moving.
    pub fn is_empty(&self) -> bool {
        self.from == self.to && !self.lines
    }

    fn ordered(&self) -> (Point, Point) {
        if self.from <= self.to { (self.from, self.to) } else { (self.to, self.from) }
    }

    pub fn line_range(&self) -> std::ops::RangeInclusive<i64> {
        let ((first, _), (last, _)) = self.ordered();
        first..=last
    }

    /// The columns selected on `line` in a terminal `width` wide.
    pub fn columns(&self, line: i64, width: u16) -> Option<Range<u16>> {
        let ((first, from), (last, to)) = self.ordered();
        if line < first || line > last {
            return None;
        }
        let from = if line == first && !self.lines { from } else { 0 };
        let to = if line == last && !self.lines { to + 1 } else { width };
        let to = to.min(width);
        (from < to).then_some(from..to)
    }

    /// The selected text, with the rows from `row`. Lines it lacks are left out, and so are
    /// empty lines first and last. A row broken by the width belongs with the next, so it
    /// gets neither a line break nor its trailing spaces cut.
    pub fn text<'a>(&self, row: impl Fn(i64) -> Option<&'a Row>, width: u16) -> String {
        let mut out = String::new();
        for line in self.line_range() {
            let (Some(row), Some(cols)) = (row(line), self.columns(line, width)) else { continue };
            let cells = cells(row, width);
            let text: String = cols.map(|x| cells[x as usize].as_str()).collect();
            if row.wrapped {
                out.push_str(&text);
            } else {
                out.push_str(text.trim_end());
                out.push('\n');
            }
        }
        out.trim_matches('\n').to_string()
    }
}

/// What a double click stops at, besides spaces. Not `/`, `.`, `-` or `:`, so a path or URL
/// is one word.
const SEPARATORS: &str = "\"'`()[]{}<>,;│";

/// The columns up to the last character that is not a space. Only they show as selected,
/// as only they are copied.
pub fn content(row: &Row) -> u16 {
    let (mut col, mut end) = (0usize, 0usize);
    for run in &row.runs {
        for cell in split(&run.text, run.cluster) {
            col += run.width as usize;
            if !cell.trim().is_empty() {
                end = col;
            }
        }
    }
    end as u16
}

fn split(text: &str, cluster: bool) -> Vec<&str> {
    match cluster {
        true => vec![text],
        false => text.char_indices().map(|(i, c)| &text[i..i + c.len_utf8()]).collect(),
    }
}

/// The character in each column. The column after a wide cell is empty, and the columns
/// after the last cell are spaces.
fn cells(row: &Row, width: u16) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(width as usize);
    'row: for run in &row.runs {
        for cell in split(&run.text, run.cluster) {
            if out.len() + run.width as usize > width as usize {
                break 'row;
            }
            out.push(cell.to_string());
            out.extend((1..run.width).map(|_| String::new()));
        }
    }
    out.resize(width as usize, " ".to_string());
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use nerdr_core_protocol::screen::{Run, Style};

    fn rows(lines: &[&str]) -> Vec<Row> {
        lines
            .iter()
            .map(|l| {
                let mut runs: Vec<Run> = Vec::new();
                for c in l.chars() {
                    let width = if ('\u{4e00}'..='\u{9fff}').contains(&c) { 2 } else { 1 };
                    match runs.last_mut() {
                        Some(run) if run.width == width => run.text.push(c),
                        _ => runs.push(Run { text: c.to_string(), width, cluster: false, style: Style::default() }),
                    }
                }
                Row { runs, wrapped: false }
            })
            .collect()
    }

    fn from<'a>(b: &'a [Row], top: i64) -> impl Fn(i64) -> Option<&'a Row> {
        move |line| b.get(usize::try_from(line - top).ok()?)
    }

    #[test]
    fn columns_on_the_first_middle_and_last_line_either_way() {
        let mut s = Selection::new((7, 2));
        s.drag((5, 3));
        assert_eq!(s.columns(4, 10), None);
        assert_eq!(s.columns(5, 10), Some(3..10));
        assert_eq!(s.columns(6, 10), Some(0..10));
        assert_eq!(s.columns(7, 10), Some(0..3));
    }

    #[test]
    fn text_without_trailing_spaces_and_wide_characters_once() {
        let mut s = Selection::new((11, 2));
        s.drag((12, 4));
        let b = rows(&["first", "a bold line   ", "other line"]);
        assert_eq!(s.text(from(&b, 10), 20), "bold line\nother");
        let mut s = Selection::new((0, 0));
        s.drag((0, 7));
        assert_eq!(s.text(from(&rows(&["中文 rød"]), 0), 20), "中文 rød");
    }

    #[test]
    fn rows_broken_by_the_width_are_one_line() {
        let mut b = rows(&["a long sen", "tence", "new line"]);
        b[0].wrapped = true;
        let mut s = Selection::new((0, 0));
        s.drag((2, 7));
        assert_eq!(s.text(from(&b, 0), 10), "a long sentence\nnew line");
    }

    #[test]
    fn a_double_click_takes_a_path_as_one_word() {
        let b = rows(&["see (src/main.rs:12) now"]);
        let s = Selection::word((0, 8), b.first(), 30);
        assert_eq!(s.text(from(&b, 0), 30), "src/main.rs:12");
        assert!(Selection::word((0, 3), b.first(), 30).is_empty(), "a space is only itself");
    }

    #[test]
    fn dragging_from_a_word_keeps_the_word() {
        let b = rows(&["one two three"]);
        let mut s = Selection::word((0, 5), b.first(), 20);
        s.drag((0, 0));
        assert_eq!(s.text(from(&b, 0), 20), "one two");
        s.drag((0, 12));
        assert_eq!(s.text(from(&b, 0), 20), "two three");
    }

    #[test]
    fn a_triple_click_takes_the_line() {
        let b = rows(&["", "a line", "two"]);
        let mut s = Selection::line((1, 4));
        assert!(!s.is_empty());
        s.drag((2, 0));
        assert_eq!(s.text(from(&b, 0), 10), "a line\ntwo");
    }

    #[test]
    fn content_ends_at_the_last_character() {
        assert_eq!(content(&rows(&["~$ %      [main]   "])[0]), 16);
        assert_eq!(content(&rows(&["    "])[0]), 0);
    }
}
