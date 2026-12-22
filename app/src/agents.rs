use std::time::Duration;

use gpui::{
    AnyElement, BoxShadow, Context, Div, FontWeight, Hsla, MouseButton, MouseDownEvent, SharedString,
    Stateful, Window, deferred, div, linear_color_stop, linear_gradient, point, prelude::*, svg,
};

use crate::scale::px;
use nerdr_client::agent::{Activity, Badge};
use nerdr_client::id::TerminalId;
use nerdr_client::time::Timestamp;
use nerdr_client::list::{Batch, Card, Entry, Layout, Section, Tab, arrange};

use crate::shortcuts::{self, Command};
use crate::terminal::TerminalView;
use crate::glide::glide;
use crate::theme::{UI_FONT, hsla};


pub const WIDTH: f32 = 310.0;
pub const MIN_WIDTH: f32 = 200.0;
pub const MAX_WIDTH: f32 = 640.0;

pub fn asks(c: &Card) -> bool {
    c.badge == Some(Badge::Asking)
}

/// Whether the card moves, so the list has to be drawn again on the pulse.
pub fn pulses(c: &Card) -> bool {
    c.badge == Some(Badge::Working)
}

/// What `nerdr diff` asked for, or else the folder the terminal is in.
pub fn diff_source(c: &Card) -> crate::diff::Source {
    match &c.diff {
        Some(d) => crate::diff::Source { folder: d.folder.clone(), pr: d.pr.clone() },
        None => crate::diff::Source { folder: c.folder.clone(), pr: None },
    }
}

fn is_idle(c: &Card) -> bool {
    c.listed().activity == Activity::Idle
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
    glows: [nerdr_core_protocol::display::Rgb; 2],
    hovered_more: Hsla,
    bright: Hsla,
    quiet: Hsla,
    ask: Hsla,
    failed: Hsla,
    done: Hsla,
    busy: Hsla,
    shells: Hsla,
    ring: bool,
}

impl Look {
    fn new(view: &TerminalView, scale: f32) -> Look {
        let theme = view.theme;
        let panel = view.panel();
        let glows = view.glows();
        let tint = view.tint as f32 / 100.0;
        Look {
            theme,
            now: Timestamp::now().millis(),
            mono: view.metrics.regular.family.clone(),
            scale: scale * view.zoom(),
            zoom: view.zoom(),
            dim: hsla(theme.on_list(0.55)),
            panel_top: hsla(crate::theme::mix(theme.sink(panel, 0.45), glows[0], tint)),
            panel_bottom: hsla(crate::theme::mix(theme.sink(panel, 0.6), glows[1], tint)),
            glows,
            hovered_more: hsla(theme.ink(theme.background, 0.16)),
            bright: hsla(theme.foreground),
            quiet: hsla(theme.on_list(0.35)),
            ask: hsla(theme.accent),
            failed: hsla(theme.ansi[1]),
            done: hsla(theme.ansi[4]),
            busy: hsla(theme.ansi[2]),
            shells: hsla(theme.ansi[6]),
            ring: view.in_list,
        }
    }

    fn glass(&self, a: f32) -> Hsla {
        self.theme.glass(a)
    }

    /// The color of what the card wants from you; nothing when it wants nothing.
    fn accent(&self, badge: Option<Badge>) -> Option<Hsla> {
        match badge? {
            Badge::Asking => Some(self.ask),
            Badge::Failed => Some(self.failed),
            Badge::Unread => Some(self.done),
            Badge::Working => Some(self.busy),
            Badge::Starting => Some(Hsla { a: 0.5, ..self.busy }),
            Badge::Seen => None,
        }
    }
}

const DOT: f32 = 8.0;

/// Pulses are drawn from the clock and looked at on `PULSE`, not on every frame as GPUI
/// animations are, since each frame draws the whole window.
pub const PULSE: Duration = Duration::from_millis(100);

const BREATH: u64 = 2400;
const GROWTH: f32 = 2.0;

/// From 0 to 1 and back once per `period` milliseconds.
fn phase(now: u64, period: u64) -> f32 {
    let x = (now % period) as f32 / period as f32;
    (1.0 - (x * std::f32::consts::TAU).cos()) / 2.0
}

/// The halo's size is rounded to device pixels, so between two of them only its alpha
/// moves. Stepping the phase with the size draws the window a third as often.
pub fn breath(now: u64, scale: f32) -> u32 {
    let steps = (GROWTH * scale).round().max(1.0);
    (phase(now, BREATH) * steps).round() as u32
}

