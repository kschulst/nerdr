//! What the card shows when no terminal is open: the two ways to start, and where the keys
//! and the settings are. It is the same the first time and later.

use gpui::{Context, Div, FontWeight, Hsla, MouseButton, MouseDownEvent, Stateful, div, prelude::*, svg};

use crate::popup::Tab;
use crate::scale::px;
use crate::shortcuts::{self, Command};
use crate::terminal::TerminalView;
use crate::theme::{UI_FONT, hsla};

const WIDTH: f32 = 560.0;

struct Colors {
    fg: Hsla,
    dim: Hsla,
    ghost: Hsla,
    line: Hsla,
    field: Hsla,
    hover: Hsla,
    accent: Hsla,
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

pub fn render(view: &TerminalView, cx: &mut Context<TerminalView>) -> Stateful<Div> {
    let c = Colors::new(view);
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
