//! The settings (Cmd+,), saved as `key=value` lines in `~/.config/nerdr/innstillinger`, so the
//! file can be edited by hand, and deleting it gives the defaults.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use gpui::{Context, Div, Keystroke, MouseButton, MouseDownEvent, SharedString, TextSystem, Window, div, prelude::*};

use crate::popup::{self, Look};
use crate::scale::px;
use crate::shortcuts::{self, Command};
use crate::terminal::TerminalView;

const FILE: &str = "innstillinger";
/// Where the app kept them before they moved to the config folder.
const OLD_FILE: &str = "app-innstillinger";
pub const DEFAULT_FONT_SIZE: f32 = 13.0;
pub const MIN_FONT_SIZE: f32 = 8.0;
pub const MAX_FONT_SIZE: f32 = 32.0;

pub struct Saved(HashMap<String, String>);

impl Saved {
    pub fn load() -> Saved {
        let text = file().and_then(|f| {
            copy_old(&f);
            std::fs::read_to_string(f).ok()
        });
        Saved(parse(&text.unwrap_or_default()))
    }

    /// The screenshot test reads none of the user's settings.
    pub fn defaults() -> Saved {
        Saved(HashMap::new())
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.0.get(key).map(String::as_str)
    }

    /// `NERDR_FONT` wins, since it is set for one start.
    pub fn font(&self) -> Option<String> {
        std::env::var("NERDR_FONT").ok().or_else(|| self.get("font").map(str::to_string))
    }

    pub fn font_size(&self) -> f32 {
        let size = |s: &str| s.parse().ok().filter(|s: &f32| (MIN_FONT_SIZE..=MAX_FONT_SIZE).contains(s));
        std::env::var("NERDR_FONT_SIZE").ok().and_then(|s| size(&s)).or_else(|| self.get("font_size").and_then(size)).unwrap_or(DEFAULT_FONT_SIZE)
    }
}

fn parse(text: &str) -> HashMap<String, String> {
    text.lines()
        .filter_map(|l| {
            let (key, value) = l.split_once('=')?;
            let key = key.trim();
            (!key.is_empty() && !key.starts_with('#')).then(|| (key.to_string(), value.trim().to_string()))
        })
        .collect()
}

pub fn file() -> Option<PathBuf> {
    Some(nerdr_client::dirs::config_dir()?.join(FILE))
}

/// Copied and not moved, so an older build still finds its own.
fn copy_old(new: &Path) {
    let Some(old) = nerdr_client::dirs::data_dir().map(|d| d.join(OLD_FILE)) else { return };
    if !new.exists() && old.exists() {
        let _ = std::fs::create_dir_all(new.parent().unwrap_or(new));
        let _ = std::fs::copy(old, new);
    }
}

/// What `save_settings` writes. A line with another key is kept, so a setting from a newer
/// build is still there after an older one has saved.
const KEYS: [&str; 13] = ["theme", "groups", "look", "colors", "said", "batches", "folded", "updates", "restore", "fullscreen_hint", "skipped", "font", "font_size"];

pub fn save(text: &str) {
    if let Some(file) = file() {
        let old = std::fs::read_to_string(&file).unwrap_or_default();
        let _ = std::fs::create_dir_all(file.parent().unwrap_or(&file));
        let _ = std::fs::write(file, with_unknown(text, &old));
    }
}

fn with_unknown(text: &str, old: &str) -> String {
    let unknown = old.lines().filter(|l| !l.trim().is_empty() && !l.split_once('=').is_some_and(|(k, _)| KEYS.contains(&k.trim())));
    unknown.fold(text.to_string(), |text, line| text + line + "\n")
}

/// The installed fonts with every glyph as wide as the next. Loading each one takes a while,
/// so it is done in the background the first time the panel opens.
fn monospaced(text: &TextSystem) -> Vec<SharedString> {
    let size = gpui::px(13.0);
    let mut names: Vec<String> = text.all_font_names().into_iter().filter(|n| !n.starts_with('.')).collect();
    names.sort_by_key(|n| n.to_lowercase());
    names.dedup();
    names
        .into_iter()
        .filter(|name| {
            let id = text.resolve_font(&gpui::font(name.clone()));
            let width = |c| text.advance(id, size, c).ok().map(|a| a.width);
            // `resolve_font` falls back to another font without saying so.
            text.get_font_for_id(id).is_some_and(|f| f.family.as_ref() == name)
                && width('i').is_some()
                && ['M', 'W', '.'].iter().all(|&c| width(c) == width('i'))
        })
        .map(SharedString::from)
        .collect()
}

#[derive(Default)]
pub struct Panel {
    row: usize,
}

#[derive(Clone, Copy, PartialEq)]
enum Row {
    Font,
    Size,
    Theme,
    Color,
    Replies,
    Groups,
    Batches,
    Updates,
    CheckNow,
    Restore,
}

const ROWS: [Row; 10] =
    [Row::Font, Row::Size, Row::Theme, Row::Color, Row::Replies, Row::Groups, Row::Batches, Row::Updates, Row::CheckNow, Row::Restore];