fn breath_phase(now: u64, scale: f32) -> f32 {
    breath(now, scale) as f32 / (GROWTH * scale).round().max(1.0)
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
    let base = match (c.badge, l.accent(c.badge)) {
        (Some(Badge::Working), Some(color)) => {
            let t = breath_phase(l.now, l.scale);
            base.child(halo(color, 3.0 + GROWTH * t, 0.32 - 0.25 * t)).child(ring).child(dot(color))
        }
        (Some(Badge::Starting), Some(color)) => base.child(dot(color)),
        (_, Some(color)) => base.child(halo(color, 2.5, 0.22)).child(ring).child(dot(color)),
        (_, None) => base.child(dot(gpui::transparent_black()).border(px(1.5)).border_color(l.quiet)),
    };
    base.when(c.background, |d| d.child(shells_mark(l))).into_any_element()
}

/// On the dot, since it is about the state: the Claude waits for you, but what it started
/// runs on. It does not breathe, so a card that only waits on a server draws nothing.
fn shells_mark(l: &Look) -> Div {
    const MARK: f32 = 6.0;
    div()
        .absolute()
        .right(px(-MARK / 2.0 - 0.5))
        .bottom(px(-MARK / 2.0 - 0.5))
        .size(px(MARK))
        .rounded_full()
        .bg(l.shells)
        .border(px(1.0))
        .border_color(l.theme.shade(0.8))
}

fn line(text: impl Into<SharedString>) -> Div {
    div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(text.into())
}

/// A `line` on a row of its own. GPUI keeps the first measure of text that does not wrap,
/// and in a column that is taken with almost no width, which truncates it all.
fn own_row(line: Div) -> Div {
    div().flex().child(line.flex_1())
}

/// Folded, their dots on the lead stand in for them, also for those that wait for you.
fn under<'a>(view: &TerminalView, b: &Batch<'a>) -> Vec<&'a Card> {
    if open(view, b) { b.cards.clone() } else { Vec::new() }
}

/// The batch has no lead on the screen, so it needs a name of its own.
fn batch_name(b: &Batch) -> String {
    b.name.clone().unwrap_or_else(|| format!("Startet fra {}", b.id))
}

pub(crate) fn title_of(section: Section) -> &'static str {
    match section {
        Section::Active => "Aktive",
        Section::Done => "Ferdige",
        Section::Waiting => "Venter",
        Section::Working => "Jobber",
        Section::Idle => "Ledige",
        Section::Recent => "Nylig",
    }
}

/// The sections that have cards, with their entries in the order of the list. The keys go
/// through them in this order too, so it is the order on the screen.
fn sections(view: &TerminalView) -> Vec<(Section, Vec<Entry<'_>>)> {
    let mut sections = arrange(&view.terminals, view.layout);
    if view.layout == Layout::Inbox && view.inbox_below {
        sections.sort_by_key(|(s, _)| *s == Section::Waiting);
    }
    sections
}

/// The one you are in stays when its section is folded, so folding does not hide where you are.
fn shown(view: &TerminalView, section: Section, e: &Entry) -> bool {
    !folded(view, section) || view.current().is_some_and(|id| e.has(id.as_str()))
}

/// The inbox layout has no headings to open a section with, so what was folded in another
/// layout must not hide anything there.
fn folded(view: &TerminalView, section: Section) -> bool {
    view.layout != Layout::Inbox && view.folded.contains(section.key())
}

/// A batch opens while you are in it, as the shells of a card do, or when you have opened it.
pub fn open(view: &TerminalView, b: &Batch) -> bool {
    view.open_batches.contains(&b.id)
        || view.current().is_some_and(|id| b.lead.is_some_and(|l| l.has(id.as_str())) || b.cards.iter().any(|c| c.has(id.as_str())))
}

/// The cards with a row, top to bottom.
pub fn listed(view: &TerminalView) -> Vec<&Card> {
    let mut out = Vec::new();
    for (section, entries) in sections(view) {
        for e in entries.iter().filter(|e| shown(view, section, e)) {
            match e {
                Entry::Card(c) => out.push(*c),
                Entry::Batch(b) => {
                    out.extend(b.lead);
                    out.extend(under(view, b));
                }
            }
        }
    }
    out
}

