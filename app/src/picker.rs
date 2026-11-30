use std::ops::Range;

use gpui::{
    Context, Div, FontWeight, HighlightStyle, Hsla, MouseButton, MouseDownEvent, SharedString, StyledText, div,
    prelude::*, px,
};
use nerdr_kjerne::ny::Velger;

use crate::terminal::TerminalView;
use crate::theme::{hsla, mix};

const WIDTH: f32 = 620.0;
const ROWS: usize = 12;
const UI_FONT: &str = ".SystemUIFont";

/// `tegn` are char indices into `text`; highlights take byte ranges.
fn byte_ranges(text: &str, tegn: &[usize]) -> Vec<Range<usize>> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    tegn.iter().filter_map(|&i| chars.get(i).map(|&(b, c)| b..b + c.len_utf8())).collect()
}

pub fn render(view: &TerminalView, velger: &Velger, cx: &mut Context<TerminalView>) -> Div {
    let theme = view.theme;
    let dim = hsla(mix(theme.foreground, theme.background, 0.45));
    let faint = hsla(mix(theme.foreground, theme.background, 0.8));
    let selected = hsla(mix(theme.background, theme.foreground, 0.1));
    let accent = hsla(theme.accent);

    let title = if velger.fortsett { "Fortsett en samtale" } else { "Ny Claude" };
    let header = div()
        .flex()
        .items_center()
        .text_size(px(12.0))
        .child(div().font_weight(FontWeight::MEDIUM).child(title))
        .child(div().flex_1())
        .child(div().text_color(dim).child("Enter starter · Esc lukker"));

    let query = velger.søk();
    let placeholder = if velger.fortsett { "Søk i tidligere samtaler" } else { "Søk etter en mappe" };
    let search = div()
        .flex()
        .items_center()
        .gap(px(1.0))
        .text_size(px(15.0))
        .py(px(4.0))
        .when(!query.is_empty(), |d| d.child(query.to_string()))
        .child(div().w(px(1.5)).h(px(17.0)).bg(accent))
        .when(query.is_empty(), |d| d.child(div().pl(px(2.0)).text_color(dim).child(placeholder)));

    let hits = velger.treff();
    let chosen = velger.felt.valgt;
    let start = chosen.saturating_sub(ROWS - 1);
    let mut list = div().flex().flex_col().gap(px(1.0));
    for (i, t) in hits.iter().enumerate().skip(start).take(ROWS) {
        let text = t.kandidat.vis.clone();
        let highlights: Vec<_> = byte_ranges(&text, t.tegn)
            .into_iter()
            .map(|r| (r, HighlightStyle { color: Some(accent), font_weight: Some(FontWeight::BOLD), ..Default::default() }))
            .collect();
        let row = div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .px(px(10.0))
            .py(px(5.0))
            .rounded(px(6.0))
            .when(i == chosen, |d| d.bg(selected))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(StyledText::new(SharedString::from(text)).with_highlights(highlights)),
            )
            .children(t.kandidat.alder.clone().map(|a| div().flex_none().text_color(dim).text_size(px(11.5)).child(a)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |view, _: &MouseDownEvent, window, cx| {
                    view.pick(i, window);
                    cx.stop_propagation();
                    cx.notify();
                }),
            );
        list = list.child(row);
    }

    let status: SharedString = if velger.søker && !velger.fortsett {
        "leter etter mapper …".into()
    } else if query.is_empty() && !velger.fortsett {
        format!("Skriv for å søke i {} mapper", velger.antall()).into()
    } else if hits.is_empty() {
        "Ingen treff".into()
    } else {
        format!("{} treff", hits.len()).into()
    };

    let panel = div()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .w(px(WIDTH))
        .p(px(12.0))
        .rounded(px(10.0))
        .bg(hsla(theme.background))
        .border_1()
        .border_color(faint)
        .shadow_lg()
        .font_family(UI_FONT)
        .text_size(px(13.0))
        .text_color(hsla(theme.foreground))
        .child(header)
        .child(search)
        .when(!hits.is_empty(), |d| d.child(list))
        .child(div().text_size(px(11.5)).text_color(dim).child(status))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());

    div()
        .absolute()
        .inset_0()
        .occlude()
        .flex()
        .justify_center()
        .items_start()
        .pt(px(110.0))
        .bg(Hsla { a: 0.45, ..hsla(theme.surround) })
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|view, _: &MouseDownEvent, _, cx| {
                view.picker = None;
                cx.notify();
            }),
        )
        .child(panel)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn char_indices_become_byte_ranges() {
        assert_eq!(byte_ranges("~/blå", &[0, 4]), vec![0..1, 4..6]);
    }
}
