use nerdr_core_protocol::screen::Row;

/// Where a link is on the screen: a column range on each row it covers.
#[derive(Debug, Clone, PartialEq)]
pub struct Link {
    pub url: String,
    pub spans: Vec<(usize, usize, usize)>,
}

struct Cell<'a> {
    c: char,
    row: usize,
    col: usize,
    width: usize,
    link: Option<&'a str>,
}

/// The cells of the soft-wrapped line that `row` is part of.
fn line(rows: &[Row], row: usize) -> Vec<Cell<'_>> {
    let mut first = row;
    while first > 0 && rows[first - 1].wrapped {
        first -= 1;
    }
    let mut out = Vec::new();
    for (y, r) in rows.iter().enumerate().skip(first) {
        let mut col = 0;
        for run in &r.runs {
            let width = run.width as usize;
            let link = run.style.link.as_deref();
            if run.cluster {
                out.push(Cell { c: run.text.chars().next().unwrap_or(' '), row: y, col, width, link });
                col += width;
                continue;
            }
            for c in run.text.chars() {
                out.push(Cell { c, row: y, col, width, link });
                col += width;
            }
        }
        if !r.wrapped {
            break;
        }
    }
    out
}

fn spans(cells: &[Cell]) -> Vec<(usize, usize, usize)> {
    let mut out: Vec<(usize, usize, usize)> = Vec::new();
    for c in cells {
        match out.last_mut() {
            Some((row, _, to)) if *row == c.row && *to == c.col => *to = c.col + c.width,
            _ => out.push((c.row, c.col, c.col + c.width)),
        }
    }
    out
}

const SCHEMES: [&str; 3] = ["https://", "http://", "file://"];

fn ends_url(c: char) -> bool {
    c.is_whitespace() || matches!(c, '<' | '>' | '"' | '\'' | '`' | '│' | '┃' | '|') || ('\u{2500}'..='\u{259f}').contains(&c)
}

/// The end of the URL that starts at `start`, without the punctuation that ends a
/// sentence or closes brackets the URL did not open.
fn url_end(chars: &[char], start: usize) -> usize {
    let mut end = start;
    while end < chars.len() && !ends_url(chars[end]) {
        end += 1;
    }
    loop {
        let Some(&last) = chars[start..end].last() else { break };
        let unopened = |open: char| chars[start..end].iter().filter(|&&c| c == open).count() < chars[start..end].iter().filter(|&&c| c == last).count();
        let drop = match last {
            '.' | ',' | ';' | ':' | '!' | '?' | '*' => true,
            ')' => unopened('('),
            ']' => unopened('['),
            '}' => unopened('{'),
            _ => false,
        };
        if !drop {
            break;
        }
        end -= 1;
    }
    end
}

/// The link at a cell: an OSC 8 hyperlink, or a URL written out in the text.
pub fn at(rows: &[Row], col: usize, row: usize) -> Option<Link> {
    if row >= rows.len() {
        return None;
    }
    let cells = line(rows, row);
    let i = cells.iter().position(|c| c.row == row && (c.col..c.col + c.width).contains(&col))?;
    if let Some(url) = cells[i].link {
        let from = cells[..i].iter().rposition(|c| c.link != Some(url)).map_or(0, |p| p + 1);
        let to = cells[i..].iter().position(|c| c.link != Some(url)).map_or(cells.len(), |p| i + p);
        return Some(Link { url: url.to_string(), spans: spans(&cells[from..to]) });
    }
    let chars: Vec<char> = cells.iter().map(|c| c.c).collect();
    let text: String = chars.iter().collect();
    let mut search = 0;
    while let Some((start, scheme)) = SCHEMES.iter().filter_map(|s| find(&chars, &text, s, search).map(|p| (p, s))).min() {
        let end = url_end(&chars, start);
        if end > start + scheme.len() && (start..end).contains(&i) {
            return Some(Link { url: chars[start..end].iter().collect(), spans: spans(&cells[start..end]) });
        }
        search = end.max(start + 1);
    }
    None
}

/// Char index of the first `needle` at or after char index `from`.
fn find(chars: &[char], text: &str, needle: &str, from: usize) -> Option<usize> {
    let byte_from: usize = chars[..from.min(chars.len())].iter().map(|c| c.len_utf8()).sum();
    let byte = text[byte_from..].find(needle)? + byte_from;
    Some(text[..byte].chars().count())
}

#[cfg(test)]
mod tests {
    use super::*;
    use nerdr_core_protocol::screen::{Run, Style};

    fn row(text: &str, wrapped: bool) -> Row {
        Row { runs: vec![Run { text: text.into(), width: 1, cluster: false, style: Style::default() }], wrapped }
    }

    #[test]
    fn a_url_in_the_text_without_the_full_stop() {
        let rows = [row("se https://nerdr.no/a?b=1. ok", false)];
        let link = at(&rows, 10, 0).unwrap();
        assert_eq!(link.url, "https://nerdr.no/a?b=1");
        assert_eq!(link.spans, [(0, 3, 25)]);
        assert_eq!(at(&rows, 1, 0), None);
    }

    #[test]
    fn brackets_the_url_opened_stay() {
        let rows = [row("(se https://en.wikipedia.org/wiki/Rust_(språk))", false)];
        assert_eq!(at(&rows, 5, 0).unwrap().url, "https://en.wikipedia.org/wiki/Rust_(språk)");
    }

    #[test]
    fn a_url_wrapped_over_two_rows() {
        let rows = [row("x https://nerdr", true), row(".no/side y", false)];
        let link = at(&rows, 2, 1).unwrap();
        assert_eq!(link.url, "https://nerdr.no/side");
        assert_eq!(link.spans, [(0, 2, 15), (1, 0, 8)]);
    }

    #[test]
    fn an_osc_8_link_is_the_cells_it_covers() {
        let linked = Style { link: Some("https://nerdr.no".into()), ..Style::default() };
        let rows = [Row {
            runs: vec![
                Run { text: "se ".into(), width: 1, cluster: false, style: Style::default() },
                Run { text: "her".into(), width: 1, cluster: false, style: linked },
            ],
            wrapped: false,
        }];
        assert_eq!(at(&rows, 4, 0), Some(Link { url: "https://nerdr.no".into(), spans: vec![(0, 3, 6)] }));
    }
}