/// The rows top to bottom, with the shells of the agent you are in. A folded batch with
/// nothing on show has the first of it, so the arrows can go in and open it.
pub fn rows(view: &TerminalView) -> Vec<TerminalId> {
    let mut out = Vec::new();
    let mut add = |c: &Card| {
        out.push(c.id.clone());
        if view.in_space(c) {
            out.extend(c.tabs.iter().map(|s| s.id.clone()));
        }
    };
    for (section, entries) in sections(view) {
        for e in entries.iter().filter(|e| shown(view, section, e)) {
            match e {
                Entry::Card(c) => add(c),
                Entry::Batch(b) => {
                    if let Some(lead) = b.lead {
                        add(lead);
                    }
                    let under = under(view, b);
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
    let now = Timestamp::now().millis();
    let mut list = div().flex().flex_col().px(px(8.0)).pt(px(10.0)).gap(px(10.0));
    let mut work: Option<Div> = None;
    let mut order = Vec::new();
    let mut inbox_rows: Option<Div> = None;
    for (kind, entries) in sections(view) {
        let (key, title) = (kind.key(), title_of(kind));
        let folded = folded(view, kind);
        let hovered = view.hovered_section.as_deref() == Some(key);
        let mut rows = div().flex().flex_col().gap(px(2.0));
        if view.layout != Layout::Inbox {
            order.push(heading_id(key));
        }
        let count: usize = entries.iter().map(|e| e.cards().len()).sum();
        for e in entries.iter().filter(|e| shown(view, kind, e)) {
            let (id, parts) = match e {
                Entry::Card(c) => (c.id.to_string(), card_rows(view, c, kind, None, false, hovered, &look, now, cx)),
                Entry::Batch(b) => (format!("batch-{}", b.id), batch_rows(view, b, kind, hovered, &look, now, cx)),
            };
            order.push(id.clone());
            rows = rows.child(glide(id, &view.motion, view.animations, div().flex().flex_col().gap(px(2.0)).children(parts)));
        }
        match (view.layout, kind) {
            (Layout::Inbox, Section::Waiting) if view.inbox_below => inbox_rows = Some(rows),
            // What waits and what you work with are one run of rows with a line between, which
            // glides with the cards, since a gap that stood still while they moved looked odd.
            (Layout::Inbox, _) => {
                let mut run = work.take().unwrap_or_else(|| div().flex().flex_col().gap(px(2.0))).child(rows);
                // Also with nothing under, so the line always tells where the inbox ends.
                if kind == Section::Waiting {
                    order.push(DIVIDER.to_string());
                    run = run.child(glide(DIVIDER, &view.motion, view.animations, divider(&look)));
                }
                work = Some(run);
            }
            _ => {
                // Open, the rows show how many there are; folded, the count stands in for them.
                let label = if folded { format!("{count} {}", title.to_lowercase()) } else { title.to_string() };
                list = list.child(section(view, key, label, rows, hovered, &look, cx));
            }
        }
    }
    let list = list.children(work);
    let named = view.workspaces.labels.len() > 1;
    view.motion.borrow_mut().begin(order);
    div()
        .flex()
        .flex_col()
        .flex_none()
        .relative()
        .w(px(view.list_width))
        .font_family(UI_FONT)
        .text_size(px(13.0))
        .child(
            div()
                .flex_none()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .mx(px(8.0))
                .pt(px(6.0))
                .pb(px(14.0))
                .border_b_1()
                .border_color(look.glass(0.26))
                .child(start_buttons(view, &look, cx)),
        )
        .child(
            div()
                .id("cards")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .pb(px(10.0))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|view, e: &MouseDownEvent, _, cx| {
                        view.menu = Some(crate::menu::Menu::list(e.position));
                        cx.notify();
                    }),
                )
                .child(list),
        )
        // At most half, so the rest of the list stays in view when many wait.
        .children(inbox_rows.map(|rows| {
            div()
                .id("inbox")
                .flex_none()
                .max_h(gpui::relative(0.5))
                .overflow_y_scroll()
                .mx(px(8.0))
                .pt(px(8.0))
                .pb(px(10.0))
                .border_t_1()
                .border_color(look.glass(0.14))
                .child(rows)
        }))
        .children(crate::update::render(view, cx))
        .children(named.then(|| space_bar(view, &look, cx)))
        .children(space_menu(view, &look, cx))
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

/// The way into the popup for those who do not know the keys. A new Claude is wide, since it is
/// started more often than the sessions are searched.
fn start_buttons(view: &TerminalView, l: &Look, cx: &mut Context<TerminalView>) -> Div {
    let button = |id: &'static str| {
        div()
            .id(id)
            .flex()
            .items_center()
            .h(px(36.0))
            .rounded(px(9.0))
            .bg(l.glass(0.06))
            .border_1()
            .border_color(l.glass(0.10))
            .cursor_pointer()
            .hover(|s| s.bg(l.glass(0.10)))
    };
    let new = button("new-claude")
        .flex_1()
        .min_w_0()
        .gap(px(8.0))
        .px(px(12.0))
        .text_size(px(13.0))
        .text_color(l.bright)
        .child(svg().path("new.svg").flex_none().size(px(13.0)).text_color(l.dim))
        .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child("Ny Claude"))
        .child(div().flex_none().text_size(px(10.5)).text_color(l.quiet).child(shortcuts::label(Command::New)))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|view, _: &MouseDownEvent, window, cx| {
                view.open_tab(crate::popup::Tab::New, window, cx);
                cx.stop_propagation();
                cx.notify();
            }),
        );
    let search = button("search")
        .flex_none()
        .justify_center()
        .w(px(36.0))
        .tooltip(crate::topbar::tip(view.theme, "Søk", Command::Sessions))
        .child(svg().path("search.svg").flex_none().size(px(15.0)).text_color(l.dim))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|view, _: &MouseDownEvent, window, cx| {
                view.workspaces.menu = false;
                view.open_tab(crate::popup::Tab::Sessions, window, cx);
                cx.stop_propagation();
                cx.notify();
            }),
        );
    div().flex().gap(px(8.0)).child(new).child(search)
}

