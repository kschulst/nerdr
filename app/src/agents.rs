use std::collections::HashSet;
use std::time::Duration;

use gpui::{
    AnyElement, BoxShadow, Context, Div, FontWeight, Hsla, MouseButton, MouseDownEvent, SharedString, Stateful, Window, div,
    linear_color_stop, linear_gradient, point, prelude::*, svg,
};

use crate::scale::px;
use crate::shortcuts::{self, Command};
use nerdr_core_protocol::terminal::ListResult;
use nerdr_kjerne::merke::Merke;
use nerdr_kjerne::terminaler::{self, Terminal};

use crate::terminal::TerminalView;
use crate::theme::{UI_FONT, hsla};


pub const WIDTH: f32 = 310.0;
pub const MIN_WIDTH: f32 = 200.0;
pub const MAX_WIDTH: f32 = 640.0;

/// What a card shows, worked out once per list instead of on every frame.
pub struct Card {
    pub id: String,
    title: String,
    merke: Option<Merke>,
    /// Claudes you have seen, and terminals that are not Claudes.
    idle: bool,
    /// The group the card is listed in, which for the pinned card is the one it had
    /// when you went in.
    listed_idle: bool,
    listed_since: u64,
    since: u64,
    project: String,
    branch: Option<String>,
    pub folder: std::path::PathBuf,
    pub claude_pid: Option<u32>,
    pub session: String,
    pub diff: Option<terminaler::Diffkilde>,
    /// The other terminals in the session, in a tree under the agent.
    pub shells: Vec<Shell>,
    /// The first line of what the Claude last said, filled in by the view.
    pub said: Option<String>,
    /// The terminal that started it with `nerdr ny`.
    parent: Option<String>,
    /// The card at the top of the ones that started it, or the terminal when that is gone.
    /// The card at the top has its own id.
    pub batch: Option<String>,
    batch_place: Option<Place>,
}

pub struct Shell {
    pub id: String,
    program: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    idle: bool,
    since: u64,
}

/// The places the card and the batch you are in had when you went in, so they do not move
/// while you work there.
#[derive(Default)]
pub struct Pins {
    card: Option<(String, Place)>,
    batch: Option<(String, Place)>,
}

impl Pins {
    /// Before being the current one counts as seen. Going between the agent and its shells,
    /// or between those in a batch, keeps the place it had when you came.
    pub fn enter(&mut self, cards: &[Card], c: &Card) {
        if self.card.as_ref().is_none_or(|(id, _)| *id != c.id) {
            self.card = Some((c.id.clone(), c.place()));
        }
        match &c.batch {
            Some(b) if self.batch.as_ref().is_none_or(|(id, _)| id != b) => {
                self.batch = Some((b.clone(), batch_place(cards, b, |c| c.place())));
            }
            Some(_) => {}
            None => self.batch = None,
        }
    }
}

/// With the one that does most: active while one of them is, from when that last changed.
fn batch_place(cards: &[Card], id: &str, place: impl Fn(&Card) -> Place) -> Place {
    let members: Vec<Place> = cards.iter().filter(|c| c.batch.as_deref() == Some(id)).map(place).collect();
    let idle = members.iter().all(|p| p.idle);
    let since = members.iter().filter(|p| idle || !p.idle).map(|p| p.since).max().unwrap_or(0);
    Place { idle, since }
}

impl Card {
    pub fn asks(&self) -> bool {
        self.merke == Some(Merke::Spør)
    }

    /// Whether the card moves, so the list has to be drawn again on the pulse.
    pub fn pulses(&self) -> bool {
        self.merke == Some(Merke::Jobber)
    }

    /// What `nerdr diff` asked for, or else the folder the terminal is in.
    pub fn diff_source(&self) -> crate::diff::Source {
        match &self.diff {
            Some(d) => crate::diff::Source { folder: d.mappe.clone(), pr: d.pr.clone() },
            None => crate::diff::Source { folder: self.folder.clone(), pr: None },
        }
    }

    pub fn place(&self) -> Place {
        Place { idle: self.idle, since: self.since }
    }

