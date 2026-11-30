use std::collections::HashSet;
use std::rc::Rc;
use std::time::Duration;

use futures::StreamExt;
use futures::channel::mpsc::UnboundedReceiver;
use gpui::{
    App, Bounds, ClipboardItem, Context, FocusHandle, Focusable, Font, FontStyle, FontWeight,
    KeyDownEvent, ModifiersChangedEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point,
    Render, ScrollDelta, ScrollWheelEvent, ShapedLine, SharedString, Size, StrikethroughStyle,
    TextRun, UnderlineStyle, Window, div, font, prelude::*, px, size,
};
use nerdr_core_protocol::display::{CellPx, DisplaySetParams};
use nerdr_core_protocol::input::{InputEvent, InputParams, MouseAction, MouseEvent};
use nerdr_core_protocol::methods::{
    DisplaySet, EventsSubscribe, Empty, TerminalAttach, TerminalDetach, TerminalInput, TerminalList,
    TerminalLabel, TerminalResize, TerminalStart, TerminalStop,
};
use nerdr_core_protocol::screen::{Row, Screen, ScreenParams, Style, Underline};
use nerdr_core_protocol::terminal::{AttachParams, IdParams, LabelParams, ListResult, ResizeParams, Role, StartParams, Terminal};
use nerdr_kjerne::kobling::Melding;
use nerdr_kjerne::{ny, start};

use crate::agents;
use crate::core::{Core, Pending};
use crate::element::TerminalElement;
use crate::glyphs::Glyph;
use crate::grid::{self, Piece};
use crate::keys::{self, Action};
use crate::links;
use crate::picker;
use crate::theme::{NERDR, Theme, hsla, mix};
use crate::topbar;

pub const PADDING_TOP: f32 = 8.0;
pub const PADDING_SIDE: f32 = 14.0;
pub const PADDING_BOTTOM: f32 = 10.0;
/// Between the terminal's frame and the edges of the window and the list.
const INSET: f32 = 10.0;

pub struct Metrics {
    pub regular: Font,
    pub bold: Font,
    pub italic: Font,
    pub bold_italic: Font,
    pub size: Pixels,
    pub cell: Size<Pixels>,
}

impl Metrics {
    pub fn new(family: SharedString, font_size: f32, window: &Window) -> Metrics {
        let regular = font(family);
        let with = |weight: FontWeight, style: FontStyle| Font { weight, style, ..regular.clone() };
        let bold = with(FontWeight::SEMIBOLD, FontStyle::Normal);
        let italic = with(FontWeight::NORMAL, FontStyle::Italic);
        let bold_italic = with(FontWeight::SEMIBOLD, FontStyle::Italic);
        let font_px = px(font_size);
        let text = window.text_system();
        let id = text.resolve_font(&regular);
        let width = text.advance(id, font_px, 'm').map(|a| a.width).unwrap_or(font_px * 0.6);
        // Whole device pixels in height, so rows never land between them. The width stays
        // exact, or the glyphs of a long run would drift from the grid.
        let scale = window.scale_factor();
        let height = px((font_size * 1.2 * scale).round() / scale);
        Metrics { regular, bold, italic, bold_italic, size: font_px, cell: size(width, height) }
    }

    fn font(&self, style: &Style) -> Font {
        match (style.bold, style.italic) {
            (false, false) => self.regular.clone(),
            (true, false) => self.bold.clone(),
            (false, true) => self.italic.clone(),
            (true, true) => self.bold_italic.clone(),
        }
    }
}

pub enum Target {
    New,
    Existing(String),
}

/// One row, shaped and with its colors looked up. Rebuilt only when the core says the row
/// changed, or when colors or size change.
pub struct RowPaint {
    pub backgrounds: Vec<(usize, usize, gpui::Hsla)>,
    pub texts: Vec<(usize, ShapedLine)>,
    pub glyphs: Vec<(usize, Glyph, gpui::Hsla)>,
}

pub struct CursorPaint {
    pub at: Point<f32>,
    pub shape: nerdr_core_protocol::screen::CursorShape,
    pub under: Option<(ShapedLine, usize)>,
}

