use std::ops::Range;

use gpui::{
    AnyElement, Context, Div, FontWeight, HighlightStyle, MouseButton, MouseDownEvent, SharedString, StyledText, div,
    prelude::*,
};

use crate::scale::px;
use crate::shortcuts::{self, Command};
use nerdr_client::search::{Candidate, Search};

use crate::field::Field;

use crate::popup::{self, Look};
use crate::terminal::TerminalView;

pub const ROWS: usize = 12;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Run {
    Hit,
    Dim,
}

/// The folders and conversations that can be started, and the field they are searched from.
pub struct Picker {
    pub search: Search,
    pub field: Field,
}

impl Picker {
    pub fn new(search: Search) -> Picker {
        Picker { search, field: Field::default() }
    }

    /// The text is typed again in this picker, as when you go from one tab to another.
    pub fn type_text(&mut self, text: &str) {
        self.field.type_text(text);
        self.search.set_query(&self.field.text);
    }

    pub fn toggle_mode(&mut self) {
        self.search.toggle_mode();
        self.field.selected = 0;
    }
}

/// Where the part that tells the rows apart starts: after the parent folders, or
/// after the folder name in front of a conversation's title.
fn dim_until(k: &Candidate) -> usize {
    match k.conversation {
        Some(_) => k.label.find("  ").map_or(0, |i| i + 2),
        None => k.label.rfind('/').map_or(0, |i| i + 1),
    }
}

/// Byte ranges for highlights, which must not overlap. `tegn` are char indices
/// into `text`, and a hit wins over the dimmed prefix.
pub(crate) fn runs(text: &str, tegn: &[usize], dim_until: usize) -> Vec<(Range<usize>, Run)> {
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

pub fn render(view: &TerminalView, picker: &Picker, cx: &mut Context<TerminalView>) -> Div {
    let theme = view.theme;
    let l = Look::new(theme);

    let modes = popup::tabs(&l, if picker.search.conversations_mode { popup::Tab::Resume } else { popup::Tab::New }, cx);

    let (velger, query) = (&picker.search, picker.field.text.as_str());
    let placeholder = if velger.conversations_mode { "Søk i tidligere samtaler" } else { "Søk etter en mappe" };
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

    let hits = velger.hits();
    let chosen = picker.field.selected;
    let start = chosen.saturating_sub(ROWS - 1);
    let mut list = div().flex().flex_col().gap(px(1.0)).p(px(6.0)).border_t_1().border_color(l.line);
    for (i, t) in hits.iter().enumerate().skip(start).take(ROWS) {
        let text = t.candidate.label.clone();
        let highlights: Vec<_> = runs(&text, t.indices, dim_until(t.candidate))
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
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(StyledText::new(SharedString::from(text)).with_highlights(highlights)),
            )
            .children(t.candidate.age.clone().map(|a| div().flex_none().text_color(l.dim).text_size(px(11.5)).child(a)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |view, _: &MouseDownEvent, window, cx| {
                    view.pick(i, window, cx);
                    cx.stop_propagation();
                    cx.notify();
                }),
            );
        list = list.child(row.when(i == chosen, |d| d.bg(l.selected)));
    }

    let reading = if velger.conversations_mode { "leser samtaler …" } else { "leter etter mapper …" };
    let status: SharedString = if query.is_empty() && !velger.conversations_mode {
        if velger.is_reading() { reading.into() } else { format!("{} mapper", velger.len()).into() }
    } else if hits.is_empty() {
        if velger.is_reading() { reading.into() } else { "Ingen treff".into() }
    } else if velger.is_reading() {
        format!("{} treff · {reading}", hits.len()).into()
    } else {
        format!("{} treff", hits.len()).into()
    };
    let hints: Vec<AnyElement> = if hits.is_empty() && velger.conversations_mode && !query.is_empty() {
        vec![l.hint(shortcuts::keys(Command::New), "Ny", false)]
    } else if hits.is_empty() {
        vec![l.hint(&["⎋"], "Lukk", false)]
    } else {
        vec![l.hint(&["↑", "↓"], "Velg", false), l.hint(&["⏎"], if velger.conversations_mode { "Fortsett" } else { "Start" }, true)]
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
        let k = |label: &str, conversation: Option<&str>| Candidate {
            folder: label.into(),
            label: label.into(),
            conversation: conversation.and_then(nerdr_client::id::ConversationId::parse),
            age: None,
        };
        assert_eq!(dim_until(&k("~/git/nerdr", None)), 6);
        assert_eq!(dim_until(&k("nerdr  Fiks popupen", Some("0b1c2d3e-0000-4000-8000-000000000000"))), 7);
    }
}