    pub fn merke(&self) -> Option<Merke> {
        self.merke
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn project(&self) -> &str {
        &self.project
    }

    pub fn branch(&self) -> Option<&str> {
        self.branch.as_deref()
    }

    pub fn since(&self) -> u64 {
        self.since
    }

    /// Whether the terminal is the agent's or one of the shells with it.
    pub fn has(&self, id: &str) -> bool {
        self.id == id || self.shells.iter().any(|s| s.id == id)
    }
}

/// The exited terminals, and cards for the running ones: active first and idle under, the
/// last changed on top, as in the TUI. The current one and its batch keep their place
/// (`pins`) so they do not move while you work in them.
pub fn from_list(list: ListResult, current: Option<&str>, batches: bool, pins: &mut Pins) -> (Vec<Terminal>, Vec<Card>) {
    let mut all: Vec<Terminal> = list.terminals.iter().map(|t| terminaler::fra_kjernen(t, &list.sessions)).collect();
    let session = |t: &Terminal| t.sesjon.trim_start_matches('s').parse::<u64>().unwrap_or(u64::MAX);
    all.sort_by_key(|t| (session(t), terminaler::nummer(&t.id)));
    let (exited, running): (Vec<_>, Vec<_>) = all.into_iter().partition(|t| t.avsluttet.is_some());
    let mut cards: Vec<Card> = agents(&running)
        .into_iter()
        .map(|(t, shells)| Card {
            shells: shells.into_iter().map(|s| Shell { id: s.id.clone(), program: s.fanenavn().to_string() }).collect(),
            parent: t.forelder.clone().filter(|_| batches),
            ..card(t, current == Some(t.id.as_str()))
        })
        .collect();
    place_cards(&mut cards, current, pins);
    (exited, cards)
}

fn place_cards(cards: &mut [Card], current: Option<&str>, pins: &mut Pins) {
    let batches: Vec<Option<String>> = cards.iter().map(|c| batch_of(cards, c)).collect();
    let tops: HashSet<String> = batches.iter().flatten().cloned().collect();
    for (c, b) in cards.iter_mut().zip(batches) {
        c.batch = b.or_else(|| tops.contains(&c.id).then(|| c.id.clone()));
    }
    match cards.iter().find(|c| current.is_some_and(|id| c.has(id))) {
        Some(c) => pins.enter(cards, c),
        None => pins.batch = None,
    }
    let place = |c: &Card| match &pins.card {
        Some((id, p)) if *id == c.id => *p,
        _ => c.place(),
    };
    // Stable, so equal times keep the order above.
    cards.sort_by(|a, b| {
        let (a, b) = (place(a), place(b));
        a.idle.cmp(&b.idle).then(b.since.cmp(&a.since))
    });
    for c in cards.iter_mut() {
        let p = place(c);
        (c.listed_idle, c.listed_since) = (p.idle, p.since);
        // You are looking at it, but it keeps its color while it keeps its place.
        if !c.listed_idle && c.merke == Some(Merke::Sett) && current == Some(c.id.as_str()) {
            c.merke = Some(Merke::Ulest);
        }
    }
    let listed = |c: &Card| Place { idle: c.listed_idle, since: c.listed_since };
    let places: Vec<Option<Place>> = cards
        .iter()
        .map(|c| {
            let b = c.batch.as_deref()?;
            Some(match &pins.batch {
                Some((id, p)) if id == b => *p,
                _ => batch_place(cards, b, listed),
            })
        })
        .collect();
    for (c, p) in cards.iter_mut().zip(places) {
        c.batch_place = p;
    }
}

/// Those a Claude started, and those they started in turn, are one batch under the first.
fn batch_of(cards: &[Card], c: &Card) -> Option<String> {
    let mut at = c.parent.clone()?;
    for _ in 0..8 {
        let Some(p) = cards.iter().find(|p| p.has(&at)) else { break };
        if p.id == c.id {
            return None;
        }
        match &p.parent {
            Some(next) => at = next.clone(),
            None => return Some(p.id.clone()),
        }
    }
    Some(at)
}

/// Each Claude is an agent, and so is a session without one, on the first terminal that
/// runs a program. The rest of the session goes with its first agent. `running` is in
/// session order.
fn agents(running: &[Terminal]) -> Vec<(&Terminal, Vec<&Terminal>)> {
    let mut out = Vec::new();
    for session in running.chunk_by(|a, b| a.sesjon == b.sesjon) {
        let claudes: Vec<&Terminal> = session.iter().filter(|t| t.claude).collect();
        let lead = claudes.first().copied().or_else(|| session.iter().find(|t| t.kjører_program())).unwrap_or(&session[0]);
        out.push((lead, session.iter().filter(|t| !t.claude && t.id != lead.id).collect()));
        out.extend(claudes.into_iter().skip(1).map(|t| (t, Vec::new())));
    }
    out
}

fn card(t: &Terminal, current: bool) -> Card {
    let claude = t.claude(None);
    let merke = nerdr_kjerne::agent::agent(t, None, false).map(|a| match a.merke(t.sett.unwrap_or(0)) {
        // You are looking at it, so it is not unread.
        Merke::Ulest if current => Merke::Sett,
        m => m,
    });
    let repo = nerdr_kjerne::git::les(&t.mappe);
    let status_title = t.status.as_ref().and_then(|s| s.title.clone()).filter(|s| !s.is_empty());
    Card {
        id: t.id.clone(),
        title: nerdr_kjerne::tekst::eget_navn(t, repo.as_ref())
            .map(str::to_string)
            .or_else(|| task(t))
            .or(status_title)
            .unwrap_or_else(|| t.fanenavn().to_string()),
        merke,
        idle: merke.is_none_or(|m| m == Merke::Sett),
        listed_idle: false,
        listed_since: 0,
        since: if claude.endret > 0 { claude.endret } else { t.startet },
        project: nerdr_kjerne::tekst::sted(t, repo.as_ref()),
        branch: repo.and_then(|r| r.branch),
        folder: t.mappe.clone(),
        claude_pid: t.claude.then_some(t.pid),
        session: t.sesjon.clone(),
        diff: t.diff.clone(),
        shells: Vec::new(),
        said: None,
        parent: t.forelder.clone(),
        batch: None,
        batch_place: None,
    }
}

/// A Claude that reports its state to the core titles itself without the spinner in
/// front, which `oppgave` looks for.
fn task(t: &Terminal) -> Option<String> {
    if let Some(o) = t.oppgave() {
        return Some(o.to_string());
    }
    let title = t.tittel.trim();
    (t.claude && !title.is_empty() && title != t.fanenavn()).then(|| title.to_string())
}

pub fn ago(since: u64, now: u64) -> String {
    let s = now.saturating_sub(since) / 1000;
    match s {
        0..60 => format!("{s}s"),
        60..3600 => format!("{}m", s / 60),
        3600..86400 => format!("{}t", s / 3600),
        _ => format!("{}d", s / 86400),
    }
}

struct Look {
    theme: &'static crate::theme::Theme,
    now: u64,
    mono: SharedString,
    scale: f32,
    zoom: f32,
    dim: Hsla,
    panel_top: Hsla,
    panel_bottom: Hsla,
    hovered_more: Hsla,
    bright: Hsla,
    quiet: Hsla,
    ask: Hsla,
    failed: Hsla,
    done: Hsla,
    busy: Hsla,
    ring: bool,
}

impl Look {
    fn new(view: &TerminalView, scale: f32) -> Look {
        let theme = view.theme;
        let panel = view.panel();
        Look {
            theme,
            now: nerdr_kjerne::nå_ms(),
            mono: view.metrics.regular.family.clone(),
            scale: scale * view.zoom(),
            zoom: view.zoom(),
            dim: hsla(theme.on_list(0.55)),
            panel_top: hsla(theme.sink(panel, 0.45)),
            panel_bottom: hsla(theme.sink(panel, 0.6)),
            hovered_more: hsla(theme.ink(theme.background, 0.16)),
            bright: hsla(theme.foreground),
            quiet: hsla(theme.on_list(0.35)),
            ask: hsla(theme.accent),
            failed: hsla(theme.ansi[1]),
            done: hsla(theme.ansi[4]),
            busy: hsla(theme.ansi[2]),
            ring: view.in_list,
        }
    }

    fn glass(&self, a: f32) -> Hsla {
        self.theme.glass(a)
    }