pub struct Frame {
    pub rows: Vec<Rc<RowPaint>>,
    pub cursor: Option<CursorPaint>,
    pub marked: Option<ShapedLine>,
    pub background: gpui::Hsla,
    pub cursor_color: gpui::Hsla,
    pub cell: Size<Pixels>,
    /// Row, first and last column of each part of the link under the mouse.
    pub link: Vec<(usize, usize, usize)>,
    pub link_color: gpui::Hsla,
    pub focused: bool,
}

pub struct TerminalView {
    core: Core,
    focus: FocusHandle,
    pub metrics: Metrics,
    pub theme: &'static Theme,
    id: Option<String>,
    pub terminals: Vec<agents::Card>,
    pinned: Option<(String, agents::Place)>,
    listing: bool,
    list_stale: bool,
    /// Our terminal is gone, so the next list picks another.
    orphan: bool,
    /// Started without a terminal: the first list picks the top card, and only an
    /// empty core gets a new shell, so every start does not leave one behind.
    choosing: bool,
    attached: bool,
    screen: Screen,
    cache: Vec<Option<Rc<RowPaint>>>,
    sent_size: Option<(u16, u16)>,
    origin: Point<Pixels>,
    title: String,
    error: Option<String>,
    pub marked: Option<String>,
    pub picker: Option<nerdr_kjerne::ny::Velger>,
    pub list_width: f32,
    pub list_hidden: bool,
    /// The edge of the list is being dragged.
    pub resizing: bool,
    /// The link under the mouse while Cmd is held.
    link: Option<links::Link>,
    _picker_reader: Option<gpui::Task<()>>,
    _messages: gpui::Task<()>,
    _tick: gpui::Task<()>,
}

