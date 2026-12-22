use std::collections::HashSet;
use std::time::Duration;

use futures::StreamExt;
use futures::channel::mpsc::UnboundedReceiver;
use gpui::{App, Context, FocusHandle, Focusable, Pixels, Point, SharedString, Size, Window};
use nerdr_core_protocol::input::{InputEvent, InputParams, Key, KeyAction, KeyEvent};
use nerdr_core_protocol::methods::{DisplaySet, EventsSubscribe, Empty, TerminalInput, TerminalStart, TerminalStop};
use nerdr_core_protocol::terminal::{IdParams, StartParams};
use nerdr_client::claude_code::last_reply;
use nerdr_client::id::{ConversationId, SessionId, TerminalId};
use nerdr_client::link::Message;
use nerdr_client::list::{Card, Layout, Pins};
use nerdr_client::roster::Roster;
use nerdr_client::search::{ROOTS_VARIABLE, Roots, Search};
use nerdr_client::launch::{self, Launch};
use nerdr_client::terminal::Labels;

use crate::picker::Picker;

use crate::agents;
use crate::core::{Core, Pending};
use crate::links;
use crate::scale;
use crate::shell_env;
use crate::topbar;
use crate::theme::Theme;

mod disk;
mod history;
mod input;
mod messages;
mod paint;
mod pane;
mod render;
mod selection;

pub use paint::{Frame, Metrics};
use paint::display;
use pane::Pane;

pub const PADDING_TOP: f32 = 8.0;
pub const PADDING_SIDE: f32 = 14.0;
pub const PADDING_BOTTOM: f32 = 10.0;
/// Between the terminal's frame and the edges of the window and the list.
pub const INSET: f32 = 10.0;
pub const BORDER: f32 = 1.0;
/// How long a terminal is on the screen before it counts as read.
const SEEN_AFTER: Duration = Duration::from_millis(1500);
/// The glows as they were before they could be turned up.
pub const DEFAULT_COLORS: u8 = 50;
pub const MAX_COLORS: u8 = 200;
const COLORS_STEP: u8 = 10;

/// What a session had on the screen when you left it, so it is there when you come back.
struct Space {
    panes: Vec<(TerminalId, bool)>,
    focused: TerminalId,
    split: f32,
    zoomed: bool,
}

pub enum Target {
    New,
    Existing(TerminalId),
}

