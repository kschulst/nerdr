//! The settings (Cmd+,), saved as `key=value` lines in `~/.config/nerdr/innstillinger`, so the
//! file can be edited by hand, and deleting it gives the defaults.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use std::time::{Duration, Instant};

use gpui::{AnyElement, ClipboardItem, Stateful, Context, Div, Keystroke, MouseButton, MouseDownEvent, PathPromptOptions, SharedString, TextSystem, Window, div, prelude::*, svg};

use nerdr_client::list::Layout;

use crate::popup::{self, Look};
use crate::scale::px;
use crate::shortcuts::{self, Command};
use crate::terminal::TerminalView;
use crate::theme::hsla;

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

    /// The defaults with `key=value` lines over them.
    pub fn with(text: &str) -> Saved {
        Saved(parse(text))
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.0.get(key).map(String::as_str)
    }

    /// `NERDR_FONT` wins, since it is set for one start.
    pub fn font(&self) -> Option<String> {
        std::env::var("NERDR_FONT").ok().or_else(|| self.get("font").map(str::to_string))
    }

    /// The glow behind the list. Versions before the scale wrote only `look`, so `look=flat`
    /// is still off.
    pub fn colors(&self) -> u8 {
        match (self.get("colors").and_then(|v| v.parse::<u8>().ok()), self.get("look")) {
            (Some(c), _) => c.min(crate::terminal::MAX_COLORS),
            (None, Some("flat")) => 0,
            (None, _) => crate::terminal::DEFAULT_COLORS,
        }
    }

    /// The steps of the front page that are done.
    pub fn asked(&self) -> Vec<String> {
        self.get("asked").unwrap_or_default().split(',').filter(|s| !s.is_empty()).map(str::to_string).collect()
    }

    pub fn tint(&self) -> u8 {
        self.get("tint").and_then(|v| v.parse::<u8>().ok()).map_or(0, |t| t.min(100))
    }

    /// Waiting, working and idle, unless another was chosen. `done` was written by the versions
    /// where active and done was the default, mostly without anyone choosing it, so a choice
    /// of it now is written as `active`.
    pub fn layout(&self) -> Layout {
        match self.get("groups") {
            Some("inbox") => Layout::Inbox,
            Some("active") => Layout::ActiveDone,
            _ => Layout::ByState,
        }
    }

    pub fn inbox_below(&self) -> bool {
        self.get("inbox") == Some("bottom")
    }

    pub fn animations(&self) -> bool {
        self.get("animations") == Some("on")
    }

    pub fn linger(&self) -> bool {
        self.get("linger") != Some("off")
    }

    pub fn batches(&self) -> bool {
        self.get("batches") != Some("off")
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
    nerdr_client::dirs::settings_file()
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
const KEYS: [&str; 21] = ["theme", "glow", "asked", "groups", "look", "colors", "said", "batches", "folded", "updates", "restore", "fullscreen_hint", "links", "image_preview", "skipped", "project_roots", "font", "font_size", "animations", "linger", "inbox"];

pub fn save(text: &str) {
    if let Some(file) = file() {
        let old = std::fs::read_to_string(&file).unwrap_or_default();
        let _ = std::fs::create_dir_all(file.parent().unwrap_or(&file));
        let _ = std::fs::write(file, with_unknown(text, &old));
    }
}

/// One line, for the keys `save` does not write.
pub fn save_value(key: &str, value: &str) {
    if let Some(file) = file() {
        let old = std::fs::read_to_string(&file).unwrap_or_default();
        let kept = old.lines().filter(|l| !l.trim().is_empty() && l.split_once('=').is_none_or(|(k, _)| k.trim() != key));
        let text = kept.fold(String::new(), |text, line| text + line + "\n") + &format!("{key}={value}\n");
        let _ = std::fs::create_dir_all(file.parent().unwrap_or(&file));
        let _ = std::fs::write(file, text);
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
    /// Chosen with the keys. The mouse does what it clicks without choosing, so nothing is
    /// marked until a key is used.
    stop: Option<usize>,
    section: Section,
    /// The fonts are listed instead of the section, with this one chosen.
    fonts: Option<usize>,
    copied: Option<Instant>,
    /// Which of the two buttons on the version row ↵ presses.
    version_button: usize,
    /// The layout under the pointer, which the demo shows instead of the chosen one.
    hovered_layout: Option<Layout>,
    demo_started: Option<Instant>,
    demo_motion: crate::glide::Shared,
    /// Redraws the demo when it goes to the next step, while the list section is open.
    demo_clock: Option<gpui::Task<()>>,
}

#[derive(Clone, Copy, PartialEq, Default)]
enum Section {
    #[default]
    General,
    Look,
    List,
    ClaudeCode,
}

const SECTIONS: [(Section, &str, &str); 4] = [
    (Section::General, "settings.svg", "Generelt"),
    (Section::Look, "appearance.svg", "Utseende"),
    (Section::List, "list.svg", "Agentliste"),
    (Section::ClaudeCode, "claude.svg", "Claude Code"),
];

/// What the arrow keys move between.
#[derive(Clone, Copy, PartialEq)]
enum Row {
    Restore,
    FullscreenHint,
    Updates,
    Version,
    Theme,
    Font,
    Size,
    Glow,
    Glows,
    Groups,
    Animations,
    Linger,
    Placement,
    Batches,
    Replies,
    Links,
    ImagePreview,
    Root(usize),
    AddRoot,
}

impl Row {
    fn section(self) -> Section {
        match self {
            Row::Restore | Row::FullscreenHint | Row::Updates | Row::Version => Section::General,
            Row::Theme | Row::Font | Row::Size | Row::Glow | Row::Glows => Section::Look,
            Row::Groups | Row::Animations | Row::Linger | Row::Placement | Row::Batches | Row::Replies => Section::List,
            Row::Links | Row::ImagePreview | Row::Root(_) | Row::AddRoot => Section::ClaudeCode,
        }
    }
}

const LAYOUTS: [Layout; 3] = [Layout::ByState, Layout::Inbox, Layout::ActiveDone];

/// In the order of `LAYOUTS`. The last is whether it is marked new.
const GROUPS: [(&str, &str, bool); 3] = [
    ("Tilstand", "Venter, jobber og ledige.", false),
    ("Innboks", "Det som venter på deg øverst, og resten etter siste endring.", true),
    ("Aktivitet", "Aktive og ferdige.", false),
];

const STRENGTHS: [u8; 4] = [0, crate::terminal::DEFAULT_COLORS, 100, crate::terminal::MAX_COLORS];
const COPIED_FOR: Duration = Duration::from_millis(1500);
/// How many fonts the list shows around the chosen one.
const FONTS_SHOWN: usize = 11;

impl TerminalView {
    fn stops(&self) -> Vec<Row> {
        let mut rows = vec![Row::Restore, Row::FullscreenHint, Row::Updates, Row::Version, Row::Theme, Row::Font, Row::Size, Row::Glows, Row::Glow, Row::Groups, Row::Animations, Row::Linger, Row::Placement, Row::Batches, Row::Replies, Row::Links, Row::ImagePreview];
        rows.retain(|r| self.layout == Layout::Inbox || *r != Row::Placement);
        rows.extend((0..self.roots_shown().len()).map(Row::Root));
        rows.push(Row::AddRoot);
        rows
    }

    /// The folders from the settings, or from `NERDR_MAPPER` and the home folder until they
    /// are changed here.
    fn roots_shown(&self) -> Vec<String> {
        match &self.project_roots {
            Some(roots) => roots.clone(),
            None => match crate::shell_env::var_now(nerdr_client::search::ROOTS_VARIABLE).filter(|v| !v.trim().is_empty()) {
                Some(v) => v.split(':').map(str::trim).filter(|s| !s.is_empty()).map(str::to_string).collect(),
                None => vec!["~".into()],
            },
        }
    }

    pub fn toggle_settings(&mut self, cx: &mut Context<Self>) {
        if self.settings.take().is_some() {
            return;
        }
        self.picker = None;
        self.task = None;
        self.search = None;
        self.help = None;
        self.news = None;
        self.settings = Some(Panel { demo_started: Some(Instant::now()), ..Panel::default() });
        let clock = cx.spawn(async move |this, cx| loop {
            let left = this.update(cx, |v, cx| {
                let p = v.settings.as_ref()?;
                if p.section == Section::List {
                    cx.notify();
                }
                Some(crate::layout_demo::step_at(p.demo_started?.elapsed()).1)
            });
            match left {
                Ok(Some(left)) => cx.background_executor().timer(left + Duration::from_millis(5)).await,
                _ => break,
            }
        });
        if let Some(p) = &mut self.settings {
            p.demo_clock = Some(clock);
        }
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
        let stops = self.stops();
        let Some(p) = &mut self.settings else { return };
        if let Some(chosen) = p.fonts {
            let count = self.fonts.as_ref().map_or(0, Vec::len);
            match k.key.as_str() {
                "escape" => p.fonts = None,
                "up" | "k" => p.fonts = Some(chosen.saturating_sub(1)),
                "down" | "j" => p.fonts = Some((chosen + 1).min(count.saturating_sub(1))),
                "enter" | "space" => self.pick_font(chosen, window),
                _ => {}
            }
            return;
        }
        let in_section = |s: Section| stops.iter().enumerate().filter(move |(_, r)| r.section() == s).map(|(i, _)| i);
        let up = matches!((k.key.as_str(), k.modifiers.control), ("up" | "k", _) | ("p", true));
        let down = matches!((k.key.as_str(), k.modifiers.control), ("down" | "j", _) | ("n", true));
        let moved = match p.stop {
            None if up => in_section(p.section).next_back(),
            None if down => in_section(p.section).next(),
            Some(i) if up => Some(i.saturating_sub(1)),
            Some(i) if down => Some((i + 1).min(stops.len() - 1)),
            _ => None,
        };
        if let Some(i) = moved {
            p.stop = Some(i);
            p.section = stops[i].section();
            return;
        }
        if k.key == "escape" || (k.key == "c" && k.modifiers.control) {
            self.settings = None;
            return;
        }
        let Some(row) = p.stop.and_then(|i| stops.get(i).copied()) else { return };
        match k.key.as_str() {
            "backspace" | "delete" => {
                if let Row::Root(i) = row {
                    self.remove_root(i);
                }
            }
            "enter" | "space" => self.press(row, window, cx),
            "left" | "h" => self.change(row, -1, window, cx),
            "right" | "l" => self.change(row, 1, window, cx),
            _ => {}
        }
    }

    /// Enter, or a click on the row: what a button does, a switch turned, or the font list.
    fn press(&mut self, row: Row, window: &mut Window, cx: &mut Context<Self>) {
        match row {
            Row::Font => self.open_fonts(),
            Row::Version => {
                let button = self.settings.as_ref().map_or(0, |p| p.version_button);
                self.press_version(button, cx);
            }
            Row::AddRoot => self.add_root(cx),
            Row::Root(_) => {}
            _ => self.change(row, 1, window, cx),
        }
    }

    fn change(&mut self, row: Row, step: i32, window: &mut Window, cx: &mut Context<Self>) {
        match row {
            Row::Font => {
                let Some(fonts) = self.fonts.as_ref().filter(|f| !f.is_empty()) else { return };
                let now = fonts.iter().position(|f| *f == self.metrics.regular.family);
                let i = now.map_or(0, |i| (i as i32 + step).rem_euclid(fonts.len() as i32) as usize);
                self.pick_font(i, window);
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
                let next = (self.theme_index() as i32 + step).clamp(0, 2) as usize;
                self.choose_theme(next, window, cx);
            }
            Row::Glow => {
                let next = (glow_index(self.colors) as i32 + step).clamp(0, STRENGTHS.len() as i32 - 1) as usize;
                self.choose_glow(next);
            }
            Row::Glows => {
                let last = crate::theme::GLOWS.len() as i32 - 1;
                let next = (self.glows_index().map_or(-1, |i| i as i32) + step).clamp(0, last) as usize;
                self.choose_glows(next);
            }
            Row::Groups => {
                let next = (layout_index(self.layout) as i32 + step).clamp(0, GROUPS.len() as i32 - 1) as usize;
                self.choose_layout(LAYOUTS[next]);
            }
            Row::Replies => self.toggle_replies(),
            Row::Animations => {
                self.animations = !self.animations;
                self.save_settings();
            }
            Row::Linger => {
                self.linger = !self.linger;
                self.save_settings();
            }
            Row::Placement => self.set_inbox_below(!self.inbox_below),
            Row::Batches => self.toggle_batches(window, cx),
            Row::Updates => crate::update::set_updates(self, self.updates != Some(true), cx),
            Row::Restore => {
                self.restore = !self.restore;
                self.save_settings();
            }
            Row::FullscreenHint => {
                self.fullscreen_hint = !self.fullscreen_hint;
                self.save_settings();
            }
            Row::Links => {
                self.claude_links = !self.claude_links;
                self.save_settings();
            }
            Row::ImagePreview => {
                self.image_preview = !self.image_preview;
                self.preview = None;
                self.save_settings();
            }
            Row::Version => {
                if let Some(p) = &mut self.settings {
                    p.version_button = usize::from(step > 0);
                }
            }
            Row::Root(_) | Row::AddRoot => {}
        }
    }

    fn press_version(&mut self, button: usize, cx: &mut Context<Self>) {
        match button {
            0 => self.open_history(cx),
            _ => crate::update::check_now(self, cx),
        }
    }

    /// Mørk, Lys and then System, as the segment shows them.
    pub(crate) fn theme_index(&self) -> usize {
        match self.follows_system {
            true => 2,
            false => crate::theme::THEMES.iter().position(|t| std::ptr::eq(*t, self.theme)).unwrap_or(0),
        }
    }

    pub(crate) fn choose_theme(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.follows_system = i == 2;
        let theme = crate::theme::THEMES.get(i).copied().unwrap_or_else(|| crate::theme::of_system(window.appearance()));
        self.set_theme(theme, window, cx);
        self.save_settings();
    }

    /// None for colors written in the settings file.
    pub(crate) fn glows_index(&self) -> Option<usize> {
        match &self.glow {
            None => Some(0),
            Some(name) => crate::theme::GLOWS.iter().position(|g| g.name == name),
        }
    }

    pub(crate) fn choose_glows(&mut self, i: usize) {
        self.glow = crate::theme::GLOWS.get(i).map(|g| g.name.to_string());
        self.save_settings();
    }

    fn choose_glow(&mut self, i: usize) {
        self.colors = STRENGTHS[i];
        if self.colors > 0 {
            self.colors_on = self.colors;
        }
        self.save_settings();
    }

    fn open_fonts(&mut self) {
        let Some(fonts) = self.fonts.as_ref().filter(|f| !f.is_empty()) else { return };
        let now = fonts.iter().position(|f| *f == self.metrics.regular.family).unwrap_or(0);
        if let Some(p) = &mut self.settings {
            p.fonts = Some(now);
        }
    }

    fn pick_font(&mut self, i: usize, window: &mut Window) {
        let Some(family) = self.fonts.as_ref().and_then(|f| f.get(i)).cloned() else { return };
        self.chosen_font = Some(family.to_string());
        self.set_font(family, self.base_size, window);
        self.save_settings();
        if let Some(p) = &mut self.settings {
            p.fonts = None;
        }
    }

    fn remove_root(&mut self, i: usize) {
        let mut roots = self.roots_shown();
        if i < roots.len() {
            roots.remove(i);
            self.project_roots = Some(roots);
            self.save_settings();
        }
    }

    fn add_root(&mut self, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Legg til".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = chosen.await else { return };
            let _ = this.update(cx, |v, cx| {
                let mut roots = v.roots_shown();
                for path in paths {
                    let path = home_as_tilde(&path);
                    if !roots.contains(&path) {
                        roots.push(path);
                    }
                }
                v.project_roots = Some(roots);
                v.save_settings();
                cx.notify();
            });
        })
        .detach();
    }

    fn copy_path(&mut self, cx: &mut Context<Self>) {
        let Some(path) = file() else { return };
        cx.write_to_clipboard(ClipboardItem::new_string(path.display().to_string()));
        if let Some(p) = &mut self.settings {
            p.copied = Some(Instant::now());
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(COPIED_FOR).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
    }

    fn set_inbox_below(&mut self, below: bool) {
        self.inbox_below = below;
        self.save_settings();
    }

    /// Changed from what a deleted file gives.
    fn changed(&self, row: Row) -> bool {
        match row {
            Row::Theme => self.theme_index() != 0,
            Row::Font => self.chosen_font.is_some(),
            Row::Size => self.base_size != DEFAULT_FONT_SIZE,
            Row::Glow => self.colors != crate::terminal::DEFAULT_COLORS,
            Row::Glows => self.glows_index() != Some(0),
            Row::Groups => self.layout != Layout::ByState,
            Row::Animations => self.animations,
            Row::Linger => !self.linger,
            Row::Placement => self.inbox_below,
            Row::Batches => !self.batches,
            Row::Replies => self.replies_shown,
            Row::Restore => self.restore,
            Row::FullscreenHint => !self.fullscreen_hint,
            Row::Links => !self.claude_links,
            Row::ImagePreview => !self.image_preview,
            Row::Updates => self.updates == Some(true),
            Row::Version | Row::Root(_) | Row::AddRoot => false,
        }
    }
}

fn glow_index(colors: u8) -> usize {
    match colors {
        0 => 0,
        c => (1..STRENGTHS.len()).min_by_key(|&i| STRENGTHS[i].abs_diff(c)).unwrap_or(1),
    }
}

/// What a row shows to the right of its name.
enum Control {
    Switch(bool),
    Segment(&'static [&'static str], usize),
    /// The pairs of glows, and which is chosen if one of them is.
    Swatches(Option<usize>),
    /// Under the name instead of to the right, since each option has a line of its own.
    Choices(&'static [(&'static str, &'static str, bool)], usize),
    Stepper(String),
    Menu(SharedString),
    Buttons([&'static str; 2]),
    Remove,
    None,
}

/// The name and the line under it.
fn texts(view: &TerminalView, row: Row) -> (SharedString, Option<&'static str>, Option<&'static str>) {
    let key = |c| Some(shortcuts::label(c));
    let (name, desc, key): (SharedString, _, _) = match row {
        Row::Restore => ("Gjenopprett sesjoner".into(), Some("Åpner sesjonene som kjørte, når maskinen har startet på nytt."), None),
        Row::FullscreenHint => ("Fullscreen-hint".into(), Some("Viser en linje under terminalen når Claude Code ikke er i fullscreen."), None),
        Row::Updates => ("Si fra om nye versjoner".into(), Some("Sjekker én gang i timen. nerdr sender ingenting annet."), None),
        Row::Version => (concat!("nerdr ", env!("CARGO_PKG_VERSION")).into(), None, None),
        Row::Theme => ("Tema".into(), Some("System følger utseendet i operativsystemet."), None),
        Row::Font => ("Skrift".into(), Some("Brukes i terminalen. Bare skrifter med like brede tegn vises."), None),
        Row::Size => ("Størrelse".into(), Some("Tastene for større og mindre skrift endrer den også."), None),
        Row::Glow => ("Bakgrunnslys".into(), Some("Hvor sterkt lyset bak agentlista er."), key(Command::Color)),
        Row::Glows => (
            "Farger".into(),
            Some(view.glows_index().and_then(|i| crate::theme::GLOWS.get(i)).map_or("Fra innstillingsfila.", |g| g.label)),
            None,
        ),
        Row::Groups => ("Inndeling".into(), None, None),
        Row::Animations => ("Animasjoner".into(), Some("Bevegelse på kortene når de bytter plass."), None),
        Row::Linger => ("Forsinkelse".into(), Some("Kortet du går ut av, flytter seg først 0,2 s etter at du er på det neste."), None),
        Row::Placement => ("Plassering".into(), Some("Hvor innboksen står i agentlista."), None),
        Row::Batches => ("Samle startede agenter".into(), Some("Claude-er som en annen Claude har startet, legges under den."), None),
        Row::Replies => ("Siste svar".into(), Some("Viser det siste Claude svarte, under tittelen."), key(Command::Replies)),
        Row::Links => ("Klikkbare lenker".into(), Some("Claude-ene nerdr starter, lager lenker til bilder og filer. Gjelder nye Claude-er."), None),
        Row::ImagePreview => ("Forhåndsvis bilder".into(), Some("Viser bildet når musa står over en lenke til det."), None),
        Row::Root(i) => (view.roots_shown().get(i).cloned().unwrap_or_default().into(), None, None),
        Row::AddRoot => ("+ Legg til mappe …".into(), None, None),
    };
    (name, desc, key)
}

fn control(view: &TerminalView, row: Row) -> Control {
    match row {
        Row::Restore => Control::Switch(view.restore),
        Row::FullscreenHint => Control::Switch(view.fullscreen_hint),
        Row::Updates => Control::Switch(view.updates == Some(true)),
        Row::Version => Control::Buttons([
            "Versjonsnotater",
            if matches!(view.update, Some(crate::update::Update::Checking)) { "Leter …" } else { "Se etter oppdateringer" },
        ]),
        Row::Theme => Control::Segment(&["Mørk", "Lys", "System"], view.theme_index()),
        Row::Font => Control::Menu(view.metrics.regular.family.clone()),
        Row::Size => Control::Stepper(format!("{}", view.base_size)),
        Row::Glow => Control::Segment(&["Av", "Svake", "Sterke", "Kraftige"], glow_index(view.colors)),
        Row::Glows => Control::Swatches(view.glows_index()),
        Row::Groups => Control::Choices(&GROUPS, layout_index(view.layout)),
        Row::Animations => Control::Switch(view.animations),
        Row::Linger => Control::Switch(view.linger),
        Row::Placement => Control::Segment(&["Øverst", "Nederst"], usize::from(view.inbox_below)),
        Row::Batches => Control::Switch(view.batches),
        Row::Replies => Control::Switch(view.replies_shown),
        Row::Links => Control::Switch(view.claude_links),
        Row::ImagePreview => Control::Switch(view.image_preview),
        Row::Root(_) => Control::Remove,
        Row::AddRoot => Control::None,
    }
}

/// An option clicked in a segment or among the choices.
fn choose(v: &mut TerminalView, row: Row, i: usize, window: &mut Window, cx: &mut Context<TerminalView>) {
    clicked(v, row.section());
    match row {
        Row::Theme => v.choose_theme(i, window, cx),
        Row::Glow => v.choose_glow(i),
        Row::Glows => v.choose_glows(i),
        Row::Groups => v.choose_layout(LAYOUTS[i]),
        Row::Placement => v.set_inbox_below(i == 1),
        _ => {}
    }
    cx.stop_propagation();
    cx.notify();
}

fn layout_index(layout: Layout) -> usize {
    LAYOUTS.iter().position(|l| *l == layout).unwrap_or(0)
}

/// A click: the keys start again from nothing, in the section of what was clicked.
fn clicked(v: &mut TerminalView, section: Section) {
    if let Some(p) = &mut v.settings {
        p.stop = None;
        p.section = section;
        p.fonts = None;
    }
}

fn switch(l: &Look, on: bool, knob_on: gpui::Hsla) -> Div {
    let knob = div().absolute().top(px(2.0)).size(px(14.0)).rounded_full().bg(if on { knob_on } else { l.dim });
    div()
        .relative()
        .flex_none()
        .w(px(30.0))
        .h(px(18.0))
        .rounded_full()
        .bg(if on { l.accent } else { l.faint })
        .child(if on { knob.right(px(2.0)) } else { knob.left(px(2.0)) })
}

fn render_control(view: &TerminalView, l: &Look, row: Row, selected: bool, cx: &mut Context<TerminalView>) -> Option<Div> {
    let segment = |options: &'static [&'static str], on: usize, cx: &mut Context<TerminalView>| {
        let parts = options.iter().enumerate().map(|(i, name)| {
            div()
                .px(px(10.0))
                .py(px(2.0))
                .rounded(px(5.0))
                .cursor_pointer()
                .when(i == on, |d| d.bg(l.selected).text_color(l.fg))
                .when(i != on, |d| d.text_color(l.dim))
                .child(*name)
                .on_mouse_down(MouseButton::Left, cx.listener(move |v, _: &MouseDownEvent, w, cx| choose(v, row, i, w, cx)))
        });
        div().flex().flex_none().p(px(2.0)).rounded(px(7.0)).bg(l.key_bg()).text_size(px(12.0)).children(parts.collect::<Vec<_>>())
    };
    let step = |label: &'static str, by: i32, cx: &mut Context<TerminalView>| {
        div().px(px(9.0)).text_color(l.dim).cursor_pointer().child(label).on_mouse_down(
            MouseButton::Left,
            cx.listener(move |v, _: &MouseDownEvent, w, cx| {
                clicked(v, row.section());
                v.change(row, by, w, cx);
                cx.stop_propagation();
                cx.notify();
            }),
        )
    };
    let bordered = |d: Div| d.flex().flex_none().items_center().rounded(px(6.0)).border_1().border_color(l.faint);
    Some(match control(view, row) {
        Control::Switch(on) => switch(l, on, hsla(view.theme.lift)),
        Control::Segment(options, on) => segment(options, on, cx),
        Control::Choices(..) => return None,
        Control::Swatches(on) => {
            let dots = crate::theme::GLOWS.iter().enumerate().map(|(i, g)| {
                div()
                    .size(px(20.0))
                    .p(px(2.0))
                    .rounded_full()
                    .border_1()
                    .border_color(if on == Some(i) { l.accent } else { gpui::transparent_black() })
                    .cursor_pointer()
                    .child(div().size_full().rounded_full().bg(gpui::linear_gradient(
                        135.0,
                        gpui::linear_color_stop(hsla(g.colors[0]), 0.5),
                        gpui::linear_color_stop(hsla(g.colors[1]), 0.5),
                    )))
                    .on_mouse_down(MouseButton::Left, cx.listener(move |v, _: &MouseDownEvent, w, cx| choose(v, row, i, w, cx)))
            });
            div().flex().flex_none().gap(px(2.0)).children(dots.collect::<Vec<_>>())
        }
        Control::Stepper(value) => bordered(div())
            .text_size(px(12.0))
            .child(step("−", -1, cx))
            .child(div().px(px(4.0)).child(value))
            .child(step("+", 1, cx)),
        Control::Menu(font) => bordered(div())
            .gap(px(6.0))
            .px(px(10.0))
            .py(px(2.0))
            .child(div().font_family(font.clone()).child(font))
            .child(div().text_color(l.ghost).child("▾")),
        Control::Buttons(labels) => {
            let marked = view.settings.as_ref().and_then(|p| p.stop.map(|_| p.version_button));
            let selected = selected.then_some(marked).flatten();
            let buttons = labels.into_iter().enumerate().map(|(i, label)| {
                let fg = l.fg;
                bordered(div())
                    .id(("version-button", i))
                    .px(px(10.0))
                    .py(px(2.0))
                    .text_size(px(12.0))
                    .cursor_pointer()
                    .hover(move |d| d.text_color(fg))
                    .when(selected == Some(i), |d| d.bg(l.key_bg()).border_color(l.dim))
                    .child(label)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |v, _: &MouseDownEvent, _, cx| {
                            clicked(v, row.section());
                            v.press_version(i, cx);
                            cx.stop_propagation();
                            cx.notify();
                        }),
                    )
            });
            div().flex().flex_none().gap(px(8.0)).children(buttons.collect::<Vec<_>>())
        }
        Control::Remove => div().px(px(4.0)).text_color(l.ghost).cursor_pointer().child("×").on_mouse_down(
            MouseButton::Left,
            cx.listener(move |v, _: &MouseDownEvent, _, cx| {
                if let Row::Root(i) = row {
                    v.remove_root(i);
                }
                cx.stop_propagation();
                cx.notify();
            }),
        ),
        Control::None => return None,
    })
}