impl TerminalView {
    pub fn new(
        mut core: Core,
        messages: UnboundedReceiver<Vec<Melding>>,
        target: Target,
        metrics: Metrics,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> TerminalView {
        let theme = &NERDR;
        core.call::<DisplaySet>(display(theme, &metrics, window), None);
        core.call::<EventsSubscribe>(Empty {}, None);

        let mut view = TerminalView {
            core,
            focus: cx.focus_handle(),
            metrics,
            theme,
            id: None,
            terminals: Vec::new(),
            pinned: None,
            listing: false,
            list_stale: false,
            orphan: false,
            choosing: false,
            attached: false,
            screen: Screen::default(),
            cache: Vec::new(),
            sent_size: None,
            origin: Point::default(),
            title: String::new(),
            error: None,
            marked: None,
            picker: None,
            list_width: agents::WIDTH,
            list_hidden: false,
            resizing: false,
            link: None,
            _picker_reader: None,
            // The cards say how long ago things happened.
            _tick: cx.spawn(async move |this, cx| loop {
                cx.background_executor().timer(Duration::from_secs(5)).await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }),
            _messages: cx.spawn_in(window, async move |this, cx| {
                let mut messages = messages;
                while let Some(batch) = messages.next().await {
                    let alive = this.update_in(cx, |view, window, cx| view.handle(batch, window, cx));
                    if alive.is_err() {
                        break;
                    }
                }
            }),
        };
        view.refresh_list();
        match target {
            Target::Existing(id) => view.attach(id),
            Target::New => view.choosing = true,
        }
        cx.observe_window_activation(window, |view, window, cx| {
            view.send(vec![InputEvent::Focus { focused: window.is_window_active() }]);
            cx.notify();
        })
        .detach();
        view
    }

    fn start(&mut self, params: StartParams, window: &Window) {
        let (cols, rows) = self.fits(window.viewport_size());
        let params = StartParams { cols: Some(cols), rows: Some(rows), env: Some(start::miljø()), ..params };
        self.core.call::<TerminalStart>(params, Some(Pending::Start));
    }

    fn start_shell(&mut self, cwd: String, session: Option<String>, window: &Window) {
        let params =
            StartParams { command: start::skallkommando(), cwd, labels: start::etiketter(false), session, ..StartParams::default() };
        self.start(params, window);
    }

    /// The folders under `NERDR_MAPPER` take seconds to read, so the picker opens at
    /// once and gets them as they are read.
    fn open_picker(&mut self, resume: bool, cx: &mut Context<Self>) {
        let velger = ny::Velger::ny(resume, &nerdr_kjerne::konfigkatalog().join("projects"), &HashSet::new());
        if resume {
            self._picker_reader = None;
            self.picker = Some(velger);
            return;
        }
        let (roots, stop) = (velger.røtter(), velger.stopp());
        let (tx, mut rx) = futures::channel::mpsc::unbounded();
        let home = std::path::PathBuf::from(std::env::var("HOME").unwrap_or_default());
        std::thread::spawn(move || {
            ny::les_mapper(&roots, &home, &stop, |folders, done| {
                let _ = tx.unbounded_send((folders, done));
            });
        });
        self._picker_reader = Some(cx.spawn(async move |this, cx| {
            while let Some((folders, done)) = rx.next().await {
                let alive = this.update(cx, |view, cx| {
                    if let Some(p) = &mut view.picker {
                        p.legg_til(folders, done);
                        cx.notify();
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        }));
        self.picker = Some(velger);
    }

    /// Starts a Claude in the folder, or resumes the conversation, at hit `i`.
    pub fn pick(&mut self, i: usize, window: &mut Window) {
        let Some(p) = &mut self.picker else { return };
        p.felt.valgt = i;
        let Some((folder, conversation)) = p.valgt().map(|k| (k.mappe.clone(), k.samtale.clone())) else { return };
        self.picker = None;
        let params = StartParams {
            command: start::kommando(start::Valg { samtale: conversation.as_deref(), ..start::Valg::default() }),
            cwd: folder.display().to_string(),
            labels: start::etiketter(true),
            session_name: Some(start::sesjonsnavn(&folder)),
            ..StartParams::default()
        };
        self.start(params, window);
    }

    fn picker_key(&mut self, k: &gpui::Keystroke, window: &mut Window) {
        let Some(p) = &mut self.picker else { return };
        let ctrl = k.modifiers.control;
        let n = p.antall_treff();
        match (k.key.as_str(), ctrl) {
            ("escape", _) | ("c", true) => self.picker = None,
            ("enter", _) => {
                let i = p.felt.valgt;
                self.pick(i, window);
            }
            ("up", _) | ("k" | "p", true) => p.felt.flytt(-1, n),
            ("down", _) | ("j" | "n", true) => p.felt.flytt(1, n),
            ("backspace", _) => {
                p.felt.søk.pop();
                p.felt.valgt = 0;
                p.finn_treff();
            }
            ("u", true) => {
                p.felt.søk.clear();
                p.felt.valgt = 0;
                p.finn_treff();
            }
            (_, false) if !k.modifiers.platform && !k.modifiers.alt => {
                if let Some(text) = &k.key_char {
                    p.felt.skriv(text);
                    p.finn_treff();
                }
            }
            _ => {}
        }
    }

    /// `None` goes back to the size the app started with.
    fn zoom(&mut self, step: Option<f32>, window: &mut Window) {
        let size = step.map_or_else(font_size, |s| f32::from(self.metrics.size) + s).clamp(8.0, 32.0);
        self.metrics = Metrics::new(self.metrics.regular.family.clone(), size, window);
        self.cache.clear();
        self.cache.resize(self.screen.rows.len(), None);
        self.core.call::<DisplaySet>(display(self.theme, &self.metrics, window), None);
    }

    /// The cell under `p`, when it is on the screen.
    fn cell_under(&self, p: Point<Pixels>) -> Option<(usize, usize)> {
        let cell = self.metrics.cell;
        let rel = p - self.origin;
        let (x, y) = (f32::from(rel.x) / f32::from(cell.width), f32::from(rel.y) / f32::from(cell.height));
        let inside = x >= 0.0 && y >= 0.0 && x < f32::from(self.screen.cols) && y < self.screen.rows.len() as f32;
        inside.then_some((x as usize, y as usize))
    }

    fn link_at(&self, p: Point<Pixels>) -> Option<links::Link> {
        let (col, row) = self.cell_under(p)?;
        links::at(&self.screen.rows, col, row)
    }

    /// Temporary keys until the prefix keys come.
    fn command_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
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
            "n" | "r" => {
                self.open_picker(key == "r", cx);
                None
            }
            "up" => at.map_or(Some(0), |i| i.checked_sub(1)),
            "down" => Some(at.map_or(0, |i| i + 1)),
            "t" => {
                if let Some(c) = at.map(|i| &self.terminals[i]) {
                    self.start_shell(c.folder.display().to_string(), Some(c.session.clone()), window);
                }
                None
            }
            _ => key.parse::<usize>().ok().filter(|n| (1..=9).contains(n)).map(|n| n - 1),
        };
        if let Some(c) = target.and_then(|i| self.terminals.get(i)) {
            self.switch_to(c.id.clone(), window);
            cx.notify();
        }
    }

    fn fits(&self, viewport: Size<Pixels>) -> (u16, u16) {
        // The frame and its border of 1 px on each side.
        let (left, above) = if self.list_hidden { (INSET, topbar::HEIGHT) } else { (0.0, INSET + topbar::TITLE_HEIGHT) };
        let w = f32::from(viewport.width) - self.shown_list_width() - left - INSET - 2.0 - 2.0 * PADDING_SIDE;
        let h = f32::from(viewport.height) - above - INSET - 2.0 - PADDING_TOP - PADDING_BOTTOM;
        let cols = (w / f32::from(self.metrics.cell.width)).floor().clamp(1.0, 1000.0) as u16;
        let rows = (h / f32::from(self.metrics.cell.height)).floor().clamp(1.0, 1000.0) as u16;
        (cols, rows)
    }

    pub fn current(&self) -> Option<&str> {
        self.id.as_deref()
    }

    pub fn panel(&self) -> nerdr_core_protocol::display::Rgb {
        mix(self.theme.surround, self.theme.background, 0.2)
    }

    pub fn line(&self) -> nerdr_core_protocol::display::Rgb {
        mix(self.terminal_bg(), self.theme.foreground, 0.18)
    }

    fn terminal_bg(&self) -> nerdr_core_protocol::display::Rgb {
        self.theme.default_bg(&self.screen.colors, self.screen.modes.reverse_video)
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    fn shown_list_width(&self) -> f32 {
        if self.list_hidden { 0.0 } else { self.list_width }
    }

    pub fn toggle_list(&mut self, window: &mut Window) {
        self.list_hidden = !self.list_hidden;
        self.focus.focus(window);
    }

    pub fn new_session(&mut self, cx: &mut Context<Self>) {
        self.open_picker(false, cx);
    }

    pub fn close(&mut self, id: &str) {
        self.core.call::<TerminalStop>(IdParams { id: id.to_string() }, None);
    }

    /// Many events can come at once, so at most one list is asked for at a time.
    fn refresh_list(&mut self) {
        if self.listing {
            self.list_stale = true;
        } else {
            self.listing = true;
            self.core.call::<TerminalList>(Empty {}, Some(Pending::List));
        }
    }

    pub fn switch_to(&mut self, id: String, window: &mut Window) {
        self.focus.focus(window);
        if self.id.as_deref() == Some(id.as_str()) {
            return;
        }
        if let Some(old) = self.id.take().filter(|_| self.attached) {
            self.mark_seen(&old);
            self.core.call::<TerminalDetach>(IdParams { id: old }, None);
        }
        self.mark_seen(&id);
        // The place it has now, before going in marks it as seen.
        self.pinned = self.terminals.iter().find(|c| c.id == id).map(|c| (id.clone(), c.place()));
        self.screen = Screen::default();
        self.cache.clear();
        self.attached = false;
        self.sent_size = None;
        self.marked = None;
        self.attach(id);
    }

    /// The same label the TUI sets, so both agree on what you have seen.
    fn mark_seen(&mut self, id: &str) {
        let set = [(nerdr_kjerne::terminaler::SETT.to_string(), agents::now_ms().to_string())].into();
        self.core.call::<TerminalLabel>(LabelParams { id: id.to_string(), set, remove: Vec::new() }, None);
    }

    fn attach(&mut self, id: String) {
        self.core.call::<TerminalAttach>(AttachParams { id: id.clone(), role: Role::Control }, Some(Pending::Attach));
        self.id = Some(id);
    }

    fn send(&mut self, events: Vec<InputEvent>) {
        if let Some(id) = self.id.clone().filter(|_| self.attached) {
            self.core.call::<TerminalInput>(InputParams { id, events }, None);
        }
    }

    fn handle(&mut self, batch: Vec<Melding>, window: &mut Window, cx: &mut Context<Self>) {
        for message in batch {
            match message {
                Melding::Svar { id, svar } => match (self.core.take(id), svar) {
                    (Some(Pending::Start), Ok(v)) => match serde_json::from_value::<Terminal>(v) {
                        Ok(t) => {
                            self.set_title(&t.title, window);
                            self.switch_to(t.id, window);
                        }
                        Err(e) => self.error = Some(format!("Unexpected reply to terminal.start: {e}")),
                    },
                    (Some(Pending::Attach), Ok(v)) => {
                        let Ok(t) = serde_json::from_value::<Terminal>(v) else { continue };
                        // A reply to an attach we have since switched away from.
                        if self.id.as_deref() != Some(t.id.as_str()) {
                            continue;
                        }
                        self.attached = true;
                        self.set_title(&t.title, window);
                        self.send(vec![InputEvent::Focus { focused: window.is_window_active() }]);
                    }
                    (Some(Pending::List), reply) => {
                        self.listing = false;
                        if let Ok(list) = reply.map_err(|e| e.to_string()).and_then(|v| serde_json::from_value::<ListResult>(v).map_err(|e| e.to_string())) {
                            let (exited, running) = agents::from_list(list, self.id.as_deref(), &mut self.pinned);
                            for t in exited.into_iter().filter(|t| t.fra_nerdr) {
                                self.core.call::<TerminalStop>(IdParams { id: t.id }, None);
                            }
                            self.terminals = running;
                        }
                        if std::mem::take(&mut self.list_stale) {
                            self.refresh_list();
                        } else if self.orphan || self.choosing {
                            let new = std::mem::take(&mut self.choosing);
                            self.orphan = false;
                            match self.terminals.first() {
                                Some(t) => self.switch_to(t.id.clone(), window),
                                None if new => {
                                    let cwd = std::env::current_dir().map(|d| d.display().to_string()).unwrap_or_else(|_| "/".into());
                                    self.start_shell(cwd, None, window);
                                }
                                // The empty area offers a new session.
                                None => self.set_title("", window),
                            }
                        }
                    }
                    (Some(p), Err(e)) => self.error = Some(format!("{p:?} failed: {e}")),
                    (None, Err(e)) => eprintln!("nerdr-app: {e}"),
                    (None, Ok(_)) => {}
                },
                Melding::Varsel(n) => self.notification(&n.method, n.params, window, cx),
                Melding::Ugyldig(line) => eprintln!("nerdr-app: {line}"),
                Melding::Lukket(why) => self.error = Some(why),
            }
        }
        cx.notify();
    }

    fn notification(&mut self, method: &str, params: serde_json::Value, window: &mut Window, cx: &mut Context<Self>) {
        if method.starts_with("events.") && !matches!(method, "events.bell" | "events.size") {
            self.refresh_list();
        }
        let ours = |p: &serde_json::Value| p.get("id").and_then(|v| v.as_str()) == self.id.as_deref();
        if !ours(&params) {
            return;
        }
        match method {
            "terminal.screen" => {
                let Ok(update) = serde_json::from_value::<ScreenParams>(params) else { return };
                self.apply(update);
            }
            "events.title" => {
                if let Some(title) = params.get("title").and_then(|t| t.as_str()) {
                    self.set_title(title, window);
                }
            }
            "events.exited" | "events.removed" => {
                self.id = None;
                self.attached = false;
                self.orphan = true;
                self.refresh_list();
                cx.notify();
            }
            _ => {}
        }
    }

    fn apply(&mut self, update: ScreenParams) {
        let redo_all = update.full || update.colors.is_some() || update.cols != self.screen.cols || update.modes.is_some_and(|m| m.reverse_video != self.screen.modes.reverse_video);
        if redo_all {
            self.cache.clear();
        } else {
            for line in &update.lines {
                if let Some(slot) = self.cache.get_mut(line.y as usize) {
                    *slot = None;
                }
            }
        }
        self.screen.apply(update);
        self.cache.resize(self.screen.rows.len(), None);
    }

    fn set_title(&mut self, title: &str, window: &mut Window) {
        if title != self.title {
            self.title = title.to_string();
            window.set_window_title(if title.is_empty() { "nerdr" } else { title });
        }
    }

    fn row_paint(&self, row: &Row, window: &Window) -> RowPaint {
        let o = &self.screen.colors;
        let reverse = self.screen.modes.reverse_video;
        let mut backgrounds: Vec<(usize, usize, gpui::Hsla)> = Vec::new();
        for (from, to, style) in grid::spans(row) {
            let Some(bg) = self.theme.resolve(style, o, reverse).1 else { continue };
            let bg = hsla(bg);
            match backgrounds.last_mut() {
                Some(last) if last.1 == from && last.2 == bg => last.1 = to,
                _ => backgrounds.push((from, to, bg)),
            }
        }
        let mut texts = Vec::new();
        let mut glyphs = Vec::new();
        for piece in grid::pieces(row) {
            match piece {
                Piece::Text { col, text, style } => texts.push((col, self.shape(text, style, None, window))),
                Piece::Glyph { col, glyph, style } => {
                    glyphs.push((col, glyph, hsla(self.theme.resolve(style, o, reverse).0)));
                }
            }
        }
        RowPaint { backgrounds, texts, glyphs }
    }

    fn shape(&self, text: String, style: &Style, color: Option<gpui::Hsla>, window: &Window) -> ShapedLine {
        let o = &self.screen.colors;
        let reverse = self.screen.modes.reverse_video;
        let fg = color.unwrap_or_else(|| hsla(self.theme.resolve(style, o, reverse).0));
        let decoration = style.underline_color.map(|c| {
            let (rgb, _) = self.theme.resolve(&Style { fg: Some(c), ..Style::default() }, o, reverse);
            hsla(rgb)
        });
        let run = TextRun {
            len: text.len(),
            font: self.metrics.font(style),
            color: fg,
            background_color: None,
            underline: style.underline.map(|u| UnderlineStyle {
                thickness: px(1.0),
                color: decoration,
                wavy: u == Underline::Curly,
            }),
            strikethrough: style.strikethrough.then_some(StrikethroughStyle { thickness: px(1.0), color: None }),
        };
        window.text_system().shape_line(text.into(), self.metrics.size, &[run], None)
    }

    /// Called from prepaint with the terminal's bounds: sends the size and builds the
    /// rows that changed.
    pub fn frame(&mut self, bounds: Bounds<Pixels>, window: &mut Window) -> Frame {
        self.origin = bounds.origin;
        let cell = self.metrics.cell;
        let cols = (f32::from(bounds.size.width) / f32::from(cell.width)).floor().clamp(1.0, 1000.0) as u16;
        let rows = (f32::from(bounds.size.height) / f32::from(cell.height)).floor().clamp(1.0, 1000.0) as u16;
        if self.attached
            && self.sent_size != Some((cols, rows))
            && let Some(id) = self.id.clone()
        {
            self.core.call::<TerminalResize>(ResizeParams { id, cols, rows }, None);
            self.sent_size = Some((cols, rows));
        }

        for y in 0..self.screen.rows.len() {
            if self.cache[y].is_none() {
                let paint = self.row_paint(&self.screen.rows[y], window);
                self.cache[y] = Some(Rc::new(paint));
            }
        }
        let rows = self.cache.iter().map(|r| r.clone().expect("built above")).collect();

        let c = self.screen.cursor;
        let cursor = (c.visible && self.attached).then(|| {
            let at = Point { x: c.x as f32, y: c.y as f32 };
            let under = self
                .screen
                .rows
                .get(c.y as usize)
                .and_then(|row| grid::cell(row, c.x as usize))
                .filter(|(text, _, _)| text != " ")
                .map(|(text, style, width)| {
                    let bg = self.theme.default_bg(&self.screen.colors, self.screen.modes.reverse_video);
                    (self.shape(text, style, Some(hsla(bg)), window), width)
                });
            CursorPaint { at, shape: c.shape, under }
        });
        let marked = self.marked.clone().filter(|m| !m.is_empty()).map(|m| {
            let style = Style { underline: Some(Underline::Single), ..Style::default() };
            self.shape(m, &style, None, window)
        });
        Frame {
            rows,
            cursor,
            marked,
            background: hsla(self.terminal_bg()),
            cursor_color: hsla(self.screen.colors.cursor.unwrap_or(self.theme.cursor)),
            cell,
            focused: self.focus.is_focused(window),
            link: self.link.as_ref().map(|l| l.spans.clone()).unwrap_or_default(),
            link_color: hsla(self.theme.accent),
        }
    }

    pub fn cursor_bounds(&self) -> Bounds<Pixels> {
        let cell = self.metrics.cell;
        let c = self.screen.cursor;
        Bounds {
            origin: self.origin + Point { x: cell.width * c.x as f32, y: cell.height * c.y as f32 },
            size: cell,
        }
    }

    pub fn commit_text(&mut self, text: &str, cx: &mut Context<Self>) {
        self.marked = None;
        if !text.is_empty() {
            self.send(vec![InputEvent::Text { text: text.into() }]);
        }
        cx.notify();
    }

    fn key_down(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        if k.modifiers.platform {
            match k.key.as_str() {
                "v" => self.paste(cx),
                "q" => cx.quit(),
                "w" => window.remove_window(),
                key => self.command_key(key, window, cx),
            }
            cx.stop_propagation();
            cx.notify();
            return;
        }
        // Typing goes to the search, not through the platform's text input.
        if self.picker.is_some() {
            self.picker_key(k, window);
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

    fn paste(&mut self, cx: &mut Context<Self>) {
        let Some(text) = cx.read_from_clipboard().and_then(|c: ClipboardItem| c.text()) else { return };
        // The user asked for this paste, as in any terminal.
        self.send(vec![InputEvent::Paste { text, allow_unsafe: true }]);
    }

    fn cell_at(&self, p: Point<Pixels>) -> (u16, u16) {
        let cell = self.metrics.cell;
        let rel = p - self.origin;
        let col = (f32::from(rel.x) / f32::from(cell.width)).floor().max(0.0) as u16;
        let row = (f32::from(rel.y) / f32::from(cell.height)).floor().max(0.0) as u16;
        (col.min(self.screen.cols.saturating_sub(1)), row.min((self.screen.rows.len() as u16).saturating_sub(1)))
    }

    fn mouse(&mut self, action: MouseAction, button: Option<MouseButton>, at: Point<Pixels>, mods: &gpui::Modifiers) {
        if !self.screen.modes.mouse {
            return;
        }
        use nerdr_core_protocol::input::{Mod, MouseButton as B};
        let button = button.and_then(|b| match b {
            MouseButton::Left => Some(B::Left),
            MouseButton::Right => Some(B::Right),
            MouseButton::Middle => Some(B::Middle),
            _ => None,
        });
        let mut m = Vec::new();
        if mods.shift {
            m.push(Mod::Shift);
        }
        if mods.control {
            m.push(Mod::Ctrl);
        }
        if mods.alt {
            m.push(Mod::Alt);
        }
        let (col, row) = self.cell_at(at);
        self.send(vec![InputEvent::Mouse(MouseEvent { action, button, col, row, mods: m })]);
    }

    fn scroll(&mut self, e: &ScrollWheelEvent) {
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
}

impl TerminalView {
    fn empty(&self, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let dim = hsla(mix(self.theme.foreground, self.theme.background, 0.5));
        div()
            .id("tom")
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(14.0))
            .font_family(".SystemUIFont")
            .text_size(px(13.0))
            .text_color(dim)
            .child("Ingen sesjoner")
            .child(
                div()
                    .id("ny-sesjon")
                    .px(px(14.0))
                    .py(px(6.0))
                    .rounded(px(7.0))
                    .text_color(hsla(self.theme.foreground))
                    .bg(hsla(mix(self.theme.background, self.theme.foreground, 0.08)))
                    .hover(|s| s.bg(hsla(mix(self.theme.background, self.theme.foreground, 0.14))))
                    .child("Ny sesjon  ⌘N")
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|view, _: &MouseDownEvent, _, cx| {
                            view.new_session(cx);
                            cx.stop_propagation();
                            cx.notify();
                        }),
                    ),
            )
    }
}

impl Focusable for TerminalView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for TerminalView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.link = (window.modifiers().platform && self.picker.is_none()).then(|| self.link_at(window.mouse_position())).flatten();
        let bg = hsla(self.terminal_bg());
        let area = div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .pt(px(PADDING_TOP))
            .px(px(PADDING_SIDE))
            .pb(px(PADDING_BOTTOM));
        let area = if let Some(error) = &self.error {
            area.child(error.clone())
        } else if self.id.is_none() && !self.choosing {
            area.child(self.empty(cx))
        } else {
            area.when(self.link.is_some(), |d| d.cursor_pointer())
                .on_mouse_down(MouseButton::Left, cx.listener(|v, e: &MouseDownEvent, w, cx| {
                    v.focus.focus(w);
                    if e.modifiers.platform && let Some(link) = v.link_at(e.position) {
                        cx.open_url(&link.url);
                        return;
                    }
                    v.mouse(MouseAction::Press, Some(e.button), e.position, &e.modifiers);
                    cx.notify();
                }))
                .on_mouse_up(MouseButton::Left, cx.listener(|v, e: &MouseUpEvent, _, _| {
                    v.mouse(MouseAction::Release, Some(e.button), e.position, &e.modifiers);
                }))
                .on_mouse_move(cx.listener(|v, e: &MouseMoveEvent, _, cx| {
                    if e.modifiers.platform || v.link.is_some() {
                        cx.notify();
                    }
                    if e.pressed_button.is_some() {
                        v.mouse(MouseAction::Motion, e.pressed_button, e.position, &e.modifiers);
                    }
                }))
                .on_scroll_wheel(cx.listener(|v, e: &ScrollWheelEvent, _, _| v.scroll(e)))
                .child(TerminalElement::new(cx.entity(), self.focus.clone()))
        };
        let line = hsla(self.line());
        // With the list shown, the bar sits over the list only and the frame reaches as
        // high as it does low, so the title moves into the frame.
        let side = !self.list_hidden;
        let frame = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .bg(bg)
            .rounded(px(12.0))
            .border_1()
            .border_color(line)
            .overflow_hidden()
            .mr(px(INSET))
            .mb(px(INSET))
            .when(side, |d| d.mt(px(INSET)).child(topbar::title(self)))
            .when(!side, |d| d.ml(px(INSET)))
            .child(area);
        let body = div().flex().flex_1().min_h_0();
        let body = if side {
            body.child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_none()
                        .child(topbar::render(self, true, cx))
                        .child(div().flex().flex_1().min_h_0().child(agents::render(self, cx)))
                        .child(div().px(px(12.0)).py(px(8.0)).child(topbar::build_tag(self))),
                )
                .child(frame)
        } else {
            body.flex_col().child(topbar::render(self, false, cx)).child(frame)
        };
        div()
            .flex()
            .size_full()
            .bg(hsla(self.panel()))
            .text_color(hsla(self.theme.foreground))
            .font_family(self.metrics.regular.family.clone())
            .text_size(self.metrics.size)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .on_modifiers_changed(cx.listener(|_, _: &ModifiersChangedEvent, _, cx| cx.notify()))
            .when(self.resizing, |d| d.cursor_col_resize())
            .on_mouse_move(cx.listener(|v, e: &MouseMoveEvent, _, cx| {
                if !v.resizing {
                    return;
                }
                if e.pressed_button == Some(MouseButton::Left) {
                    v.list_width = f32::from(e.position.x).clamp(agents::MIN_WIDTH, agents::MAX_WIDTH);
                } else {
                    v.resizing = false;
                }
                cx.notify();
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|v, _: &MouseUpEvent, _, cx| {
                if std::mem::take(&mut v.resizing) {
                    cx.notify();
                }
            }))
            .relative()
            .flex_col()
            .child(body)
            .children(self.picker.as_ref().map(|v| picker::render(self, v, cx)))
    }
}

fn display(theme: &Theme, metrics: &Metrics, window: &Window) -> DisplaySetParams {
    let scale = window.scale_factor();
    let cell_px = CellPx {
        width: (f32::from(metrics.cell.width) * scale).round() as u32,
        height: (f32::from(metrics.cell.height) * scale).round() as u32,
    };
    DisplaySetParams { colors: theme.display_colors(), cell_px: Some(cell_px) }
}

pub fn font_size() -> f32 {
    std::env::var("NERDR_FONT_SIZE").ok().and_then(|s| s.parse().ok()).filter(|s: &f32| *s >= 6.0).unwrap_or(13.0)
}

pub fn snap(v: Pixels, scale: f32) -> Pixels {
    px((f32::from(v) * scale).round() / scale)
}
