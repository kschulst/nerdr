//! Keys, clipboard and mouse on their way to the core.

use gpui::{ClipboardItem, Context, KeyDownEvent, MouseButton, Pixels, Point, ScrollDelta, ScrollWheelEvent, Window};
use nerdr_core_protocol::input::{InputEvent, MouseAction, MouseEvent};
use nerdr_kjerne::ny::{Felttast, Søketast};

use crate::keys::{self, Action};
use crate::picker;

use super::{Dir, TerminalView};

impl TerminalView {
    pub(super) fn key_down(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        if self.in_list && !self.popup_open() && self.list_key(k, window) {
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if k.modifiers.platform {
            match k.key.as_str() {
                "v" if self.task.is_some() => {
                    if let (Some(t), Some(text)) = (&mut self.task, cx.read_from_clipboard().and_then(|c| c.text())) {
                        t.paste(&text);
                    }
                }
                "v" if self.diff().is_none() => self.paste(cx),
                "q" => cx.quit(),
                "," => self.toggle_settings(cx),
                "?" => self.toggle_help(),
                "/" if k.modifiers.shift => self.toggle_help(),
                // With Shift as in Ghostty.
                "enter" => self.toggle_zoom(),
                "w" => self.close_focused(),
                "n" if k.modifiers.shift => self.open_task(),
                key => match direction(key).filter(|_| !k.modifiers.shift && self.task.is_none() && self.picker.is_none()) {
                    Some(dir) => self.go(dir, e.is_held, window),
                    None => self.command_key(key, window, cx),
                },
            }
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if self.help.is_some() {
            self.help_key(k);
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if self.settings.is_some() {
            self.settings_key(k, window, cx);
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if self.task.is_some() {
            self.task_key(k, window, cx);
            cx.stop_propagation();
            cx.notify();
            return;
        }
        // Typing goes to the search, not through the platform's text input.
        if self.picker.is_some() {
            self.picker_key(k, window, cx);
            cx.stop_propagation();
            cx.notify();
            return;
        }
        // The keys jetdiff doesn't take are not for the terminal behind it.
        if self.diff().is_some() {
            return;
        }
        match keys::translate(k, e.is_held) {
            Action::Send(key) => {
                self.send(vec![InputEvent::Key(key)]);
                cx.stop_propagation();
            }
            Action::Ignore => cx.stop_propagation(),
            Action::Text => {}
        }
    }

    /// Any other key leaves the list and goes where it would have gone.
    fn list_key(&mut self, k: &gpui::Keystroke, window: &mut Window) -> bool {
        let m = &k.modifiers;
        match k.key.as_str() {
            _ if !m.platform || m.control || m.alt || m.shift => {
                self.leave_list();
                return false;
            }
            "up" | "k" => self.step_list(true, window),
            "down" | "j" => self.step_list(false, window),
            "right" | "l" => self.leave_list(),
            "left" | "h" => {}
            _ => {
                self.leave_list();
                return false;
            }
        }
        true
    }

    pub(super) fn paste(&mut self, cx: &mut Context<Self>) {
        let Some(text) = cx.read_from_clipboard().and_then(|c: ClipboardItem| c.text()) else { return };
        // The user asked for this paste, as in any terminal.
        self.send(vec![InputEvent::Paste { text, allow_unsafe: true }]);
    }

    pub(super) fn mouse(&mut self, i: usize, action: MouseAction, button: Option<MouseButton>, at: Point<Pixels>, mods: &gpui::Modifiers) {
        let Some(pane) = self.panes.get(i).filter(|p| p.screen.modes.mouse) else { return };
        let (col, row) = pane.cell_at(&self.metrics, at);
        use nerdr_core_protocol::input::MouseButton as B;
        let button = button.and_then(|b| match b {
            MouseButton::Left => Some(B::Left),
            MouseButton::Right => Some(B::Right),
            MouseButton::Middle => Some(B::Middle),
            _ => None,
        });
        let mods = keys::mods(mods, mods.shift);
        self.send_to(i, vec![InputEvent::Mouse(MouseEvent { action, button, col, row, mods })]);
    }

    pub(super) fn scroll(&mut self, i: usize, e: &ScrollWheelEvent) {
        let Some(pane) = self.panes.get(i).filter(|p| p.screen.modes.mouse) else { return };
        let (col, row) = pane.cell_at(&self.metrics, e.position);
        let lines = match e.delta {
            ScrollDelta::Lines(p) => p.y,
            ScrollDelta::Pixels(p) => f32::from(p.y) / f32::from(self.metrics.cell.height),
        };
        let steps = lines.abs().round() as usize;
        let button = if lines > 0.0 {
            nerdr_core_protocol::input::MouseButton::WheelUp
        } else {
            nerdr_core_protocol::input::MouseButton::WheelDown
        };
        let events = (0..steps.min(10))
            .map(|_| InputEvent::Mouse(MouseEvent { action: MouseAction::Press, button: Some(button), col, row, mods: Vec::new() }))
            .collect::<Vec<_>>();
        if !events.is_empty() {
            self.send_to(i, events);
        }
    }

    /// Temporary keys until the prefix keys come.
    pub(super) fn command_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let target = match key {
            "=" | "+" => {
                self.set_zoom(Some(1.0), window);
                None
            }
            "-" => {
                self.set_zoom(Some(-1.0), window);
                None
            }
            "0" => {
                self.set_zoom(None, window);
                None
            }
            "s" => {
                self.toggle_list(window);
                None
            }
            "i" => {
                self.toggle_replies();
                cx.notify();
                None
            }
            "g" => {
                self.toggle_color();
                cx.notify();
                None
            }
            "n" | "r" => {
                let resume = key == "r";
                match &mut self.picker {
                    // Keeps what is typed, so the search can be tried in the other list.
                    Some(p) if p.fortsett != resume => p.bytt(),
                    Some(_) => {}
                    None => self.open_picker(resume, cx),
                }
                None
            }
            "t" => {
                self.new_shell(window, cx);
                None
            }
            "d" => {
                self.toggle_diff(window, cx);
                None
            }
            _ => key.parse::<usize>().ok().filter(|n| (1..=9).contains(n)).map(|n| n - 1),
        };
        if let Some(id) = target.and_then(|i| crate::agents::listed(self).get(i).map(|c| c.id.clone())) {
            self.switch_to(id, window);
            cx.notify();
        }
    }

    pub(super) fn picker_key(&mut self, k: &gpui::Keystroke, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = &mut self.picker else { return };
        let ctrl = k.modifiers.control;
        let side = picker::ROWS as isize;
        let tast = match (k.key.as_str(), ctrl) {
            ("escape", _) | ("c", true) => Felttast::Lukk,
            ("enter", _) => Felttast::Velg,
            ("r", true) => Felttast::Bytt,
            ("pageup", _) => Felttast::Side(-side),
            ("pagedown", _) => Felttast::Side(side),
            ("up", _) | ("k" | "p", true) => Felttast::Opp,
            ("down", _) | ("j" | "n", true) => Felttast::Ned,
            ("backspace", _) => Felttast::Slett,
            ("u", true) => Felttast::Tøm,
            (_, false) if !k.modifiers.platform && !k.modifiers.alt => match &k.key_char {
                Some(text) => Felttast::Tekst(text),
                None => return,
            },
            _ => return,
        };
        let n = p.antall_treff();
        match p.felt.tast(tast, n) {
            Søketast::Lukk => self.picker = None,
            Søketast::Velg => {
                let i = p.felt.valgt;
                self.pick(i, window, cx);
            }
            Søketast::Bytt => p.bytt(),
            Søketast::Endret => p.finn_treff(),
            Søketast::Flyttet | Søketast::Ubrukt => {}
        }
    }

    pub fn commit_text(&mut self, text: &str, cx: &mut Context<Self>) {
        self.marked = None;
        if !text.is_empty() {
            self.send(vec![InputEvent::Text { text: text.into() }]);
        }
        cx.notify();
    }
}

fn direction(key: &str) -> Option<Dir> {
    Some(match key {
        "h" | "left" => Dir::Left,
        "j" | "down" => Dir::Down,
        "k" | "up" => Dir::Up,
        "l" | "right" => Dir::Right,
        _ => return None,
    })
}