/// One line per option, indented under the name. Only the chosen one is marked when the row
/// is, so the whole list does not turn grey.
fn render_choices(l: &Look, row: Row, options: &'static [(&'static str, &'static str, bool)], on: usize, selected: bool, hover: gpui::Hsla, cx: &mut Context<TerminalView>) -> Div {
    let options = options.iter().enumerate().map(|(i, &(name, desc, new))| {
        let chosen = i == on;
        let radio = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(14.0))
            .rounded_full()
            .border_1()
            .border_color(if chosen { l.accent } else { l.dim })
            .when(chosen, |d| d.child(div().size(px(6.0)).rounded_full().bg(l.accent)));
        let marked = chosen && selected;
        let name_line = div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(div().flex_none().child(name))
            .when(new, |d| d.child(div().flex_none().px(px(5.0)).rounded(px(4.0)).bg(l.accent.opacity(0.15)).text_color(l.accent).text_size(px(10.5)).child("Ny")));
        div()
            .id(("settings-choice", i))
            .flex()
            .items_start()
            .gap(px(9.0))
            .px(px(8.0))
            .py(px(5.0))
            .rounded(px(6.0))
            .cursor_pointer()
            .when(marked, |d| d.bg(l.selected))
            .when(!marked, |d| d.hover(|d| d.bg(hover)))
            .child(radio.mt(px(3.0)))
            .child(
                div().flex_1().min_w_0().flex().flex_col().child(name_line).child(div().text_size(px(11.5)).line_height(px(16.0)).text_color(l.dim).child(desc)),
            )
            .on_mouse_down(MouseButton::Left, cx.listener(move |v, _: &MouseDownEvent, w, cx| choose(v, row, i, w, cx)))
            .when(row == Row::Groups, |d| {
                d.on_hover(cx.listener(move |v, hovered: &bool, _, cx| {
                    if let Some(p) = &mut v.settings {
                        if *hovered {
                            p.hovered_layout = Some(LAYOUTS[i]);
                        } else if p.hovered_layout == Some(LAYOUTS[i]) {
                            p.hovered_layout = None;
                        }
                    }
                    cx.notify();
                }))
            })
    });
    div().flex().flex_col().gap(px(1.0)).ml(px(4.0)).children(options.collect::<Vec<_>>())
}