    /// The color of what the card wants from you; nothing when it wants nothing.
    fn accent(&self, m: Option<Merke>) -> Option<Hsla> {
        match m? {
            Merke::Spør => Some(self.ask),
            Merke::Feil => Some(self.failed),
            Merke::Ulest => Some(self.done),
            Merke::Jobber => Some(self.busy),
            Merke::Starter => Some(Hsla { a: 0.5, ..self.busy }),
            Merke::Sett => None,
        }
    }
}

const DOT: f32 = 8.0;

/// Pulses are drawn from the clock and the list is drawn again on `PULSE`, not on every
/// frame as GPUI animations are, since each frame draws the whole window.
pub const PULSE: Duration = Duration::from_millis(100);

/// From 0 to 1 and back once per `period` milliseconds.
fn phase(now: u64, period: u64) -> f32 {
    let x = (now % period) as f32 / period as f32;
    (1.0 - (x * std::f32::consts::TAU).cos()) / 2.0
}

/// A circle of its own behind the dot, because a shadow keeps the corners of the dot and
/// turns square as it spreads. The spread is whole device pixels, or the layers are rounded
/// apart on a screen at scale 1.
fn halo(color: Hsla, spread: f32, alpha: f32, scale: f32) -> Div {
    let spread = (spread * scale).round() / scale;
    div()
        .absolute()
        .left(px(-spread))
        .top(px(-spread))
        .size(px(DOT + 2.0 * spread))
        .rounded_full()
        .bg(Hsla { a: alpha, ..color })
}

/// The halo breathes while the Claude works, which is calmer than a spinner. A dark ring
/// between the dot and the halo keeps the color clear over the colored backdrop, and the
/// done ones are hollow.
fn status_dot(c: &Card, l: &Look) -> AnyElement {
    let dot = |color: Hsla| div().absolute().size(px(DOT)).rounded_full().bg(color);
    let halo = |color, spread, alpha| halo(color, spread, alpha, l.scale);
    let shade = l.theme.shade(0.6);
    let ring = halo(shade, 1.5, shade.a);
    let base = div().relative().flex_none().size(px(DOT));
    match (c.merke, l.accent(c.merke)) {
        (Some(Merke::Jobber), Some(color)) => {
            let t = phase(l.now, 2400);
            base.child(halo(color, 3.0 + 2.0 * t, 0.32 - 0.25 * t)).child(ring).child(dot(color)).into_any_element()
        }
        (Some(Merke::Starter), Some(color)) => base.child(dot(color)).into_any_element(),
        (_, Some(color)) => base.child(halo(color, 2.5, 0.22)).child(ring).child(dot(color)).into_any_element(),
        (_, None) => base.child(dot(gpui::transparent_black()).border(px(1.5)).border_color(l.quiet)).into_any_element(),
    }
}

fn line(text: impl Into<SharedString>) -> Div {
    div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(text.into())
}

/// A `line` on a row of its own. GPUI keeps the first measure of text that does not wrap,
/// and in a column that is taken with almost no width, which truncates it all.
fn own_row(line: Div) -> Div {
    div().flex().child(line.flex_1())
}

/// A card of its own, or the Claudes another Claude started.
pub enum Entry<'a> {
    Card(&'a Card),
    Batch(Batch<'a>),
}

pub struct Batch<'a> {
    pub id: String,
    /// The Claude that started them, as their heading while it is at work.
    pub lead: Option<&'a Card>,
    name: String,
    pub cards: Vec<&'a Card>,
}

impl Entry<'_> {
    fn cards(&self) -> Vec<&Card> {
        match self {
            Entry::Card(c) => vec![c],
            Entry::Batch(b) => b.lead.into_iter().chain(b.cards.iter().copied()).collect(),
        }
    }

    fn has(&self, id: &str) -> bool {
        self.cards().iter().any(|c| c.has(id))
    }
}

impl<'a> Batch<'a> {
    /// Folded, their dots on the lead stand in for them, also for those that wait for you.
    fn under(&self, view: &TerminalView) -> Vec<&'a Card> {
        if open(view, self) { self.cards.clone() } else { Vec::new() }
    }
}

/// The words the titles start with, as «Stegsjekk» for «Stegsjekk newCustomer».
fn common_start(titles: &[&str]) -> Option<String> {
    let mut words: Vec<&str> = titles.first()?.split_whitespace().collect();
    for t in &titles[1..] {
        let n = words.iter().zip(t.split_whitespace()).take_while(|(a, b)| **a == *b).count();
        words.truncate(n);
    }
    let name = words.join(" ");
    let name = name.trim_end_matches([':', '-', '–', '·']).trim();
    (!name.is_empty() && titles.len() > 1).then(|| name.to_string())
}

/// The sections that have cards, with their key, title and entries in the order of the list.
fn sections(view: &TerminalView) -> Vec<(&'static str, &'static str, Vec<Entry<'_>>)> {
    arrange(&view.terminals, view.by_state)
}

