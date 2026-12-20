//! A task written before the Claude starts (Cmd+Shift+N): it starts in the chat folder with the
//! task as its first message, and finds the folders itself.

use gpui::{Context, Div, HighlightStyle, Keystroke, SharedString, StyledText, Window, div, prelude::*};

use crate::scale::px;
use nerdr_client::launch::{self, ChatFolderError, Launch};

use crate::popup::{self, FIELD_SIZE, Look};
use crate::terminal::TerminalView;
use crate::text_field::TextField;

const PLACEHOLDER: &str = "Chat";
/// A glyph in the text instead of an element beside it, so it follows the text when a long
/// line wraps.
const CURSOR: &str = "▏";

#[derive(Default)]
pub struct Task {
    pub field: TextField,
}

pub enum Step {
    Close,
    Start(String),
    Typed,
    Unused,
}

impl Task {
    pub fn key(&mut self, k: &Keystroke) -> Step {
        match (k.key.as_str(), k.modifiers.control) {
            ("escape", _) | ("c", true) => Step::Close,
            ("enter", _) if k.modifiers.shift => {
                self.field.insert("\n");
                Step::Typed
            }
            ("enter", _) => Step::Start(self.field.text().trim().to_string()),
            _ => match self.field.key(k) {
                Some(_) => Step::Typed,
                None => Step::Unused,
            },
        }
    }

    pub fn paste(&mut self, text: &str) {
        self.field.insert(&text.replace("\r\n", "\n"));
    }
}

impl TerminalView {
    pub fn open_task(&mut self) {
        self.picker = None;
        self.search = None;
        self.settings = None;
        self.help = None;
        self.news = None;
        self.task.get_or_insert_default();
    }

    pub fn task_key(&mut self, k: &Keystroke, window: &mut Window, cx: &mut Context<Self>) {
        let Some(t) = &mut self.task else { return };
        match t.key(k) {
            Step::Close => self.task = None,
            Step::Start(text) => {
                self.task = None;
                self.start_chat(&text, window, cx);
            }
            Step::Typed | Step::Unused => {}
        }
    }

    fn start_chat(&mut self, task: &str, window: &Window, cx: &mut Context<Self>) {
        match launch::chat_folder() {
            Ok(folder) => {
                let prompt = (!task.is_empty()).then_some(task);
                self.start(launch::claude(&folder, Launch { prompt, ..Launch::default() }), window, cx);
            }
            Err(e) => {
                let why = match e {
                    ChatFolderError::HomeNotFound => "fant ikke hjemmemappa".to_string(),
                    ChatFolderError::Io(e) => e.to_string(),
                };
                self.error = Some(format!("Fikk ikke laget chat-mappa: {why}"))
            }
        }
    }
}

/// The text with the cursor in it, or the placeholder. Each line wraps at the edge of the
/// field.
fn text(task: &Task, l: &Look) -> Div {
    if task.field.is_empty() {
        return div().flex().items_center().gap(px(1.0)).child(l.cursor()).child(l.placeholder(PLACEHOLDER));
    }
    let height = px(FIELD_SIZE + 8.0);
    let (before, after) = task.field.split();
    let shown = format!("{before}{CURSOR}{after}");
    let cursor_at = before.len();
    let cursor = HighlightStyle { color: Some(l.accent), ..Default::default() };
    let mut start = 0;
    div().flex().flex_col().w_full().line_height(height).children(shown.split('\n').map(|line| {
        let range = start..start + line.len();
        start = range.end + 1;
        let text = StyledText::new(SharedString::from(line.to_string()));
        let text = if range.contains(&cursor_at) {
            let at = cursor_at - range.start;
            text.with_highlights([(at..at + CURSOR.len(), cursor)])
        } else {
            text
        };
        // In a row of its own, or GPUI measures the text before it has the width to wrap in.
        div().flex().min_h(height).child(div().flex_1().min_w_0().child(text))
    }))
}

pub fn render_popup(view: &TerminalView, task: &Task, cx: &mut Context<TerminalView>) -> Div {
    let theme = view.theme;
    let l = Look::new(theme);
    let mut hints = Vec::new();
    if !task.field.is_empty() {
        hints.push(l.hint(&["⇧", "⏎"], "Ny linje", false));
    }
    hints.push(l.hint(&["⏎"], "Start", true));
    let panel = l
        .panel(theme)
        .child(l.field().child(l.field_text().flex_1().min_w_0().child(text(task, &l))))
        .child(l.meta(div(), hints));
    popup::overlay(theme, panel, |view| view.task = None, cx)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(s: &'static str) -> Keystroke {
        Keystroke::parse(s).unwrap()
    }

    #[test]
    fn enter_starts_and_shift_enter_is_a_new_line() {
        let mut t = Task::default();
        t.paste("fiks\r\ntestene ");
        assert!(matches!(t.key(&key("shift-enter")), Step::Typed));
        assert_eq!(t.field.text(), "fiks\ntestene \n");
        assert!(matches!(t.key(&key("enter")), Step::Start(s) if s == "fiks\ntestene"));
    }

    #[test]
    fn option_backspace_takes_the_last_word() {
        let mut t = Task::default();
        t.paste("rydd i lista ");
        t.key(&key("alt-backspace"));
        assert_eq!(t.field.text(), "rydd i ");
    }
}
