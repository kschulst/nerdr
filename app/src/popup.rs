//! What the popups over the terminal share: the dimmed backdrop, the panel, the big
//! field and the line at the bottom with the status and the keys.

use gpui::{AnyElement, Context, Div, FontWeight, Hsla, MouseButton, MouseDownEvent, div, prelude::*};

use crate::scale::px;
use crate::shortcuts::{self, Command};

use crate::terminal::TerminalView;
use crate::theme::{Theme, UI_FONT, hsla};

const WIDTH: f32 = 620.0;
pub const FIELD_SIZE: f32 = 20.0;

pub struct Look {
    pub fg: Hsla,
    pub dim: Hsla,
    pub ghost: Hsla,
    pub faint: Hsla,
    pub line: Hsla,
    pub selected: Hsla,
    pub accent: Hsla,
    key_bg: Hsla,
}

impl Look {
    pub fn new(theme: &Theme) -> Look {
        Look {
            fg: hsla(theme.foreground),
            dim: hsla(theme.dim()),
            ghost: hsla(theme.ink(theme.raised, 0.35)),
            faint: hsla(theme.ink(theme.raised, 0.2)),
            line: hsla(theme.ink(theme.raised, 0.12)),
            selected: hsla(theme.ink(theme.raised, 0.14)),
            accent: hsla(theme.accent),
            key_bg: hsla(theme.ink(theme.raised, 0.04)),
        }
    }

    pub fn key_bg(&self) -> Hsla {
        self.key_bg
    }

    pub fn cursor(&self) -> Div {
        div().flex_none().w(px(1.5)).h(px(FIELD_SIZE + 4.0)).bg(self.accent)
    }

    pub fn placeholder(&self, text: &'static str) -> Div {
        div().pl(px(2.0)).text_color(self.ghost).child(text)
    }

    pub fn key(&self, label: &'static str) -> Div {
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
            .border_color(self.faint)
            .bg(self.key_bg)
            .text_size(px(11.0))
            .child(label)
    }

    /// The keys, then what they do. The one Enter does is brighter.
    pub fn hint(&self, keys: &[&'static str], verb: &'static str, primary: bool) -> AnyElement {
        div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .text_color(if primary { self.fg } else { self.dim })
            .children(keys.iter().map(|k| self.key(k)))
            .child(verb)
            .into_any_element()
    }

    pub fn field(&self) -> Div {
        div().flex().items_center().gap(px(10.0)).px(px(16.0)).py(px(11.0))
    }

    pub fn field_text(&self) -> Div {
        div().text_size(px(FIELD_SIZE)).line_height(px(28.0)).font_weight(FontWeight::LIGHT)
    }

    pub fn meta(&self, status: impl IntoElement, hints: Vec<AnyElement>) -> Div {
        div()
            .flex()
            .items_center()
            .gap(px(14.0))
            .px(px(14.0))
            .py(px(9.0))
            .border_t_1()
            .border_color(self.line)
            .text_size(px(11.5))
            .text_color(self.dim)
            .child(status)
            .child(div().flex_1())
            .children(hints)
    }

    pub fn panel(&self, theme: &Theme) -> Div {
        div()
            .flex()
            .flex_col()
            .w(px(WIDTH))
            // With a big zoom the panel would be bigger than the window.
            .max_w_full()
            .max_h_full()
            .overflow_hidden()
            .rounded(px(14.0))
            .bg(hsla(theme.raised))
            .border_1()
            .border_color(self.faint)
            .shadow_lg()
            .font_family(UI_FONT)
            .text_size(px(13.0))
            .text_color(self.fg)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
    }
}

/// The three ways to a Claude, from the one that runs to a new one. The text goes with you
/// to the next.
#[derive(Clone, Copy, PartialEq)]
pub enum Tab {
    Sessions,
    Resume,
    New,
}

/// Over the field, so the field has its width and you see where you are before you type.
/// The search in what was written is wide and has none, since a tab is the same window.
pub fn tabs(l: &Look, on: Tab, cx: &mut Context<TerminalView>) -> Div {
    let tab = |tab: Tab, label: &'static str, shortcut: &'static str| {
        div()
            .flex()
            .gap(px(5.0))
            .px(px(10.0))
            .py(px(4.0))
            .rounded(px(6.0))
            .when(tab == on, |d| d.bg(l.selected).text_color(l.fg))
            .when(tab != on, |d| {
                d.text_color(l.dim).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |view, _: &MouseDownEvent, window, cx| {
                        view.open_tab(tab, window, cx);
                        cx.stop_propagation();
                        cx.notify();
                    }),
                )
            })
            .child(label)
            .child(div().text_color(l.dim).child(shortcut))
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(2.0))
        .text_size(px(12.0))
        .font_weight(FontWeight::NORMAL)
        .child(tab(Tab::Sessions, "Sesjoner", shortcuts::label(Command::Sessions)))
        .child(tab(Tab::New, "Ny", shortcuts::label(Command::New)))
}

/// Over the terminal, and a click beside the panel closes it.
pub fn overlay(theme: &Theme, panel: Div, close: fn(&mut TerminalView), cx: &mut Context<TerminalView>) -> Div {
    overlay_dimmed(theme, panel, close, 0.45, cx)
}

/// `dim` is how much of the surround is laid over the window behind.
pub fn overlay_dimmed(theme: &Theme, panel: Div, close: fn(&mut TerminalView), dim: f32, cx: &mut Context<TerminalView>) -> Div {
    div()
        .absolute()
        .inset_0()
        .occlude()
        .flex()
        .justify_center()
        .items_start()
        .pt(px(110.0))
        .px(px(24.0))
        .pb(px(24.0))
        .bg(Hsla { a: dim, ..hsla(theme.surround) })
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |view, _: &MouseDownEvent, _, cx| {
                close(view);
                cx.notify();
            }),
        )
        .child(panel)
}