/// The lead of a batch heads it in every state, so the batch keeps its shape while the lead
/// comes and goes between working and idle.
fn arrange(terminals: &[Card], by_state: bool) -> Vec<(&'static str, &'static str, Vec<Entry<'_>>)> {
    let sections: &[(&'static str, &'static str)] = if by_state {
        &[(WAITING, "Venter"), (WORKING, "Jobber"), (IDLE, "Ledige")]
    } else {
        &[(ACTIVE, "Aktive"), (DONE, "Ferdige")]
    };
    let mut placed = HashSet::new();
    let mut all: Vec<(&'static str, u64, Entry)> = Vec::new();
    for c in terminals {
        let Some(id) = c.batch.as_deref() else {
            all.push((section_of(c, by_state), c.listed_since, Entry::Card(c)));
            continue;
        };
        if !placed.insert(id) {
            continue;
        }
        let lead = terminals.iter().find(|c| c.id == id);
        let mut cards: Vec<&Card> = terminals.iter().filter(|c| c.batch.as_deref() == Some(id) && c.id != id).collect();
        cards.sort_by_key(|c| terminaler::nummer(&c.id));
        let place = c.batch_place.unwrap_or(c.place());
        let waits = lead.into_iter().chain(cards.iter().copied()).any(|m| section_of(m, true) == WAITING);
        let key = match (by_state, place.idle) {
            (false, false) => ACTIVE,
            (false, true) => DONE,
            (true, true) => IDLE,
            (true, false) if waits => WAITING,
            (true, false) => WORKING,
        };
        let titles: Vec<&str> = cards.iter().map(|c| c.title.as_str()).collect();
        let name = common_start(&titles).unwrap_or_else(|| format!("Startet fra {id}"));
        all.push((key, place.since, Entry::Batch(Batch { id: id.to_string(), lead, name, cards })));
    }
    let mut out = Vec::new();
    for &(key, title) in sections {
        let (mut mine, rest): (Vec<_>, Vec<_>) = all.into_iter().partition(|(k, _, _)| *k == key);
        all = rest;
        // A new one goes in under the one you were about to click.
        if key == WAITING {
            mine.sort_by_key(|(_, since, _)| *since);
        } else {
            mine.sort_by_key(|(_, since, _)| std::cmp::Reverse(*since));
        }
        if !mine.is_empty() {
            out.push((key, title, mine.into_iter().map(|(_, _, e)| e).collect()));
        }
    }
    out
}

/// The one you are in stays when its section is folded, so folding does not hide where you are.
fn shown(view: &TerminalView, key: &str, e: &Entry) -> bool {
    !view.folded.contains(key) || view.current().is_some_and(|id| e.has(id))
}

/// A batch opens while you are in it, as the shells of a card do, or when you have opened it.
pub fn open(view: &TerminalView, b: &Batch) -> bool {
    view.open_batches.contains(&b.id)
        || view.current().is_some_and(|id| b.lead.is_some_and(|l| l.has(id)) || b.cards.iter().any(|c| c.has(id)))
}

/// The cards with a row, top to bottom.
pub fn listed(view: &TerminalView) -> Vec<&Card> {
    let mut out = Vec::new();
    for (key, _, entries) in sections(view) {
        for e in entries.iter().filter(|e| shown(view, key, e)) {
            match e {
                Entry::Card(c) => out.push(*c),
                Entry::Batch(b) => {
                    out.extend(b.lead);
                    out.extend(b.under(view));
                }
            }
        }
    }
    out
}

/// The rows top to bottom, with the shells of the agent you are in. A folded batch with
/// nothing on show has the first of it, so the arrows can go in and open it.
pub fn rows(view: &TerminalView) -> Vec<String> {
    let mut out = Vec::new();
    let mut add = |c: &Card| {
        out.push(c.id.clone());
        if view.in_space(c) {
            out.extend(c.shells.iter().map(|s| s.id.clone()));
        }
    };
    for (key, _, entries) in sections(view) {
        for e in entries.iter().filter(|e| shown(view, key, e)) {
            match e {
                Entry::Card(c) => add(c),
                Entry::Batch(b) => {
                    if let Some(lead) = b.lead {
                        add(lead);
                    }
                    let under = b.under(view);
                    match under.first() {
                        None if b.lead.is_none() => b.cards.first().into_iter().for_each(|c| add(c)),
                        _ => under.into_iter().for_each(&mut add),
                    }
                }
            }
        }
    }
    out
}

pub fn render(view: &TerminalView, window: &Window, cx: &mut Context<TerminalView>) -> impl IntoElement {
    let look = Look::new(view, window.scale_factor());
    let now = nerdr_kjerne::nå_ms();
    let mut list = div().flex().flex_col().px(px(8.0)).gap(px(10.0)).child(search_field(&look, cx));
    for (key, title, entries) in sections(view) {
        let folded = view.folded.contains(key);
        let hovered = view.hovered_section.as_deref() == Some(key);
        let mut rows = div().flex().flex_col().gap(px(2.0));
        let count: usize = entries.iter().map(|e| e.cards().len()).sum();
        for e in entries.iter().filter(|e| shown(view, key, e)) {
            rows = match e {
                Entry::Card(c) => rows.children(card_rows(view, c, None, false, hovered, &look, now, cx)),
                Entry::Batch(b) => rows.children(batch_rows(view, b, hovered, &look, now, cx)),
            };
        }
        // Open, the rows show how many there are; folded, the count stands in for them.
        let label = if folded { format!("{count} {}", title.to_lowercase()) } else { title.to_string() };
        list = list.child(section(key, label, rows, hovered, &look, cx));
    }
    div()
        .flex()
        .flex_col()
        .flex_none()
        .relative()
        .w(px(view.list_width))
        .font_family(UI_FONT)
        .text_size(px(13.0))
        .child(div().id("cards").flex_1().min_h_0().overflow_y_scroll().pb(px(10.0)).child(list))
        .children(crate::update::render(view, cx))
        .child(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .right(px(-3.0))
                .w(px(6.0))
                .cursor_col_resize()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|view, _: &MouseDownEvent, _, cx| {
                        view.resizing = true;
                        cx.stop_propagation();
                        cx.notify();
                    }),
                ),
        )
}

/// The card, and under it the shells of the agent you are in. Only the row with the keys has
/// a surface, as in the rest of the list. `fold` is what folds the batch the card leads.
#[allow(clippy::too_many_arguments)]
fn card_rows(
    view: &TerminalView,
    c: &Card,
    mut fold: Option<Stateful<Div>>,
    one_line: bool,
    hovered: bool,
    look: &Look,
    now: u64,
    cx: &mut Context<TerminalView>,
) -> Vec<AnyElement> {
    let current = view.current();
    let shown = |id: &str| match current {
        Some(here) if here == id => Shown::Focused,
        _ if view.showing(id) => Shown::Beside,
        _ => Shown::No,
    };
    let in_space = view.in_space(c) && !c.shells.is_empty();
    let only = |id: &str| if !in_space || shown(id) == Shown::Focused { shown(id) } else { Shown::No };
    let row = row_view(c, only(&c.id), !in_space && !c.shells.is_empty(), one_line, fold.take(), hovered, look, now, cx);
    let mut out = vec![on_click(row, &c.id, cx).into_any_element()];
    if in_space {
        for sh in &c.shells {
            out.push(on_click(shell_row(sh, only(&sh.id), look, cx), &sh.id, cx).into_any_element());
        }
    }
    out
}

