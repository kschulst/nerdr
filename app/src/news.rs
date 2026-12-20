//! What is new (from «Hva er nytt» on the update card), in the frame of the keys: the
//! versions since the one installed on the left, and the notes of the chosen one on the right.

use gpui::{Context, Div, FontWeight, Keystroke, MouseButton, MouseDownEvent, div, prelude::*};

use crate::popup::{self, Look};
use crate::release::Release;
use crate::scale::px;
use crate::terminal::TerminalView;
use crate::theme::hsla;
use crate::update::{self, Update};

#[derive(Default)]
pub struct News {
    version: usize,
}

/// Also when the card is shrunk to a line, since the popup stays open over it.
fn release(view: &TerminalView) -> Option<&Release> {
    match view.update.as_ref()? {
        Update::Available { release } => Some(release),
        Update::Later(inner) => match inner.as_ref() {
            Update::Available { release } => Some(release),
            _ => None,
        },
        _ => None,
    }
}

impl TerminalView {
    pub fn open_news(&mut self) {
        self.picker = None;
        self.task = None;
        self.search = None;
        self.settings = None;
        self.help = None;
        self.news = Some(News::default());
    }

    pub fn news_key(&mut self, k: &Keystroke, cx: &mut Context<Self>) {
        let count = release(self).map_or(0, |r| r.notes.len());
        let Some(n) = &mut self.news else { return };
        let up = matches!((k.key.as_str(), k.modifiers.control), ("up" | "k", _) | ("p", true));
        let down = matches!((k.key.as_str(), k.modifiers.control), ("down" | "j", _) | ("n", true));
        if up {
            n.version = n.version.saturating_sub(1);
        } else if down {
            n.version = (n.version + 1).min(count.saturating_sub(1));
        } else if k.key == "enter" {
            self.news = None;
            update::install(self, cx);
        } else if k.key == "escape" || (k.key == "c" && k.modifiers.control) {
            self.news = None;
        }
    }
}

pub fn render(view: &TerminalView, news: &News, cx: &mut Context<TerminalView>) -> Option<Div> {
    let release = release(view)?;
    let chosen = release.notes.get(news.version)?;
    let theme = view.theme;
    let l = Look::new(theme);
    let hover = hsla(theme.ink(theme.raised, 0.07));
    let versions = release.notes.iter().enumerate().map(|(i, notes)| {
        let on = i == news.version;
        div()
            .id(("news-version", i))
            .mx(px(6.0))
            .px(px(10.0))
            .py(px(5.0))
            .rounded(px(8.0))
            .cursor_pointer()
            .when(on, |d| d.bg(l.selected))
            .when(!on, |d| d.text_color(l.dim).hover(|d| d.bg(hover)))
            .child(notes.version.clone())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |v, _: &MouseDownEvent, _, cx| {
                    if let Some(n) = &mut v.news {
                        n.version = i;
                    }
                    cx.notify();
                }),
            )
    });
    let side = div().id("news-versions").flex().flex_col().flex_none().w(px(130.0)).h(px(400.0)).overflow_y_scroll().py(px(8.0)).border_r_1().border_color(l.line).children(versions.collect::<Vec<_>>());
    let sections = chosen.sections.iter().map(|(title, points)| {
        div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .px(px(16.0))
            .pt(px(10.0))
            .when(!title.is_empty(), |d| d.child(div().text_size(px(11.5)).font_weight(FontWeight::MEDIUM).text_color(l.dim).child(title.clone())))
            .children(points.iter().map(|p| div().flex().gap(px(8.0)).child(div().flex_none().text_color(l.dim).child("·")).child(div().flex_1().min_w_0().child(p.clone()))))
    });
    let main = div()
        .id("news-notes")
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .h(px(400.0))
        .overflow_y_scroll()
        .py(px(8.0))
        .child(div().px(px(16.0)).pt(px(4.0)).text_size(px(16.0)).child(format!("nerdr {}", chosen.version)))
        .children(sections.collect::<Vec<_>>())
        .child(div().h(px(8.0)));
    let mut hints = Vec::new();
    if release.notes.len() > 1 {
        hints.push(l.hint(&["↑", "↓"], "Versjon", false));
    }
    hints.push(l.hint(&["↵"], "Oppdater", true));
    hints.push(l.hint(&["esc"], "Lukk", false));
    let status = div().child(concat!("Du har ", env!("CARGO_PKG_VERSION")));
    let panel = l.panel(theme).w(px(WIDTH)).child(div().flex().child(side).child(main)).child(l.meta(status, hints));
    Some(popup::overlay(theme, panel, |v| v.news = None, cx))
}

/// As wide as the keys and the settings, so they look like one kind of window.
const WIDTH: f32 = 700.0;
