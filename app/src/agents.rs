use gpui::{Context, MouseButton, MouseDownEvent, div, prelude::*, px};
use nerdr_core_protocol::terminal::ListResult;
use nerdr_kjerne::register::Tilstand;
use nerdr_kjerne::terminaler::{self, Terminal};

use crate::terminal::{PADDING_TOP, TerminalView};
use crate::theme::{Theme, hsla, mix};

pub const WIDTH: f32 = 230.0;

/// The exited terminals, and the running ones in the order the list shows them: by
/// session, then oldest first.
pub fn from_list(list: ListResult) -> (Vec<Terminal>, Vec<Terminal>) {
    let mut all: Vec<Terminal> = list.terminals.iter().map(|t| terminaler::fra_kjernen(t, &list.sessions)).collect();
    let session = |t: &Terminal| t.sesjon.trim_start_matches('s').parse::<u64>().unwrap_or(u64::MAX);
    all.sort_by_key(|t| (session(t), terminaler::nummer(&t.id)));
    all.into_iter().partition(|t| t.avsluttet.is_some())
}

fn name(t: &Terminal) -> String {
    t.oppgave().map_or_else(|| t.fanenavn().to_string(), str::to_string)
}

pub fn render(view: &TerminalView, cx: &mut Context<TerminalView>) -> impl IntoElement {
    let theme: &Theme = view.theme;
    let dim = hsla(mix(theme.foreground, theme.background, 0.45));
    let selected_bg = hsla(mix(theme.background, theme.foreground, 0.08));
    let state_color = |t: &Terminal| match terminaler::tilstand(t.status.as_ref()) {
        Some(Tilstand::Spør) => Some(hsla(theme.cursor)),
        Some(Tilstand::Jobber) => Some(hsla(theme.ansi[4])),
        Some(Tilstand::Klar) if t.claude => Some(hsla(theme.ansi[2])),
        _ => None,
    };

    let mut list = div()
        .flex()
        .flex_col()
        .flex_none()
        .w(px(WIDTH))
        .h_full()
        .pt(px(PADDING_TOP + 6.0))
        .px(px(8.0))
        .gap(px(2.0))
        .bg(hsla(mix(theme.background, theme.ansi[0], 0.6)));
    for t in &view.terminals {
        let id = t.id.clone();
        let dot = div().flex_none().size(px(7.0)).rounded_full();
        let dot = match state_color(t) {
            Some(c) => dot.bg(c),
            None => dot,
        };
        let mut item = div()
            .flex()
            .flex_col()
            .px(px(10.0))
            .py(px(6.0))
            .rounded(px(6.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(7.0))
                    .child(dot)
                    .child(div().overflow_hidden().whitespace_nowrap().text_ellipsis().child(name(t))),
            )
            .child(div().pl(px(14.0)).text_color(dim).text_size(px(11.5)).child(t.sesjonsnavn.clone()))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |view, _: &MouseDownEvent, window, cx| {
                    view.switch_to(id.clone(), window);
                    cx.stop_propagation();
                    cx.notify();
                }),
            );
        if view.current() == Some(t.id.as_str()) {
            item = item.bg(selected_bg);
        }
        list = list.child(item);
    }
    list
}