/// The lead with a dot for each of the others on its card, or a heading of their own when the
/// lead is gone. Open, the dots are the rows under, and an opened batch has an arrow that
/// folds it.
fn batch_rows(view: &TerminalView, b: &Batch, hovered: bool, l: &Look, now: u64, cx: &mut Context<TerminalView>) -> Vec<AnyElement> {
    let open = open(view, b);
    let locked = view.open_batches.contains(&b.id);
    let id = b.id.clone();
    let fold = div()
        .id(SharedString::from(format!("batch-{}", b.id)))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(3.0))
        .px(px(4.0))
        .py(px(4.0))
        .rounded(px(4.0))
        .cursor_pointer()
        .hover(|s| s.bg(l.glass(0.08)))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |view, _: &MouseDownEvent, _, cx| {
                view.toggle_batch(&id);
                cx.stop_propagation();
                cx.notify();
            }),
        );
    let fold = if !open {
        Some(fold.children(b.cards.iter().map(|c| {
            let d = div().size(px(5.0)).rounded_full();
            match l.accent(c.merke) {
                Some(color) => d.bg(color),
                None => d.border(px(1.0)).border_color(l.quiet),
            }
        })))
    } else {
        locked.then(|| fold.text_size(px(9.0)).text_color(l.quiet).child("▾"))
    };
    let mut out = match b.lead {
        Some(lead) => card_rows(view, lead, fold, false, hovered, l, now, cx),
        None => vec![
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .px(px(10.0))
                .py(px(6.0))
                .text_size(px(12.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(l.dim)
                .child(line(b.name.clone()).flex_1())
                .children(fold)
                .into_any_element(),
        ],
    };
    let under = b.under(view);
    if !under.is_empty() {
        let rows = div().flex().flex_col().gap(px(2.0)).ml(px(18.0));
        out.push(rows.children(under.into_iter().flat_map(|c| card_rows(view, c, None, true, hovered, l, now, cx))).into_any_element());
    }
    out
}

/// Behind the whole window with `color`: almost black, with a glow in two corners of the
/// list. The terminal keeps its own background over it.
pub fn backdrop(view: &TerminalView, window: &Window) -> Div {
    let look = Look::new(view, window.scale_factor());
    div()
        .absolute()
        .inset_0()
        .overflow_hidden()
        .bg(linear_gradient(180.0, linear_color_stop(look.panel_top, 0.0), linear_color_stop(look.panel_bottom, 1.0)))
        .child(glow(look.theme.glows[0], 1.2, 1.0, look.zoom).top(px(-40.0)).left(px(-20.0)))
        .child(glow(look.theme.glows[1], 1.0, 0.75, look.zoom).bottom(px(-30.0)).left(px(view.shown_list_width() - 70.0)))
}

/// A wide faint glow with a brighter core, made of shadows since GPUI has no radial
/// gradient. `strength` scales how strong it is, `reach` how far it spreads.
fn glow(color: nerdr_core_protocol::display::Rgb, strength: f32, reach: f32, zoom: f32) -> Div {
    let color = hsla(color);
    let tone = |a: f32| Hsla { a: a * strength, ..color };
    div().absolute().size(px(80.0)).rounded_full().shadow(vec![
        shadow(tone(0.3), 0.0, 340.0 * reach, 90.0 * reach, zoom),
        shadow(tone(0.4), 0.0, 170.0 * reach, 20.0 * reach, zoom),
    ])
}

/// The way into the popup for those who do not know the keys: the field opens it on the
/// sessions, and + on a new one.
fn search_field(l: &Look, cx: &mut Context<TerminalView>) -> Stateful<Div> {
    let new = div()
        .id("new-session-button")
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(20.0))
        .rounded(px(5.0))
        .text_size(px(15.0))
        .text_color(l.dim)
        .hover(|s| s.bg(l.glass(0.1)).text_color(l.bright))
        .child("+")
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|view, _: &MouseDownEvent, window, cx| {
                view.open_tab(crate::popup::Tab::New, window, cx);
                cx.stop_propagation();
                cx.notify();
            }),
        );
    div()
        .id("search")
        .group("search")
        .flex()
        .items_center()
        .gap(px(9.0))
        .pl(px(10.0))
        .pr(px(4.0))
        .py(px(4.0))
        .mt(px(2.0))
        .mb(px(2.0))
        .rounded(px(9.0))
        .bg(l.glass(0.03))
        .border_1()
        .border_color(l.glass(0.07))
        .text_color(l.quiet)
        .cursor_pointer()
        .hover(|s| s.bg(l.glass(0.06)))
        .child(svg().path("search.svg").flex_none().size(px(13.0)).text_color(l.quiet))
        .child(div().flex_1().py(px(3.0)).group_hover("search", |s| s.text_color(l.dim)).child("Søk eller start …"))
        .child(div().flex_none().text_size(px(11.0)).child(shortcuts::label(Command::Sessions)))
        .child(new)
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|view, _: &MouseDownEvent, window, cx| {
                view.open_tab(crate::popup::Tab::Sessions, window, cx);
                cx.stop_propagation();
                cx.notify();
            }),
        )
}

/// The dot a card has in the list, for a row outside it.
pub fn dot(view: &TerminalView, scale: f32, c: &Card) -> AnyElement {
    status_dot(c, &Look::new(view, scale))
}

pub struct Hit<'a> {
    pub card: &'a Card,
    /// The chars in the title the search found.
    pub title: Vec<usize>,
}

/// Each word is in the title, project or branch, as the picker finds folders, or else word for
/// word in what the Claude said last, since a long text has the letters of almost any word.
/// Equally good ones keep the order of the list.
pub fn hits<'a>(cards: &'a [Card], query: &str) -> Vec<Hit<'a>> {
    let score = |c: &'a Card| -> Option<(i32, Hit<'a>)> {
        let mut sum = 0;
        let mut title = Vec::new();
        for word in query.split_whitespace() {
            let in_title = nerdr_kjerne::ny::poeng(word, &c.title);
            let elsewhere = [c.project.as_str(), c.branch.as_deref().unwrap_or_default()]
                .iter()
                .filter_map(|f| nerdr_kjerne::ny::poeng(word, f).map(|(p, _)| p))
                .max();
            let said = c.said.as_ref().is_some_and(|s| s.to_lowercase().contains(&word.to_lowercase()));
            match (in_title, elsewhere) {
                (Some((p, chars)), e) if e.is_none_or(|e| p >= e) => {
                    sum += p;
                    title.extend(chars);
                }
                (_, Some(e)) => sum += e,
                _ if said => {}
                _ => return None,
            }
        }
        title.sort_unstable();
        title.dedup();
        Some((sum, Hit { card: c, title }))
    };
    let mut scored: Vec<(i32, Hit)> = cards.iter().filter_map(score).collect();
    scored.sort_by_key(|(p, _)| std::cmp::Reverse(*p));
    scored.into_iter().map(|(_, h)| h).collect()
}

/// Also how the settings file names them, so they cannot change.
const ACTIVE: &str = "active";
const DONE: &str = "done";
const WORKING: &str = "working";
const WAITING: &str = "waiting";
const IDLE: &str = "idle";

/// A question, a failure and an unread answer all wait for you, and until you look you
/// cannot tell which of them stops the work.
pub fn section_of(c: &Card, by_state: bool) -> &'static str {
    match (by_state, c.listed_idle, c.merke) {
        (false, false, _) => ACTIVE,
        (false, true, _) => DONE,
        (true, true, _) => IDLE,
        (true, false, Some(Merke::Jobber | Merke::Starter)) => WORKING,
        (true, false, _) => WAITING,
    }
}

/// A divider that folds the rows under it, lit with them while the mouse is on it so it
/// shows what a click folds.
fn section(key: &'static str, label: String, rows: Div, hovered: bool, l: &Look, cx: &mut Context<TerminalView>) -> Div {
    let divider = heading(label, l)
        .id(key)
        .pt(px(6.0))
        .cursor_pointer()
        .when(hovered, |d| d.text_color(l.bright))
        .on_hover(cx.listener(move |view, hovered: &bool, _, cx| {
            if *hovered {
                view.hovered_section = Some(key.to_string());
            } else if view.hovered_section.as_deref() == Some(key) {
                view.hovered_section = None;
            }
            cx.notify();
        }))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |view, _: &MouseDownEvent, _, cx| {
                view.toggle_section(key);
                cx.stop_propagation();
                cx.notify();
            }),
        );
    div().rounded(px(10.0)).when(hovered, |d| d.bg(l.glass(0.04))).child(divider).child(rows)
}