fn heading(l: &Look, text: &str) -> Div {
    div().px(px(16.0)).pt(px(14.0)).pb(px(2.0)).text_size(px(11.0)).text_color(l.ghost).child(text.to_uppercase())
}

fn render_row(view: &TerminalView, l: &Look, row: Row, stop: usize, selected: bool, cx: &mut Context<TerminalView>) -> Stateful<Div> {
    let hover = hsla(view.theme.ink(view.theme.raised, 0.07));
    let (name, desc, key) = texts(view, row);
    let folder = matches!(row, Row::Root(_));
    let below = matches!(control(view, row), Control::Choices(..));
    let name_line = div()
        .flex()
        .items_center()
        .gap(px(6.0))
        .when(folder, |d| d.font_family(view.metrics.regular.family.clone()).text_size(px(12.5)))
        .when(row == Row::AddRoot, |d| d.text_color(l.dim))
        .child(name)
        .children(key.map(|k| l.key(k)))
        .children(view.changed(row).then(|| div().size(px(5.0)).rounded_full().bg(l.accent)));
    let texts = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .child(name_line)
        .children(desc.map(|d| div().text_size(px(11.5)).line_height(px(16.0)).text_color(l.dim).child(d)));
    div()
        .id(("settings-row", stop))
        .flex()
        .when(below, |d| d.flex_col().gap(px(4.0)))
        .when(!below, |d| d.items_center().gap(px(12.0)))
        .mx(px(6.0))
        .px(px(10.0))
        .py(px(if folder { 5.0 } else { 7.0 }))
        .rounded(px(8.0))
        .cursor_pointer()
        .when(folder, |d| d.mx(px(16.0)).border_1().border_color(l.line).mb(px(4.0)))
        .when(selected && !below, |d| d.bg(l.selected))
        .when(!selected && !below, |d| d.hover(|d| d.bg(hover)))
        .child(texts)
        .children(render_control(view, l, row, selected, cx))
        .children(match control(view, row) {
            Control::Choices(options, on) => {
                let choices = render_choices(l, row, options, on, selected, hover, cx);
                Some(match (row, view.settings.as_ref()) {
                    (Row::Groups, Some(p)) => div().flex().items_start().gap(px(18.0)).child(choices.flex_1().min_w_0()).child(crate::layout_demo::render(
                        p.hovered_layout.unwrap_or(view.layout),
                        p.demo_started.unwrap_or_else(Instant::now),
                        &p.demo_motion,
                        view.theme,
                    )),
                    _ => choices,
                })
            }
            _ => None,
        })
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |v, _: &MouseDownEvent, w, cx| {
                clicked(v, row.section());
                v.press(row, w, cx);
                cx.notify();
            }),
        )
}