/// In the order of `ROWS`, so moving up and down goes from one to the next.
const SECTIONS: [(&str, &[Row]); 4] = [
    ("Skrift", &[Row::Font, Row::Size]),
    ("Visning", &[Row::Theme, Row::Color, Row::Replies, Row::Groups, Row::Batches]),
    ("Oppdateringer", &[Row::Updates, Row::CheckNow]),
    ("Oppstart", &[Row::Restore]),
];

impl TerminalView {
    pub fn toggle_settings(&mut self, cx: &mut Context<Self>) {
        if self.settings.take().is_some() {
            return;
        }
        self.picker = None;
        self.task = None;
        self.search = None;
        self.help = None;
        self.settings = Some(Panel::default());
        if self.fonts.is_none() {
            self.fonts = Some(Vec::new());
            let text = cx.text_system().clone();
            cx.spawn(async move |this, cx| {
                let fonts = cx.background_executor().spawn(async move { monospaced(&text) }).await;
                let _ = this.update(cx, |v, cx| {
                    v.fonts = Some(fonts);
                    cx.notify();
                });
            })
            .detach();
        }
    }

    pub fn settings_key(&mut self, k: &Keystroke, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = &mut self.settings else { return };
        let row = ROWS[p.row];
        match k.key.as_str() {
            "escape" => self.settings = None,
            "c" if k.modifiers.control => self.settings = None,
            "up" | "k" => p.row = p.row.saturating_sub(1),
            "down" | "j" => p.row = (p.row + 1).min(ROWS.len() - 1),
            "enter" | "space" if row == Row::CheckNow => self.change(row, 1, window, cx),
            _ if row == Row::CheckNow => {}
            "left" | "h" => self.change(row, -1, window, cx),
            "right" | "l" | "enter" | "space" => self.change(row, 1, window, cx),
            _ => {}
        }
    }

    fn change(&mut self, row: Row, step: i32, window: &mut Window, cx: &mut Context<Self>) {
        match row {
            Row::Font => {
                let Some(fonts) = self.fonts.as_ref().filter(|f| !f.is_empty()) else { return };
                let now = fonts.iter().position(|f| *f == self.metrics.regular.family);
                let i = now.map_or(0, |i| (i as i32 + step).rem_euclid(fonts.len() as i32) as usize);
                let family = fonts[i].clone();
                self.chosen_font = Some(family.to_string());
                self.set_font(family, self.base_size, window);
                self.save_settings();
            }
            Row::Size => {
                let size = (self.base_size + step as f32).clamp(MIN_FONT_SIZE, MAX_FONT_SIZE);
                self.chosen_size = Some(size);
                self.base_size = size;
                crate::diff::set_font_size(size, cx);
                self.set_font(self.metrics.regular.family.clone(), size, window);
                self.save_settings();
            }
            Row::Theme => {
                let themes = crate::theme::THEMES;
                let now = match self.follows_system {
                    true => themes.len(),
                    false => themes.iter().position(|t| std::ptr::eq(*t, self.theme)).unwrap_or(0),
                };
                let next = (now as i32 + step).rem_euclid(themes.len() as i32 + 1) as usize;
                self.follows_system = next == themes.len();
                let theme = themes.get(next).copied().unwrap_or_else(|| crate::theme::of_system(window.appearance()));
                self.set_theme(theme, window, cx);
                self.save_settings();
            }
            Row::Color => self.step_colors(step),
            Row::Replies => self.toggle_replies(),
            Row::Groups => self.toggle_groups(),
            Row::Batches => self.toggle_batches(window, cx),
            Row::Updates => crate::update::set_updates(self, self.updates != Some(true), cx),
            Row::CheckNow => crate::update::check_now(self, cx),
            Row::Restore => {
                self.restore = !self.restore;
                self.save_settings();
            }
        }
    }

    fn value(&self, row: Row) -> SharedString {
        let on = |b: bool| SharedString::from(if b { "På" } else { "Av" });
        match row {
            Row::Font => self.metrics.regular.family.clone(),
            Row::Size => format!("{}", self.base_size).into(),
            Row::Theme if self.follows_system => SharedString::from("System"),
            Row::Theme => SharedString::from(self.theme.label),
            Row::Color if self.colors == 0 => SharedString::from("Av"),
            Row::Color => format!("{}", self.colors).into(),
            Row::Replies => on(self.replies_shown),
            Row::Groups => SharedString::from(if self.by_state { "Venter, jobber, ledige" } else { "Aktive og ferdige" }),
            Row::Batches => on(self.batches),
            Row::Updates => on(self.updates == Some(true)),
            Row::CheckNow => SharedString::from(if matches!(self.update, Some(crate::update::Update::Checking)) {
                "Leter …"
            } else {
                "Se etter oppdateringer"
            }),
            Row::Restore => on(self.restore),
        }
    }
}