fn heading(text: impl Into<SharedString>, l: &Look) -> Div {
    let rule = || div().flex_1().h(px(1.0)).bg(l.glass(0.09));
    div()
        .flex()
        .items_center()
        .gap(px(10.0))
        .px(px(10.0))
        .pb(px(4.0))
        .text_size(px(11.0))
        .text_color(l.quiet)
        .child(rule())
        .child(text.into())
        .child(rule())
}

/// Closes at once, as a tab does. Over the time, which it hides on hover.
fn close_button(id: &str, top: f32, l: &Look, cx: &mut Context<TerminalView>) -> Stateful<Div> {
    let id = id.to_string();
    div()
        .id(SharedString::from(format!("close-{id}")))
        .absolute()
        .top(px(top))
        .right(px(6.0))
        .flex()
        .items_center()
        .justify_center()
        .size(px(17.0))
        .rounded(px(4.0))
        .text_size(px(14.0))
        .text_color(l.dim)
        .opacity(0.0)
        .group_hover(CARD, |s| s.opacity(1.0))
        .hover(|s| s.bg(l.hovered_more).text_color(l.bright))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |view, _: &MouseDownEvent, _, cx| {
                view.close(&id);
                cx.stop_propagation();
                cx.notify();
            }),
        )
        .child("×")
}

const CARD: &str = "card";

/// Whether the row's terminal is on the screen, and whether it has the keys.
#[derive(Clone, Copy, PartialEq)]
enum Shown {
    No,
    Beside,
    Focused,
}

/// A click goes to the row's agent and gives the row the keys.
fn on_click(row: Stateful<Div>, id: &str, cx: &mut Context<TerminalView>) -> Stateful<Div> {
    let id = id.to_string();
    row.on_mouse_down(
        MouseButton::Left,
        cx.listener(move |view, _: &MouseDownEvent, window, cx| {
            view.leave_list();
            view.switch_to(id.clone(), window);
            cx.stop_propagation();
            cx.notify();
        }),
    )
}

/// The surface of a row: strong where the keys go, faint for the others on the screen.
fn surface(row: Stateful<Div>, shown: Shown, l: &Look) -> Stateful<Div> {
    match shown {
        Shown::Focused => {
            let mut shadows = vec![shadow(l.theme.shade(0.5), 2.0, 8.0, -2.0, l.zoom)];
            // A frame as a shadow, since a border would make the row taller.
            if l.ring {
                shadows.push(shadow(l.glass(0.18), 0.0, 0.0, 1.0, l.zoom));
            }
            row.bg(l.glass(0.12)).shadow(shadows)
        }
        Shown::Beside => row.bg(l.glass(0.06)),
        Shown::No => row.hover(|s| s.bg(l.glass(0.05))),
    }
}

/// A terminal of the agent, as a row like its card but in from the edge, as the tabs in a
/// folder in Arc.
fn shell_row(s: &Shell, shown: Shown, l: &Look, cx: &mut Context<TerminalView>) -> Stateful<Div> {
    let row = div()
        .id(SharedString::from(s.id.clone()))
        .group(CARD)
        .relative()
        .flex()
        .items_center()
        .gap(px(9.0))
        .ml(px(14.0))
        .pl(px(10.0))
        .pr(px(28.0))
        .h(px(28.0))
        .rounded(px(8.0))
        .child(div().flex_none().w(px(DOT + 6.0)).font_family(l.mono.clone()).text_size(px(10.5)).text_color(l.quiet).child("›_"))
        .child(line(s.program.clone()).flex_1().line_height(px(20.0)))
        .child(close_button(&s.id, 5.5, l, cx));
    surface(row, shown, l)
}

/// Rows as the tabs in Arc: nothing but the one you are in has a surface, so the backdrop
/// gets the room. The active ones have the project in their color and the time on a line
/// above, so the task under gets the whole width.
/// `folded` is an agent with terminals the list does not show.
/// `one_line` is the row of an idle card, which those in a batch always have.
#[allow(clippy::too_many_arguments)]
fn row_view(
    c: &Card,
    shown: Shown,
    folded: bool,
    one_line: bool,
    fold: Option<Stateful<Div>>,
    faded: bool,
    l: &Look,
    now: u64,
    cx: &mut Context<TerminalView>,
) -> Stateful<Div> {
    let current = shown != Shown::No;
    let row = div()
        .id(SharedString::from(c.id.clone()))
        .group(CARD)
        .relative()
        .flex()
        .px(px(10.0))
        .py(px(7.0))
        .rounded(px(8.0));
    let row = surface(row, shown, l);
    let title = line(c.title.clone()).flex_1().line_height(px(20.0)).when(!current && faded, |d| d.text_color(l.quiet));
    let said = |indent: f32| {
        c.said.as_ref().map(|s| own_row(line(s.clone()).text_size(px(12.0)).line_height(px(17.0)).text_color(l.quiet)).pl(px(indent)))
    };
    if c.listed_idle || one_line {
        let (row, title) = if one_line { (row.py(px(5.0)), title.text_size(px(12.5))) } else { (row, title) };
        let top = div()
            .flex()
            .items_center()
            .gap(px(9.0))
            .child(status_dot(c, l))
            .child(title)
            .children(fold)
            .child(time(c, folded, l, now));
        return row.flex_col().child(top).children(said(DOT + 9.0)).child(close_button(&c.id, 8.5, l, cx));
    }
    let project = match c.merke {
        Some(Merke::Starter) => None,
        m => l.accent(m),
    };
    // On main the branch says nothing the project does not.
    let branch = c.branch.as_ref().filter(|b| !matches!(b.as_str(), "main" | "master"));
    row.flex_col()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .text_size(px(11.5))
                .line_height(px(17.0))
                .child(status_dot(c, l))
                .child(line(c.project.clone()).flex_none().max_w(px(150.0)).font_weight(FontWeight::MEDIUM).text_color(project.unwrap_or(l.dim)))
                .child(line(branch.cloned().unwrap_or_default()).flex_1().text_size(px(11.0)).text_color(l.quiet))
                .children(fold)
                .child(time(c, folded, l, now)),
        )
        .child(own_row(title.font_weight(FontWeight::MEDIUM)))
        .children(said(0.0))
        .child(close_button(&c.id, 7.0, l, cx))
}

fn shadow(color: Hsla, y: f32, blur: f32, spread: f32, zoom: f32) -> BoxShadow {
    BoxShadow {
        color,
        offset: point(gpui::px(0.0), gpui::px(y * zoom)),
        blur_radius: gpui::px(blur * zoom),
        spread_radius: gpui::px(spread * zoom),
    }
}

