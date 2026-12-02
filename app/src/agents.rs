use std::time::Duration;

use gpui::{
    AnyElement, BoxShadow, Context, Div, FontWeight, Hsla, MouseButton, MouseDownEvent, SharedString, Stateful, div,
    point, prelude::*, px,
};
use nerdr_core_protocol::terminal::ListResult;
use nerdr_kjerne::merke::Merke;
use nerdr_kjerne::terminaler::{self, Terminal};

use crate::terminal::TerminalView;
use crate::theme::{UI_FONT, hsla, mix};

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
}

#[derive(Clone, Copy)]
pub struct Place {
    idle: bool,
    since: u64,
}

impl Card {
    /// Whether the card moves, so the list has to be drawn again on the pulse.
    pub fn pulses(&self) -> bool {
        self.merke == Some(Merke::Jobber)
    }

    pub fn place(&self) -> Place {
        Place { idle: self.idle, since: self.since }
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
    let mut cards: Vec<Card> = running.iter().map(|t| card(t, current == Some(t.id.as_str()))).collect();
    // Stable, so equal times keep the order above.
    if let Some(c) = cards.iter().find(|c| current == Some(c.id.as_str()))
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
    }
    (exited, cards)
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
        title: task(t).or(status_title).unwrap_or_else(|| t.fanenavn().to_string()),
        merke,
        idle: merke.is_none_or(|m| m == Merke::Sett),
        listed_idle: false,
        since: if claude.endret > 0 { claude.endret } else { t.startet },
        project: nerdr_kjerne::tekst::sted(t, repo.as_ref()),
        branch: repo.and_then(|r| r.branch),
        folder: t.mappe.clone(),
        claude_pid: t.claude.then_some(t.pid),
        session: t.sesjon.clone(),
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
        3600..86400 => format!("{}h", s / 3600),
        _ => format!("{}d", s / 86400),
    }
}

struct Look {
    now: u64,
    dim: Hsla,
    panel: Hsla,
    surface: Hsla,
    surface_hovered: Hsla,
    selected: Hsla,
    hovered: Hsla,
    hovered_more: Hsla,
    bright: Hsla,
    quiet: Hsla,
    ask: Hsla,
    failed: Hsla,
    done: Hsla,
    busy: Hsla,
}

