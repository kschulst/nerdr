//! Keys, clipboard and mouse on their way to the core.

use std::path::PathBuf;

use gpui::{ClipboardItem, Context, ExternalPaths, KeyDownEvent, MouseButton, Pixels, Point, ScrollDelta, ScrollEvent, Window};
use nerdr_core_protocol::input::{InputEvent, Key, KeyAction, KeyEvent, MouseAction, MouseEvent};
use nerdr_core_protocol::methods::TerminalScrollback;
use nerdr_core_protocol::screen::ScrollbackParams;
use crate::field::{FieldKey, Outcome};

use crate::core::Pending;
use crate::keys::{self, Action};
use crate::picker;
use crate::shortcuts::{self, Command};

use super::selection::Selection;
use super::TerminalView;

/// Rows per step of a mouse wheel, as in most terminals.
const WHEEL_ROWS: f32 = 3.0;

impl TerminalView {
    /// nerdr's keys, before the diff gets them.
    pub(super) fn shortcut_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        if self.in_list && !self.popup_open() && self.list_key(k, window, cx) {
            cx.stop_propagation();
            cx.notify();
            return;
        }
        // A comment in the diff takes Enter and Cmd+V itself.
        if let Some(command) = shortcuts::command(k).filter(|c| !matches!(c, Command::Paste | Command::Zoom) && !self.field_takes(k, *c)) {
            self.run(command, e.is_held, window, cx);
            cx.stop_propagation();
            cx.notify();
        }
    }

    pub(super) fn key_down(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        if self.menu.take().is_some() && k.key == "escape" {
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if let Some(command) = shortcuts::command(k).filter(|c| !self.field_takes(k, *c)) {
            self.run(command, e.is_held, window, cx);
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if shortcuts::swallowed(&k.modifiers) && !self.typing() {
            cx.stop_propagation();
            return;
        }
        if self.news.is_some() {
            self.news_key(k, cx);
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if (self.workspaces.closing || self.workspaces.menu) && self.workspaces.naming.is_none() && k.key == "escape" {
            if !std::mem::take(&mut self.workspaces.closing) {
                self.workspaces.menu = false;
            }
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if let Some(naming) = &mut self.workspaces.naming {
            match naming.key(k) {
                crate::workspace::Typed::Close => self.workspaces.naming = None,
                crate::workspace::Typed::Done(label) => {
                    let space = naming.space;
                    self.workspaces.naming = None;
                    cx.emit(crate::workspace::Event::Name(space, label));
                }
                crate::workspace::Typed::Changed | crate::workspace::Typed::Unused => {}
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
        if self.search.is_some() {
            self.search_key(k, window, cx);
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
                let key = if self.focused_is_claude() { keys::for_claude(key) } else { Some(key) };
                if let Some(key) = key {
                    self.follow();
                    self.send(vec![InputEvent::Key(key)]);
                }
                cx.stop_propagation();
            }
            Action::Ignore => cx.stop_propagation(),
            Action::Text => {}
        }
    }

    /// Any other key leaves the list and goes where it would have gone.
    fn list_key(&mut self, k: &gpui::Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let m = &k.modifiers;
        match k.key.as_str() {
            _ if !shortcuts::only_list(m) => {
                self.leave_list(window, cx);
                return false;
            }
            "up" | "k" => self.step_list(true, window, cx),
            "down" | "j" => self.step_list(false, window, cx),
            "right" | "l" => self.leave_list(window, cx),
            "left" | "h" => {}
            _ => {
                self.leave_list(window, cx);
                return false;
            }
        }
        true
    }

    pub(crate) fn paste(&mut self, cx: &mut Context<Self>) {
        let Some(text) = cx.read_from_clipboard().and_then(|c: ClipboardItem| c.text()) else { return };
        self.paste_text(text);
    }

    fn paste_text(&mut self, text: String) {
        self.follow();
        // The user asked for this paste, as in any terminal.
        self.send(vec![InputEvent::Paste { text, allow_unsafe: true }]);
    }

    /// The selection, as in other terminals on Linux. macOS has no selection clipboard, so
    /// there it is what is selected in nerdr.
    pub(super) fn middle_click(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
        self.leave_list(window, cx);
        self.focus_pane(i, window);
        #[cfg(any(target_os = "linux", target_os = "freebsd"))]
        let text = cx.read_from_primary().and_then(|c| c.text());
        #[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
        let text = {
            let _ = cx;
            self.panes.iter().find_map(|p| p.selected_text())
        };
        if let Some(text) = text.filter(|t| !t.is_empty()) {
            self.paste_text(text);
        }
    }

    /// As in Ghostty and iTerm, so Claude Code makes a picture into `[Image #1]`.
    pub(super) fn drop_files(&mut self, i: usize, paths: &ExternalPaths, window: &mut Window, cx: &mut Context<Self>) {
        if paths.paths().is_empty() {
            return;
        }
        self.focus.focus(window, cx);
        self.leave_list(window, cx);
        self.focus_pane(i, window);
        self.follow();
        // A file name can hold a line break, and the core should refuse it rather than send Enter.
        self.send(vec![InputEvent::Paste { text: dropped_paths(paths.paths()), allow_unsafe: false }]);
    }

    pub(super) fn right_click(&mut self, i: usize, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
        self.leave_list(window, cx);
        self.focus_pane(i, window);
        let selected = self.panes.get(i).is_some_and(|p| p.selected_text().is_some());
        let link = self.link_at(at).map(|(_, l)| l.url);
        self.menu = Some(crate::menu::Menu::new(at, selected, link, self.focused_is_claude()));
    }

    /// To the program when it tracks the mouse, unless Shift is held.
    pub(super) fn to_program(&self, i: usize, mods: &gpui::Modifiers) -> bool {
        self.panes.get(i).is_some_and(|p| p.screen.modes.mouse) && !mods.shift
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

    /// A new click takes away the old selection. Two select the word and three the line.
    pub(super) fn select(&mut self, i: usize, at: Point<Pixels>, clicks: usize) {
        let Some(pane) = self.panes.get_mut(i) else { return };
        let point = pane.point_at(&self.metrics, at);
        let width = pane.screen.cols;
        pane.selection = Some(match clicks {
            1 => Selection::new(point),
            2 => Selection::word(point, pane.line(point.0), width),
            _ => Selection::line(point),
        });
        pane.selecting = true;
    }

    /// Past the top or bottom the view scrolls, a row for each move of the mouse.
    pub(super) fn drag_selection(&mut self, i: usize, at: Point<Pixels>) {
        let Some(pane) = self.panes.get_mut(i).filter(|p| p.selecting) else { return };
        let bounds = pane.bounds;
        if at.y < bounds.top() {
            pane.scroll = (pane.scroll + 1).min(pane.max_scroll());
        } else if at.y >= bounds.bottom() {
            pane.scroll = pane.scroll.saturating_sub(1);
        }
        let point = pane.point_at(&self.metrics, at);
        if let Some(s) = &mut pane.selection {
            s.drag(point);
        }
        self.fetch_history(i);
    }

    pub(super) fn end_selection(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(pane) = self.panes.get_mut(i) else { return };
        pane.selecting = false;
        if pane.selection.as_ref().is_some_and(Selection::is_empty) {
            pane.selection = None;
        }
        #[cfg(any(target_os = "linux", target_os = "freebsd"))]
        if let Some(text) = pane.selected_text() {
            cx.write_to_primary(ClipboardItem::new_string(text));
        }
        #[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
        let _ = cx;
    }

    pub(crate) fn copy(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = self.pane().and_then(|p| p.selected_text()) {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    fn follow(&mut self) {
        if let Some(pane) = self.panes.get_mut(self.focused) {
            pane.follow();
        }
    }

    /// The program gets the wheel when it tracks the mouse. Without, the wheel is arrow keys
    /// on the alternate screen, which has no history, and scrolls the history otherwise.
    pub(super) fn scroll(&mut self, i: usize, e: &ScrollEvent) {
        let Some(pane) = self.panes.get_mut(i) else { return };
        pane.wheel += match e.delta {
            ScrollDelta::Lines(p) => p.y * WHEEL_ROWS,
            ScrollDelta::Pixels(p) => f32::from(p.y) / f32::from(self.metrics.cell.height),
        };
        let rows = pane.wheel.trunc();
        pane.wheel -= rows;
        if rows == 0.0 {
            return;
        }
        let up = rows > 0.0;
        let steps = rows.abs() as u32;
        let modes = pane.screen.modes;
        if modes.mouse && !e.modifiers.shift {
            let (col, row) = pane.cell_at(&self.metrics, e.position);
            let button = if up {
                nerdr_core_protocol::input::MouseButton::WheelUp
            } else {
                nerdr_core_protocol::input::MouseButton::WheelDown
            };
            let events = (0..steps.min(10))
                .map(|_| InputEvent::Mouse(MouseEvent { action: MouseAction::Press, button: Some(button), col, row, mods: Vec::new() }))
                .collect();
            self.send_to(i, events);
        } else if modes.alternate_screen {
            let key = if up { Key::ArrowUp } else { Key::ArrowDown };
            let events = (0..steps.min(10))
                .map(|_| InputEvent::Key(KeyEvent { key, mods: Vec::new(), action: KeyAction::Press, text: None, unshifted: None }))
                .collect();
            self.send_to(i, events);
        } else {
            pane.scroll = if up { pane.scroll.saturating_add(steps) } else { pane.scroll.saturating_sub(steps) }.min(pane.max_scroll());
            self.fetch_history(i);
        }
    }

    /// Asks the core for the rows in view that are not fetched, a screen more on each side
    /// so the wheel does not wait on every step, and for those the selection covers, so
    /// they are there to copy after they have scrolled off the screen.
    pub(super) fn fetch_history(&mut self, i: usize) {
        let Some(pane) = self.panes.get_mut(i).filter(|p| p.attached) else { return };
        let top = pane.screen.top;
        let height = pane.screen.rows.len() as u16;
        let selected = pane.selection.as_ref().map(|s| *s.line_range().start()..*s.line_range().end() + 1);
        let order = match pane.scroll {
            0 => None,
            _ => pane.history.order(pane.shown(), top, height),
        };
        let order = order.or_else(|| selected.and_then(|lines| pane.history.order(lines, top, 0)));
        if let Some((from, count)) = order {
            let id = pane.id.clone();
            self.core.call::<TerminalScrollback>(ScrollbackParams { id: id.to_string(), from, count }, Some(Pending::Scrollback(id)));
        }
    }

    fn typing(&self) -> bool {
        self.task.is_some() || self.picker.is_some() || self.search.is_some()
    }

    /// Cmd+← and Cmd+→ go to the start and end of the line in a field, not to the next card.
    /// Only the arrows: Alt+H and Alt+L on Linux would be typed.
    fn field_takes(&self, k: &gpui::Keystroke, command: Command) -> bool {
        self.typing() && matches!(command, Command::Go(super::Dir::Left | super::Dir::Right)) && matches!(k.key.as_str(), "left" | "right")
    }

    fn run(&mut self, command: Command, held: bool, window: &mut Window, cx: &mut Context<Self>) {
        use crate::popup::Tab;
        let typing = self.typing();
        let card = match command {
            Command::Card(i) => Some(i),
            Command::Paste => {
                let text = cx.read_from_clipboard().and_then(|c| c.text()).unwrap_or_default();
                if let Some(t) = &mut self.task {
                    t.paste(&text);
                } else if let Some(s) = &mut self.search
                    && !text.is_empty()
                {
                    s.paste(&text);
                } else if self.task.is_none() && self.search.is_none() && self.diff().is_none() {
                    self.paste(cx);
                }
                None
            }
            Command::Copy if self.diff().is_none() => {
                self.copy(cx);
                None
            }
            Command::Go(dir) if !typing => {
                self.go(dir, held, window);
                None
            }
            other => {
                match other {
                    Command::Sessions => self.open_tab(Tab::Sessions, window, cx),
                    Command::New => self.open_tab(Tab::New, window, cx),
                    Command::Resume => self.open_tab(Tab::Resume, window, cx),
                    Command::Task => self.open_task(),
                    Command::Shell => self.new_shell(window, cx),
                    Command::Close => self.close_focused(),
                    Command::Diff => self.toggle_diff(window, cx),
                    Command::ToggleList => self.toggle_list(window, cx),
                    Command::Zoom => self.toggle_zoom(),
                    Command::Bigger => self.set_zoom(Some(1.0), window),
                    Command::Smaller => self.set_zoom(Some(-1.0), window),
                    Command::ResetSize => self.set_zoom(None, window),
                    Command::Color => self.toggle_color(),
                    Command::Replies => self.toggle_replies(),
                    Command::Settings => self.toggle_settings(cx),
                    Command::Help => self.toggle_help(),
                    Command::Quit => cx.quit(),
                    Command::Card(_) | Command::Paste | Command::Copy | Command::Go(_) => {}
                }
                None
            }
        };
        if let Some(id) = card.and_then(|i| crate::agents::listed(self).get(i).map(|c| c.id.clone())) {
            self.switch_to(id, window, cx);
        }
    }

    pub(super) fn picker_key(&mut self, k: &gpui::Keystroke, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = &mut self.picker else { return };
        let ctrl = k.modifiers.control;
        let side = picker::ROWS as isize;
        let tast = match (k.key.as_str(), ctrl) {
            ("escape", _) | ("c", true) => FieldKey::Close,
            ("enter", _) => FieldKey::Choose,
            ("pageup", _) => FieldKey::Page(-side),
            ("pagedown", _) => FieldKey::Page(side),
            ("up", _) | ("k" | "p", true) => FieldKey::Up,
            ("down", _) | ("j" | "n", true) => FieldKey::Down,
            _ => {
                if p.field.edit(k) {
                    p.search.set_query(p.field.text());
                }
                return;
            }
        };
        let n = p.search.hit_count();
        match p.field.key(tast, n) {
            Outcome::Close => self.picker = None,
            Outcome::Choose => {
                let i = p.field.selected;
                self.pick(i, window, cx);
            }
            Outcome::Moved => {}
        }
    }

    pub fn commit_text(&mut self, text: &str, cx: &mut Context<Self>) {
        self.marked = None;
        if !text.is_empty() {
            self.follow();
            self.send(vec![InputEvent::Text { text: text.into() }]);
        }
        cx.notify();
    }
}

/// Ghostty's escape: a backslash before each character a shell reads, which keeps the
/// path one word and does not touch a name that needs none.
fn dropped_paths(paths: &[PathBuf]) -> String {
    let escaped = paths.iter().map(|p| {
        let mut out = String::new();
        for c in p.to_string_lossy().chars() {
            if "\\ ()[]{}<>\"'`!#$&;|*?\t".contains(c) {
                out.push('\\');
            }
            out.push(c);
        }
        out
    });
    escaped.collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dropped(paths: &[&str]) -> String {
        dropped_paths(&paths.iter().map(PathBuf::from).collect::<Vec<_>>())
    }

    #[test]
    fn a_plain_path_is_left_as_it_is() {
        assert_eq!(dropped(&["/tmp/Skjermbilde.png"]), "/tmp/Skjermbilde.png");
        assert_eq!(dropped(&["/tmp/blåbær-ø.png"]), "/tmp/blåbær-ø.png");
    }

    #[test]
    fn a_space_gets_a_backslash() {
        assert_eq!(dropped(&["/tmp/Skjermbilde 2026-12-18 kl. 10.00.png"]), r"/tmp/Skjermbilde\ 2026-12-18\ kl.\ 10.00.png");
    }

    #[test]
    fn every_character_a_shell_reads_gets_a_backslash() {
        assert_eq!(dropped(&["\\ ()[]{}<>\"'`!#$&;|*?\t"]), "\\\\\\ \\(\\)\\[\\]\\{\\}\\<\\>\\\"\\'\\`\\!\\#\\$\\&\\;\\|\\*\\?\\\t");
    }

    #[test]
    fn several_paths_are_split_by_a_space() {
        assert_eq!(dropped(&["/tmp/a b.png", "/tmp/c.txt"]), r"/tmp/a\ b.png /tmp/c.txt");
    }

    /// The core refuses the paste then, as `allow_unsafe` is not set.
    #[test]
    fn a_line_break_is_left_in() {
        assert_eq!(dropped(&["/tmp/a\nb"]), "/tmp/a\nb");
    }
}
