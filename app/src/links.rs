use std::path::{Path, PathBuf};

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
    while let Some(&last) = chars[start..end].last() {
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

/// The link at a cell: an OSC 8 hyperlink, or a URL or the path to an image written out
/// in the text.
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
    let (start, end) = image_path(&chars, i)?;
    let path: String = chars[start..end].iter().collect();
    Some(Link { url: file_url(Path::new(&path)), spans: spans(&cells[start..end]) })
}

const IMAGES: [&str; 5] = ["png", "jpg", "jpeg", "gif", "webp"];

fn is_image(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| IMAGES.iter().any(|i| e.eq_ignore_ascii_case(i)))
}

/// Only images, since opening a path opens it in its app, which for a `.app` or a
/// `.command` runs it.
fn image_path(chars: &[char], i: usize) -> Option<(usize, usize)> {
    let start = (0..=i).rev().find(|&s| chars[s] == '/' && (s == 0 || ends_url(chars[s - 1]) || "([".contains(chars[s - 1])))?;
    let end = url_end(chars, start);
    let path: String = chars[start..end].iter().collect();
    ((start..end).contains(&i) && is_image(Path::new(&path))).then_some((start, end))
}

fn file_url(path: &Path) -> String {
    let mut url = String::from("file://");
    for &b in path.to_string_lossy().as_bytes() {
        if b.is_ascii_alphanumeric() || b"/-._~".contains(&b) {
            url.push(b as char);
        } else {
            url.push_str(&format!("%{b:02X}"));
        }
    }
    url
}

/// The image a link goes to, to show while the mouse is over it.
pub fn image(url: &str) -> Option<PathBuf> {
    let rest = url.strip_prefix("file://")?;
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    let bytes = rest.as_bytes();
    let mut path = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = (bytes[i] == b'%').then(|| rest.get(i + 1..i + 3)).flatten().and_then(|h| u8::from_str_radix(h, 16).ok());
        match hex {
            Some(b) => {
                path.push(b);
                i += 3;
            }
            None => {
                path.push(bytes[i]);
                i += 1;
            }
        }
    }
    let path = PathBuf::from(String::from_utf8(path).ok()?);
    (path.is_absolute() && is_image(&path)).then_some(path)
}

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

    #[test]
    fn a_path_to_an_image_is_a_link_and_other_paths_are_not() {
        let rows = [row("lagret i /tmp/skjerm bilde/ø.png. og /Applications/X.app", false)];
        assert_eq!(at(&rows, 12, 0), None);
        let rows = [row("lagret i (/tmp/skjermbilde/ø.png). og /Applications/X.app", false)];
        let link = at(&rows, 12, 0).unwrap();
        assert_eq!(link.url, "file:///tmp/skjermbilde/%C3%B8.png");
        assert_eq!(link.spans, [(0, 10, 32)]);
        assert_eq!(image(&link.url), Some(PathBuf::from("/tmp/skjermbilde/ø.png")));
        assert_eq!(at(&rows, 45, 0), None);
    }

    #[test]
    fn only_images_are_shown() {
        assert_eq!(image("file:///private/tmp/a/1.PNG"), Some(PathBuf::from("/private/tmp/a/1.PNG")));
        assert_eq!(image("file:///tmp/a.txt"), None);
        assert_eq!(image("https://nerdr.no/a.png"), None);
    }
}
