//! The search field of the picker: the text and the chosen hit.

#[derive(Default)]
pub struct Field {
    pub text: String,
    pub selected: usize,
}

impl Field {
    pub fn type_text(&mut self, text: &str) {
        self.text.extend(text.chars().filter(|c| !c.is_control()));
        self.selected = 0;
    }

    pub fn move_by(&mut self, step: isize, count: usize) {
        let last = count.saturating_sub(1) as isize;
        self.selected = (self.selected as isize + step).clamp(0, last) as usize;
    }
}

/// The keys the field takes, without knowing which terminal they come from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FieldKey<'a> {
    Close,
    Choose,
    /// Switches between folders and conversations.
    Toggle,
    Up,
    Down,
    /// Rows, negative upwards.
    Page(isize),
    Backspace,
    Clear,
    Text(&'a str),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Outcome {
    Close,
    Choose,
    Toggle,
    /// The text changed, so the hits must be worked out again.
    Changed,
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
            FieldKey::Toggle => Outcome::Toggle,
            FieldKey::Up => step(-1),
            FieldKey::Down => step(1),
            FieldKey::Page(rows) => step(rows),
            FieldKey::Backspace => {
                self.text.pop();
                self.selected = 0;
                Outcome::Changed
            }
            FieldKey::Clear => {
                self.text.clear();
                self.selected = 0;
                Outcome::Changed
            }
            FieldKey::Text(text) => {
                self.type_text(text);
                Outcome::Changed
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_and_deleting_changes_the_text_and_resets_the_choice() {
        let mut field = Field { selected: 3, ..Field::default() };
        assert_eq!(field.key(FieldKey::Text("a"), 10), Outcome::Changed);
        assert_eq!((field.text.as_str(), field.selected), ("a", 0));
        field.selected = 2;
        assert_eq!(field.key(FieldKey::Backspace, 10), Outcome::Changed);
        assert_eq!((field.text.as_str(), field.selected), ("", 0));
        field.type_text("abc");
        assert_eq!(field.key(FieldKey::Clear, 10), Outcome::Changed);
        assert_eq!(field.text, "");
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