const SPACE_BAR: f32 = 36.0;

/// Under the list as in Arc, and only with two or more spaces, since most have one. The first
/// is made from the menu in the list.
fn space_bar(view: &TerminalView, l: &Look, cx: &mut Context<TerminalView>) -> Div {
    let (dim, bright, quiet) = (l.dim, l.bright, l.quiet);
    let bar = &view.workspaces;
    let label = bar.labels.get(bar.active).cloned().unwrap_or_default();
    let open = bar.menu || bar.switching();
    let name = div()
        .id("space-name")
        .max_w(px(160.0))
        .px(px(6.0))
        .rounded(px(5.0))
        .text_size(px(12.0))
        .text_color(if open { bright } else { dim })
        .cursor_pointer()
        .hover(move |s| s.text_color(bright))
        .child(div().overflow_hidden().whitespace_nowrap().text_ellipsis().child(label))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|view, _: &MouseDownEvent, _, cx| {
                view.workspaces.menu = !view.workspaces.menu;
                cx.stop_propagation();
                cx.notify();
            }),
        );
    let dots = div().flex().items_center().gap(px(2.0)).children((0..bar.labels.len()).map(|i| {
        let here = i == bar.active;
        div()
            .id(SharedString::from(format!("space-dot-{i}")))
            .p(px(2.0))
            .cursor_pointer()
            .child(div().size(px(5.0)).rounded_full().bg(if here { bright } else { quiet }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |view, _: &MouseDownEvent, _, cx| {
                    view.workspaces.menu = false;
                    cx.emit(crate::workspace::Event::Go(i));
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
    }));
    div()
        .flex_none()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .h(px(SPACE_BAR))
        .mx(px(8.0))
        .mb(px(6.0))
        .child(name)
        .child(dots)
}

/// Over the bar at the bottom, and painted after `space_menu_outside`.
fn space_menu(view: &TerminalView, l: &Look, cx: &mut Context<TerminalView>) -> Option<impl IntoElement> {
    use crate::workspace::{Event, Naming};
    let bar = &view.workspaces;
    if !(bar.menu || bar.error.is_some()) {
        return None;
    }
    let field = |n: &Naming, hint: &str| {
        // The caret is laid over the hint, so the hint stays where the name will begin.
        let text = if n.text.is_empty() {
            let caret = div().absolute().top_0().left(px(-3.0)).text_color(l.bright).child("▏");
            div().relative().text_color(l.quiet).child(hint.to_string()).child(caret)
        } else {
            div().text_color(l.bright).child(format!("{}▏", n.text))
        };
        div().flex().items_center().gap(px(8.0)).px(px(10.0)).py(px(6.0)).rounded(px(7.0)).bg(l.glass(0.08)).child(text.flex_1())
    };
    let row = |id: SharedString| div().id(id).flex().items_center().gap(px(8.0)).px(px(10.0)).py(px(6.0)).rounded(px(7.0)).cursor_pointer();
    let mut rows = div().flex().flex_col().gap(px(1.0));
    for (i, label) in bar.labels.iter().enumerate() {
        let here = i == bar.active;
        if let Some(n) = bar.naming.as_ref().filter(|n| n.space == Some(i)) {
            rows = rows.child(field(n, "Navn"));
            continue;
        }
        if here && bar.closing {
            let stops = match view.roster.terminals().len() {
                0 => "Ingen terminaler stoppes.".to_string(),
                1 => "Terminalen i det stoppes.".to_string(),
                n => format!("De {n} terminalene i det stoppes."),
            };
            let button = |id: &'static str, text: &'static str| {
                div().id(id).flex_none().px(px(7.0)).py(px(2.0)).rounded(px(6.0)).cursor_pointer().hover(|s| s.bg(l.glass(0.1))).child(text)
            };
            rows = rows.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(7.0))
                    .bg(l.glass(0.06))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .child(div().text_color(l.bright).child(format!("Lukke {label}?")))
                            .child(div().text_size(px(11.0)).text_color(l.quiet).child(stops)),
                    )
                    .child(button("space-close", "Lukk").text_color(l.failed).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |view, _: &MouseDownEvent, _, cx| {
                            view.workspaces.closing = false;
                            view.workspaces.menu = false;
                            cx.emit(Event::Close(i));
                            cx.stop_propagation();
                        }),
                    ))
                    .child(button("space-keep", "Avbryt").text_color(l.dim).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|view, _: &MouseDownEvent, _, cx| {
                            view.workspaces.closing = false;
                            cx.stop_propagation();
                            cx.notify();
                        }),
                    )),
            );
            continue;
        }
        let group = SharedString::from(format!("space-row-{i}"));
        let name = label.clone();
        let rename = div()
            .id(SharedString::from(format!("space-pencil-{i}")))
            .flex_none()
            .p(px(4.0))
            .rounded(px(5.0))
            .text_color(l.quiet)
            .opacity(0.0)
            .group_hover(group.clone(), |s| s.opacity(1.0))
            .hover(|s| s.bg(l.glass(0.1)).text_color(l.bright))
            .child(svg().path("pencil.svg").size(px(11.0)).text_color(l.dim))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |view, _: &MouseDownEvent, _, cx| {
                    view.workspaces.naming = Some(Naming { text: name.clone(), space: Some(i) });
                    cx.stop_propagation();
                    cx.notify();
                }),
            );
        let close = (i > 0).then(|| {
            div()
                .id(SharedString::from(format!("space-x-{i}")))
                .flex_none()
                .px(px(5.0))
                .rounded(px(5.0))
                .text_color(l.quiet)
                .opacity(0.0)
                .group_hover(group.clone(), |s| s.opacity(1.0))
                .hover(|s| s.bg(l.glass(0.1)).text_color(l.bright))
                .child("×")
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |_, _: &MouseDownEvent, _, cx| {
                        cx.emit(Event::AskClose(i));
                        cx.stop_propagation();
                    }),
                )
        });
        rows = rows.child(
            row(SharedString::from(format!("space-{i}")))
                .group(group)
                .when(here, |d| d.bg(l.glass(0.08)))
                .hover(|s| s.bg(l.glass(0.1)))
                .child(div().flex_none().size(px(6.0)).rounded_full().bg(if here { l.bright } else { l.quiet }))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_color(if here { l.bright } else { l.dim })
                        .child(label.clone()),
                )
                .child(rename)
                .children(close)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |view, _: &MouseDownEvent, _, cx| {
                        view.workspaces.menu = false;
                        cx.emit(Event::Go(i));
                        cx.stop_propagation();
                        cx.notify();
                    }),
                ),
        );
    }
    let new = match bar.naming.as_ref().filter(|n| n.space.is_none()) {
        Some(n) => field(n, "Navn på nytt område").into_any_element(),
        None => row("space-new".into())
            .text_color(l.dim)
            .hover(|s| s.bg(l.glass(0.1)).text_color(l.bright))
            .child(div().flex_none().w(px(6.0)).text_size(px(13.0)).child("+"))
            .child("Nytt område")
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|view, _: &MouseDownEvent, _, cx| {
                    view.workspaces.naming = Some(Naming { text: String::new(), space: None });
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .into_any_element(),
    };
    let menu = div()
        .id("space-menu")
        .absolute()
        // With one space there is no name over the line to open it under.
        .bottom(px(if bar.labels.len() > 1 { SPACE_BAR + 10.0 } else { 10.0 }))
        .left(px(8.0))
        .right(px(8.0))
        .flex()
        .flex_col()
        .gap(px(4.0))
        .p(px(4.0))
        .rounded(px(10.0))
        .bg(hsla(l.theme.raised))
        .border_1()
        .border_color(l.glass(0.12))
        .shadow(vec![shadow(l.theme.shade(0.3), 4.0, 16.0, 0.0, l.zoom)])
        .text_size(px(12.5))
        .children(bar.error.clone().map(|e| div().px(px(10.0)).py(px(6.0)).text_color(l.failed).child(e)))
        .child(rows)
        .child(div().h(px(1.0)).mx(px(6.0)).bg(l.glass(0.08)))
        .child(new)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
    Some(deferred(menu))
}