fn render_fonts(view: &TerminalView, l: &Look, chosen: usize, cx: &mut Context<TerminalView>) -> Vec<Div> {
    let fonts = view.fonts.clone().unwrap_or_default();
    let first = chosen.saturating_sub(FONTS_SHOWN / 2).min(fonts.len().saturating_sub(FONTS_SHOWN));
    let rows = fonts.into_iter().enumerate().skip(first).take(FONTS_SHOWN).map(|(i, font)| {
        div()
            .mx(px(6.0))
            .px(px(10.0))
            .py(px(4.0))
            .rounded(px(8.0))
            .cursor_pointer()
            .font_family(font.clone())
            .when(i == chosen, |d| d.bg(l.selected))
            .when(font == view.metrics.regular.family, |d| d.text_color(l.accent))
            .child(font)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |v, _: &MouseDownEvent, w, cx| {
                    v.pick_font(i, w);
                    cx.notify();
                }),
            )
    });
    rows.collect()
}

/// The sections on the left, and the settings of the one with the chosen row on the right.
pub fn render(view: &TerminalView, panel: &Panel, scale: f32, cx: &mut Context<TerminalView>) -> Div {
    let theme = view.theme;
    let l = Look::new(theme);
    let stops = view.stops();
    let current = panel.stop.and_then(|i| stops.get(i).copied());
    let section = panel.section;
    let hover = hsla(theme.ink(theme.raised, 0.07));
    let sections = SECTIONS.iter().enumerate().map(|(i, &(s, icon, name))| {
        let on = s == section;
        div()
            .id(("settings-section", i))
            .flex()
            .items_center()
            .gap(px(10.0))
            .mx(px(6.0))
            .px(px(10.0))
            .py(px(5.0))
            .rounded(px(8.0))
            .cursor_pointer()
            .when(on, |d| d.bg(l.selected))
            .when(!on, |d| d.hover(|d| d.bg(hover)))
            .child(svg().path(icon).flex_none().size(px(16.0)).text_color(if on { l.fg } else { l.dim }))
            .child(name)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |v, _: &MouseDownEvent, _, cx| {
                    clicked(v, s);
                    cx.notify();
                }),
            )
    });
    let side = div().flex().flex_col().flex_none().w(px(170.0)).py(px(8.0)).border_r_1().border_color(l.line).children(sections.collect::<Vec<_>>());
    let title = SECTIONS.iter().find(|(s, ..)| *s == section).map_or("", |(_, _, n)| n);
    let mut body: Vec<AnyElement> = Vec::new();
    if let Some(chosen) = panel.fonts {
        body.push(heading(&l, "Skrift").into_any_element());
        body.extend(render_fonts(view, &l, chosen, cx).into_iter().map(IntoElement::into_any_element));
    } else {
        for (stop, &row) in stops.iter().enumerate().filter(|(_, r)| r.section() == section) {
            match row {
                Row::Updates => body.push(heading(&l, "Oppdateringer").into_any_element()),
                Row::Font => body.push(heading(&l, "Skrift").into_any_element()),
                Row::Root(0) | Row::AddRoot if !matches!(stops.get(stop.wrapping_sub(1)), Some(Row::Root(_))) => body.push(
                    div()
                        .px(px(16.0))
                        .pt(px(4.0))
                        .pb(px(8.0))
                        .flex()
                        .flex_col()
                        .child("Let etter prosjekter i")
                        .child(div().text_size(px(11.5)).text_color(l.dim).child("Når du starter en ny Claude, viser velgeren repoene under disse mappene."))
                        .into_any_element(),
                ),
                _ => {}
            }
            body.push(render_row(view, &l, row, stop, Some(stop) == panel.stop, cx).into_any_element());
        }
        if section == Section::List {
            body.push(heading(&l, "Tilstander").into_any_element());
            body.push(crate::marks::legend(view, &l, scale).into_any_element());
        }
    }
    let main = div()
        .id("settings-section")
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .h(px(400.0))
        .overflow_y_scroll()
        .py(px(8.0))
        .child(div().px(px(16.0)).pt(px(4.0)).pb(px(6.0)).text_size(px(16.0)).child(title))
        .children(body);
    let copied = panel.copied.is_some_and(|t| t.elapsed() < COPIED_FOR);
    let path = div()
        .id("settings-path")
        .px(px(5.0))
        .ml(px(-5.0))
        .rounded(px(5.0))
        .cursor_pointer()
        .hover(|d| d.bg(l.selected).text_color(l.fg))
        .child(if copied { "✓ Kopiert".to_string() } else { file().map(|f| home_as_tilde(&f)).unwrap_or_default() })
        .when(copied, |d| d.text_color(hsla(theme.ansi[2])))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|v, _: &MouseDownEvent, _, cx| {
                v.copy_path(cx);
                cx.stop_propagation();
                cx.notify();
            }),
        );
    let change = match (panel.fonts, current) {
        (Some(_), _) => Some(l.hint(&["↵"], "Velg", true)),
        (None, Some(Row::Font | Row::Version | Row::AddRoot)) => Some(l.hint(&["↵"], "Åpne", true)),
        (None, Some(Row::Root(_))) => Some(l.hint(&["⌫"], "Fjern", true)),
        (None, None) => None,
        (None, Some(_)) => Some(l.hint(&["←", "→"], "Endre", true)),
    };
    let buttons = (panel.fonts.is_none() && current == Some(Row::Version)).then(|| l.hint(&["←", "→"], "Knapp", false));
    let hints = [Some(l.hint(&["↑", "↓"], "Velg", false)), buttons, change, Some(l.hint(&["esc"], "Lukk", false))].into_iter().flatten().collect();
    let panel = l.panel(theme).w(px(WIDTH)).child(div().flex().child(side).child(main)).child(l.meta(path, hints));
    popup::overlay_dimmed(theme, panel, |v| v.settings = None, DIM, cx)
}

