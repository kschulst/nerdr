//! What is new, in the frame of the keys: the versions on the left, and the notes of the
//! chosen one on the right. From the update card they are those since the one installed,
//! and from the settings the latest releases, also those before it.

use gpui::{Context, Div, FontWeight, Keystroke, MouseButton, MouseDownEvent, div, prelude::*};

use crate::popup::{self, Look};
use crate::release::{self, Notes, Release};
use crate::settings::Panel;
use crate::scale::px;
use crate::terminal::TerminalView;
use crate::theme::hsla;
use crate::update::{self, Update};

#[derive(Default)]
pub struct News {
    version: usize,
    list: List,
    /// So esc goes back to the settings as they were.
    from: Option<Panel>,
}

#[derive(Default)]
enum List {
    #[default]
    FromCard,
    Loading,
    Failed,
    Got(Vec<Notes>),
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

fn notes<'a>(view: &'a TerminalView, news: &'a News) -> Option<&'a [Notes]> {
    match &news.list {
        List::FromCard => release(view).map(|r| r.notes.as_slice()),
        List::Got(notes) => Some(notes),
        List::Loading | List::Failed => None,
    }
}

/// What ↵ installs. From the settings it is the newest release, when it is newer and no
/// other update or core swap is under way.
fn installable(view: &TerminalView, news: &News) -> Option<Release> {
    if let Some(release) = release(view) {
        return Some(release.clone());
    }
    let List::Got(notes) = &news.list else { return None };
    let newest = notes.first()?;
    let free = matches!(view.update, None | Some(Update::Ask | Update::Done(_) | Update::Failed(_)));
    let installed = env!("CARGO_PKG_VERSION");
    (free && update::can_install() && release::newer(&newest.version, installed)).then(|| Release {
        version: newest.version.clone(),
        notes: notes.iter().take_while(|n| release::newer(&n.version, installed)).cloned().collect(),
    })
}

fn close(view: &mut TerminalView) {
    if let Some(news) = view.news.take() {
        view.settings = news.from;
    }
}

impl TerminalView {
    /// From the settings, so also when there is no new version, with one call to GitHub
    /// even when the checks are turned off, since it is asked for.
    pub fn open_history(&mut self, cx: &mut Context<Self>) {
        let from = self.settings.take();
        self.open_news();
        self.news = Some(News { list: List::Loading, from, ..News::default() });
        cx.spawn(async move |this, cx| {
            let found = update::history(cx).await;
            let _ = this.update(cx, |view, cx| {
                let Some(news) = view.news.as_mut().filter(|n| matches!(n.list, List::Loading)) else { return };
                news.list = match found {
                    Ok(notes) if !notes.is_empty() => List::Got(notes),
                    _ => List::Failed,
                };
                cx.notify();
            });
        })
        .detach();
    }

    pub fn open_news(&mut self) {
        self.picker = None;
        self.task = None;
        self.search = None;
        self.settings = None;
        self.help = None;
        self.news = Some(News::default());
    }

    pub fn news_key(&mut self, k: &Keystroke, cx: &mut Context<Self>) {
        let Some(news) = &self.news else { return };
        let count = notes(self, news).map_or(0, <[Notes]>::len);
        let install = installable(self, news);
        let Some(n) = &mut self.news else { return };
        let up = matches!((k.key.as_str(), k.modifiers.control), ("up" | "k", _) | ("p", true));
        let down = matches!((k.key.as_str(), k.modifiers.control), ("down" | "j", _) | ("n", true));
        if up {
            n.version = n.version.saturating_sub(1);
        } else if down {
            n.version = (n.version + 1).min(count.saturating_sub(1));
        } else if k.key == "enter"
            && let Some(release) = install
        {
            self.news = None;
            self.announced = Some(release.version.clone());
            // Also over the card shrunk to a line, which `install` does not take.
            self.update = Some(Update::Available { release });
            update::install(self, cx);
        } else if k.key == "escape" || (k.key == "c" && k.modifiers.control) {
            close(self);
        }
    }
}

pub fn render(view: &TerminalView, news: &News, cx: &mut Context<TerminalView>) -> Option<Div> {
    let notes = notes(view, news);
    if notes.is_none() && matches!(news.list, List::FromCard) {
        return None;
    }
    let notes = notes.unwrap_or_default();
    let theme = view.theme;
    let l = Look::new(theme);
    let hover = hsla(theme.ink(theme.raised, 0.07));
    let marked = matches!(news.list, List::Got(_));
    let versions = notes.iter().enumerate().map(|(i, notes)| {
        let on = i == news.version;
        let newer = marked && release::newer(&notes.version, env!("CARGO_PKG_VERSION"));
        div()
            .id(("news-version", i))
            .flex()
            .items_center()
            .gap(px(8.0))
            .mx(px(6.0))
            .px(px(10.0))
            .py(px(5.0))
            .rounded(px(8.0))
            .cursor_pointer()
            .when(on, |d| d.bg(l.selected))
            .when(!on, |d| d.text_color(l.dim).hover(|d| d.bg(hover)))
            .child(notes.version.clone())
            .when(newer, |d| d.child(div().size(px(5.0)).rounded_full().bg(l.accent)))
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
    let main = div().id("news-notes").flex_1().min_w_0().flex().flex_col().h(px(400.0)).overflow_y_scroll().py(px(8.0));
    let main = match notes.get(news.version) {
        Some(chosen) => {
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
            main.child(div().px(px(16.0)).pt(px(4.0)).text_size(px(16.0)).child(format!("nerdr {}", chosen.version)))
                .children(sections.collect::<Vec<_>>())
                .child(div().h(px(8.0)))
        }
        None => main.child(div().px(px(16.0)).pt(px(4.0)).text_color(l.dim).child(match news.list {
            List::Failed => "Fikk ikke svar fra GitHub",
            _ => "Henter versjonene fra GitHub …",
        })),
    };
    let mut hints = Vec::new();
    if notes.len() > 1 {
        hints.push(l.hint(&["↑", "↓"], "Versjon", false));
    }
    if installable(view, news).is_some() {
        hints.push(l.hint(&["↵"], "Oppdater", true));
    }
    hints.push(l.hint(&["esc"], if news.from.is_some() { "Tilbake" } else { "Lukk" }, false));
    let status = div().child(concat!("Du har ", env!("CARGO_PKG_VERSION")));
    let panel = l.panel(theme).w(px(WIDTH)).child(div().flex().child(side).child(main)).child(l.meta(status, hints));
    Some(popup::overlay(theme, panel, |v| v.news = None, cx))
}

/// As wide as the keys and the settings, so they look like one kind of window.
const WIDTH: f32 = 700.0;