fn time(c: &Card, folded: bool, l: &Look, now: u64) -> Div {
    let shells = folded.then(|| div().font_family(l.mono.clone()).text_size(px(10.5)).child("›_"));
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.0))
        .text_size(px(11.0))
        .text_color(l.quiet)
        .group_hover(CARD, |s| s.opacity(0.0))
        .children(shells)
        .child(ago(c.since, now))
}

#[cfg(test)]
mod tests {
    use super::{agents, batch_of, card, common_start, hits};
    use nerdr_kjerne::terminaler::Terminal;

    #[test]
    fn those_started_from_a_batch_join_the_batch_of_the_first() {
        let with = |id: &str, parent: Option<&str>| {
            let mut t = terminal(id, id, true, "claude");
            t.forelder = parent.map(String::from);
            card(&t, false)
        };
        let mut lead = with("t1", None);
        lead.shells.push(super::Shell { id: "t2".into(), program: "zsh".into() });
        let cards = [lead, with("t3", Some("t2")), with("t4", Some("t3")), with("t5", Some("t9")), with("t6", Some("t6"))];
        let batches: Vec<Option<String>> = cards.iter().map(|c| batch_of(&cards, c)).collect();
        assert_eq!(batches, [None, Some("t1".into()), Some("t1".into()), Some("t9".into()), None]);
    }

    /// The ids top to bottom, with a batch as its lead or its name and then the rest of it.
    fn order(cards: &[super::Card]) -> Vec<String> {
        let mut out = Vec::new();
        for (key, _, entries) in super::arrange(cards, false) {
            for e in entries {
                match e {
                    super::Entry::Card(c) => out.push(format!("{key}:{}", c.id)),
                    super::Entry::Batch(b) => {
                        out.push(format!("{key}:{}", b.lead.map_or(b.name.clone(), |l| format!("[{}]", l.id))));
                        out.extend(b.cards.iter().map(|c| format!("  {}", c.id)));
                    }
                }
            }
        }
        out
    }

    #[test]
    fn the_batch_you_are_in_keeps_its_shape_and_place_while_the_lead_changes() {
        use nerdr_kjerne::merke::Merke;
        let list = |lead: (Option<Merke>, u64), child: u64, current: Option<&str>, pins: &mut super::Pins| {
            let with = |id: &str, parent: Option<&str>, merke: Option<Merke>, since: u64| {
                let mut t = terminal(id, id, true, "claude");
                t.forelder = parent.map(String::from);
                let idle = merke.is_none_or(|m| m == Merke::Sett);
                super::Card { merke, idle, since, ..card(&t, false) }
            };
            let mut cards = vec![
                with("t1", None, lead.0, lead.1),
                with("t2", Some("t1"), Some(Merke::Jobber), child),
                with("t3", Some("t1"), Some(Merke::Sett), 10),
                with("t9", None, Some(Merke::Jobber), 120),
            ];
            super::place_cards(&mut cards, current, pins);
            order(&cards)
        };
        let mut pins = super::Pins::default();
        let first = list((Some(Merke::Jobber), 100), 50, Some("t2"), &mut pins);
        assert_eq!(first, ["active:t9", "active:[t1]", "  t2", "  t3"]);
        // The lead goes idle and the child changes, which would put the batch on top.
        assert_eq!(list((Some(Merke::Sett), 200), 300, Some("t2"), &mut pins), first);
        assert_eq!(list((Some(Merke::Jobber), 400), 500, Some("t2"), &mut pins), first);
        // Out of it, the batch goes where the one that does most is.
        let mut outside = super::Pins::default();
        assert_eq!(list((Some(Merke::Sett), 200), 300, None, &mut outside)[0], "active:[t1]");
    }

    #[test]
    fn a_batch_is_named_after_the_words_its_titles_start_with() {
        assert_eq!(common_start(&["Stegsjekk newCustomer", "Stegsjekk recurringAML"]).as_deref(), Some("Stegsjekk"));
        assert_eq!(common_start(&["Camunda: ett", "Camunda: to"]).as_deref(), Some("Camunda"));
        assert_eq!(common_start(&["Fiks testene", "Rydd"]), None);
        assert_eq!(common_start(&["Alene"]), None);
    }

    #[test]
    fn the_search_finds_each_word_in_a_field_and_what_was_said_word_for_word() {
        let with = |id: &str, title: &str, project: &str, said: Option<&str>| super::Card {
            title: title.into(),
            project: project.into(),
            said: said.map(String::from),
            ..card(&terminal(id, id, true, "claude"), false)
        };
        let cards = [
            with("t1", "Fiks testene", "nerdr", None),
            with("t2", "Rydd i lista", "api-bm-customer", Some("Testene er grønne nå")),
            with("t3", "Søk i sesjoner", "nerdr", None),
        ];
        let ids = |q: &str| hits(&cards, q).iter().map(|h| h.card.id.as_str()).collect::<Vec<_>>();
        assert_eq!(ids("nerdr søk"), ["t3"]);
        assert_eq!(ids("testene"), ["t1", "t2"]);
        assert_eq!(ids("grønne"), ["t2"]);
        assert_eq!(ids("bmc"), ["t2"]);
        assert_eq!(ids(""), ["t1", "t2", "t3"]);
        assert!(ids("zzz").is_empty());
        assert_eq!(hits(&cards, "nerdr søk")[0].title, [0, 1, 2]);
    }

    /// The fixture of the commands' fasit, as the list sees it. `$ROT` is a folder of its own.
    fn fixture_list(name: &str, current: Option<&str>, by_state: bool) -> String {
        let root = std::env::temp_dir().join(format!("nerdr-app-fasit-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../fasit/fixture.json"))
            .unwrap()
            .replace("$ROT", &root.display().to_string());
        let fixture: serde_json::Value = serde_json::from_str(&text).unwrap();
        for r in fixture["repos"].as_array().unwrap() {
            let git = std::path::Path::new(r["folder"].as_str().unwrap()).join(".git");
            std::fs::create_dir_all(&git).unwrap();
            std::fs::write(git.join("HEAD"), format!("{}\n", r["head"].as_str().unwrap())).unwrap();
        }
        let mut list: nerdr_core_protocol::terminal::ListResult = serde_json::from_value(fixture["terminal_list"].clone()).unwrap();
        for t in list.terminals.iter_mut().filter(|t| t.started == 0) {
            t.started = nerdr_kjerne::nå_ms();
        }
        let (exited, cards) = super::from_list(list, current, true, &mut super::Pins::default());
        let mut out: Vec<String> = vec![format!("exited: {}", exited.iter().map(|t| t.id.as_str()).collect::<Vec<_>>().join(" "))];
        for (key, _, entries) in super::arrange(&cards, by_state) {
            out.push(key.to_string());
            for e in entries {
                let line = |c: &super::Card| format!("{} {:?} {} | {} | {}", c.id, c.merke, c.title, c.project, c.branch.as_deref().unwrap_or("-"));
                match e {
                    super::Entry::Card(c) => out.push(format!("  {}", line(c))),
                    super::Entry::Batch(b) => {
                        out.push(format!("  batch {}", b.id));
                        out.extend(b.lead.into_iter().chain(b.cards.iter().copied()).map(|c| format!("    {}", line(c))));
                    }
                }
            }
        }
        let _ = std::fs::remove_dir_all(&root);
        out.join("\n").replace(&root.display().to_string(), "$ROT") + "\n"
    }