/// Over the whole window, so a click anywhere outside the space menu closes it, as with the
/// other popups.
pub fn space_menu_outside(view: &TerminalView, cx: &mut Context<TerminalView>) -> Option<Div> {
    let bar = &view.workspaces;
    if !(bar.menu || bar.error.is_some()) {
        return None;
    }
    let close = |view: &mut TerminalView, _: &MouseDownEvent, _: &mut Window, cx: &mut Context<TerminalView>| {
        let bar = &mut view.workspaces;
        (bar.menu, bar.naming, bar.closing, bar.error) = (false, None, false, None);
        cx.stop_propagation();
        cx.notify();
    };
    Some(
        div()
            .absolute()
            .inset_0()
            .occlude()
            .on_mouse_down(MouseButton::Left, cx.listener(close))
            .on_mouse_down(MouseButton::Right, cx.listener(close))
            .on_mouse_down(MouseButton::Middle, cx.listener(close)),
    )
}

/// The card, and under it the shells of the agent you are in. Only the row with the keys has
/// a surface, as in the rest of the list. `fold` is what folds the batch the card leads, and
/// `kind` the section it stands in, which for the lead of a batch is the batch's.
#[allow(clippy::too_many_arguments)]
fn card_rows(
    view: &TerminalView,
    c: &Card,
    kind: Section,
    mut fold: Option<Stateful<Div>>,
    one_line: bool,
    hovered: bool,
    look: &Look,
    now: u64,
    cx: &mut Context<TerminalView>,
) -> Vec<AnyElement> {
    let current = view.current();
    let shown = |id: &TerminalId| match current {
        Some(here) if here == id => Shown::Focused,
        _ if view.showing(id) => Shown::Beside,
        _ => Shown::No,
    };
    let in_space = view.in_space(c) && !c.tabs.is_empty();
    let only = |id: &TerminalId| if !in_space || shown(id) == Shown::Focused { shown(id) } else { Shown::No };
    let look_of = match view.layout {
        // Only what waits gets two lines, so the size shows where the list divides.
        Layout::Inbox if kind == Section::Waiting => Weight::Full,
        Layout::Inbox => Weight::Idle,
        _ if is_idle(c) => Weight::Idle,
        _ => Weight::Full,
    };
    let row = row_view(c, only(&c.id), !in_space && !c.tabs.is_empty(), one_line, look_of, fold.take(), hovered, look, now, cx);
    let mut out = vec![on_click(row, &c.id, cx).into_any_element()];
    if in_space {
        for sh in &c.tabs {
            out.push(on_click(shell_row(sh, only(&sh.id), look, cx), &sh.id, cx).into_any_element());
        }
    }
    out
}