fn label(row: Row) -> (&'static str, Option<&'static str>) {
    match row {
        Row::Font => ("Skrift", None),
        Row::Size => ("Skriftstørrelse", None),
        Row::Theme => ("Tema", None),
        Row::Color => ("Farger", Some(shortcuts::label(Command::Color))),
        Row::Replies => ("Siste melding", Some(shortcuts::label(Command::Replies))),
        Row::Groups => ("Grupper", None),
        Row::Batches => ("Kull", None),
        Row::Updates => ("Si fra om nye versjoner", None),
        Row::CheckNow => (concat!("nerdr ", env!("CARGO_PKG_VERSION")), None),
        Row::Restore => ("Åpne sesjoner igjen etter omstart", None),
    }
}

fn index(row: Row) -> usize {
    ROWS.iter().position(|&r| r == row).unwrap_or(0)
}

/// The sections on the left, and the settings of the one with the selected row on the right.
pub fn render(view: &TerminalView, panel: &Panel, cx: &mut Context<TerminalView>) -> Div {
    let theme = view.theme;
    let l = Look::new(theme);
    let current = ROWS[panel.row];
    let section = SECTIONS.iter().position(|(_, rows)| rows.contains(&current)).unwrap_or(0);
    let sections = SECTIONS.iter().enumerate().map(|(s, (name, rows))| {
        let first = index(rows[0]);
        div()
            .mx(px(6.0))
            .px(px(10.0))
            .py(px(7.0))
            .rounded(px(8.0))
            .cursor_pointer()
            .when(s == section, |d| d.bg(l.selected))
            .when(s != section, |d| d.text_color(l.dim))
            .child(*name)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |v, _: &MouseDownEvent, _, cx| {
                    if let Some(p) = &mut v.settings {
                        p.row = first;
                    }
                    cx.notify();
                }),
            )
    });
    let side = div().flex().flex_col().w(px(170.0)).py(px(8.0)).border_r_1().border_color(l.line).children(sections);
    let (name, rows) = SECTIONS[section];
    let rows = rows.iter().map(|&row| {
        let i = index(row);
        let (name, key) = label(row);
        let value = div().child(view.value(row));
        let value = if row == Row::Font { value.font_family(view.metrics.regular.family.clone()) } else { value };
        let button = row == Row::CheckNow;
        div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .mx(px(6.0))
            .px(px(10.0))
            .py(px(8.0))
            .rounded(px(8.0))
            .cursor_pointer()
            .when(i == panel.row, |d| d.bg(l.selected))
            .child(name)
            .children(key.map(|k| div().text_size(px(11.5)).text_color(l.ghost).child(k)))
            .child(div().flex_1())
            .map(|d| {
                if button {
                    d.child(value.px(px(10.0)).py(px(3.0)).rounded(px(6.0)).border_1().border_color(l.ghost))
                } else {
                    d.child(div().text_color(l.ghost).child("‹")).child(value).child(div().text_color(l.ghost).child("›"))
                }
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |v, _: &MouseDownEvent, w, cx| {
                    if let Some(p) = &mut v.settings {
                        p.row = i;
                    }
                    v.change(row, 1, w, cx);
                    cx.notify();
                }),
            )
    });
    let main = div()
        .flex_1()
        .flex()
        .flex_col()
        .py(px(8.0))
        .child(div().px(px(16.0)).pt(px(4.0)).pb(px(8.0)).text_size(px(16.0)).child(name))
        .children(rows);
    let path = file().map(|f| home_as_tilde(&f)).unwrap_or_default();
    let change = if current == Row::CheckNow { l.hint(&["↵"], "Trykk", true) } else { l.hint(&["←", "→"], "Endre", true) };
    let hints = vec![l.hint(&["↑", "↓"], "Velg", false), change, l.hint(&["esc"], "Lukk", false)];
    let panel = l
        .panel(theme)
        .child(div().flex().min_h(px(230.0)).child(side).child(main))
        .child(l.meta(div().child(path), hints));
    popup::overlay(theme, panel, |v| v.settings = None, cx)
}

fn home_as_tilde(path: &Path) -> String {
    match std::env::var_os("HOME").map(PathBuf::from).and_then(|h| path.strip_prefix(h).ok().map(Path::to_path_buf)) {
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::{parse, with_unknown};

    #[test]
    fn keeps_the_lines_it_does_not_write() {
        let old = "look=flat\nrestore=on\nlater=1\n# mine\n";
        assert_eq!(with_unknown("look=color\n", old), "look=color\nlater=1\n# mine\n");
    }

    #[test]
    fn a_value_is_written_once() {
        assert_eq!(with_unknown("colors=60\n", "colors=50\n"), "colors=60\n");
    }

    #[test]
    fn reads_lines_with_and_without_spaces_and_skips_comments() {
        let saved = parse("look=color\n font_size = 15 \n# font=x\nwrong\n");
        assert_eq!(saved.get("look").map(String::as_str), Some("color"));
        assert_eq!(saved.get("font_size").map(String::as_str), Some("15"));
        assert!(!saved.contains_key("# font"));
        assert_eq!(saved.len(), 2);
    }
}
