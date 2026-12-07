use std::ops::Range;

use gpui::{
    AnyElement, Context, Div, FontWeight, HighlightStyle, MouseButton, MouseDownEvent, SharedString, StyledText, div,
    prelude::*,
};

use crate::scale::px;
use nerdr_kjerne::ny::{Kandidat, Velger};

use crate::popup::{self, Look};
use crate::terminal::TerminalView;

pub const ROWS: usize = 12;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Run {
    Hit,
    Dim,
}

/// Where the part that tells the rows apart starts: after the parent folders, or
/// after the folder name in front of a conversation's title.
fn dim_until(k: &Kandidat) -> usize {
    match k.samtale {
        Some(_) => k.vis.find("  ").map_or(0, |i| i + 2),
        None => k.vis.rfind('/').map_or(0, |i| i + 1),
    }
}

/// Byte ranges for highlights, which must not overlap. `tegn` are char indices
/// into `text`, and a hit wins over the dimmed prefix.
fn runs(text: &str, tegn: &[usize], dim_until: usize) -> Vec<(Range<usize>, Run)> {
    let mut out: Vec<(Range<usize>, Run)> = Vec::new();
    for (i, (b, c)) in text.char_indices().enumerate() {
        let run = if tegn.contains(&i) {
            Run::Hit
        } else if b < dim_until {
            Run::Dim
        } else {
            continue;
        };
        let end = b + c.len_utf8();
        match out.last_mut() {
            Some((r, last)) if *last == run && r.end == b => r.end = end,
            _ => out.push((b..end, run)),
        }
    }
    out
}

pub fn render(view: &TerminalView, velger: &Velger, cx: &mut Context<TerminalView>) -> Div {
    let theme = view.theme;
    let l = Look::new(theme);

    let mode = |label: &'static str, shortcut: &'static str, on: bool| {
        div()
            .flex()
            .gap(px(5.0))
            .px(px(9.0))
            .py(px(3.0))
            .rounded(px(6.0))
            .when(on, |d| d.bg(l.selected).text_color(l.fg))
            .when(!on, |d| d.text_color(l.dim))
            .child(label)
            .child(div().text_color(l.dim).child(shortcut))
            .when(!on, |d| {
                d.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|view, _: &MouseDownEvent, _, cx| {
                        if let Some(p) = &mut view.picker {
                            p.bytt();
                        }
                        cx.stop_propagation();
                        cx.notify();
                    }),
                )
            })
    };
    let modes = div()
        .flex()
        .flex_none()
        .gap(px(2.0))
        .p(px(2.0))
        .rounded(px(8.0))
        .border_1()
        .border_color(l.line)
        .bg(l.surround)
        .text_size(px(11.5))
        .child(mode("Ny", "⌘N", !velger.fortsett))
        .child(mode("Fortsett", "⌘R", velger.fortsett));

    let query = velger.søk();
    let placeholder = if velger.fortsett { "Søk i tidligere samtaler" } else { "Søk etter en mappe" };
    let search = l
        .field()
        .child(
            l.field_text()
                .flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap(px(1.0))
                .whitespace_nowrap()
                .overflow_hidden()
                .when(!query.is_empty(), |d| d.child(query.to_string()))
                .child(l.cursor())
                .when(query.is_empty(), |d| d.child(l.placeholder(placeholder))),
        )
        .child(modes);

    let hits = velger.treff();
    let chosen = velger.felt.valgt;
    let start = chosen.saturating_sub(ROWS - 1);
    let mut list = div().flex().flex_col().gap(px(1.0)).p(px(6.0)).border_t_1().border_color(l.line);
    for (i, t) in hits.iter().enumerate().skip(start).take(ROWS) {
        let text = t.kandidat.vis.clone();
        let highlights: Vec<_> = runs(&text, t.tegn, dim_until(t.kandidat))
            .into_iter()
            .map(|(r, run)| {
                let style = match run {
                    Run::Hit => HighlightStyle { color: Some(l.accent), font_weight: Some(FontWeight::BOLD), ..Default::default() },
                    Run::Dim => HighlightStyle { color: Some(l.dim), ..Default::default() },
                };
                (r, style)
            })
            .collect();
        let row = div()
            .relative()
            .flex()
            .items_center()
            .gap(px(8.0))
            .px(px(12.0))
            .py(px(6.0))
            .rounded(px(8.0))
            .when(i == chosen, |d| {
                d.bg(l.selected)
                    .child(div().absolute().left_0().top(px(6.0)).bottom(px(6.0)).w(px(3.0)).rounded(px(2.0)).bg(l.accent))
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(StyledText::new(SharedString::from(text)).with_highlights(highlights)),
            )
            .children(t.kandidat.alder.clone().map(|a| div().flex_none().text_color(l.dim).text_size(px(11.5)).child(a)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |view, _: &MouseDownEvent, window, cx| {
                    view.pick(i, window, cx);
                    cx.stop_propagation();
                    cx.notify();
                }),
            );
        list = list.child(row);
    }

    let reading = if velger.fortsett { "leser samtaler …" } else { "leter etter mapper …" };
    let status: SharedString = if query.is_empty() && !velger.fortsett {
        if velger.søker() { reading.into() } else { format!("{} mapper", velger.antall()).into() }
    } else if hits.is_empty() {
        if velger.søker() { reading.into() } else { "Ingen treff".into() }
    } else if velger.søker() {
        format!("{} treff · {reading}", hits.len()).into()
    } else {
        format!("{} treff", hits.len()).into()
    };
    let hints: Vec<AnyElement> = if hits.is_empty() {
        vec![l.hint(&["⎋"], "Lukk", false)]
    } else {
        vec![l.hint(&["↑", "↓"], "Velg", false), l.hint(&["⏎"], if velger.fortsett { "Fortsett" } else { "Start" }, true)]
    };

    let panel = l.panel(theme).child(search).when(!hits.is_empty(), |d| d.child(list)).child(l.meta(status, hints));
    popup::overlay(theme, panel, |view| view.picker = None, cx)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hits_win_over_the_dimmed_parent_and_ranges_are_bytes() {
        assert_eq!(
            runs("~/blå/ab", &[0, 4, 6], 7),
            vec![(0..1, Run::Hit), (1..4, Run::Dim), (4..6, Run::Hit), (6..7, Run::Dim), (7..8, Run::Hit)]
        );
    }

    #[test]
    fn the_parent_is_dimmed_for_folders_and_the_folder_name_for_conversations() {
        let k = |vis: &str, samtale: Option<&str>| Kandidat {
            mappe: vis.into(),
            vis: vis.into(),
            samtale: samtale.map(Into::into),
            alder: None,
        };
        assert_eq!(dim_until(&k("~/git/nerdr", None)), 6);
        assert_eq!(dim_until(&k("nerdr  Fiks popupen", Some("id"))), 7);
    }
}
