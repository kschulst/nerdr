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
        if self.in_list && self.task.is_none() && self.picker.is_none() && self.list_key(k, window) {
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
                "v" => self.paste(cx),
                "q" => cx.quit(),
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
            "b" => {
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
                if let Some(c) = self.here() {
                    let folder = c.folder.clone();
                    self.open_differ(&folder);
                }
                None
            }
            _ => key.parse::<usize>().ok().filter(|n| (1..=9).contains(n)).map(|n| n - 1),
        };
        if let Some(id) = target.and_then(|i| crate::agents::listed(self).get(i).map(|c| c.id.clone())) {
            self.switch_to(id, window);
            cx.notify();
        }
    }

    /// Left out of the README until the diff is part of the app.
    fn open_differ(&mut self, folder: &std::path::Path) {
        let env = crate::shell_env::vars();
        let Some(name) = env.get("NERDR_DIFF").filter(|s| !s.is_empty()) else { return };
        let path = env.get("PATH").map_or("", String::as_str);
        let Some(differ) = find_differ(name.as_ref(), path.as_ref()) else { return };
        let child = std::process::Command::new(differ)
            .arg(folder)
            .env_clear()
            .envs(&env)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
        match child {
            // Waited for so it does not stay a zombie until the app quits.
            Ok(mut child) => {
                std::thread::spawn(move || child.wait());
            }
            Err(e) => self.error = Some(format!("Fikk ikke startet {name}: {e}")),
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

/// A name with a slash is a path, as in the shell.
fn find_differ(name: &std::ffi::OsStr, path: &std::ffi::OsStr) -> Option<std::path::PathBuf> {
    let name = std::path::Path::new(name);
    if name.components().count() > 1 {
        return name.is_file().then(|| name.to_path_buf());
    }
    std::env::split_paths(path).map(|folder| folder.join(name)).find(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::find_differ;
    use std::ffi::OsStr;

    #[test]
    fn a_name_is_looked_up_in_path_and_a_path_is_used_as_it_is() {
        let folder = std::env::temp_dir().join(format!("nerdr-differ-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let differ = folder.join("differ");
        assert_eq!(find_differ(OsStr::new("differ"), folder.as_os_str()), None);
        std::fs::write(&differ, "").unwrap();
        assert_eq!(find_differ(OsStr::new("differ"), folder.as_os_str()), Some(differ.clone()));
        assert_eq!(find_differ(differ.as_os_str(), OsStr::new("")), Some(differ.clone()));
        assert_eq!(find_differ(folder.join("missing").as_os_str(), folder.as_os_str()), None);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
