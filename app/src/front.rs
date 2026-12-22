//! What the card shows when no terminal is open: the two ways to start, and where the keys
//! and the settings are. Until the look, the project folders and the updates are chosen, it
//! asks for them first.

use gpui::{Context, Div, FontWeight, Hsla, MouseButton, MouseDownEvent, Stateful, div, linear_color_stop, linear_gradient, prelude::*, svg};

use crate::popup::Tab;
use crate::scale::px;
use crate::shortcuts::{self, Command};
use crate::terminal::TerminalView;
use crate::theme::{GLOWS, LIGHT, NERDR, Theme, UI_FONT, hsla};

const WIDTH: f32 = 560.0;

struct Colors {
    fg: Hsla,
    dim: Hsla,
    ghost: Hsla,
    line: Hsla,
    field: Hsla,
    hover: Hsla,
    accent: Hsla,
    on_accent: Hsla,
    done: Hsla,
}

impl Colors {
    fn new(view: &TerminalView) -> Colors {
        let t = view.theme;
        let bg = view.terminal_bg();
        Colors {
            fg: hsla(t.foreground),
            dim: hsla(t.dim()),
            ghost: hsla(t.ink(bg, 0.4)),
            line: hsla(t.ink(bg, 0.1)),
            field: hsla(t.ink(bg, 0.04)),
            hover: hsla(t.ink(bg, 0.09)),
            accent: hsla(t.accent),
            on_accent: hsla(bg),
            done: hsla(t.ansi[2]),
        }
    }

    fn key(&self, label: &'static str) -> Div {
        div()
            .flex()
            .items_center()
            .justify_center()
            .min_w(px(20.0))
            .h(px(18.0))
            .px(px(5.0))
            .rounded(px(5.0))
            .border_1()
            .border_b_2()
            .border_color(self.line)
            .text_size(px(11.0))
            .text_color(self.dim)
            .child(label)
    }

    fn keys(&self, c: Command) -> Div {
        div().flex().flex_none().gap(px(3.0)).children(shortcuts::keys(c).iter().map(|k| self.key(k)))
    }
}

fn logo(c: &Colors) -> Div {
    div()
        .flex()
        .text_size(px(34.0))
        .font_weight(FontWeight::BOLD)
        .text_color(c.fg)
        .child("nerd")
        .child(div().text_color(c.accent).child("r"))
}

fn opens(tab: Tab, cx: &mut Context<TerminalView>) -> impl Fn(&MouseDownEvent, &mut gpui::Window, &mut gpui::App) + 'static {
    cx.listener(move |v, _: &MouseDownEvent, w, cx| {
        v.open_tab(tab, w, cx);
        cx.stop_propagation();
        cx.notify();
    })
}

/// The quiet links at the bottom.
fn corner(c: &Colors, id: &'static str, text: &'static str, command: Command, cx: &mut Context<TerminalView>) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(6.0))
        .px(px(8.0))
        .py(px(4.0))
        .rounded(px(7.0))
        .cursor_pointer()
        .hover(|d| d.bg(c.hover).text_color(c.fg))
        .child(text)
        .child(c.keys(command))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |v, _: &MouseDownEvent, _, cx| {
                match command {
                    Command::Settings => v.toggle_settings(cx),
                    _ => v.toggle_help(),
                }
                cx.stop_propagation();
                cx.notify();
            }),
        )
}

/// One of the two ways to start. They have the same shape, so the first one stands out by
/// its fill alone.
struct Action {
    id: &'static str,
    icon: &'static str,
    name: &'static str,
    desc: &'static str,
    command: Command,
    tab: Tab,
}

fn action(c: &Colors, a: Action, filled: bool, cx: &mut Context<TerminalView>) -> Stateful<Div> {
    div()
        .id(a.id)
        .w(px(WIDTH))
        .flex()
        .items_center()
        .gap(px(14.0))
        .px(px(18.0))
        .py(px(12.0))
        .rounded(px(12.0))
        .border_1()
        .border_color(c.line)
        .when(filled, |d| d.bg(c.field))
        .cursor_pointer()
        .hover(|d| d.bg(c.hover))
        .child(svg().path(a.icon).flex_none().size(px(16.0)).text_color(if filled { c.fg } else { c.dim }))
        .child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .gap(px(1.0))
                .child(div().text_size(px(14.0)).text_color(c.fg).child(a.name))
                .child(div().text_size(px(12.0)).text_color(c.dim).child(a.desc)),
        )
        .child(c.keys(a.command))
        .on_mouse_down(MouseButton::Left, opens(a.tab, cx))
}

/// Each step is done when what it asks for is in the settings file, so a step chosen in the
/// settings is not asked again, and one left halfway comes back.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
    Look,
    Projects,
    Updates,
}