/// The lead with a dot for each of the others on its card, or a heading of their own when the
/// lead is gone. Open, the dots are the rows under, and an opened batch has an arrow that
/// folds it.
fn batch_rows(view: &TerminalView, b: &Batch, kind: Section, hovered: bool, l: &Look, now: u64, cx: &mut Context<TerminalView>) -> Vec<AnyElement> {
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
            match l.accent(c.badge) {
                Some(color) => d.bg(color),
                None => d.border(px(1.0)).border_color(l.quiet),
            }
        })))
    } else {
        locked.then(|| fold.text_size(px(9.0)).text_color(l.quiet).child("▾"))
    };
    // In the inbox layout the lead stands for the batch, so it shows the one of them that asks
    // most of you.
    let strongest = (view.layout == Layout::Inbox)
        .then(|| b.lead.into_iter().chain(b.cards.iter().copied()).filter_map(|c| c.badge).max_by_key(|b| b.urgency()))
        .flatten();
    let mut out = match b.lead {
        Some(lead) => {
            let mut lead = lead.clone();
            lead.badge = strongest.or(lead.badge);
            card_rows(view, &lead, kind, fold, false, hovered, l, now, cx)
        }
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
                .child(line(batch_name(b)).flex_1())
                .children(fold)
                .into_any_element(),
        ],
    };
    let under = under(view, b);
    if !under.is_empty() {
        let rows = div().flex().flex_col().gap(px(2.0)).ml(px(18.0));
        out.push(rows.children(under.into_iter().flat_map(|c| card_rows(view, c, kind, None, true, hovered, l, now, cx))).into_any_element());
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
        .child(glow(look.glows[0], 550.0, 0.065, view.colors).top_0().left(px(20.0)))
        .child(glow(look.glows[1], 410.0, 0.072, view.colors).bottom(px(10.0)).left(px(view.shown_list_width() - 30.0)))
}

/// `strength` is the alpha in the middle at the default colors, which more colors scale.
fn glow(color: nerdr_core_protocol::display::Rgb, radius: f32, strength: f32, colors: u8) -> Div {
    let scale = colors as f32 / crate::terminal::DEFAULT_COLORS as f32;
    crate::glow::glow(crate::glow::Glow { color: hsla(color), radius, strength: strength * scale })
}

/// The dot a card has in the list, for a row outside it.
pub fn dot(view: &TerminalView, scale: f32, c: &Card) -> AnyElement {
    status_dot(c, &Look::new(view, scale))
}

