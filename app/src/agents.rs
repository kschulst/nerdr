use std::time::Duration;

use gpui::{
    AnyElement, BoxShadow, Context, Div, FontWeight, Hsla, MouseButton, MouseDownEvent, SharedString, Stateful, Window, div,
    linear_color_stop, linear_gradient, point, prelude::*,
};

use crate::scale::px;
use nerdr_core_protocol::terminal::ListResult;
use nerdr_kjerne::merke::Merke;
use nerdr_kjerne::terminaler::{self, Terminal};

use crate::terminal::TerminalView;
use crate::theme::{UI_FONT, hsla, mix};

const PURPLE: u32 = 0x8b5cf6;
const TEAL: u32 = 0x14b8a6;
const BLACK: nerdr_core_protocol::display::Rgb = nerdr_core_protocol::display::Rgb { r: 0, g: 0, b: 0 };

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
}

pub struct Shell {
    pub id: String,
    program: String,
}

#[derive(Clone, Copy)]
pub struct Place {
    idle: bool,
    since: u64,
}

impl Card {
    pub fn asks(&self) -> bool {
        self.merke == Some(Merke::Spør)
    }

    /// Whether the card moves, so the list has to be drawn again on the pulse.
    pub fn pulses(&self) -> bool {
        self.merke == Some(Merke::Jobber)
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

    /// Whether the terminal is the agent's or one of the shells with it.
    pub fn has(&self, id: &str) -> bool {
        self.id == id || self.shells.iter().any(|s| s.id == id)
    }
}

/// The exited terminals, and cards for the running ones: active first and idle under, the
/// last changed on top, as in the TUI. The current one keeps its place (`pinned`) so it
/// does not move while you work in it.
pub fn from_list(list: ListResult, current: Option<&str>, pinned: &mut Option<(String, Place)>) -> (Vec<Terminal>, Vec<Card>) {
    let mut all: Vec<Terminal> = list.terminals.iter().map(|t| terminaler::fra_kjernen(t, &list.sessions)).collect();
    let session = |t: &Terminal| t.sesjon.trim_start_matches('s').parse::<u64>().unwrap_or(u64::MAX);
    all.sort_by_key(|t| (session(t), terminaler::nummer(&t.id)));
    let (exited, running): (Vec<_>, Vec<_>) = all.into_iter().partition(|t| t.avsluttet.is_some());
    let mut cards: Vec<Card> = agents(&running)
        .into_iter()
        .map(|(t, shells)| Card {
            shells: shells.into_iter().map(|s| Shell { id: s.id.clone(), program: s.fanenavn().to_string() }).collect(),
            ..card(t, current == Some(t.id.as_str()))
        })
        .collect();
    // Stable, so equal times keep the order above.
    if let Some(c) = cards.iter().find(|c| current.is_some_and(|id| c.has(id)))
        && pinned.as_ref().is_none_or(|(id, _)| *id != c.id)
    {
        *pinned = Some((c.id.clone(), c.place()));
    }
    let pinned = &*pinned;
    let place = |c: &Card| match pinned {
        Some((id, p)) if *id == c.id => *p,
        _ => c.place(),
    };
    cards.sort_by(|a, b| {
        let (a, b) = (place(a), place(b));
        a.idle.cmp(&b.idle).then(b.since.cmp(&a.since))
    });
    for c in &mut cards {
        c.listed_idle = place(c).idle;
        // You are looking at it, but it keeps its color while it keeps its place.
        if !c.listed_idle && c.merke == Some(Merke::Sett) && current == Some(c.id.as_str()) {
            c.merke = Some(Merke::Ulest);
        }
    }
    (exited, cards)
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
        since: if claude.endret > 0 { claude.endret } else { t.startet },
        project: nerdr_kjerne::tekst::sted(t, repo.as_ref()),
        branch: repo.and_then(|r| r.branch),
        folder: t.mappe.clone(),
        claude_pid: t.claude.then_some(t.pid),
        session: t.sesjon.clone(),
        diff: t.diff.clone(),
        shells: Vec::new(),
        said: None,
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

fn ago(since: u64, now: u64) -> String {
    let s = now.saturating_sub(since) / 1000;
    match s {
        0..60 => format!("{s}s"),
        60..3600 => format!("{}m", s / 60),
        3600..86400 => format!("{}t", s / 3600),
        _ => format!("{}d", s / 86400),
    }
}

struct Look {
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
            now: nerdr_kjerne::nå_ms(),
            mono: view.metrics.regular.family.clone(),
            scale: scale * view.zoom(),
            zoom: view.zoom(),
            dim: hsla(theme.dim()),
            panel_top: hsla(mix(panel, BLACK, 0.45)),
            panel_bottom: hsla(mix(panel, BLACK, 0.6)),
            hovered_more: hsla(mix(theme.background, theme.foreground, 0.16)),
            bright: hsla(theme.foreground),
            quiet: hsla(mix(theme.foreground, theme.background, 0.65)),
            ask: hsla(theme.accent),
            failed: hsla(theme.ansi[1]),
            done: hsla(theme.ansi[4]),
            busy: hsla(theme.ansi[2]),
            ring: view.in_list,
        }
    }

