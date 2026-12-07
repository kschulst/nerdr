use std::collections::HashSet;
use std::rc::Rc;
use std::time::Duration;

use futures::StreamExt;
use futures::channel::mpsc::UnboundedReceiver;
use gpui::{App, Context, FocusHandle, Focusable, Pixels, Point, Size, Window};
use nerdr_core_protocol::input::InputEvent;
use nerdr_core_protocol::methods::{DisplaySet, EventsSubscribe, Empty, TerminalStart, TerminalStop};
use nerdr_core_protocol::screen::Screen;
use nerdr_core_protocol::terminal::{IdParams, StartParams};
use nerdr_kjerne::kobling::Melding;
use nerdr_kjerne::{ny, register, start};

use crate::agents;
use crate::core::{Core, Pending};
use crate::links;
use crate::scale;
use crate::shell_env;
use crate::topbar;
use crate::theme::{NERDR, Theme, mix};

mod input;
mod messages;
mod paint;
mod render;

pub use paint::{Frame, Metrics};
use paint::{RowPaint, display};

pub const PADDING_TOP: f32 = 8.0;
pub const PADDING_SIDE: f32 = 14.0;
pub const PADDING_BOTTOM: f32 = 10.0;
/// Between the terminal's frame and the edges of the window and the list.
const INSET: f32 = 10.0;
const BORDER: f32 = 1.0;

pub enum Target {
    New,
    Existing(String),
}

