//! The search field of the picker: the text and the chosen hit.

use gpui::Keystroke;

use crate::text_field::{Edit, TextField};

#[derive(Default)]
pub struct Field {
    pub input: TextField,
    pub selected: usize,
}

impl Field {
    pub fn text(&self) -> &str {
        self.input.text()
    }

    pub fn type_text(&mut self, text: &str) {
        self.input.type_text(text);
        self.selected = 0;
    }

    /// True when the text changed, so the hits must be worked out again.
    pub fn edit(&mut self, k: &Keystroke) -> bool {
        let changed = self.input.key(k) == Some(Edit::Changed);
        if changed {
            self.selected = 0;
        }
        changed
    }

    pub fn move_by(&mut self, step: isize, count: usize) {
        let last = count.saturating_sub(1) as isize;
        self.selected = (self.selected as isize + step).clamp(0, last) as usize;
    }
}

/// The keys the field takes, without knowing which terminal they come from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FieldKey {
    Close,
    Choose,
    Up,
    Down,
    /// Rows, negative upwards.
    Page(isize),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Outcome {
    Close,
    Choose,
    Moved,
}

impl Field {
    /// `count` is the hits the search has.
    pub fn key(&mut self, key: FieldKey, count: usize) -> Outcome {
        let mut step = |by| {
            self.move_by(by, count);
            Outcome::Moved
        };
        match key {
            FieldKey::Close => Outcome::Close,
            FieldKey::Choose => Outcome::Choose,
            FieldKey::Up => step(-1),
            FieldKey::Down => step(1),
            FieldKey::Page(rows) => step(rows),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_and_deleting_changes_the_text_and_resets_the_choice() {
        let mut field = Field { selected: 3, ..Field::default() };
        field.type_text("a");
        assert_eq!((field.text(), field.selected), ("a", 0));
        field.selected = 2;
        assert!(field.edit(&Keystroke::parse("backspace").unwrap()));
        assert_eq!((field.text(), field.selected), ("", 0));
    }

    #[test]
    fn the_choice_stops_at_the_ends() {
        let mut field = Field::default();
        field.key(FieldKey::Up, 10);
        assert_eq!(field.selected, 0);
        for _ in 0..3 {
            field.key(FieldKey::Page(5), 10);
        }
        assert_eq!(field.selected, 9);
        field.key(FieldKey::Down, 10);
        assert_eq!(field.selected, 9);
    }
}
