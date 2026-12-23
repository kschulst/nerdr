//! Fork: what the fork of nerdr does differently, kept out of upstream's files so a merge from
//! upstream seldom meets it.

use std::path::Path;

use jetdiff_ui::CommentWritten;
use jetdiff_viewmodel::Side;

/// The text a comment from the diff is sent to Claude as. `pr` is the PR's number when the diff is one.
pub(crate) fn comment_text(e: &CommentWritten, path: &Path, pr: Option<u32>) -> String {
    let pr = pr.map(|n| format!("PR #{n}, ")).unwrap_or_default();
    let version = |side| match side {
        Side::Left => "gammel kode",
        Side::Right => "ny kode",
    };
    match e.start {
        None => format!(
            "Kommentar på {pr}{}:{} ({}), `{}`:\n{}",
            path.display(),
            e.line,
            version(e.side),
            e.code.trim(),
            e.text
        ),
        Some(start) => {
            // Unified can mark from deleted rows into added ones
            let versions = if start.side == e.side { version(e.side) } else { "gammel og ny kode" };
            format!(
                "Kommentar på {pr}{}:{}–{} ({versions}):\n```\n{}\n```\n{}",
                path.display(),
                start.line,
                e.line,
                e.code,
                e.text
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jetdiff_ui::CommentStart;

    fn comment(start: Option<CommentStart>, code: &str) -> CommentWritten {
        CommentWritten {
            path: "/repo/src/a.rs".into(),
            side: Side::Right,
            line: 14,
            start,
            code: code.into(),
            text: "Hvorfor?".into(),
            target: jetdiff_ui::CommentTarget::Embedder,
        }
    }

    #[test]
    fn one_line_is_as_before() {
        let text = comment_text(&comment(None, "  let a = 1;"), Path::new("src/a.rs"), Some(12));
        assert_eq!(text, "Kommentar på PR #12, src/a.rs:14 (ny kode), `let a = 1;`:\nHvorfor?");
    }

    #[test]
    fn a_line_range_has_the_lines_and_the_code_in_a_block() {
        let start = Some(CommentStart { side: Side::Right, line: 12 });
        let text = comment_text(&comment(start, "a\nb\nc"), Path::new("src/a.rs"), None);
        assert_eq!(text, "Kommentar på src/a.rs:12–14 (ny kode):\n```\na\nb\nc\n```\nHvorfor?");
    }

    #[test]
    fn a_line_range_from_deleted_into_added_rows_has_both_versions() {
        let start = Some(CommentStart { side: Side::Left, line: 12 });
        let text = comment_text(&comment(start, "a\nb"), Path::new("src/a.rs"), None);
        assert!(text.starts_with("Kommentar på src/a.rs:12–14 (gammel og ny kode):"));
    }
}