pub struct TerminalView {
    core: Core,
    focus: FocusHandle,
    pub metrics: Metrics,
    pub theme: &'static Theme,
    id: Option<String>,
    pub terminals: Vec<agents::Card>,
    pinned: Option<(String, agents::Place)>,
    /// The shell Cmd+T goes back to, by the card it is under.
    last_shell: std::collections::HashMap<String, String>,
    /// Asked to stop, so a terminal that exits does not hand over to one on its way out.
    stopping: HashSet<String>,
    listing: bool,
    list_stale: bool,
    replace_on_next_list: bool,
    /// Started without a terminal: the first list picks the top card, and only an
    /// empty core gets a new shell, so every start does not leave one behind.
    choosing: bool,
    attached: bool,
    screen: Screen,
    cache: Vec<Option<Rc<RowPaint>>>,
    sent_size: Option<(u16, u16)>,
    origin: Point<Pixels>,
    title: String,
    pub(crate) error: Option<String>,
    pub marked: Option<String>,
    pub picker: Option<nerdr_kjerne::ny::Velger>,
    pub task: Option<crate::task::Task>,
    /// By conversation: the file, when it was changed and the last reply in it.
    replies: std::collections::HashMap<String, (std::path::PathBuf, std::time::SystemTime, Option<String>)>,
    pub list_width: f32,
    pub list_hidden: bool,
    /// Grouped by what the Claude is doing instead of active and done.
    pub by_state: bool,
    /// The first line of what the Claude last said, under the title.
    pub replies_shown: bool,
    /// Purple and teal behind the window instead of the flat panel.
    pub color: bool,
    /// The pulse stops while the window is in the background.
    pub active: bool,
    /// The edge of the list is being dragged.
    pub resizing: bool,
    /// The sections in the list that are folded, by name.
    pub folded: std::collections::HashSet<String>,
    pub hovered_section: Option<String>,
    pub update: Option<crate::update::Update>,
    /// Whether to ask GitHub for new releases, and nothing until you have answered.
    pub updates: Option<bool>,
    pub skipped: Option<String>,
    /// The release the card was shown for, so «Senere» and «Lukk» do not bring it back.
    pub announced: Option<String>,
    /// The link under the mouse while Cmd is held.
    link: Option<links::Link>,
    _picker_reader: Option<gpui::Task<()>>,
    _messages: gpui::Task<()>,
    _tick: gpui::Task<()>,
    _pulse: gpui::Task<()>,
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
            last_shell: Default::default(),
            stopping: HashSet::new(),
            listing: false,
            list_stale: false,
            replace_on_next_list: false,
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
            task: None,
            replies: Default::default(),
            list_width: agents::WIDTH,
            list_hidden: false,
            by_state: saved("groups").as_deref() == Some("state"),
            color: saved("look").as_deref() == Some("color"),
            replies_shown: saved("said").as_deref() == Some("on"),
            active: true,
            resizing: false,
            folded: saved("folded").unwrap_or_default().split(',').filter(|s| !s.is_empty()).map(str::to_string).collect(),
            hovered_section: None,
            update: None,
            updates: saved("updates").map(|v| v == "on"),
            skipped: saved("skipped"),
            announced: None,
            link: None,
            _picker_reader: None,
            // The cards say how long ago things happened.
            _tick: cx.spawn(async move |this, cx| loop {
                cx.background_executor().timer(Duration::from_secs(5)).await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }),
            _pulse: cx.spawn(async move |this, cx| loop {
                cx.background_executor().timer(agents::PULSE).await;
                let alive = this.update(cx, |v, cx| {
                    if v.active && v.terminals.iter().any(|c| c.pulses()) {
                        cx.notify();
                    }
                });
                if alive.is_err() {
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
        crate::update::start(&mut view, cx);
        view.refresh_list();
        match target {
            Target::Existing(id) => view.attach(id),
            Target::New => view.choosing = true,
        }
        cx.observe_window_activation(window, |view, window, cx| {
            view.active = window.is_window_active();
            view.send(vec![InputEvent::Focus { focused: view.active }]);
            cx.notify();
        })
        .detach();
        view
    }

    /// Right after the app starts, the shell's environment can take a second more.
    pub(crate) fn start(&mut self, params: StartParams, window: &Window, cx: &mut Context<Self>) {
        let (cols, rows) = self.fits(window.viewport_size());
        let params = StartParams { cols: Some(cols), rows: Some(rows), ..params };
        cx.spawn(async move |this, cx| {
            let env = cx.background_executor().spawn(async { shell_env::vars() }).await;
            let params = StartParams { env: Some(env), ..params };
            let _ = this.update(cx, |view, _| view.core.call::<TerminalStart>(params, Some(Pending::Start)));
        })
        .detach();
    }

    fn start_shell(&mut self, cwd: String, session: Option<String>, window: &Window, cx: &mut Context<Self>) {
        let params =
            StartParams { command: start::skallkommando(), cwd, labels: start::etiketter(false), session, ..StartParams::default() };
        self.start(params, window, cx);
    }

    /// Only a file that has changed is read again, since the list comes on every change in
    /// the core.
    pub(crate) fn read_replies(&mut self) {
        if !self.replies_shown {
            self.replies.clear();
            self.terminals.iter_mut().for_each(|c| c.said = None);
            return;
        }
        let konfig = nerdr_kjerne::konfigkatalog();
        let mut kept = std::collections::HashMap::new();
        for c in &mut self.terminals {
            let Some(id) = c.claude_pid.and_then(|pid| register::samtale(&konfig.join("sessions"), pid)).map(|r| r.id) else { continue };
            let file = match self.replies.remove(&id) {
                Some((file, changed, said)) => Some((file, changed, said)),
                None => nerdr_kjerne::samtaler::fil(&konfig.join("projects"), &id).map(|f| (f, std::time::UNIX_EPOCH, None)),
            };
            let Some((file, changed, said)) = file else { continue };
            let now = std::fs::metadata(&file).and_then(|m| m.modified()).unwrap_or(changed);
            let said = if now != changed { nerdr_kjerne::samtaler::siste_svar(&file) } else { said };
            c.said = said.clone();
            kept.insert(id, (file, now, said));
        }
        self.replies = kept;
    }

    /// Reading the folders and conversations takes up to seconds, so the picker opens
    /// at once and gets them as they are read.
    pub fn open_picker(&mut self, resume: bool, cx: &mut Context<Self>) {
        let konfig = nerdr_kjerne::konfigkatalog();
        let running: HashSet<String> = self
            .terminals
            .iter()
            .filter_map(|c| register::samtale(&konfig.join("sessions"), c.claude_pid?))
            .map(|r| r.id)
            .collect();
        let roots = ny::mapper_fra(shell_env::var(ny::MAPPER_VARIABEL));
        let velger = ny::Velger::ny(resume, &konfig.join("projects"), &running, &roots);
        let (tx, mut rx) = futures::channel::mpsc::unbounded();
        velger.les_i_bakgrunnen(move |found| {
            let _ = tx.unbounded_send(found);
        });
        self._picker_reader = Some(cx.spawn(async move |this, cx| {
            while let Some(found) = rx.next().await {
                let alive = this.update(cx, |view, cx| {
                    if let Some(p) = &mut view.picker {
                        p.ta_imot(found);
                        cx.notify();
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        }));
        self.task = None;
        self.picker = Some(velger);
    }

    pub fn pick(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = &mut self.picker else { return };
        p.felt.valgt = i;
        let Some((folder, conversation)) = p.valgt().map(|k| (k.mappe.clone(), k.samtale.clone())) else { return };
        self.picker = None;
        self.start(start::claude(&folder, start::Valg { samtale: conversation.as_deref(), ..start::Valg::default() }), window, cx);
    }

    /// `None` goes back to the size the app started with.
    fn set_zoom(&mut self, step: Option<f32>, window: &mut Window) {
        let size = step.map_or_else(font_size, |s| f32::from(self.metrics.size) + s).clamp(8.0, 32.0);
        self.metrics = Metrics::new(self.metrics.regular.family.clone(), size, window);
        self.cache.clear();
        self.cache.resize(self.screen.rows.len(), None);
        window.set_rem_size(gpui::px(scale::REM * self.zoom()));
        self.core.call::<DisplaySet>(display(self.theme, &self.metrics, window), None);
    }

    /// How much bigger the terminal is than at the start, which the rest of the window follows.
    pub fn zoom(&self) -> f32 {
        f32::from(self.metrics.size) / font_size()
    }

    /// The cell under `p`, when it is on the screen.
    fn cell_under(&self, p: Point<Pixels>) -> Option<(usize, usize)> {
        let (x, y) = self.metrics.cells_at(p - self.origin);
        let inside = x >= 0.0 && y >= 0.0 && x < f32::from(self.screen.cols) && y < self.screen.rows.len() as f32;
        inside.then_some((x as usize, y as usize))
    }

    fn link_at(&self, p: Point<Pixels>) -> Option<links::Link> {
        let (col, row) = self.cell_under(p)?;
        links::at(&self.screen.rows, col, row)
    }

    fn fits(&self, viewport: Size<Pixels>) -> (u16, u16) {
        let (left, above) = if self.list_hidden { (INSET, topbar::HEIGHT) } else { (0.0, INSET + topbar::TITLE_HEIGHT) };
        let z = self.zoom();
        let w = f32::from(viewport.width) - z * (self.shown_list_width() + left + INSET + 2.0 * BORDER + 2.0 * PADDING_SIDE);
        let h = f32::from(viewport.height) - z * (above + INSET + 2.0 * BORDER + PADDING_TOP + PADDING_BOTTOM);
        self.metrics.cells_in(w, h)
    }

    pub fn current(&self) -> Option<&str> {
        self.id.as_deref()
    }

    pub fn card_of(&self, id: &str) -> Option<&agents::Card> {
        self.terminals.iter().find(|c| c.has(id))
    }

    /// The card whose session you are in.
    pub fn here(&self) -> Option<&agents::Card> {
        self.card_of(self.id.as_deref()?)
    }

    /// Between the agent on `card`, or the one you are with, and the shell you last used with
    /// it, making one the first time.
    pub fn toggle_shell(&mut self, card: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        let c = match card {
            Some(card) => self.terminals.iter().find(|c| c.id == card),
            None => self.here(),
        };
        let Some(c) = c else { return };
        let in_shell = self.id.as_deref().is_some_and(|id| id != c.id && c.has(id));
        let next = if in_shell {
            Some(c.id.clone())
        } else {
            let last = self.last_shell.get(&c.id).filter(|id| c.has(id));
            last.cloned().or_else(|| c.shells.first().cloned())
        };
        match next {
            Some(id) => self.switch_to(id, window),
            None => {
                let (folder, session) = (c.folder.display().to_string(), c.session.clone());
                self.start_shell(folder, Some(session), window, cx);
            }
        }
    }

    fn remember_shell(&mut self) {
        let Some(id) = self.id.clone() else { return };
        if let Some(c) = self.card_of(&id).filter(|c| c.id != id) {
            self.last_shell.insert(c.id.clone(), id);
        }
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

    pub fn shown_list_width(&self) -> f32 {
        if self.list_hidden { 0.0 } else { self.list_width }
    }

    pub fn toggle_list(&mut self, window: &mut Window) {
        self.list_hidden = !self.list_hidden;
        self.focus.focus(window);
    }

    pub fn toggle_groups(&mut self) {
        self.by_state = !self.by_state;
        self.save_settings();
    }

    pub fn toggle_color(&mut self) {
        self.color = !self.color;
        self.save_settings();
    }

    pub fn toggle_replies(&mut self) {
        self.replies_shown = !self.replies_shown;
        self.read_replies();
        self.save_settings();
    }

    pub fn toggle_section(&mut self, key: &str) {
        if !self.folded.remove(key) {
            self.folded.insert(key.to_string());
        }
        self.save_settings();
    }

    /// Whether the card has a row in the list. The one you are in stays when its section is
    /// folded, so folding does not hide where you are.
    pub fn shown(&self, c: &agents::Card) -> bool {
        !self.folded.contains(agents::section_of(c, self.by_state)) || self.current().is_some_and(|id| c.has(id))
    }

    pub fn save_settings(&self) {
        if let Some(file) = settings_file() {
            let _ = std::fs::create_dir_all(file.parent().unwrap_or(&file));
            let groups = if self.by_state { "state" } else { "done" };
            let look = if self.color { "color" } else { "flat" };
            let said = if self.replies_shown { "on" } else { "off" };
            let mut folded: Vec<&str> = self.folded.iter().map(String::as_str).collect();
            folded.sort();
            let mut text = format!("groups={groups}\nlook={look}\nsaid={said}\nfolded={}\n", folded.join(","));
            if let Some(on) = self.updates {
                text += &format!("updates={}\n", if on { "on" } else { "off" });
            }
            if let Some(v) = &self.skipped {
                text += &format!("skipped={v}\n");
            }
            let _ = std::fs::write(file, text);
        }
    }

    /// A card takes its shells with it; a shell goes alone.
    pub fn close(&mut self, id: &str) {
        let mut ids = vec![id.to_string()];
        if let Some(c) = self.terminals.iter().find(|c| c.id == id) {
            ids.extend(c.shells.iter().cloned());
        }
        for id in ids {
            self.stopping.insert(id.clone());
            self.core.call::<TerminalStop>(IdParams { id }, None);
        }
    }
}

impl Focusable for TerminalView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

fn settings_file() -> Option<std::path::PathBuf> {
    Some(nerdr_kjerne::datamappe()?.join("app-innstillinger"))
}

fn saved(key: &str) -> Option<String> {
    let text = std::fs::read_to_string(settings_file()?).ok()?;
    text.lines().find_map(|l| l.trim().strip_prefix(key)?.strip_prefix('=').map(str::to_string))
}

pub fn font_size() -> f32 {
    std::env::var("NERDR_FONT_SIZE").ok().and_then(|s| s.parse().ok()).filter(|s: &f32| *s >= 6.0).unwrap_or(13.0)
}