/// Each word is in the title, project or branch, as the picker finds folders, or else word for
/// word in what the Claude said last, since a long text has the letters of almost any word.
/// Equally good ones keep the order of the list.
pub fn hits<'a>(cards: &'a [Card], query: &str) -> Vec<&'a Card> {
    let score = |c: &'a Card| -> Option<(i32, &'a Card)> {
        let mut sum = 0;
        for word in query.split_whitespace() {
            let best = [c.title.as_str(), c.project.as_str(), c.branch.as_deref().unwrap_or_default()]
                .iter()
                .filter_map(|f| nerdr_client::search::score(word, f).map(|(p, _)| p))
                .max();
            let said = c.said.as_ref().is_some_and(|s| s.to_lowercase().contains(&word.to_lowercase()));
            match best {
                Some(p) => sum += p,
                None if said => {}
                None => return None,
            }
        }
        Some((sum, c))
    };
    let mut scored: Vec<(i32, &Card)> = cards.iter().filter_map(score).collect();
    scored.sort_by_key(|(p, _)| std::cmp::Reverse(*p));
    scored.into_iter().map(|(_, c)| c).collect()
}

/// A divider that folds the rows under it, lit with them while the mouse is on it so it
/// shows what a click folds.
fn heading_id(key: &str) -> String {
    format!("heading-{key}")
}

/// The heading glides with the cards, so they are not drawn over it while they move.
fn section(view: &TerminalView, key: &'static str, label: String, rows: Div, hovered: bool, l: &Look, cx: &mut Context<TerminalView>) -> Div {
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
    div().rounded(px(10.0)).when(hovered, |d| d.bg(l.glass(0.04))).child(glide(heading_id(key), &view.motion, view.animations, divider)).child(rows)
}

const DIVIDER: &str = "divider";