pub struct TerminalView {
    pub(crate) core: Core,
    pub(crate) focus: FocusHandle,
    pub metrics: Metrics,
    pub theme: &'static Theme,
    pub follows_system: bool,
    /// The steps of the front page that are done, since older versions wrote the settings they
    /// ask for without anyone choosing them.
    pub asked: Vec<String>,
    /// A step of the front page opened by hand, instead of the first not done.
    pub front_step: Option<crate::front::Step>,
    /// The terminals shown side by side, which are the rows marked in the list.
    panes: Vec<Pane>,
    focused: usize,
    /// How much of the width the first pane has.
    split: f32,
    /// The line between the panes is being dragged.
    pub splitting: bool,
    /// Only the pane with the keys is on the screen; the rest stay marked in the list.
    zoomed: bool,
    /// The pane being moved to another place.
    dragging: Option<usize>,
    /// The pane and the edge of it the one being moved lands on.
    drop_target: Option<(usize, pane::Edge)>,
    /// The core session on the screen, and the key in `spaces`, so a Claude started in one of
    /// its shells stays in it with a card of its own. A new terminal not in the list yet has
    /// its id in its place.
    space: Option<SessionId>,
    spaces: std::collections::HashMap<SessionId, Space>,
    /// A shell is being started to go beside the ones shown.
    start_beside: bool,
    pub terminals: Vec<Card>,
    pins: Pins,
    pub(crate) roster: Roster,
    /// Asked to stop, so a terminal that exits does not hand over to one on its way out.
    stopping: HashSet<TerminalId>,
    listing: bool,
    list_stale: bool,
    cards_stale: bool,
    /// Started without a terminal: the first list picks the top card.
    choosing: bool,
    pub(crate) error: Option<String>,
    pub marked: Option<String>,
    pub picker: Option<crate::picker::Picker>,
    pub(crate) claude_code: nerdr_client::claude_code::ClaudeCode,
    disk: disk::Disk,
    _disk_reader: Option<gpui::Task<()>>,
    pub task: Option<crate::task::Task>,
    pub search: Option<crate::search::AgentSearch>,
    /// Everything said in the conversations, read again in the background each time the
    /// search opens.
    pub history: std::sync::Arc<nerdr_client::history::History>,
    /// Goes up each time the history is read, so the search knows to search again.
    pub history_version: u64,
    _history_reader: Option<gpui::Task<()>>,
    _summary_reader: Option<gpui::Task<()>>,
    /// The query, the history it was found in, and what was found.
    #[allow(clippy::type_complexity)]
    pub search_cache: std::cell::RefCell<Option<((String, bool, u64), std::rc::Rc<Vec<nerdr_client::history::Found>>)>>,
    pub settings: Option<crate::settings::Panel>,
    pub help: Option<crate::help::Help>,
    pub news: Option<crate::news::News>,
    pub menu: Option<crate::menu::Menu>,
    /// The monospaced fonts for the settings, empty while they are read.
    pub fonts: Option<Vec<SharedString>>,
    /// What the settings have saved, so a font from `NERDR_FONT` is not written to the file.
    pub chosen_font: Option<String>,
    pub chosen_size: Option<f32>,
    /// The size Cmd+0 goes back to, which the zoom is measured from.
    pub base_size: f32,
    /// By conversation: the file, when it was changed and the last reply in it.
    replies: std::collections::HashMap<ConversationId, (std::path::PathBuf, std::time::SystemTime, Option<String>)>,
    pub list_width: f32,
    pub list_scroll: gpui::ScrollHandle,
    pub list_hidden: bool,
    /// The keys move between the rows in the list instead of going to the terminal.
    pub in_list: bool,
    pub layout: Layout,
    /// The first line of what the Claude last said, under the title.
    pub replies_shown: bool,
    pub animations: bool,
    pub linger: bool,
    /// What waits for you, under the list in the inbox layout instead of over it.
    pub inbox_below: bool,
    pub motion: crate::glide::Shared,
    /// Purple and teal behind the window instead of the flat panel.
    /// How strong the glows behind the list are, from 0 for none to 100.
    pub colors: u8,
    /// What Cmd+G turns the glows back on to.
    pub colors_on: u8,
    /// Which pair of glows, as the settings file says it. None until it is chosen.
    pub glow: Option<String>,
    /// How far the list is tinted toward the glows, from 0 to 100. Only in the settings file,
    /// to try more color with.
    pub tint: u8,
    /// The folders the picker looks for projects in, when set in the settings. `NERDR_MAPPER`
    /// is then not read, so the two do not have to agree.
    pub project_roots: Option<Vec<String>>,
    /// The pulse stops while the window or the space is in the background.
    pub active: bool,
    /// The space of this view is the one in the window.
    shown: bool,
    pub workspaces: crate::workspace::Bar,
    /// The edge of the list is being dragged.
    pub resizing: bool,
    /// Pressed in the bar. It moves at the first move after, since moving at the press hands
    /// the mouse to the desktop before a double click.
    moving_window: bool,
    /// Pressed on the title of a card, which the press in the window reads on its way up.
    on_title: bool,
    /// The sections in the list that are folded, by name.
    pub folded: std::collections::HashSet<String>,
    pub hovered_section: Option<String>,
    /// One per terminal, made the first time it is shown and kept, so the file and scroll stay.
    diffs: std::collections::HashMap<TerminalId, (crate::diff::Source, crate::diff::Diff)>,
    /// The terminals that show their diff, so it is there again when you come back.
    diff_shown: HashSet<TerminalId>,
    /// The terminal an editor opened from the diff goes back to, until the editor has started.
    editor_from: Option<TerminalId>,
    /// The editor and the terminal it goes back to when it exits.
    editor: Option<(TerminalId, TerminalId)>,
    /// Comments for a Claude that asks, sent when it no longer does.
    queued_comments: std::collections::HashMap<TerminalId, Vec<String>>,
    /// When `nerdr diff` last asked each terminal, `None` until the first list.
    diff_asked: Option<std::collections::HashMap<TerminalId, u64>>,
    /// Batches you opened, which stay open when you are not in them.
    pub open_batches: HashSet<TerminalId>,
    /// Those a Claude started stand as a batch under it.
    pub batches: bool,
    pub update: Option<crate::update::Update>,
    /// Whether to ask GitHub for new releases, and nothing until you have answered.
    pub updates: Option<bool>,
    pub skipped: Option<String>,
    /// A check for new releases is running, or waiting for the next.
    pub checking: bool,
    /// The release the card was shown for, so «Senere» and «Lukk» do not bring it back.
    pub announced: Option<String>,
    /// Start what the previous core ran, when the core has just started.
    pub restore: bool,
    /// `FORCE_HYPERLINK` for the Claudes started from here.
    pub claude_links: bool,
    pub image_preview: bool,
    /// Turned off with the `×` on the hint.
    pub fullscreen_hint: bool,
    /// Until it is done, an empty list is not a reason to start a shell.
    restoring: bool,
    /// The link under the mouse while Cmd is held, and the pane it is in.
    link: Option<(usize, links::Link)>,
    /// The image under the mouse, and where the mouse came onto the link.
    pub(crate) preview: Option<(std::path::PathBuf, Point<Pixels>)>,
    _picker_reader: Option<gpui::Task<()>>,
    _messages: gpui::Task<()>,
    _tick: gpui::Task<()>,
    /// The step of the pulse last drawn, see `agents::breath`.
    breath: u32,
    _pulse: gpui::Task<()>,
}