    #[test]
    fn the_list_of_the_fixture_is_the_same_as_the_fasit() {
        let mut out = String::new();
        for (name, current, by_state) in
            [("active", None, false), ("state", None, true), ("active-in-t2", Some("t2"), false), ("state-in-t2", Some("t2"), true)]
        {
            out += &format!("# {name}\n{}\n", fixture_list(name, current, by_state));
        }
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../fasit/app-liste.txt");
        if std::env::var("NERDR_FASIT").as_deref() == Ok("skriv") {
            std::fs::write(path, &out).unwrap();
            return;
        }
        let fasit = std::fs::read_to_string(path).unwrap_or_default();
        assert!(out == fasit, "app-liste.txt differs. If intended: NERDR_FASIT=skriv cargo test -p nerdr-app.\nGot:\n{out}\nFasit:\n{fasit}");
    }

    #[test]
    fn the_card_you_are_in_is_never_unread() {
        let merke = |current| {
            fixture_list("unread", current, false).lines().find(|l| l.trim_start().starts_with("t2 ")).unwrap().to_string()
        };
        assert!(merke(None).contains("Some(Ulest)"));
        assert!(merke(Some("t2")).contains("Some(Sett)"));
    }

    #[test]
    fn a_pinned_card_that_is_seen_keeps_its_place_and_goes_from_seen_to_unread() {
        use nerdr_kjerne::merke::Merke;
        let card_at = |merke: Merke, since: u64| {
            let idle = merke == Merke::Sett;
            super::Card { merke: Some(merke), idle, since, ..card(&terminal("t1", "t1", true, "claude"), false) }
        };
        let other = || super::Card { merke: Some(Merke::Jobber), since: 500, ..card(&terminal("t2", "t2", true, "claude"), false) };
        let mut pins = super::Pins::default();
        let mut cards = vec![card_at(Merke::Ulest, 100), other()];
        super::place_cards(&mut cards, Some("t1"), &mut pins);
        assert_eq!(cards.iter().find(|c| c.id == "t1").unwrap().merke, Some(Merke::Ulest));
        // Going in marks it seen, but the place from before stays.
        let mut cards = vec![card_at(Merke::Sett, 100), other()];
        super::place_cards(&mut cards, Some("t1"), &mut pins);
        let t1 = cards.iter().find(|c| c.id == "t1").unwrap();
        assert_eq!(t1.merke, Some(Merke::Ulest));
        assert_eq!(super::section_of(t1, false), "active");
        // Out of it, it is seen and idle.
        let mut cards = vec![card_at(Merke::Sett, 100), other()];
        super::place_cards(&mut cards, None, &mut super::Pins::default());
        let t1 = cards.iter().find(|c| c.id == "t1").unwrap();
        assert_eq!(t1.merke, Some(Merke::Sett));
        assert_eq!(super::section_of(t1, false), "done");
    }

    #[test]
    fn waiting_is_oldest_first_and_the_other_sections_newest_first() {
        use nerdr_kjerne::merke::Merke;
        let with = |id: &str, merke: Merke, since: u64| {
            let idle = merke == Merke::Sett;
            super::Card { merke: Some(merke), idle, since, ..card(&terminal(id, id, true, "claude"), false) }
        };
        let mut cards = vec![
            with("t1", Merke::Ulest, 300),
            with("t2", Merke::Spør, 100),
            with("t3", Merke::Ulest, 200),
            with("t4", Merke::Jobber, 100),
            with("t5", Merke::Jobber, 400),
            with("t6", Merke::Sett, 100),
            with("t7", Merke::Sett, 600),
        ];
        super::place_cards(&mut cards, None, &mut super::Pins::default());
        let sections: Vec<(&str, Vec<String>)> = super::arrange(&cards, true)
            .into_iter()
            .map(|(key, _, entries)| {
                let ids = entries.iter().map(|e| match e {
                    super::Entry::Card(c) => c.id.clone(),
                    super::Entry::Batch(b) => b.id.clone(),
                });
                (key, ids.collect())
            })
            .collect();
        assert_eq!(
            sections,
            [("waiting", vec!["t2", "t3", "t1"]), ("working", vec!["t5", "t4"]), ("idle", vec!["t7", "t6"])]
                .map(|(k, v)| (k, v.into_iter().map(String::from).collect::<Vec<_>>()))
        );
    }

    fn terminal(id: &str, session: &str, claude: bool, program: &str) -> Terminal {
        Terminal {
            id: id.into(),
            sesjon: session.into(),
            sesjonsnavn: session.into(),
            tittel: String::new(),
            forgrunn: program.into(),
            mappe: "/".into(),
            bredde: 80,
            høyde: 24,
            sett: None,
            fra_nerdr: true,
            claude,
            forelder: None,
            avsluttet: None,
            status: None,
            startet: 0,
            pid: 1,
            diff: None,
        }
    }

    fn ids<'a>(groups: &[(&'a Terminal, Vec<&'a Terminal>)]) -> Vec<(&'a str, Vec<&'a str>)> {
        groups.iter().map(|(t, rest)| (t.id.as_str(), rest.iter().map(|r| r.id.as_str()).collect())).collect()
    }

    #[test]
    fn shells_go_with_the_first_claude_in_their_session() {
        let running = [
            terminal("t1", "s1", true, "claude"),
            terminal("t4", "s1", false, "zsh"),
            terminal("t5", "s1", true, "claude"),
            terminal("t6", "s1", false, "nvim"),
            terminal("t2", "s2", true, "claude"),
        ];
        assert_eq!(ids(&agents(&running)), [("t1", vec!["t4", "t6"]), ("t5", vec![]), ("t2", vec![])]);
    }

    #[test]
    fn a_session_without_a_claude_is_one_agent_on_its_first_program() {
        let running = [terminal("t3", "s1", false, "zsh"), terminal("t4", "s1", false, "nvim"), terminal("t7", "s2", false, "-zsh")];
        assert_eq!(ids(&agents(&running)), [("t4", vec!["t3"]), ("t7", vec![])]);
    }
}