const WIDTH: f32 = 700.0;
/// Light, so the list and the terminal show what a change does.
const DIM: f32 = 0.15;

fn home_as_tilde(path: &Path) -> String {
    match std::env::var_os("HOME").map(PathBuf::from).and_then(|h| path.strip_prefix(h).ok().map(Path::to_path_buf)) {
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use nerdr_client::list::Layout;

    use super::{Saved, parse, with_unknown};

    #[test]
    fn a_new_file_has_the_glow_the_states_and_the_batches() {
        let new = Saved(parse(""));
        assert_eq!(new.colors(), crate::terminal::DEFAULT_COLORS);
        assert_eq!(new.layout(), Layout::ByState);
        assert!(new.batches());
        assert!(new.linger());
        assert!(!new.animations());
    }

    #[test]
    fn what_was_chosen_before_is_kept() {
        let old = Saved(parse("look=flat\ngroups=done\nbatches=off\n"));
        assert_eq!(old.colors(), 0);
        assert_eq!(old.layout(), Layout::ByState);
        assert_eq!(Saved(parse("groups=inbox\n")).layout(), Layout::Inbox);
        assert_eq!(Saved(parse("groups=active\n")).layout(), Layout::ActiveDone);
        assert!(!old.batches());
        assert_eq!(Saved(parse("colors=70\nlook=color\n")).colors(), 70);
    }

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
