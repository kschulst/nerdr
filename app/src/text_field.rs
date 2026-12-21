//! The text in the fields of the popups, with a cursor, and the keys that edit it as in a
//! text field on a Mac. Ctrl does what Option does, as on Linux and Windows, and the Emacs
//! keys work as in Cocoa. A popup takes the keys it needs first, like Ctrl+K for up.

use gpui::{Div, Keystroke, SharedString, div, prelude::*};

use crate::popup::Look;

#[derive(Default, Clone, Debug)]
pub struct TextField {
    text: String,
    /// A byte index on a char boundary.
    cursor: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Edit {
    Changed,
    Moved,
}

impl TextField {
    pub fn new(text: impl Into<String>) -> TextField {
        let text = text.into();
        TextField { cursor: text.len(), text }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// The text before and after the cursor.
    pub fn split(&self) -> (&str, &str) {
        self.text.split_at(self.cursor)
    }

    /// Without control chars, as a key gives them.
    pub fn type_text(&mut self, text: &str) -> bool {
        let text: String = text.chars().filter(|c| !c.is_control()).collect();
        self.insert(&text)
    }

    /// New lines become spaces, since the field has one line.
    pub fn paste_line(&mut self, text: &str) -> bool {
        let text: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
        self.insert(&text)
    }

    pub fn insert(&mut self, text: &str) -> bool {
        self.text.insert_str(self.cursor, text);
        self.cursor += text.len();
        !text.is_empty()
    }

    /// `None` when the key is not one the field takes.
    pub fn key(&mut self, k: &Keystroke) -> Option<Edit> {
        let m = &k.modifiers;
        let (cmd, word, ctrl_only) = (m.platform, m.alt || m.control, m.control && !m.alt && !m.platform);
        let at = self.cursor;
        let to = match k.key.as_str() {
            "home" => Some(self.line_start(at)),
            "end" => Some(self.line_end(at)),
            "left" if cmd => Some(self.line_start(at)),
            "right" if cmd => Some(self.line_end(at)),
            "left" if word => Some(self.word_before(at)),
            "right" if word => Some(self.word_after(at)),
            "left" => Some(self.char_before(at)),
            "right" => Some(self.char_after(at)),
            "a" if ctrl_only => Some(self.line_start(at)),
            "e" if ctrl_only => Some(self.line_end(at)),
            "b" if ctrl_only => Some(self.char_before(at)),
            "f" if ctrl_only => Some(self.char_after(at)),
            _ => None,
        };
        if let Some(to) = to {
            self.cursor = to;
            return Some(Edit::Moved);
        }
        let range = match k.key.as_str() {
            "backspace" if cmd => self.line_start(at)..at,
            "backspace" if word => self.word_before(at)..at,
            "backspace" => self.char_before(at)..at,
            "delete" if cmd => at..self.line_end(at),
            "delete" if word => at..self.word_after(at),
            "delete" => at..self.char_after(at),
            "h" if ctrl_only => self.char_before(at)..at,
            "d" if ctrl_only => at..self.char_after(at),
            "w" if ctrl_only => self.word_before(at)..at,
            "u" if ctrl_only => self.line_start(at)..at,
            "k" if ctrl_only => at..self.line_end(at),
            _ if m.control || cmd => return None,
            // Option gives chars like @ and | on a Norwegian keyboard.
            _ => return k.key_char.as_deref().filter(|c| self.type_text(c)).map(|_| Edit::Changed),
        };
        if range.is_empty() {
            return Some(Edit::Moved);
        }
        self.cursor = range.start;
        self.text.replace_range(range, "");
        Some(Edit::Changed)
    }

    fn char_before(&self, i: usize) -> usize {
        self.text[..i].char_indices().next_back().map_or(0, |(j, _)| j)
    }

    fn char_after(&self, i: usize) -> usize {
        self.text[i..].chars().next().map_or(i, |c| i + c.len_utf8())
    }

    /// Past what is not a word, and then to the start of the word.
    fn word_before(&self, i: usize) -> usize {
        let mut chars = self.text[..i].char_indices().rev().skip_while(|(_, c)| !is_word(*c)).peekable();
        let mut start = chars.peek().map_or(0, |(j, _)| *j);
        for (j, c) in chars {
            if !is_word(c) {
                break;
            }
            start = j;
        }
        start
    }

    fn word_after(&self, i: usize) -> usize {
        let rest = &self.text[i..];
        let mut chars = rest.char_indices().skip_while(|(_, c)| !is_word(*c));
        let end = chars.find(|(_, c)| !is_word(*c)).map_or(rest.len(), |(j, _)| j);
        i + end
    }

    fn line_start(&self, i: usize) -> usize {
        self.text[..i].rfind('\n').map_or(0, |j| j + 1)
    }

    fn line_end(&self, i: usize) -> usize {
        self.text[i..].find('\n').map_or(self.text.len(), |j| i + j)
    }

    /// On one line, with the placeholder when the field is empty. Goes in `Look::field_text`.
    pub fn render(&self, l: &Look, placeholder: &'static str) -> Div {
        let (before, after) = self.split();
        div()
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(gpui::px(1.0))
            .whitespace_nowrap()
            .overflow_hidden()
            .when(!before.is_empty(), |d| d.child(SharedString::from(before.to_string())))
            .child(l.cursor())
            .when(!after.is_empty(), |d| d.child(SharedString::from(after.to_string())))
            .when(self.text.is_empty(), |d| d.child(l.placeholder(placeholder)))
    }
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(s: &'static str) -> Keystroke {
        Keystroke::parse(s).unwrap()
    }

    fn keys(f: &mut TextField, ks: &[&'static str]) {
        for k in ks {
            f.key(&key(k));
        }
    }

    /// The text with `|` where the cursor is.
    fn shown(f: &TextField) -> String {
        let (a, b) = f.split();
        format!("{a}|{b}")
    }

    #[test]
    fn the_arrows_move_by_char_word_and_line() {
        let mut f = TextField::new("fiks app/src æøå");
        keys(&mut f, &["left"]);
        assert_eq!(shown(&f), "fiks app/src æø|å");
        keys(&mut f, &["alt-left"]);
        assert_eq!(shown(&f), "fiks app/src |æøå");
        keys(&mut f, &["alt-left", "ctrl-left"]);
        assert_eq!(shown(&f), "fiks |app/src æøå");
        keys(&mut f, &["cmd-left"]);
        assert_eq!(shown(&f), "|fiks app/src æøå");
        keys(&mut f, &["alt-right"]);
        assert_eq!(shown(&f), "fiks| app/src æøå");
        keys(&mut f, &["ctrl-e"]);
        assert_eq!(shown(&f), "fiks app/src æøå|");
    }

    #[test]
    fn backspace_takes_a_char_a_word_or_the_line_before_the_cursor() {
        let mut f = TextField::new("rydd i lista  ");
        keys(&mut f, &["ctrl-backspace"]);
        assert_eq!(shown(&f), "rydd i |");
        keys(&mut f, &["alt-backspace", "backspace"]);
        assert_eq!(shown(&f), "rydd|");
        keys(&mut f, &["left", "left", "cmd-backspace"]);
        assert_eq!(shown(&f), "|dd");
    }

    #[test]
    fn delete_and_the_emacs_keys_work_after_the_cursor() {
        let mut f = TextField::new("en to tre");
        keys(&mut f, &["ctrl-a", "delete"]);
        assert_eq!(shown(&f), "|n to tre");
        keys(&mut f, &["alt-delete"]);
        assert_eq!(shown(&f), "| to tre");
        keys(&mut f, &["ctrl-f", "ctrl-f", "ctrl-k"]);
        assert_eq!(shown(&f), " t|");
    }

    #[test]
    fn typing_goes_in_at_the_cursor() {
        let mut f = TextField::new("ab");
        f.key(&key("left"));
        let x = Keystroke { key_char: Some("x".into()), ..key("x") };
        assert_eq!(f.key(&x), Some(Edit::Changed));
        assert_eq!(shown(&f), "ax|b");
        assert_eq!(f.key(&key("cmd-x")), None);
        assert_eq!(f.key(&key("ctrl-x")), None);
    }

    #[test]
    fn a_line_is_up_to_the_new_line() {
        let mut f = TextField::new("en\nto tre");
        keys(&mut f, &["cmd-backspace"]);
        assert_eq!(shown(&f), "en\n|");
    }
}