const STEPS: [Step; 3] = [Step::Look, Step::Projects, Step::Updates];

fn done(view: &TerminalView, step: Step) -> bool {
    match step {
        Step::Look => view.theme_chosen && view.glow.is_some(),
        Step::Projects => view.project_roots.is_some(),
        Step::Updates => view.updates.is_some(),
    }
}

fn open_step(view: &TerminalView) -> Option<Step> {
    view.front_step.or_else(|| STEPS.into_iter().find(|s| !done(view, *s)))
}

/// The question in the list would be the same as the last step here.
pub fn asks_updates(view: &TerminalView) -> bool {
    view.shows_front() && !done(view, Step::Updates)
}

/// Writes what the step shows, also when nothing was changed.
fn finish(v: &mut TerminalView, step: Step, window: &mut gpui::Window, cx: &mut Context<TerminalView>) {
    match step {
        Step::Look => {
            if !v.theme_chosen {
                v.choose_theme(v.theme_index(), window, cx);
            }
            if v.glow.is_none() {
                v.choose_glows(0);
            }
        }
        Step::Projects => {
            v.project_roots = Some(v.roots_shown());
            v.save_settings();
        }
        Step::Updates => {
            if v.updates.is_none() {
                crate::update::set_updates(v, false, cx);
            }
        }
    }
    v.front_step = None;
}

fn on_click(f: impl Fn(&mut TerminalView, &mut gpui::Window, &mut Context<TerminalView>) + 'static, cx: &mut Context<TerminalView>) -> impl Fn(&MouseDownEvent, &mut gpui::Window, &mut gpui::App) + 'static {
    cx.listener(move |v, _: &MouseDownEvent, w, cx| {
        f(v, w, cx);
        cx.stop_propagation();
        cx.notify();
    })
}

/// A small window in the theme: the list with its glows on the left, the terminal on the right.
fn thumb(t: &Theme, glows: [nerdr_core_protocol::display::Rgb; 2], colors: u8, w: f32, h: f32) -> Div {
    let panel = t.panel();
    let scale = colors as f32 / crate::terminal::DEFAULT_COLORS as f32;
    let light = |c, r: f32, s: f32| crate::glow::glow(crate::glow::Glow { color: hsla(c), radius: r, strength: s * scale });
    let bar = |width: f32, color: Hsla| div().h(px(3.0)).w(px(width)).rounded(px(1.5)).bg(color);
    div()
        .relative()
        .flex_none()
        .w(px(w))
        .h(px(h))
        .rounded(px(6.0))
        .overflow_hidden()
        .bg(linear_gradient(180.0, linear_color_stop(hsla(t.sink(panel, 0.45)), 0.0), linear_color_stop(hsla(t.sink(panel, 0.6)), 1.0)))
        .child(light(glows[0], w * 0.35, 0.16).top_0().left(px(4.0)))
        .child(light(glows[1], w * 0.28, 0.18).bottom_0().left(px(w * 0.3)))
        .child(
            div()
                .absolute()
                .left(px(w * 0.06))
                .top(px(h * 0.18))
                .flex()
                .flex_col()
                .gap(px(h * 0.07))
                .child(bar(w * 0.2, hsla(t.accent)))
                .child(bar(w * 0.16, hsla(t.on_list(0.35))))
                .child(bar(w * 0.18, hsla(t.on_list(0.35)))),
        )
        .child(
            div()
                .absolute()
                .left(px(w * 0.36))
                .top(px(h * 0.08))
                .right(px(w * 0.04))
                .bottom(px(h * 0.08))
                .rounded(px(3.0))
                .border_1()
                .border_color(hsla(t.ink(t.background, 0.18)))
                .bg(hsla(t.background))
                .child(div().mt(px(h * 0.1)).ml(px(w * 0.03)).w(px(2.0)).h(px(h * 0.09)).bg(hsla(t.cursor))),
        )
}

/// Mørk, Lys and System, in the order of the segment in the settings.
fn theme_cards(view: &TerminalView, c: &Colors, cx: &mut Context<TerminalView>) -> Div {
    let (w, h) = (136.0, 80.0);
    let glows = view.glows();
    let chosen = view.theme_index();
    let card = |i: usize, label: &'static str, picture: Div, cx: &mut Context<TerminalView>| {
        let on = chosen == i;
        div()
            .id(("front-theme", i))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(6.0))
            .cursor_pointer()
            .child(div().p(px(2.0)).rounded(px(9.0)).border_2().border_color(if on { c.accent } else { c.line }).child(picture))
            .child(div().text_size(px(12.5)).text_color(if on { c.fg } else { c.dim }).child(label))
            .on_mouse_down(MouseButton::Left, on_click(move |v, w, cx| v.choose_theme(i, w, cx), cx))
    };
    let system = div()
        .relative()
        .child(thumb(&NERDR, glows, view.colors, w, h))
        .child(div().absolute().top_0().right_0().w(px(w / 2.0)).h(px(h)).overflow_hidden().child(div().absolute().top_0().right_0().child(thumb(&LIGHT, glows, view.colors, w, h))));
    div()
        .flex()
        .gap(px(18.0))
        .child(card(0, "Mørk", thumb(&NERDR, glows, view.colors, w, h), cx))
        .child(card(1, "Lys", thumb(&LIGHT, glows, view.colors, w, h), cx))
        .child(card(2, "System", system, cx))
}