/// Between what waits for you and the rest.
fn divider(l: &Look) -> Div {
    div().py(px(14.0)).px(px(4.0)).child(div().h(px(1.0)).bg(l.glass(0.24)))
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
fn close_button(id: &TerminalId, top: f32, l: &Look, cx: &mut Context<TerminalView>) -> Stateful<Div> {
    let id = id.clone();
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

#[derive(Clone, Copy, PartialEq)]
enum Weight {
    Full,
    Idle,
}

/// Whether the row's terminal is on the screen, and whether it has the keys.
#[derive(Clone, Copy, PartialEq)]
enum Shown {
    No,
    Beside,
    Focused,
}

/// A click goes to the row's agent and gives the row the keys.
fn on_click(row: Stateful<Div>, id: &TerminalId, cx: &mut Context<TerminalView>) -> Stateful<Div> {
    let id = id.clone();
    // The list's menu is not about the card, and a card has none of its own.
    row.on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation()).on_mouse_down(
        MouseButton::Left,
        cx.listener(move |view, _: &MouseDownEvent, window, cx| {
            view.leave_list(window, cx);
            view.switch_to(id.clone(), window, cx);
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
fn shell_row(s: &Tab, shown: Shown, l: &Look, cx: &mut Context<TerminalView>) -> Stateful<Div> {
    let row = div()
        .id(SharedString::from(s.id.to_string()))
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
    weight: Weight,
    fold: Option<Stateful<Div>>,
    faded: bool,
    l: &Look,
    now: u64,
    cx: &mut Context<TerminalView>,
) -> Stateful<Div> {
    let current = shown != Shown::No;
    let row = div()
        .id(SharedString::from(c.id.to_string()))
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
    if weight == Weight::Idle || one_line {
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
    let project = match c.badge {
        Some(Badge::Starting) => None,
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
        inset: false,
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
        .child(ago(c.since.millis(), now))
}

#[cfg(test)]
mod tests {
    use super::{hits, title_of};
    use nerdr_client::agent::{Badge, Unseen};
    use nerdr_client::list::{Card, Entry, Layout, Pins, arrange, cards};
    use nerdr_client::repo::Repo;
    use nerdr_client::roster::Roster;
    use nerdr_client::terminal::Terminal;
    use nerdr_client::time::Timestamp;

    /// The fixture of the commands' fasit, as the list sees it. `$ROT` is a folder of its own.
    fn core_list(name: &str) -> (std::path::PathBuf, nerdr_core_protocol::terminal::ListResult) {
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
            t.started = Timestamp::now().millis();
        }
        (root, list)
    }

    fn fixture(name: &str, current: Option<&str>) -> (std::path::PathBuf, Vec<Terminal>, Vec<Card>) {
        let (root, list) = core_list(name);
        let mut roster = Roster::default();
        roster.replace(&list, &|_: u32| None);
        let terminals = roster.terminals().to_vec();
        let cards = cards(&terminals, |t| Repo::read(&t.folder), current, true, Unseen::AsUnread, &mut Pins::default(), Timestamp::now());
        (root, terminals, cards)
    }

    /// The names the fasit has had since before the badges had theirs.
    fn badge_name(badge: Option<Badge>) -> &'static str {
        match badge {
            None => "None",
            Some(Badge::Asking) => "Some(Spør)",
            Some(Badge::Failed) => "Some(Feil)",
            Some(Badge::Unread) => "Some(Ulest)",
            Some(Badge::Working) => "Some(Jobber)",
            Some(Badge::Seen) => "Some(Sett)",
            Some(Badge::Starting) => "Some(Starter)",
        }
    }

    fn fixture_list(name: &str, current: Option<&str>, layout: Layout) -> String {
        let (root, terminals, cards) = fixture(name, current);
        let mut exited: Vec<&Terminal> = terminals.iter().filter(|t| t.exit().is_some()).collect();
        exited.sort_by(|a, b| a.session.cmp(&b.session).then_with(|| a.id.cmp(&b.id)));
        let mut out: Vec<String> = vec![format!("exited: {}", exited.iter().map(|t| t.id.as_str()).collect::<Vec<_>>().join(" "))];
        for (section, entries) in arrange(&cards, layout) {
            out.push(section.key().to_string());
            for e in entries {
                let line = |c: &Card| {
                    format!("{} {} {} | {} | {}", c.id, badge_name(c.badge), c.title, c.project, c.branch.as_deref().unwrap_or("-"))
                };
                match e {
                    Entry::Card(c) => out.push(format!("  {}", line(c))),
                    Entry::Batch(b) => {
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
        for (name, current, layout) in [
            ("state", None, Layout::ByState),
            ("inbox", None, Layout::Inbox),
            ("state-in-t2", Some("t2"), Layout::ByState),
            ("inbox-in-t2", Some("t2"), Layout::Inbox),
        ] {
            out += &format!("# {name}\n{}\n", fixture_list(name, current, layout));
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
    fn cards_from_the_events_are_the_same_as_cards_from_the_list() {
        use nerdr_client::event::Event;
        let (root, list) = core_list("events");
        let now = Timestamp::now();
        let build = |roster: &Roster| cards(roster.terminals(), |t| Repo::read(&t.folder), None, true, Unseen::AsUnread, &mut Pins::default(), now);
        let registry = |_: u32| None;
        let mut replaced = Roster::default();
        replaced.replace(&list, &registry);
        let from_list = build(&replaced);
        let mut roster = Roster::default();
        for s in &list.sessions {
            roster.apply(&Event::Session { id: s.id.as_str().into(), name: s.name.clone() }, &registry);
        }
        for t in &list.terminals {
            roster.apply(&Event::Started(Box::new(t.clone())), &registry);
        }
        let from_events = build(&roster);
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(format!("{from_events:?}"), format!("{from_list:?}"));
    }

    #[test]
    fn the_card_you_are_in_is_never_unread() {
        let badge = |current| {
            fixture_list("unread", current, Layout::ByState).lines().find(|l| l.trim_start().starts_with("t2 ")).unwrap().to_string()
        };
        assert!(badge(None).contains("Some(Ulest)"));
        assert!(badge(Some("t2")).contains("Some(Sett)"));
    }

    #[test]
    fn the_sections_are_titled_in_norwegian() {
        let titles: Vec<&str> = [Layout::ByState, Layout::Inbox]
            .into_iter()
            .flat_map(|layout| {
                let (_, _, cards) = fixture("titles", None);
                arrange(&cards, layout).into_iter().map(|(s, _)| title_of(s)).collect::<Vec<_>>()
            })
            .collect();
        assert_eq!(titles, ["Venter", "Jobber", "Ledige", "Venter", "Nylig"]);
    }

    #[test]
    fn the_search_finds_each_word_in_a_field_and_what_was_said_word_for_word() {
        let (_, _, mut cards) = fixture("search", None);
        cards.truncate(3);
        let fields = [
            ("Fiks testene", "nerdr", None),
            ("Rydd i lista", "api-bm-customer", Some("Testene er grønne nå")),
            ("Søk i sesjoner", "nerdr", None),
        ];
        for (c, (title, project, said)) in cards.iter_mut().zip(fields) {
            (c.title, c.project, c.said) = (title.into(), project.into(), said.map(String::from));
            c.branch = None;
        }
        let name = |q: &str| hits(&cards, q).iter().map(|c| c.title.clone()).collect::<Vec<_>>();
        assert_eq!(name("nerdr søk"), ["Søk i sesjoner"]);
        assert_eq!(name("testene").len(), 2);
        assert_eq!(name("grønne"), ["Rydd i lista"]);
        assert_eq!(name("bmc"), ["Rydd i lista"]);
        assert_eq!(name("").len(), 3);
        assert!(name("zzz").is_empty());
    }
}