impl Look {
    fn new(view: &TerminalView) -> Look {
        let theme = view.theme;
        let panel = view.panel();
        Look {
            now: nerdr_kjerne::nå_ms(),
            dim: hsla(theme.dim()),
            panel: hsla(panel),
            surface: hsla(mix(theme.background, theme.foreground, 0.025)),
            surface_hovered: hsla(mix(theme.background, theme.foreground, 0.05)),
            selected: hsla(mix(theme.background, theme.foreground, 0.11)),
            hovered: hsla(mix(panel, theme.foreground, 0.04)),
            hovered_more: hsla(mix(theme.background, theme.foreground, 0.16)),
            bright: hsla(theme.foreground),
            quiet: hsla(mix(theme.foreground, theme.background, 0.65)),
            ask: hsla(theme.accent),
            failed: hsla(theme.ansi[1]),
            done: hsla(theme.ansi[4]),
            busy: hsla(theme.ansi[2]),
        }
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
/// turns square as it spreads.
fn halo(color: Hsla, spread: f32, alpha: f32) -> Div {
    div()
        .absolute()
        .left(px(-spread))
        .top(px(-spread))
        .size(px(DOT + 2.0 * spread))
        .rounded_full()
        .bg(Hsla { a: alpha, ..color })
}

/// The halo breathes while the Claude works, which is calmer than a spinner.
fn status_dot(c: &Card, l: &Look) -> AnyElement {
    let dot = |color: Hsla| div().size(px(DOT)).rounded_full().bg(color);
    let base = div().relative().flex_none().size(px(DOT));
    match (c.merke, l.accent(c.merke)) {
        (Some(Merke::Jobber), Some(color)) => {
            let t = phase(l.now, 2400);
            base.child(halo(color, 3.0 + 2.0 * t, 0.28 - 0.23 * t)).child(dot(color).absolute()).into_any_element()
        }
        (Some(Merke::Starter), Some(color)) => base.child(dot(color)).into_any_element(),
        (_, Some(color)) => base.child(halo(color, 3.0, 0.22)).child(dot(color).absolute()).into_any_element(),
        (_, None) => base.child(dot(l.quiet)).into_any_element(),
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

pub fn render(view: &TerminalView, cx: &mut Context<TerminalView>) -> impl IntoElement {
    let look = Look::new(view);
    let now = nerdr_kjerne::nå_ms();
    let mut list = div().flex().flex_col().px(px(8.0)).gap(px(6.0));
    let mut group: Option<(bool, Div)> = None;
    for c in &view.terminals {
        if group.as_ref().map(|(idle, _)| *idle) != Some(c.listed_idle) {
            let count = view.terminals.iter().filter(|o| o.listed_idle == c.listed_idle).count();
            let first = group.is_none();
            if let Some((_, g)) = group.take() {
                list = list.child(g);
            }
            list = list.child(heading(if c.listed_idle { "Done" } else { "Active" }, count, &look, !first));
            // Rows without a surface need less room between them than cards with a shadow.
            group = Some((c.listed_idle, div().flex().flex_col().gap(px(if view.compact && c.listed_idle { 2.0 } else { 6.0 }))));
        }
        let id = c.id.clone();
        let current = view.current() == Some(c.id.as_str());
        let item = card_view(c, current, view.compact, &look, now, cx).on_mouse_down(
            MouseButton::Left,
            cx.listener(move |view, _: &MouseDownEvent, window, cx| {
                view.switch_to(id.clone(), window);
                cx.stop_propagation();
                cx.notify();
            }),
        );
        group = group.map(|(idle, g)| (idle, g.child(item)));
    }
    if let Some((_, g)) = group {
        list = list.child(g);
    }
    div()
        .flex()
        .flex_col()
        .flex_none()
        .relative()
        .w(px(view.list_width))
        .bg(look.panel)
        .font_family(UI_FONT)
        .text_size(px(13.0))
        .child(div().id("cards").flex_1().min_h_0().overflow_y_scroll().pb(px(10.0)).child(list))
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

fn heading(text: &'static str, count: usize, l: &Look, gap: bool) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(6.0))
        .px(px(8.0))
        .pt(px(if gap { 12.0 } else { 2.0 }))
        .text_size(px(11.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(l.dim)
        .child(text)
        .child(div().px(px(6.0)).rounded_full().bg(l.hovered).text_size(px(10.5)).child(count.to_string()))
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

/// Every card floats on a surface of its own, so the list does not blend into the rest of
/// the window. In `compact` the done ones are rows without one.
fn card_view(c: &Card, current: bool, compact: bool, l: &Look, now: u64, cx: &mut Context<TerminalView>) -> Stateful<Div> {
    let time = div().flex_none().text_color(l.dim).group_hover(CARD, |s| s.opacity(0.0)).child(ago(c.since, now));
    let card = div()
        .id(SharedString::from(c.id.clone()))
        .group(CARD)
        .relative()
        .px(px(11.0))
        .bg(if current { l.selected } else { l.surface })
        .when(!current, |d| d.hover(|s| s.bg(l.surface_hovered)));
    if compact && c.listed_idle {
        return card
            .when(!current, |d| d.bg(gpui::transparent_black()))
            .flex()
            .items_center()
            .gap(px(8.0))
            .py(px(7.5))
            .rounded(px(10.0))
            .line_height(px(20.0))
            .child(status_dot(c, l))
            .child(line(c.title.clone()).flex_1().font_weight(FontWeight::MEDIUM))
            .child(time.text_size(px(11.0)))
            .child(close_button(&c.id, 9.0, l, cx));
    }
    let project = match c.merke {
        Some(Merke::Starter) => None,
        m => l.accent(m),
    };
    card.flex()
        .flex_col()
        .py(px(8.0))
        .rounded(px(12.0))
        .shadow(vec![BoxShadow {
            color: Hsla { h: 0.0, s: 0.0, l: 0.0, a: 0.35 },
            offset: point(px(0.0), px(3.0)),
            blur_radius: px(10.0),
            spread_radius: px(0.0),
        }])
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .text_size(px(11.5))
                .line_height(px(17.0))
                .child(status_dot(c, l))
                .child(line(c.project.clone()).flex_1().font_weight(FontWeight::MEDIUM).text_color(project.unwrap_or(l.dim)))
                .child(time),
        )
        .child(own_row(line(c.title.clone()).font_weight(FontWeight::MEDIUM).line_height(px(20.0))))
        .when(!compact, |d| {
            d.child(own_row(
                line(c.branch.clone().map(|b| format!("⎇ {b}")).unwrap_or_default())
                    .text_color(l.dim)
                    .text_size(px(11.5))
                    .line_height(px(17.0)),
            ))
        })
        .child(close_button(&c.id, 7.0, l, cx))
}
