use nerdr_core_protocol::screen::{Row, Style};

use crate::glyphs::{Glyph, glyph};

/// What is painted at a column. Text pieces are shaped as one line each.
#[derive(Debug, PartialEq)]
pub enum Piece<'a> {
    Text { col: usize, text: String, style: &'a Style },
    Glyph { col: usize, glyph: Glyph, style: &'a Style },
}

/// Characters the font has, at one cell each. Anything else may come from a fallback font
/// with another advance, so it gets a piece of its own and cannot push the rest of the row
/// off the grid.
fn in_font(c: char) -> bool {
    c.is_ascii() || ('\u{a0}'..'\u{250}').contains(&c)
}

pub fn pieces<'a>(row: &'a Row) -> Vec<Piece<'a>> {
    let mut out = Vec::new();
    let mut col = 0;
    for run in &row.runs {
        let style = &run.style;
        let width = run.width as usize;
        if run.cluster {
            out.push(Piece::Text { col, text: run.text.clone(), style });
            col += width;
            continue;
        }
        let mut segment = String::new();
        let mut start = col;
        let flush = |segment: &mut String, start: usize, out: &mut Vec<Piece<'a>>| {
            let decorated = style.underline.is_some() || style.strikethrough;
            if !segment.is_empty() && (decorated || segment.chars().any(|c| c != ' ')) {
                out.push(Piece::Text { col: start, text: std::mem::take(segment), style });
            }
            segment.clear();
        };
        for c in run.text.chars() {
            if let Some(glyph) = glyph(c) {
                flush(&mut segment, start, &mut out);
                out.push(Piece::Glyph { col, glyph, style });
            } else if width == 1 && in_font(c) {
                if segment.is_empty() {
                    start = col;
                }
                segment.push(c);
            } else {
                flush(&mut segment, start, &mut out);
                out.push(Piece::Text { col, text: c.to_string(), style });
            }
            col += width;
        }
        flush(&mut segment, start, &mut out);
    }
    out
}

/// Column range and style of every run, for the backgrounds.
pub fn spans(row: &Row) -> impl Iterator<Item = (usize, usize, &Style)> {
    let mut col = 0;
    row.runs.iter().map(move |run| {
        let from = col;
        col += run.columns();
        (from, col, &run.style)
    })
}

/// The text and style of the cell at `x`, and how many columns it takes.
pub fn cell(row: &Row, x: usize) -> Option<(String, &Style, usize)> {
    let mut col = 0;
    for run in &row.runs {
        let width = run.width as usize;
        if x < col + run.columns() {
            if run.cluster {
                return Some((run.text.clone(), &run.style, width));
            }
            let c = run.text.chars().nth((x - col) / width)?;
            return Some((c.to_string(), &run.style, width));
        }
        col += run.columns();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use nerdr_core_protocol::screen::Run;

    fn run(text: &str, width: u8) -> Run {
        Run { text: text.into(), width, cluster: false, style: Style::default() }
    }

    fn row(runs: Vec<Run>) -> Row {
        Row { runs, wrapped: false }
    }

    fn cols(pieces: &[Piece]) -> Vec<(usize, String)> {
        pieces
            .iter()
            .map(|p| match p {
                Piece::Text { col, text, .. } => (*col, text.clone()),
                Piece::Glyph { col, .. } => (*col, "#".into()),
            })
            .collect()
    }

    #[test]
    fn text_breaks_where_a_character_might_come_from_another_font() {
        let r = row(vec![run("ab⏺ cd", 1), run("漢字", 2), run("e", 1)]);
        assert_eq!(
            cols(&pieces(&r)),
            [(0, "ab".into()), (2, "⏺".into()), (3, " cd".into()), (6, "漢".into()), (8, "字".into()), (10, "e".into())]
        );
    }

    #[test]
    fn box_lines_are_glyphs_and_spaces_alone_are_left_out() {
        let r = row(vec![run("╭──╮   x", 1)]);
        assert_eq!(cols(&pieces(&r)), [(0, "#".into()), (1, "#".into()), (2, "#".into()), (3, "#".into()), (4, "   x".into())]);
        assert!(pieces(&row(vec![run("    ", 1)])).is_empty());
    }

    #[test]
    fn the_cell_under_the_cursor_counts_wide_cells() {
        let r = row(vec![run("ab", 1), run("漢字", 2)]);
        assert_eq!(cell(&r, 1).map(|c| c.0), Some("b".into()));
        assert_eq!(cell(&r, 5).map(|c| (c.0, c.2)), Some(("字".into(), 2)));
        assert_eq!(cell(&r, 6), None);
    }
}