    fn glass(&self, a: f32) -> Hsla {
        Hsla { a, ..self.bright }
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
    let ring = halo(gpui::black(), 1.5, 0.6);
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

/// The sections that have cards, with their key, title and cards in the order of the list.
fn sections(view: &TerminalView) -> Vec<(&'static str, &'static str, Vec<&Card>)> {
    let sections: &[(&'static str, &'static str)] = if view.by_state {
        &[(WAITING, "Venter"), (WORKING, "Jobber"), (IDLE, "Ledige")]
    } else {
        &[(ACTIVE, "Aktive"), (DONE, "Ferdige")]
    };
    let mut out = Vec::new();
    for &(key, title) in sections {
        let mut members: Vec<&Card> = view.terminals.iter().filter(|c| section_of(c, view.by_state) == key).collect();
        if members.is_empty() {
            continue;
        }
        // A new one goes in under the one you were about to click.
        if key == WAITING {
            members.sort_by_key(|c| c.since);
        }
        out.push((key, title, members));
    }
    out
}

/// The cards with a row, top to bottom.
pub fn listed(view: &TerminalView) -> Vec<&Card> {
    sections(view).into_iter().flat_map(|(_, _, m)| m).filter(|c| view.shown(c)).collect()
}

/// The rows top to bottom, with the shells of the agent you are in.
pub fn rows(view: &TerminalView) -> Vec<String> {
    let rows = listed(view).into_iter().flat_map(|c| {
        let shells = view.in_space(c).then_some(&c.shells).into_iter().flatten();
        std::iter::once(c.id.clone()).chain(shells.map(|s| s.id.clone()))
    });
    rows.collect()
}

pub fn render(view: &TerminalView, window: &Window, cx: &mut Context<TerminalView>) -> impl IntoElement {
    let look = Look::new(view, window.scale_factor());
    let now = nerdr_kjerne::nå_ms();
    let current = view.current();
    let mut list = div().flex().flex_col().px(px(8.0)).gap(px(10.0)).child(new_task(&look, cx));
    for (key, title, members) in sections(view) {
        let folded = view.folded.contains(key);
        let hovered = view.hovered_section.as_deref() == Some(key);
        let mut rows = div().flex().flex_col().gap(px(2.0));
        let shown = |id: &str| match current {
            Some(here) if here == id => Shown::Focused,
            _ if view.showing(id) => Shown::Beside,
            _ => Shown::No,
        };
        for c in members.iter().filter(|c| view.shown(c)) {
            // Only the agent you are in shows its shells, and only the row with the keys has a
            // surface, as in the rest of the list.
            if view.in_space(c) && !c.shells.is_empty() {
                let only = |id: &str| if shown(id) == Shown::Focused { Shown::Focused } else { Shown::No };
                rows = rows.child(on_click(row_view(c, only(&c.id), false, hovered, &look, now, cx), &c.id, cx));
                for sh in &c.shells {
                    rows = rows.child(on_click(shell_row(sh, only(&sh.id), &look, cx), &sh.id, cx));
                }
            } else {
                rows = rows.child(on_click(row_view(c, shown(&c.id), !c.shells.is_empty(), hovered, &look, now, cx), &c.id, cx));
            }
        }
        // Open, the rows show how many there are; folded, the count stands in for them.
        let label = if folded { format!("{} {}", members.len(), title.to_lowercase()) } else { title.to_string() };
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

/// Behind the whole window with `color`: almost black, with a glow in two corners of the
/// list. The terminal keeps its own background over it.
pub fn backdrop(view: &TerminalView, window: &Window) -> Div {
    let look = Look::new(view, window.scale_factor());
    div()
        .absolute()
        .inset_0()
        .overflow_hidden()
        .bg(linear_gradient(180.0, linear_color_stop(look.panel_top, 0.0), linear_color_stop(look.panel_bottom, 1.0)))
        .child(glow(PURPLE, 1.2, 1.0, look.zoom).top(px(-40.0)).left(px(-20.0)))
        .child(glow(TEAL, 1.0, 0.75, look.zoom).bottom(px(-30.0)).left(px(view.shown_list_width() - 70.0)))
}

/// A wide faint glow with a brighter core, made of shadows since GPUI has no radial
/// gradient. `strength` scales how strong it is, `reach` how far it spreads.
fn glow(color: u32, strength: f32, reach: f32, zoom: f32) -> Div {
    let color = Hsla::from(gpui::rgb(color));
    let tone = |a: f32| Hsla { a: a * strength, ..color };
    div().absolute().size(px(80.0)).rounded_full().shadow(vec![
        shadow(tone(0.3), 0.0, 340.0 * reach, 90.0 * reach, zoom),
        shadow(tone(0.4), 0.0, 170.0 * reach, 20.0 * reach, zoom),
    ])
}

/// The same as Cmd+N. Shaped as a field, since a search that can also start a Claude is
/// meant to take its place.
fn new_task(l: &Look, cx: &mut Context<TerminalView>) -> Stateful<Div> {
    div()
        .id("new-task")
        .flex()
        .items_center()
        .gap(px(9.0))
        .px(px(10.0))
        .py(px(7.0))
        .mt(px(2.0))
        .mb(px(2.0))
        .rounded(px(9.0))
        .bg(l.glass(0.03))
        .border_1()
        .border_color(l.glass(0.07))
        .text_color(l.quiet)
        .cursor_pointer()
        .hover(|s| s.bg(l.glass(0.06)).text_color(l.dim))
        .child(div().w(px(DOT)).flex_none().child("+"))
        .child(div().flex_1().child("Ny oppgave …"))
        .child(div().flex_none().text_size(px(11.0)).text_color(l.quiet).child("⌘N"))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|view, _: &MouseDownEvent, _, cx| {
                view.open_picker(false, cx);
                cx.stop_propagation();
                cx.notify();
            }),
        )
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
            let mut shadows = vec![shadow(Hsla { a: 0.5, ..gpui::black() }, 2.0, 8.0, -2.0, l.zoom)];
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
fn row_view(c: &Card, shown: Shown, folded: bool, faded: bool, l: &Look, now: u64, cx: &mut Context<TerminalView>) -> Stateful<Div> {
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
    if c.listed_idle {
        let top = div()
            .flex()
            .items_center()
            .gap(px(9.0))
            .child(status_dot(c, l))
            .child(title)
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
    use super::agents;
    use nerdr_kjerne::terminaler::Terminal;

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