fn swatches(view: &TerminalView, c: &Colors, cx: &mut Context<TerminalView>) -> Div {
    let chosen = view.glows_index();
    let dots = GLOWS.iter().enumerate().map(|(i, g)| {
        div()
            .id(("front-glow", i))
            .size(px(22.0))
            .p(px(2.0))
            .rounded_full()
            .border_1()
            .border_color(if chosen == Some(i) { c.accent } else { gpui::transparent_black() })
            .cursor_pointer()
            .child(div().size_full().rounded_full().bg(linear_gradient(135.0, linear_color_stop(hsla(g.colors[0]), 0.5), linear_color_stop(hsla(g.colors[1]), 0.5))))
            .on_mouse_down(MouseButton::Left, on_click(move |v, _, _| v.choose_glows(i), cx))
    });
    let name = chosen.map_or("Fra innstillingsfila", |i| GLOWS[i].label);
    div()
        .flex()
        .items_center()
        .gap(px(12.0))
        .text_size(px(12.0))
        .text_color(c.dim)
        .child("Lys bak lista")
        .child(div().flex().gap(px(2.0)).children(dots.collect::<Vec<_>>()))
        .child(name)
}

fn button(c: &Colors, id: &'static str, text: &'static str, filled: bool) -> Stateful<Div> {
    div()
        .id(id)
        .px(px(16.0))
        .py(px(5.0))
        .rounded(px(8.0))
        .cursor_pointer()
        .text_size(px(13.0))
        .child(text)
        .when(filled, |d| d.bg(c.accent).text_color(c.on_accent).font_weight(FontWeight::SEMIBOLD))
        .when(!filled, |d| d.border_1().border_color(c.line).text_color(c.dim).hover(|d| d.bg(c.hover)))
}

