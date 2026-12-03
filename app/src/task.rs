//! A task written before the Claude starts (Cmd+K): it starts in the chat folder with the
//! task as its first message, and finds the folders itself.

use gpui::{Context, Div, FontWeight, Hsla, Keystroke, MouseButton, MouseDownEvent, Window, div, prelude::*, px};
use nerdr_kjerne::start;

use crate::terminal::TerminalView;
use crate::theme::{UI_FONT, hsla, mix};

const WIDTH: f32 = 620.0;
const PLACEHOLDER: &str = "Hva skal gjøres?";

#[derive(Default)]
pub struct Task {
    pub text: String,
}

pub enum Step {
    Close,
    Start(String),
    Typed,
    Unused,
}

impl Task {
    pub fn key(&mut self, k: &Keystroke) -> Step {
        let ctrl = k.modifiers.control;
        match (k.key.as_str(), ctrl) {
            ("escape", _) | ("c", true) => Step::Close,
            ("enter", _) if k.modifiers.shift => {
                self.text.push('\n');
                Step::Typed
            }
            ("enter", _) => Step::Start(self.text.trim().to_string()),
            ("backspace", _) if k.modifiers.alt => {
                let kept = self.text.trim_end().rfind(char::is_whitespace).map_or(0, |i| i + 1);
                self.text.truncate(kept);
                Step::Typed
            }
            ("backspace", _) => {
                self.text.pop();
                Step::Typed
            }
            ("u", true) => {
                self.text.clear();
                Step::Typed
            }
            (_, false) if !k.modifiers.platform => match &k.key_char {
                Some(c) => {
                    self.text.extend(c.chars().filter(|c| !c.is_control()));
                    Step::Typed
                }
                None => Step::Unused,
            },
            _ => Step::Unused,
        }
    }

    pub fn paste(&mut self, text: &str) {
        self.text.push_str(&text.replace("\r\n", "\n"));
    }
}

impl TerminalView {
    pub fn open_task(&mut self) {
        self.picker = None;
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
        match start::chatmappe() {
            Ok(folder) => {
                let prompt = (!task.is_empty()).then_some(task);
                self.start(start::claude(&folder, start::Valg { prompt, ..start::Valg::default() }), window, cx);
            }
            Err(e) => self.error = Some(format!("Fikk ikke laget chat-mappa: {e}")),
        }
    }
}

/// The text with a cursor after it, line by line, or the placeholder.
fn text(task: &Task, accent: Hsla, dim: Hsla, size: f32) -> Div {
    let cursor = || div().flex_none().w(px(1.5)).h(px(size + 3.0)).bg(accent);
    if task.text.is_empty() {
        return div().flex().items_center().gap(px(1.0)).child(cursor()).child(div().pl(px(2.0)).text_color(dim).child(PLACEHOLDER));
    }
    let lines: Vec<&str> = task.text.split('\n').collect();
    let last = lines.len() - 1;
    div().flex().flex_col().min_w_0().children(lines.into_iter().enumerate().map(|(i, line)| {
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .min_h(px(size + 5.0))
            .child(div().min_w_0().child(line.to_string()))
            .when(i == last, |d| d.child(cursor()))
    }))
}

pub fn render_popup(view: &TerminalView, task: &Task, cx: &mut Context<TerminalView>) -> Div {
    let theme = view.theme;
    let dim = hsla(theme.dim());
    let faint = hsla(mix(theme.foreground, theme.background, 0.8));
    let header = div()
        .flex()
        .items_center()
        .text_size(px(12.0))
        .child(div().font_weight(FontWeight::MEDIUM).child("Ny chat"))
        .child(div().flex_1())
        .child(div().text_color(dim).child("↵ starter · ⇧↵ ny linje · Esc lukker"));
    let panel = div()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .w(px(WIDTH))
        .p(px(12.0))
        .rounded(px(10.0))
        .bg(hsla(theme.background))
        .border_1()
        .border_color(faint)
        .shadow_lg()
        .font_family(UI_FONT)
        .text_size(px(13.0))
        .text_color(hsla(theme.foreground))
        .child(header)
        .child(div().text_size(px(15.0)).py(px(4.0)).child(text(task, hsla(theme.accent), dim, 15.0)))
        .child(div().text_size(px(11.5)).text_color(dim).child("Claude starter i chat-mappa og finner mappene selv."))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
    div()
        .absolute()
        .inset_0()
        .occlude()
        .flex()
        .justify_center()
        .items_start()
        .pt(px(110.0))
        .bg(Hsla { a: 0.45, ..hsla(theme.surround) })
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|view, _: &MouseDownEvent, _, cx| {
                view.task = None;
                cx.notify();
            }),
        )
        .child(panel)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(s: &str) -> Keystroke {
        Keystroke::parse(s).unwrap()
    }

    #[test]
    fn enter_starts_and_shift_enter_is_a_new_line() {
        let mut t = Task::default();
        t.paste("fiks\r\ntestene ");
        assert!(matches!(t.key(&key("shift-enter")), Step::Typed));
        assert_eq!(t.text, "fiks\ntestene \n");
        assert!(matches!(t.key(&key("enter")), Step::Start(s) if s == "fiks\ntestene"));
    }

    #[test]
    fn option_backspace_takes_the_last_word() {
        let mut t = Task::default();
        t.paste("rydd i lista ");
        t.key(&key("alt-backspace"));
        assert_eq!(t.text, "rydd i ");
    }
}
