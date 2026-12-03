//! Keys, clipboard and mouse on their way to the core.

use gpui::{ClipboardItem, Context, KeyDownEvent, MouseButton, Pixels, Point, ScrollDelta, ScrollWheelEvent, Window};
use nerdr_core_protocol::input::{InputEvent, MouseAction, MouseEvent};
use nerdr_kjerne::ny::{Felttast, Søketast};

use crate::keys::{self, Action};
use crate::picker;

use super::TerminalView;

impl TerminalView {
    pub(super) fn key_down(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        if k.modifiers.platform {
            match k.key.as_str() {
                "v" if self.task.is_some() => {
                    if let (Some(t), Some(text)) = (&mut self.task, cx.read_from_clipboard().and_then(|c| c.text())) {
                        t.paste(&text);
                    }
                }
                "v" if self.diff().is_none() => self.paste(cx),
                "q" => cx.quit(),
                "w" => window.remove_window(),
                key => self.command_key(key, window, cx),
            }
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

    pub(super) fn paste(&mut self, cx: &mut Context<Self>) {
        let Some(text) = cx.read_from_clipboard().and_then(|c: ClipboardItem| c.text()) else { return };
        // The user asked for this paste, as in any terminal.
        self.send(vec![InputEvent::Paste { text, allow_unsafe: true }]);
    }

    pub(super) fn cell_at(&self, p: Point<Pixels>) -> (u16, u16) {
        let (x, y) = self.metrics.cells_at(p - self.origin);
        let (col, row) = (x.floor().max(0.0) as u16, y.floor().max(0.0) as u16);
        (col.min(self.screen.cols.saturating_sub(1)), row.min((self.screen.rows.len() as u16).saturating_sub(1)))
    }

    pub(super) fn mouse(&mut self, action: MouseAction, button: Option<MouseButton>, at: Point<Pixels>, mods: &gpui::Modifiers) {
        if !self.screen.modes.mouse {
            return;
        }
        use nerdr_core_protocol::input::MouseButton as B;
        let button = button.and_then(|b| match b {
            MouseButton::Left => Some(B::Left),
            MouseButton::Right => Some(B::Right),
            MouseButton::Middle => Some(B::Middle),
            _ => None,
        });
        let (col, row) = self.cell_at(at);
        let mods = keys::mods(mods, mods.shift);
        self.send(vec![InputEvent::Mouse(MouseEvent { action, button, col, row, mods })]);
    }

    pub(super) fn scroll(&mut self, e: &ScrollWheelEvent) {
        if !self.screen.modes.mouse {
            return;
        }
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
        let (col, row) = self.cell_at(e.position);
        let events = (0..steps.min(10))
            .map(|_| InputEvent::Mouse(MouseEvent { action: MouseAction::Press, button: Some(button), col, row, mods: Vec::new() }))
            .collect::<Vec<_>>();
        if !events.is_empty() {
            self.send(events);
        }
    }

    /// Temporary keys until the prefix keys come.
    pub(super) fn command_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let at = self.terminals.iter().position(|c| self.id.as_deref() == Some(c.id.as_str()));
        let target = match key {
            "=" | "+" => {
                self.zoom(Some(1.0), window);
                None
            }
            "-" => {
                self.zoom(Some(-1.0), window);
                None
            }
            "0" => {
                self.zoom(None, window);
                None
            }
            "b" => {
                self.toggle_list(window);
                None
            }
            "g" => {
                self.toggle_color();
                cx.notify();
                None
            }
            "k" => {
                self.open_task();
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
            "up" | "down" => {
                let shown: Vec<&str> = self.terminals.iter().filter(|c| self.shown(c)).map(|c| c.id.as_str()).collect();
                let at = shown.iter().position(|id| self.id.as_deref() == Some(*id));
                let next = if key == "up" { at.map_or(Some(0), |i| i.checked_sub(1)) } else { Some(at.map_or(0, |i| i + 1)) };
                let id = next.and_then(|i| shown.get(i)).map(|id| id.to_string());
                if let Some(id) = id {
                    self.switch_to(id, window);
                    cx.notify();
                }
                None
            }
            "t" => {
                if let Some(c) = at.map(|i| &self.terminals[i]) {
                    self.start_shell(c.folder.display().to_string(), Some(c.session.clone()), window, cx);
                }
                None
            }
            "d" => {
                self.toggle_diff(window, cx);
                None
            }
            _ => key.parse::<usize>().ok().filter(|n| (1..=9).contains(n)).map(|n| n - 1),
        };
        if let Some(c) = target.and_then(|i| self.terminals.iter().filter(|c| self.shown(c)).nth(i)) {
            self.switch_to(c.id.clone(), window);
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
