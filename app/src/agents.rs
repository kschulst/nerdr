use std::time::{SystemTime, UNIX_EPOCH};

use gpui::{
    Context, Div, FontWeight, Hsla, MouseButton, MouseDownEvent, SharedString, Stateful, div, prelude::*, px,
};
use nerdr_core_protocol::terminal::ListResult;
use nerdr_kjerne::merke::Merke;
use nerdr_kjerne::terminaler::{self, Terminal};

use crate::terminal::TerminalView;
use crate::theme::{Theme, hsla, mix};

pub const WIDTH: f32 = 310.0;
pub const MIN_WIDTH: f32 = 200.0;
pub const MAX_WIDTH: f32 = 640.0;
const UI_FONT: &str = ".SystemUIFont";

/// What a card shows, worked out once per list instead of on every frame.
pub struct Card {
    pub id: String,
    title: String,
    /// `None` when the terminal is not a Claude.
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
    pub session: String,
}

#[derive(Clone, Copy)]
pub struct Place {
    idle: bool,
    since: u64,
}

impl Card {
    pub fn place(&self) -> Place {
        Place { idle: self.idle, since: self.since }
    }
}

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// The exited terminals, and cards for the running ones in the order the list shows
/// them: the active ones first and the idle ones under, as in the TUI, with the one
/// that changed last on top.
///
/// The one you are in keeps the place it had when you went in, as in the TUI, so it
/// does not move while you work in it. `pinned` is that place.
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
    let merke = t.claude.then(|| {
        if t.starter() {
            return Merke::Starter;
        }
        match Merke::fra(&claude, t.sett.unwrap_or(0)) {
            // You are looking at it, so it is not unread.
            Merke::Ulest if current => Merke::Sett,
            m => m,
        }
    });
    let repo = nerdr_kjerne::git::les(&t.mappe);
    let folder = || t.mappe.file_name().map_or_else(|| t.mappe.display().to_string(), |n| n.to_string_lossy().into_owned());
    let status_title = t.status.as_ref().and_then(|s| s.title.clone()).filter(|s| !s.is_empty());
    Card {
        id: t.id.clone(),
        title: task(t).or(status_title).unwrap_or_else(|| t.fanenavn().to_string()),
        merke,
        idle: merke.is_none_or(|m| m == Merke::Sett),
        listed_idle: false,
        since: if claude.endret > 0 { claude.endret } else { t.startet },
        project: repo.as_ref().map_or_else(folder, |r| r.navn.clone()),
        branch: repo.and_then(|r| r.branch),
        folder: t.mappe.clone(),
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
        3600..86400 => format!("{}t", s / 3600),
        _ => format!("{}d", s / 86400),
    }
}

fn label(m: Merke) -> &'static str {
    match m {
        Merke::Spør => "spør",
        Merke::Ulest => "ferdig",
        Merke::Jobber => "jobber",
        Merke::Starter => "starter",
        Merke::Sett => "klar",
    }
}

struct Look {
    dim: Hsla,
    panel: Hsla,
    selected: Hsla,
    hovered: Hsla,
    hovered_more: Hsla,
    bright: Hsla,
    ask: Hsla,
    done: Hsla,
    busy: Hsla,
}

impl Look {
    fn new(theme: &Theme) -> Look {
        Look {
            dim: hsla(mix(theme.foreground, theme.background, 0.45)),
            panel: hsla(mix(theme.surround, theme.background, 0.5)),
            selected: hsla(mix(theme.background, theme.foreground, 0.1)),
            hovered: hsla(mix(theme.background, theme.foreground, 0.05)),
            hovered_more: hsla(mix(theme.background, theme.foreground, 0.16)),
            bright: hsla(theme.foreground),
            ask: hsla(theme.accent),
            done: hsla(theme.ansi[2]),
            busy: hsla(theme.ansi[4]),
        }
    }

    /// The color of what the card wants from you; nothing when it wants nothing.
    fn accent(&self, m: Option<Merke>) -> Option<Hsla> {
        match m? {
            Merke::Spør => Some(self.ask),
            Merke::Ulest => Some(self.done),
            Merke::Jobber => Some(self.busy),
            Merke::Starter => Some(Hsla { a: 0.5, ..self.busy }),
            Merke::Sett => None,
        }
    }
}