fn step_body(view: &TerminalView, c: &Colors, step: Step, cx: &mut Context<TerminalView>) -> Div {
    let next = |cx: &mut Context<TerminalView>| button(c, "front-next", "Neste", true).on_mouse_down(MouseButton::Left, on_click(move |v, w, cx| finish(v, step, w, cx), cx));
    let body = div().flex().flex_col().gap(px(12.0)).mt(px(14.0)).ml(px(32.0)).mb(px(2.0));
    match step {
        Step::Look => body.child(theme_cards(view, c, cx)).child(swatches(view, c, cx)).child(div().flex().justify_end().child(next(cx))),
        Step::Projects => body
            .child(div().text_size(px(12.0)).text_color(c.dim).child("nerdr leter etter prosjekter her når du starter en Claude."))
            .children(view.roots_shown().into_iter().map(|r| {
                div().px(px(12.0)).py(px(5.0)).rounded(px(8.0)).border_1().border_color(c.line).font_family(view.metrics.regular.family.clone()).text_size(px(12.5)).child(r)
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .id("front-add-root")
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .cursor_pointer()
                            .text_size(px(12.5))
                            .text_color(c.dim)
                            .hover(|d| d.text_color(c.fg))
                            .child(svg().path("new.svg").size(px(12.0)).text_color(c.dim))
                            .child("Legg til en mappe")
                            .on_mouse_down(MouseButton::Left, on_click(|v, _, cx| v.add_root(cx), cx)),
                    )
                    .child(div().flex_1())
                    .child(next(cx)),
            ),
        Step::Updates => body.child(div().text_size(px(12.0)).text_color(c.dim).child("nerdr spør GitHub én gang i timen. Ingenting annet sendes.")).child(
            div()
                .flex()
                .gap(px(8.0))
                .child(button(c, "front-updates-yes", "Ja", true).on_mouse_down(MouseButton::Left, on_click(|v, _, cx| { crate::update::set_updates(v, true, cx); v.front_step = None; }, cx)))
                .child(button(c, "front-updates-no", "Nei", false).on_mouse_down(MouseButton::Left, on_click(|v, _, cx| { crate::update::set_updates(v, false, cx); v.front_step = None; }, cx))),
        ),
    }
}

fn step_value(view: &TerminalView, step: Step) -> String {
    if !done(view, step) {
        return String::new();
    }
    match step {
        Step::Look => {
            let theme = ["Mørk", "Lys", "System"][view.theme_index().min(2)];
            let glow = view.glows_index().map_or("Egne farger", |i| GLOWS[i].label);
            format!("{theme} · {glow}")
        }
        Step::Projects => view.roots_shown().join(", "),
        Step::Updates => if view.updates == Some(true) { "Ja" } else { "Nei" }.into(),
    }
}

fn steps(view: &TerminalView, c: &Colors, cx: &mut Context<TerminalView>) -> Vec<Stateful<Div>> {
    let open = open_step(view);
    STEPS
        .into_iter()
        .enumerate()
        .map(|(n, step)| {
            let is_open = open == Some(step);
            let is_done = done(view, step) && !is_open;
            let title = match step {
                Step::Look => "Utseende",
                Step::Projects => "Hvor ligger prosjektene dine?",
                Step::Updates => "Si fra om nye versjoner?",
            };
            let badge = div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(20.0))
                .rounded_full()
                .text_size(px(11.0))
                .when(is_open, |d| d.bg(c.accent).text_color(c.on_accent))
                .when(is_done, |d| d.bg(c.done.opacity(0.18)).text_color(c.done))
                .when(!is_open && !is_done, |d| d.border_1().border_color(c.line).text_color(c.dim))
                .child(if is_done { "✓".to_string() } else { (n + 1).to_string() });
            let header = div()
                .flex()
                .items_center()
                .gap(px(12.0))
                .child(badge)
                .child(div().flex_1().text_size(px(14.0)).text_color(c.fg).child(title))
                .when(!is_open, |d| d.child(div().text_size(px(12.0)).text_color(c.dim).child(step_value(view, step))));
            div()
                .id(("front-step", n))
                .w(px(WIDTH))
                .px(px(18.0))
                .py(px(12.0))
                .rounded(px(12.0))
                .border_1()
                .border_color(c.line)
                .when(is_open, |d| d.bg(c.field))
                .when(!is_open, |d| d.cursor_pointer().hover(|d| d.bg(c.hover)))
                .child(header)
                .when(is_open, |d| d.child(step_body(view, c, step, cx)))
                .when(!is_open, |d| d.on_mouse_down(MouseButton::Left, on_click(move |v, _, _| v.front_step = Some(step), cx)))
        })
        .collect()
}

fn getting_started(view: &TerminalView, c: &Colors, cx: &mut Context<TerminalView>) -> Stateful<Div> {
    let skip = div()
        .id("front-skip")
        .pt(px(8.0))
        .text_size(px(12.0))
        .text_color(c.dim)
        .cursor_pointer()
        .hover(|d| d.text_color(c.fg))
        .child("Hopp over")
        .on_mouse_down(
            MouseButton::Left,
            on_click(
                |v, w, cx| {
                    for step in STEPS {
                        finish(v, step, w, cx);
                    }
                },
                cx,
            ),
        );
    div()
        .id("empty")
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(10.0))
        .font_family(UI_FONT)
        .text_size(px(13.0))
        .child(div().pb(px(12.0)).child(logo(c)))
        .children(steps(view, c, cx))
        .child(skip)
}

pub fn render(view: &TerminalView, cx: &mut Context<TerminalView>) -> Stateful<Div> {
    let c = Colors::new(view);
    if open_step(view).is_some() {
        return getting_started(view, &c, cx);
    }
    let new = Action {
        id: "front-new",
        icon: "new.svg",
        name: "Start en Claude i et prosjekt",
        desc: "Velg mappa den skal jobbe i.",
        command: Command::New,
        tab: Tab::New,
    };
    let sessions = Action {
        id: "front-sessions",
        icon: "search.svg",
        name: "Har du brukt Claude Code før?",
        desc: "Finn samtalene dine og fortsett der du slapp.",
        command: Command::Sessions,
        tab: Tab::Sessions,
    };
    let corners = div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .text_size(px(12.0))
        .text_color(c.dim)
        .child(corner(&c, "front-help", "Tastatursnarveier", Command::Help, cx))
        .child(div().text_color(c.ghost).child("·"))
        .child(corner(&c, "front-settings", "Innstillinger", Command::Settings, cx));
    div()
        .id("empty")
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(14.0))
        .font_family(UI_FONT)
        .text_size(px(13.0))
        .child(div().pb(px(14.0)).child(logo(&c)))
        .child(action(&c, new, true, cx))
        .child(action(&c, sessions, false, cx))
        .child(div().pt(px(26.0)).child(corners))
        .child(div().text_size(px(11.0)).text_color(c.ghost).child(concat!("nerdr ", env!("CARGO_PKG_VERSION"))))
}
