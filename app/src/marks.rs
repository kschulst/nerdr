//! What the marks on the cards mean, short at the end of the list settings and in full in
//! the help. The marks are drawn by `agents::dot`, so they are the ones the list has.

use gpui::{AnyElement, Div, div, prelude::*};
use nerdr_client::agent::Badge;
use nerdr_client::list::Card;
use nerdr_client::time::Timestamp;

use crate::popup::Look;
use crate::scale::px;
use crate::terminal::TerminalView;

pub struct Mark {
    pub badge: Badge,
    pub background: bool,
    /// The name in the help.
    pub title: &'static str,
    /// In the settings, where there is room for little: the name, and the words after it.
    pub name: &'static str,
    pub short: &'static str,
    pub line: &'static str,
}

const fn mark(badge: Badge, background: bool, title: &'static str, name: &'static str, short: &'static str, line: &'static str) -> Mark {
    Mark { badge, background, title, name, short, line }
}

pub const MARKS: [Mark; 7] = [
    mark(Badge::Asking, false, "Spør", "Spør", " deg om noe", "Claude venter på svar fra deg."),
    mark(Badge::Unread, false, "Ulest", "Ferdig", ", ikke sett", "Claude er ferdig, og du har ikke sett det."),
    mark(Badge::Failed, false, "Feil", "Feil", "", "Turen stoppet på en feil."),
    mark(Badge::Working, false, "Jobber", "Jobber", "", "Glorien puster så lenge Claude jobber."),
    mark(Badge::Starting, false, "Starter", "Starter", "", "Claude-en er startet, men har ikke meldt seg ennå."),
    mark(Badge::Seen, false, "Lest", "Lest", "", "Ferdig, og du har sett det."),
    mark(Badge::Seen, true, "I bakgrunnen", "Kjører noe", " i bakgrunnen", "Claude har startet et skall eller en monitor som kjører videre."),
];

pub fn dot(view: &TerminalView, scale: f32, badge: Badge, background: bool) -> AnyElement {
    let ms = Timestamp::from_millis(0);
    let mut card = Card::sample("mark", "", badge, ms, ms);
    card.background = background;
    crate::agents::dot(view, scale, &card)
}

/// For the settings, without «Starter», which is gone before anyone looks at it.
pub fn legend(view: &TerminalView, l: &Look, scale: f32) -> Div {
    let entries = MARKS.iter().filter(|m| m.badge != Badge::Starting).map(|m| {
        div()
            .w(px(160.0))
            .flex()
            .items_center()
            .gap(px(9.0))
            .child(dot(view, scale, m.badge, m.background))
            .child(div().flex().child(div().text_color(l.fg).child(m.name)).child(m.short))
    });
    div()
        .flex()
        .flex_wrap()
        .gap_y(px(4.0))
        .px(px(16.0))
        .pt(px(6.0))
        .pb(px(12.0))
        .text_size(px(11.5))
        .line_height(px(15.0))
        .text_color(l.dim)
        .children(entries)
}