fn dot(color: Option<Hsla>, size: f32) -> Div {
    let d = div().flex_none().size(px(size)).rounded_full();
    match color {
        Some(c) => d.bg(c),
        None => d,
    }
}

fn line(text: impl Into<SharedString>) -> Div {
    div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(text.into())
}

pub fn render(view: &TerminalView, cx: &mut Context<TerminalView>) -> impl IntoElement {
    let look = Look::new(view.theme);
    let now = now_ms();
    let mut list = div().flex().flex_col().px(px(8.0)).gap(px(6.0));
    let mut shown: Option<bool> = None;
    for c in &view.terminals {
        if shown != Some(c.listed_idle) {
            let count = view.terminals.iter().filter(|o| o.listed_idle == c.listed_idle).count();
            list = list.child(heading(if c.listed_idle { "Ledige" } else { "Aktive" }, count, &look, shown.is_some()));
            shown = Some(c.listed_idle);
        }
        let id = c.id.clone();
        let current = view.current() == Some(c.id.as_str());
        let item = card_view(c, &look, now, cx)
            .when(current, |d| d.bg(look.selected))
            .when(!current, |d| d.hover(|s| s.bg(look.hovered)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |view, _: &MouseDownEvent, window, cx| {
                    view.switch_to(id.clone(), window);
                    cx.stop_propagation();
                    cx.notify();
                }),
            );
        list = list.child(item);
    }
    div()
        .flex()
        .flex_col()
        .flex_none()
        .relative()
        .w(px(view.list_width))
        .h_full()
        .bg(look.panel)
        .font_family(UI_FONT)
        .text_size(px(13.0))
        .child(div().id("kortene").flex_1().min_h_0().overflow_y_scroll().pb(px(10.0)).child(list))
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
        .gap(px(6.0))
        .px(px(10.0))
        .pt(px(if gap { 10.0 } else { 2.0 }))
        .text_size(px(11.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(l.dim)
        .child(text)
        .child(div().text_color(Hsla { a: 0.6, ..l.dim }).child(count.to_string()))
}

/// Closes at once, as a tab does. Over the time, which it hides on hover.
fn close_button(id: &str, l: &Look, cx: &mut Context<TerminalView>) -> Stateful<Div> {
    let id = id.to_string();
    div()
        .id(SharedString::from(format!("lukk-{id}")))
        .absolute()
        .bottom(px(7.0))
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

const CARD: &str = "kort";

/// The project with the state's color in front, as in the TUI, then the task, and the
/// branch with the time under it.
fn card_view(c: &Card, l: &Look, now: u64, cx: &mut Context<TerminalView>) -> Stateful<Div> {
    let accent = l.accent(c.merke);
    let pill = c.merke.map(|m| {
        let color = accent.unwrap_or(l.dim);
        div()
            .flex_none()
            .px(px(7.0))
            .rounded_full()
            .text_size(px(10.5))
            .font_weight(FontWeight::MEDIUM)
            .text_color(color)
            .bg(Hsla { a: 0.16, ..color })
            .child(label(m))
    });
    div()
        .id(SharedString::from(c.id.clone()))
        .group(CARD)
        .relative()
        .flex()
        .flex_col()
        .px(px(10.0))
        .py(px(7.0))
        .rounded(px(8.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(7.0))
                .text_size(px(11.5))
                .line_height(px(17.0))
                .child(dot(Some(accent.unwrap_or(l.dim)), 7.0))
                .child(line(c.project.clone()).flex_1().text_color(l.dim).font_weight(FontWeight::MEDIUM))
                .children(pill),
        )
        .child(div().font_weight(FontWeight::MEDIUM).line_height(px(20.0)).child(c.title.clone()))
        .child(
            div()
                .flex()
                .gap(px(8.0))
                .text_color(l.dim)
                .text_size(px(11.5))
                .line_height(px(17.0))
                .child(line(c.branch.clone().map(|b| format!("⎇ {b}")).unwrap_or_default()).flex_1())
                .child(div().flex_none().group_hover(CARD, |s| s.opacity(0.0)).child(ago(c.since, now))),
        )
        .child(close_button(&c.id, l, cx))
}