impl TerminalView {
    pub fn new(
        mut core: Core,
        messages: UnboundedReceiver<Vec<Message>>,
        target: Target,
        metrics: Metrics,
        saved: &crate::settings::Saved,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> TerminalView {
        let theme = crate::theme::named(saved.get("theme"), window.appearance());
        let colors = saved.colors();
        core.call::<DisplaySet>(display(theme, &metrics, window), None);
        core.call::<EventsSubscribe>(Empty {}, Some(Pending::Subscribe));

        let mut view = TerminalView {
            core,
            focus: cx.focus_handle(),
            metrics,
            theme,
            follows_system: saved.get("theme") == Some(crate::theme::SYSTEM),
            asked: saved.asked(),
            front_step: None,
            panes: Vec::new(),
            focused: 0,
            split: 0.5,
            splitting: false,
            zoomed: false,
            dragging: None,
            drop_target: None,
            space: None,
            spaces: Default::default(),
            start_beside: false,
            terminals: Vec::new(),
            roster: Roster::default(),
            pins: Default::default(),
            stopping: HashSet::new(),
            listing: false,
            list_stale: false,
            cards_stale: false,
            choosing: false,
            error: None,
            marked: None,
            picker: None,
            claude_code: nerdr_client::claude_code::ClaudeCode::from_env(),
            disk: Default::default(),
            _disk_reader: None,
            task: None,
            search: None,
            history: Default::default(),
            history_version: 0,
            _history_reader: None,
            _summary_reader: None,
            search_cache: Default::default(),
            settings: None,
            help: None,
            news: None,
            menu: None,
            fonts: None,
            chosen_font: saved.get("font").map(str::to_string),
            chosen_size: saved.get("font_size").and_then(|s| s.parse().ok()),
            base_size: saved.font_size(),
            replies: Default::default(),
            list_width: agents::WIDTH,
            list_scroll: gpui::ScrollHandle::new(),
            list_hidden: false,
            in_list: false,
            layout: saved.layout(),
            colors,
            colors_on: if colors > 0 { colors } else { DEFAULT_COLORS },
            glow: saved.get("glow").map(str::to_string),
            tint: saved.tint(),
            project_roots: saved.get("project_roots").map(|v| v.split(':').filter(|s| !s.trim().is_empty()).map(|s| s.trim().to_string()).collect()),
            replies_shown: saved.get("said") == Some("on"),
            animations: saved.animations(),
            linger: saved.linger(),
            inbox_below: saved.inbox_below(),
            motion: Default::default(),
            active: false,
            shown: false,
            workspaces: Default::default(),
            breath: 0,
            resizing: false,
            moving_window: false,
            on_title: false,
            folded: saved.get("folded").unwrap_or_default().split(',').filter(|s| !s.is_empty()).map(str::to_string).collect(),
            hovered_section: None,
            diffs: Default::default(),
            diff_shown: HashSet::new(),
            editor_from: None,
            editor: None,
            queued_comments: Default::default(),
            diff_asked: None,
            open_batches: HashSet::new(),
            batches: saved.batches(),
            update: None,
            updates: saved.get("updates").map(|v| v == "on"),
            skipped: saved.get("skipped").map(str::to_string),
            checking: false,
            announced: None,
            restore: saved.get("restore") == Some("on"),
            claude_links: saved.get("links") != Some("off"),
            image_preview: saved.get("image_preview") != Some("off"),
            fullscreen_hint: saved.get("fullscreen_hint") != Some("off"),
            restoring: false,
            link: None,
            preview: None,
            _picker_reader: None,
            // The cards say how long ago things happened.
            _tick: cx.spawn_in(window, async move |this, cx| loop {
                cx.background_executor().timer(Duration::from_secs(5)).await;
                let alive = this.update_in(cx, |view, window, cx| {
                    if messages::starting_is_over(&view.roster, &view.terminals, nerdr_client::time::Timestamp::now()) {
                        view.rebuild_cards(window, cx);
                    }
                    cx.notify();
                });
                if alive.is_err() {
                    break;
                }
            }),
            _pulse: cx.spawn_in(window, async move |this, cx| loop {
                cx.background_executor().timer(agents::PULSE).await;
                let alive = this.update_in(cx, |v, window, cx| {
                    v.mark_dwelled();
                    if v.pins.let_go(nerdr_client::time::Timestamp::now()) {
                        v.rebuild_cards(window, cx);
                    }
                    if v.active && v.terminals.iter().any(agents::pulses) {
                        let breath = agents::breath(nerdr_client::time::Timestamp::now().millis(), window.scale_factor());
                        if breath != v.breath {
                            v.breath = breath;
                            cx.notify();
                        }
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
        // So the sessions are in the search when you open it, and do not come in as you read.
        view.read_summaries(cx);
        if view.restore {
            view.restore_previous(cx);
        }
        match target {
            Target::Existing(id) => view.show(vec![id.clone()], &id, window, cx),
            Target::New => view.choosing = true,
        }
        cx.observe_window_appearance(window, |view, window, cx| {
            if view.follows_system {
                view.set_theme(crate::theme::of_system(window.appearance()), window, cx);
                cx.notify();
            }
        })
        .detach();
        cx.observe_window_activation(window, |view, window, cx| {
            if !view.shown {
                return;
            }
            view.active = window.is_window_active();
            // Cmd let go in another app never reaches us.
            if !view.active {
                view.leave_list(window, cx);
            } else {
                view.reread_settings(cx);
            }
            let focused = view.active;
            view.send(vec![InputEvent::Focus { focused }]);
            cx.notify();
        })
        .detach();
        view
    }

    pub fn set_shown(&mut self, shown: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.shown == shown {
            return;
        }
        self.shown = shown;
        self.active = shown && window.is_window_active();
        if shown {
            self.workspaces.switched = Some(std::time::Instant::now());
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(crate::workspace::SWITCHING).await;
                let _ = this.update(cx, |_, cx| cx.notify());
            })
            .detach();
        }
        if shown {
            self.reread_settings(cx);
        } else {
            self.leave_list(window, cx);
            let bar = &mut self.workspaces;
            (bar.naming, bar.menu, bar.closing) = (None, false, false);
        }
        let focused = self.active;
        self.send(vec![InputEvent::Focus { focused }]);
        cx.notify();
    }

    /// Right after the app starts, the shell's environment can take a second more.
    pub(crate) fn start(&mut self, params: StartParams, window: &Window, cx: &mut Context<Self>) {
        let (cols, rows) = self.fits(crate::frame::inner_size(window));
        let cols = if self.start_beside { cols / (self.panes.len() as u16 + 1) } else { cols };
        let params = StartParams { cols: Some(cols), rows: Some(rows), ..params };
        let links = self.claude_links && Labels::parse(&params.labels).for_claude;
        cx.spawn(async move |this, cx| {
            let mut env = cx.background_executor().spawn(async { shell_env::vars() }).await;
            if links {
                launch::with_links(&mut env);
            }
            let params = StartParams { env: Some(env), ..params };
            let _ = this.update(cx, |view, _| view.core.call::<TerminalStart>(params, Some(Pending::Start)));
        })
        .detach();
    }

    fn start_shell(&mut self, cwd: String, session: Option<SessionId>, window: &Window, cx: &mut Context<Self>) {
        let params = launch::shell(std::path::Path::new(&cwd), session.as_ref());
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
        let mut kept = std::collections::HashMap::new();
        for c in &mut self.terminals {
            let Some(id) = self.roster.registered(&c.id).map(|r| r.conversation.clone()) else { continue };
            let file = match self.replies.remove(&id) {
                Some((file, changed, said)) => Some((file, changed, said)),
                None => self.claude_code.transcript(&id).map(|f| (f, std::time::UNIX_EPOCH, None)),
            };
            let Some((file, changed, said)) = file else { continue };
            let now = std::fs::metadata(&file).and_then(|m| m.modified()).unwrap_or(changed);
            let said = if now != changed { last_reply(&file) } else { said };
            c.said = said.clone();
            kept.insert(id, (file, now, said));
        }
        self.replies = kept;
    }

    /// Reading the folders and conversations takes up to seconds, so the picker opens
    /// at once and gets them as they are read.
    pub fn open_picker(&mut self, cx: &mut Context<Self>) {
        let running: HashSet<ConversationId> =
            self.terminals.iter().filter_map(|c| self.roster.registered(&c.id)).map(|r| r.conversation.clone()).collect();
        let home = std::path::PathBuf::from(std::env::var("HOME").unwrap_or_default());
        let roots = match (&self.project_roots, shell_env::var(ROOTS_VARIABLE).filter(|v| !v.trim().is_empty())) {
            (Some(set), _) => Roots::parse(&set.join(":"), &home),
            (None, Some(value)) => Roots::parse(&value, &home),
            (None, None) => Roots::from_env(),
        };
        let picker = Picker::new(Search::new(false, self.claude_code.clone(), running, roots));
        let (tx, mut rx) = futures::channel::mpsc::unbounded();
        picker.search.read_in_background(move |found| {
            let _ = tx.unbounded_send(found);
        });
        self._picker_reader = Some(cx.spawn(async move |this, cx| {
            while let Some(found) = rx.next().await {
                let alive = this.update(cx, |view, cx| {
                    if let Some(p) = &mut view.picker {
                        p.field.selected = p.search.receive(found, p.field.selected);
                        cx.notify();
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        }));
        self.task = None;
        self.search = None;
        self.settings = None;
        self.help = None;
        self.news = None;
        self.picker = Some(picker);
    }

    /// The search shows what was read last, and gets the new when it has been read.
    /// The title, the first and last prompt, the folder and the branch of every
    /// conversation, which is what finding a session needs. Only what has grown is read
    /// again.
    pub fn read_summaries(&mut self, cx: &mut Context<Self>) {
        if self._summary_reader.is_some() || self._history_reader.is_some() {
            return;
        }
        let (mut history, claude_code) = ((*self.history).clone(), self.claude_code.clone());
        let (tx, mut read) = futures::channel::mpsc::unbounded();
        let spawned = std::thread::Builder::new().name("summaries".into()).spawn(move || {
            lower_priority();
            history.refresh_summaries(&claude_code, |so_far| {
                let _ = tx.unbounded_send(so_far.clone());
            });
            let _ = tx.unbounded_send(history);
        });
        if spawned.is_err() {
            return;
        }
        let mut expected = self.history_version;
        self._summary_reader = Some(cx.spawn(async move |this, cx| {
            while let Some(history) = read.next().await {
                let applied = this.update(cx, |view, cx| {
                    // The search in what was written has read them too, and more.
                    if view.history_version != expected {
                        return false;
                    }
                    view.set_history(history);
                    expected = view.history_version;
                    cx.notify();
                    true
                });
                if !matches!(applied, Ok(true)) {
                    break;
                }
            }
            let _ = this.update(cx, |view, cx| {
                view._summary_reader = None;
                cx.notify();
            });
        }));
    }

    /// Every transcript, for the search in what was written. What it has read so far is
    /// shown while it reads, the newest first.
    pub fn read_history(&mut self, cx: &mut Context<Self>) {
        if self._history_reader.is_some() {
            return;
        }
        let (mut history, claude_code) = ((*self.history).clone(), self.claude_code.clone());
        let (tx, mut read) = futures::channel::mpsc::unbounded();
        // The first time it reads every transcript, so it gets a thread of its own that the
        // system can give less than the window.
        let spawned = std::thread::Builder::new().name("history".into()).spawn(move || {
            lower_priority();
            history.refresh_with(&claude_code, |so_far| {
                let _ = tx.unbounded_send(so_far.clone());
            });
            let _ = tx.unbounded_send(history);
        });
        if spawned.is_err() {
            return;
        }
        self._history_reader = Some(cx.spawn(async move |this, cx| {
            while let Some(history) = read.next().await {
                let alive = this.update(cx, |view, cx| {
                    view.set_history(history);
                    cx.notify();
                });
                if alive.is_err() {
                    return;
                }
            }
            let _ = this.update(cx, |view, cx| {
                view._history_reader = None;
                cx.notify();
            });
        }));
    }

    fn set_history(&mut self, history: nerdr_client::history::History) {
        self.history = std::sync::Arc::new(history);
        self.history_version += 1;
    }

    pub fn reading_summaries(&self) -> bool {
        self._summary_reader.is_some()
    }

    pub fn reading_messages(&self) -> bool {
        self._history_reader.is_some()
    }

    pub fn pick(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = &mut self.picker else { return };
        p.field.selected = i;
        let Some((folder, conversation)) = p.search.hit(i).map(|k| (k.folder.clone(), k.conversation.clone())) else { return };
        self.picker = None;
        self.start(launch::claude(&folder, Launch { conversation: conversation.as_ref(), ..Launch::default() }), window, cx);
    }

    /// `None` goes back to the size the app started with.
    fn set_zoom(&mut self, step: Option<f32>, window: &mut Window) {
        let size = step.map_or(self.base_size, |s| f32::from(self.metrics.size) + s);
        let size = size.clamp(crate::settings::MIN_FONT_SIZE, crate::settings::MAX_FONT_SIZE);
        self.set_font(self.metrics.regular.family.clone(), size, window);
    }

    pub fn set_font(&mut self, family: SharedString, size: f32, window: &mut Window) {
        self.metrics = Metrics::new(family, size, window);
        self.panes.iter_mut().for_each(Pane::forget_paint);
        window.set_rem_size(gpui::px(scale::REM * self.zoom()));
        self.core.call::<DisplaySet>(display(self.theme, &self.metrics, window), None);
    }

    pub fn set_theme(&mut self, theme: &'static Theme, window: &mut Window, cx: &mut App) {
        self.theme = theme;
        crate::diff::set_theme(theme, cx);
        self.panes.iter_mut().for_each(Pane::forget_paint);
        self.core.call::<DisplaySet>(display(theme, &self.metrics, window), None);
    }

    /// How much bigger the terminal is than the default size, which the rest of the window
    /// follows. From the default and not the chosen size, so the setting scales the window as
    /// Cmd+ and Cmd− do.
    pub fn zoom(&self) -> f32 {
        f32::from(self.metrics.size) / crate::settings::DEFAULT_FONT_SIZE
    }

    pub(crate) fn link_at(&self, p: Point<Pixels>) -> Option<(usize, links::Link)> {
        self.panes.iter().enumerate().find_map(|(i, pane)| {
            let (col, row) = pane.cell_under(&self.metrics, p)?;
            let link = match pane.scroll {
                0 => links::at(&pane.screen.rows, col, row),
                _ => {
                    let rows: Vec<_> = pane.shown().map(|l| pane.line(l).cloned().unwrap_or_default()).collect();
                    links::at(&rows, col, row)
                }
            };
            link.map(|l| (i, l))
        })
    }

    fn pane(&self) -> Option<&Pane> {
        self.panes.get(self.focused)
    }

    fn pane_of(&self, id: &TerminalId) -> Option<usize> {
        self.panes.iter().position(|p| p.id == *id)
    }

    /// On the screen now: with zoom only the one with the keys.
    pub fn showing(&self, id: &TerminalId) -> bool {
        self.pane_of(id).is_some_and(|i| !self.zoomed || i == self.focused)
    }

    pub fn focused_pane(&self) -> usize {
        self.focused
    }

    pub fn split_panes(&self) -> bool {
        self.panes.len() > 1
    }

    pub fn in_space(&self, c: &Card) -> bool {
        self.space.as_ref().is_some_and(|s| c.session == *s || c.id == s.as_str())
    }

    /// Zoom on pane `i`, or back to all of them when it is the one zoomed.
    pub fn zoom_pane(&mut self, i: usize, window: &mut Window) {
        let off = self.zoomed && i == self.focused;
        self.focus_pane(i, window);
        self.zoomed = !off && self.panes.len() > 1;
    }

    pub fn zoomed(&self) -> bool {
        self.zoomed
    }

    pub fn toggle_zoom(&mut self) {
        self.zoomed = !self.zoomed && self.panes.len() > 1;
    }

    /// The panes on the screen, column by column from the left, each from the top.
    fn columns(&self) -> Vec<Vec<usize>> {
        if self.zoomed && !self.panes.is_empty() {
            return vec![vec![self.focused]];
        }
        self.layout()
    }

    /// The columns as they stand without zoom.
    fn layout(&self) -> Vec<Vec<usize>> {
        let mut columns: Vec<Vec<usize>> = Vec::new();
        for (i, pane) in self.panes.iter().enumerate() {
            match columns.last_mut() {
                Some(column) if pane.stacked => column.push(i),
                _ => columns.push(vec![i]),
            }
        }
        columns
    }

    pub(crate) fn drag_split(&mut self, x: Pixels) {
        let (Some(first), Some(last)) = (self.panes.first(), self.panes.last()) else { return };
        let pad = self.zoom() * (PADDING_SIDE + BORDER);
        let (left, right) = (f32::from(first.bounds.left()) - pad, f32::from(last.bounds.right()) + pad);
        if right > left {
            self.split = ((f32::from(x) - left) / (right - left)).clamp(0.15, 0.85);
        }
    }

    fn fits(&self, viewport: Size<Pixels>) -> (u16, u16) {
        let (left, above) = if self.list_hidden { (INSET, topbar::HEIGHT) } else { (0.0, topbar::HEIGHT + topbar::TITLE_HEIGHT) };
        let z = self.zoom();
        let w = f32::from(viewport.width) - z * (self.shown_list_width() + left + INSET + 2.0 * BORDER + 2.0 * PADDING_SIDE);
        let h = f32::from(viewport.height) - z * (above + INSET + 2.0 * BORDER + PADDING_TOP + PADDING_BOTTOM);
        self.metrics.cells_in(w, h)
    }

    pub fn current(&self) -> Option<&TerminalId> {
        self.pane().map(|p| &p.id)
    }

    pub fn card_of(&self, id: &TerminalId) -> Option<&Card> {
        self.terminals.iter().find(|c| c.has(id.as_str()))
    }

    /// A shell in a Claude's session also has its card, so `card_of` cannot tell.
    pub(super) fn focused_is_claude(&self) -> bool {
        self.pane().is_some_and(|p| self.terminals.iter().any(|c| c.id == p.id && c.badge.is_some()))
    }

    /// The card whose session you are in.
    pub fn here(&self) -> Option<&Card> {
        self.card_of(self.current()?)
    }

    /// A new shell beside the ones shown, in the session you are in.
    pub fn new_shell(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (folder, session) = match self.here() {
            Some(c) => (c.folder.display().to_string(), Some(c.session.clone())),
            None => (std::env::current_dir().map(|d| d.display().to_string()).unwrap_or_else(|_| "/".into()), None),
        };
        self.start_beside = true;
        self.start_shell(folder, session, window, cx);
    }

    /// To the pane that way, and from the one furthest left into the list. Into the list takes
    /// a new press, so holding the key stops at the edge. With zoom the next pane gets the zoom.
    /// A hidden list stays hidden, since showing it would resize every terminal twice.
    pub(crate) fn go(&mut self, dir: Dir, held: bool, window: &mut Window) {
        match neighbour(&self.layout(), self.focused, dir) {
            Some(i) => self.focus_pane(i, window),
            None if dir == Dir::Left && !held && !self.list_hidden => self.in_list = true,
            None => {}
        }
    }

    pub(crate) fn leave_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.in_list = false;
        self.place_held(window, cx);
    }

    /// The cards that moved while you aimed at one, go to their places now.
    fn place_held(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.holds_cards() && self.pins.release() {
            self.rebuild_cards(window, cx);
        }
    }

    /// While you step through the list with Cmd, none of the cards move under you. Under
    /// the pointer they move at once, since a card that turned blue and moved later looked
    /// made up.
    pub(crate) fn holds_cards(&self) -> bool {
        self.in_list
    }

    /// The row above or under, which the window shows at once.
    pub(crate) fn step_list(&mut self, up: bool, window: &mut Window, cx: &mut Context<Self>) {
        let rows = agents::rows(self);
        let at = self.current().and_then(|here| rows.iter().position(|id| id == here));
        let next = if up { at.map_or(Some(0), |i| i.checked_sub(1)) } else { Some(at.map_or(0, |i| i + 1)) };
        if let Some(id) = next.and_then(|i| rows.get(i)).cloned() {
            self.switch_to(id, window, cx);
        }
    }

    pub fn panel(&self) -> nerdr_core_protocol::display::Rgb {
        self.theme.panel()
    }

    pub fn line(&self) -> nerdr_core_protocol::display::Rgb {
        self.theme.ink(self.terminal_bg(), 0.18)
    }

    pub(crate) fn terminal_bg(&self) -> nerdr_core_protocol::display::Rgb {
        self.pane().map_or(self.theme.background, |p| p.background(self.theme))
    }

    pub fn title(&self) -> &str {
        self.pane().map_or("", |p| p.title.as_str())
    }

    pub fn shown_list_width(&self) -> f32 {
        if self.list_hidden { 0.0 } else { self.list_width }
    }

    pub fn toggle_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.list_hidden = !self.list_hidden;
        self.focus.focus(window, cx);
    }

    pub fn choose_layout(&mut self, layout: Layout) {
        self.layout = layout;
        self.save_settings();
    }

    pub fn toggle_color(&mut self) {
        self.colors = if self.colors > 0 { 0 } else { self.colors_on };
        self.save_settings();
    }

    /// Read again when the window or the space comes forward: the colors so they can be tried
    /// in the file while nerdr runs, and what the front page asks for, since each space has its
    /// own view and would otherwise write back what it read when it was made.
    fn reread_settings(&mut self, cx: &mut Context<Self>) {
        let read = cx.background_executor().spawn(async { crate::settings::Saved::load() });
        cx.spawn(async move |this, cx| {
            let saved = read.await;
            this.update(cx, |view, cx| {
                let fresh = (saved.get("glow").map(str::to_string), saved.colors(), saved.tint(), saved.asked(), saved.get("restore") == Some("on"), saved.get("updates").map(|v| v == "on"));
                let now = (view.glow.clone(), view.colors, view.tint, view.asked.clone(), view.restore, view.updates);
                if fresh != now {
                    (view.glow, view.colors, view.tint, view.asked, view.restore, view.updates) = fresh;
                    cx.notify();
                }
            })
        })
        .detach();
    }

    pub fn shows_front(&self) -> bool {
        self.error.is_none() && self.panes.is_empty() && !self.choosing
    }

    pub fn glows(&self) -> [nerdr_core_protocol::display::Rgb; 2] {
        crate::theme::glows(self.glow.as_deref())
    }

    pub fn step_colors(&mut self, step: i32) {
        self.colors = (self.colors as i32 + step * COLORS_STEP as i32).clamp(0, MAX_COLORS as i32) as u8;
        if self.colors > 0 {
            self.colors_on = self.colors;
        }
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

    pub fn toggle_batches(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.batches = !self.batches;
        self.save_settings();
        self.rebuild_cards(window, cx);
    }

    pub fn toggle_batch(&mut self, id: &TerminalId) {
        if !self.open_batches.remove(id) {
            self.open_batches.insert(id.clone());
        }
    }

    pub fn popup_open(&self) -> bool {
        self.picker.is_some() || self.task.is_some() || self.search.is_some() || self.settings.is_some() || self.help.is_some() || self.news.is_some() || self.workspaces.naming.is_some()
    }

    /// With a connection of its own, since each start waits for the one before it.
    fn restore_previous(&mut self, cx: &mut Context<Self>) {
        self.restoring = true;
        let links = self.claude_links;
        let core = self.core.address().clone();
        cx.spawn(async move |this, cx| {
            let done = cx
                .background_executor()
                .spawn(async move {
                    let mut env = shell_env::vars();
                    if links {
                        launch::with_links(&mut env);
                    }
                    nerdr_client::restore::restore_all(&core, &env)
                })
                .await;
            let _ = this.update(cx, |view, cx| {
                view.restoring = false;
                match done {
                    Ok(o) if !o.failed.is_empty() => {
                        eprintln!("nerdr-app: {:?}", o.failed);
                        let names: Vec<&str> = o.failed.iter().map(|f| f.session_name.as_str()).collect();
                        view.error = Some(format!("Fikk ikke åpnet igjen: {}", names.join(", ")));
                    }
                    Ok(_) => {}
                    Err(e) => {
                        eprintln!("nerdr-app: {e:?}");
                        view.error = Some("Fikk ikke åpnet sesjonene igjen".into());
                    }
                }
                view.refresh_list();
                cx.notify();
            });
        })
        .detach();
    }

    pub fn save_settings(&self) {
        let groups = match self.layout {
            Layout::Inbox => "inbox",
            Layout::ByState => "state",
            Layout::ActiveDone => "active",
        };
        // Versions before the scale read only `look`.
        let look = if self.colors > 0 { "color" } else { "flat" };
        let said = if self.replies_shown { "on" } else { "off" };
        let batches = if self.batches { "on" } else { "off" };
        let mut folded: Vec<&str> = self.folded.iter().map(String::as_str).collect();
        folded.sort();
        let theme = if self.follows_system { crate::theme::SYSTEM } else { self.theme.name };
        let mut text = format!("theme={}\ngroups={groups}\nlook={look}\ncolors={}\nsaid={said}\nbatches={batches}\nfolded={}\n", theme, self.colors, folded.join(","));
        if !self.asked.is_empty() {
            text += &format!("asked={}\n", self.asked.join(","));
        }
        if let Some(on) = self.updates {
            text += &format!("updates={}\n", if on { "on" } else { "off" });
        }
        if let Some(glow) = &self.glow {
            text += &format!("glow={glow}\n");
        }
        text += &format!("restore={}\n", if self.restore { "on" } else { "off" });
        if !self.fullscreen_hint {
            text += "fullscreen_hint=off\n";
        }
        if self.animations {
            text += "animations=on\n";
        }
        if !self.linger {
            text += "linger=off\n";
        }
        if self.inbox_below {
            text += "inbox=bottom\n";
        }
        if !self.claude_links {
            text += "links=off\n";
        }
        if !self.image_preview {
            text += "image_preview=off\n";
        }
        if let Some(v) = &self.skipped {
            text += &format!("skipped={v}\n");
        }
        if let Some(roots) = &self.project_roots {
            text += &format!("project_roots={}\n", roots.join(":"));
        }
        if let Some(font) = &self.chosen_font {
            text += &format!("font={font}\n");
        }
        if let Some(size) = self.chosen_size {
            text += &format!("font_size={size}\n");
        }
        crate::settings::save(&text);
    }

    /// The diff the terminal you are in shows instead of its screen.
    pub(crate) fn diff(&self) -> Option<&crate::diff::Diff> {
        self.diff_of(self.current()?)
    }

    fn diff_of(&self, id: &TerminalId) -> Option<&crate::diff::Diff> {
        self.diff_shown.contains(id).then(|| self.diffs.get(id).map(|(_, d)| d)).flatten()
    }

    pub(crate) fn toggle_diff(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.current().cloned() else { return };
        if self.diff_shown.remove(&id) {
            // The next Cmd+D tries again, after a git init or once the PR can be fetched.
            if matches!(self.diffs.get(&id), Some((_, Err(_)))) {
                self.diffs.remove(&id);
            }
            self.focus.focus(window, cx);
            return;
        }
        if !self.focused_is_claude() {
            return;
        }
        let Some(source) = self.card_of(&id).map(agents::diff_source) else { return };
        if read_again(self.diffs.get(&id).map(|(s, _)| s), &source) {
            self.open_diff(&id, window, cx);
        }
        self.diff_shown.insert(id);
    }

    /// What `nerdr diff` asked for since the last list. What it asked before the app
    /// started, waits for Cmd+D.
    pub(super) fn show_asked_diffs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let asked: std::collections::HashMap<TerminalId, u64> =
            self.terminals.iter().filter_map(|c| Some((c.id.clone(), c.diff.as_ref()?.asked.millis()))).collect();
        let Some(seen) = self.diff_asked.replace(asked.clone()) else { return };
        for (id, _) in asked.into_iter().filter(|(id, bedt)| seen.get(id) != Some(bedt)) {
            self.open_diff(&id, window, cx);
            self.diff_shown.insert(id);
        }
    }

    /// The source `nerdr diff` asked for in the terminal, or else its folder.
    fn open_diff(&mut self, id: &TerminalId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(card) = self.card_of(id) else { return };
        let asked = card.diff.as_ref().map(|d| d.asked);
        let source = agents::diff_source(card);
        let waiting = source.pr.as_ref().map_or_else(|| "Leser diffen …".to_string(), |url| format!("Henter {url} …"));
        self.diffs.insert(id.clone(), (source.clone(), Err(waiting)));
        let terminal = id.clone();
        cx.spawn_in(window, async move |this, cx| {
            let (folder, pr) = (source.folder.clone(), source.pr.clone());
            let read = cx.background_executor().spawn(async move { crate::diff::read(&folder, pr.as_deref()) }).await;
            let _ = this.update_in(cx, |v, window, cx| {
                // A read that has been overtaken, by `nerdr diff` or a Cmd+D in another folder.
                if v.card_of(&terminal).and_then(|c| c.diff.as_ref()).map(|d| d.asked) != asked
                    || v.diffs.get(&terminal).map(|(s, _)| s) != Some(&source)
                {
                    return;
                }
                let size = f32::from(v.metrics.size);
                let diff = read.and_then(|read| crate::diff::open(read, size, cx));
                v.set_diff(terminal, source, diff, window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn set_diff(&mut self, id: TerminalId, source: crate::diff::Source, diff: crate::diff::Diff, window: &mut Window, cx: &mut Context<Self>) {
        if let Ok(view) = &diff {
            cx.subscribe_in(view, window, |v, _, e: &jetdiff_ui::OpenSource, window, cx| v.open_editor(e, window, cx)).detach();
            let terminal = id.clone();
            cx.subscribe(view, move |v, _, e: &jetdiff_ui::CommentWritten, _| v.send_comment(&terminal, e)).detach();
        }
        self.diffs.insert(id, (source, diff));
    }

    fn send_comment(&mut self, terminal: &TerminalId, e: &jetdiff_ui::CommentWritten) {
        // Enter in a shell would run the comment.
        let Some(card) = self.terminals.iter().find(|c| c.id == *terminal && c.claude_pid.is_some()) else { return };
        let Some((source, _)) = self.diffs.get(terminal) else { return };
        let path = std::path::Path::new(&e.path);
        let path = path.strip_prefix(&source.folder).unwrap_or(path);
        let version = match e.side {
            jetdiff_viewmodel::Side::Left => "gammel kode",
            jetdiff_viewmodel::Side::Right => "ny kode",
        };
        let pr = source.pr.as_deref().and_then(crate::diff::pr_number);
        let pr = pr.map(|n| format!("PR #{n}, ")).unwrap_or_default();
        let text = format!("Kommentar på {pr}{}:{} ({version}), `{}`:\n{}", path.display(), e.line, e.code.trim(), e.text);
        // In a question, Enter would pick what is selected, often Yes.
        if agents::asks(card) {
            self.queued_comments.entry(terminal.clone()).or_default().push(text);
        } else {
            self.submit(terminal, text);
        }
    }

    /// Pasted and then Enter, as a message is, so Claude reads it at once or after what it is doing.
    fn submit(&mut self, terminal: &TerminalId, text: String) {
        let enter = KeyEvent { key: Key::Enter, mods: Vec::new(), action: KeyAction::Press, text: None, unshifted: None };
        let events = vec![InputEvent::Paste { text, allow_unsafe: true }, InputEvent::Key(enter)];
        self.core.call::<TerminalInput>(InputParams { id: terminal.to_string(), events }, None);
    }

    /// After a new list. Comments for a terminal that is gone, go with it.
    pub(super) fn send_queued_comments(&mut self) {
        let queued = std::mem::take(&mut self.queued_comments);
        for (terminal, texts) in queued {
            match self.terminals.iter().find(|c| c.id == terminal) {
                Some(card) if agents::asks(card) => {
                    self.queued_comments.insert(terminal, texts);
                }
                Some(_) => texts.into_iter().for_each(|text| self.submit(&terminal, text)),
                None => {}
            }
        }
    }

    /// Neovim beside the diff, in the agent's session, and back to the diff when it exits.
    fn open_editor(&mut self, e: &jetdiff_ui::OpenSource, window: &mut Window, cx: &mut Context<Self>) {
        let Some(from) = self.current().cloned() else { return };
        let Some(card) = self.card_of(&from) else { return };
        let params = StartParams {
            command: vec!["nvim".into(), format!("+{}", e.line), e.path.display().to_string()],
            cwd: card.folder.display().to_string(),
            labels: Labels::for_shell_start(),
            session: Some(card.session.to_string()),
            ..StartParams::default()
        };
        self.editor_from = Some(from);
        self.start_beside = true;
        self.start(params, window, cx);
    }

    pub fn close_focused(&mut self) {
        if let Some(id) = self.current().cloned() {
            self.close(&id);
        }
    }

    /// A card takes its shells with it; a shell goes alone.
    pub fn close(&mut self, id: &TerminalId) {
        let mut ids = vec![id.clone()];
        if let Some(c) = self.terminals.iter().find(|c| c.id == *id) {
            ids.extend(c.tabs.iter().map(|s| s.id.clone()));
        }
        for id in ids {
            self.stopping.insert(id.clone());
            self.core.call::<TerminalStop>(IdParams { id: id.to_string() }, None);
        }
    }
}

impl gpui::EventEmitter<crate::workspace::Event> for TerminalView {}

impl Focusable for TerminalView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Dir {
    Left,
    Right,
    Up,
    Down,
}

fn read_again(cached: Option<&crate::diff::Source>, now: &crate::diff::Source) -> bool {
    cached != Some(now)
}

/// Across columns it is the pane at the same height, since the panes in a column are as high
/// as each other, and the upper one when it is between two.
fn neighbour(columns: &[Vec<usize>], focused: usize, dir: Dir) -> Option<usize> {
    let (c, r) = columns.iter().enumerate().find_map(|(c, col)| col.iter().position(|&i| i == focused).map(|r| (c, r)))?;
    match dir {
        Dir::Up => columns[c].get(r.checked_sub(1)?).copied(),
        Dir::Down => columns[c].get(r + 1).copied(),
        Dir::Left | Dir::Right => {
            let to = if dir == Dir::Left { c.checked_sub(1)? } else { c + 1 };
            let column = columns.get(to)?;
            let middle = (r as f32 + 0.5) / columns[c].len() as f32;
            column.get(((middle * column.len() as f32 - 0.001).max(0.0) as usize).min(column.len().saturating_sub(1))).copied()
        }
    }
}

/// Below the window, but not background, which throttles the disk too and made the read
/// seven times slower.
#[cfg(target_os = "macos")]
fn lower_priority() {
    const QOS_CLASS_UTILITY: u32 = 0x11;
    unsafe extern "C" {
        fn pthread_set_qos_class_self_np(qos_class: u32, relative_priority: i32) -> i32;
    }
    // SAFETY: Only changes the priority of the thread that calls it.
    unsafe {
        pthread_set_qos_class_self_np(QOS_CLASS_UTILITY, 0);
    }
}

/// On Linux each thread has its own nice value.
#[cfg(target_os = "linux")]
fn lower_priority() {
    // SAFETY: With 0 it only changes the thread that calls it.
    unsafe {
        libc::setpriority(libc::PRIO_PROCESS, 0, 10);
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn lower_priority() {}

#[cfg(test)]
mod tests {
    use super::{Dir, neighbour, read_again};
    use crate::diff::Source;

    #[test]
    fn cmd_d_reads_the_diff_again_when_the_terminal_has_moved_to_another_folder() {
        let source = |folder: &str| Source { folder: folder.into(), pr: None };
        let checkout = source("/repo");
        let worktree = source("/repo/.claude/worktrees/b");
        assert!(read_again(None, &checkout));
        assert!(!read_again(Some(&checkout), &checkout), "the file and scroll stay while the folder is the same");
        assert!(read_again(Some(&checkout), &worktree));
        let pr = Source { pr: Some("https://github.com/eier/repo/pull/1".into()), ..checkout.clone() };
        assert!(read_again(Some(&checkout), &pr));
    }

    #[test]
    fn up_and_down_stay_in_the_column_and_stop_at_its_ends() {
        let columns = vec![vec![0], vec![1, 2]];
        assert_eq!(neighbour(&columns, 1, Dir::Down), Some(2));
        assert_eq!(neighbour(&columns, 2, Dir::Up), Some(1));
        assert_eq!(neighbour(&columns, 1, Dir::Up), None);
        assert_eq!(neighbour(&columns, 0, Dir::Down), None);
    }

    #[test]
    fn to_the_side_is_the_pane_at_the_same_height() {
        let columns = vec![vec![0], vec![1, 2], vec![3, 4, 5]];
        assert_eq!(neighbour(&columns, 0, Dir::Right), Some(1));
        assert_eq!(neighbour(&columns, 1, Dir::Left), Some(0));
        assert_eq!(neighbour(&columns, 1, Dir::Right), Some(3));
        assert_eq!(neighbour(&columns, 2, Dir::Right), Some(5));
        assert_eq!(neighbour(&columns, 4, Dir::Left), Some(1));
        assert_eq!(neighbour(&columns, 3, Dir::Right), None);
        assert_eq!(neighbour(&columns, 0, Dir::Left), None);
    }

    #[test]
    fn nothing_without_panes() {
        assert_eq!(neighbour(&[], 0, Dir::Down), None);
    }
}
