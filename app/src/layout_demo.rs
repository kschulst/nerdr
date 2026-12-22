//! The list that plays beside the layouts in the settings: a card is done, you read it and
//! leave, and it moves where the layout puts it. The cards go through `arrange`, so the
//! demo places them as the list does.

use std::time::{Duration, Instant};

use gpui::{Div, Hsla, div, prelude::*};
use nerdr_client::agent::Badge;
use nerdr_client::list::{Card, Entry, Layout, Section, arrange};
use nerdr_client::time::Timestamp;

use crate::glide::{Shared, glide};
use crate::popup::Look;
use crate::scale::px;
use crate::theme::{Theme, hsla};

struct Step {
    lasts: Duration,
    inside: bool,
    read: bool,
}

const STEPS: [Step; 4] = [
    Step { lasts: Duration::from_millis(1600), inside: false, read: false },
    Step { lasts: Duration::from_millis(2000), inside: true, read: false },
    Step { lasts: Duration::from_millis(500), inside: false, read: false },
    Step { lasts: Duration::from_millis(2600), inside: false, read: true },
];

const READ: &str = "docs";
/// The waiting, working and idle layout, the taller of the two.
const LIST_HEIGHT: f32 = 152.0;

/// The step at `elapsed` from the start, and how long until the next.
pub fn step_at(elapsed: Duration) -> (usize, Duration) {
    let total: Duration = STEPS.iter().map(|s| s.lasts).sum();
    let mut t = Duration::from_nanos((elapsed.as_nanos() % total.as_nanos()) as u64);
    for (i, s) in STEPS.iter().enumerate() {
        if t < s.lasts {
            return (i, s.lasts - t);
        }
        t -= s.lasts;
    }
    (0, STEPS[0].lasts)
}

const TEXTS: [&str; 4] = ["Skriv docs er ferdig og ulest.", "Du er inne og leser. Kortet står stille.", "Du går ut …", "… og så flytter det seg."];

fn cards(read: bool) -> Vec<Card> {
    let ms = Timestamp::from_millis;
    let docs = if read { Card::sample(READ, "Skriv docs", Badge::Seen, ms(3), ms(9)) } else { Card::sample(READ, "Skriv docs", Badge::Unread, ms(3), ms(3)) };
    vec![
        Card::sample("fiks", "Fiks testene", Badge::Asking, ms(1), ms(1)),
        docs,
        Card::sample("rydd", "Rydd i lista", Badge::Working, ms(5), ms(4)),
        Card::sample("sok", "Søk i sesjoner", Badge::Seen, ms(2), ms(5)),
        Card::sample("readme", "Oppdater README", Badge::Seen, ms(0), ms(2)),
    ]
}

pub fn render(layout: Layout, started: Instant, motion: &Shared, theme: &Theme) -> Div {
    let l = Look::new(theme);
    let (now, _) = step_at(started.elapsed());
    let step = &STEPS[now];
    let cards = cards(step.read);
    let mut order = Vec::new();
    let mut list = div().flex().flex_col();
    for (section, entries) in arrange(&cards, layout) {
        let (id, head) = match (layout, section) {
            (Layout::Inbox, Section::Waiting) => (None, None),
            (Layout::Inbox, _) => (Some("divider".to_string()), Some(div().py(px(6.0)).px(px(4.0)).child(div().h(px(1.0)).bg(l.faint)))),
            _ => (
                Some(format!("label-{}", section.key())),
                Some(div().pt(px(4.0)).px(px(4.0)).text_size(px(9.5)).text_color(l.ghost).child(crate::agents::title_of(section).to_uppercase())),
            ),
        };
        if let (Some(id), Some(head)) = (id, head) {
            order.push(id.clone());
            list = list.child(glide(id, motion, true, head));
        }
        for c in entries.iter().flat_map(Entry::cards) {
            order.push(c.id.to_string());
            list = list.child(glide(c.id.to_string(), motion, true, row(c, step.inside && c.id == READ, &l, theme)));
        }
    }
    motion.borrow_mut().begin(order);
    let bar = div().flex().gap(px(4.0)).mt(px(6.0)).children(
        (0..STEPS.len()).map(|i| div().flex_1().h(px(2.0)).rounded(px(1.0)).bg(if i <= now { l.dim } else { l.line })),
    );
    div()
        .flex()
        .flex_col()
        .flex_none()
        .w(px(170.0))
        .pl(px(16.0))
        .border_l_1()
        .border_color(l.line)
        // Fixed, so the settings under do not move when the step or the layout changes.
        .child(list.h(px(LIST_HEIGHT)))
        .child(div().h(px(30.0)).mt(px(4.0)).text_size(px(11.0)).line_height(px(15.0)).text_color(l.dim).child(TEXTS[now]))
        .child(bar)
}

fn row(c: &Card, inside: bool, l: &Look, theme: &Theme) -> Div {
    let color: Option<Hsla> = match c.badge {
        Some(Badge::Asking) => Some(l.accent),
        Some(Badge::Failed) => Some(hsla(theme.ansi[1])),
        Some(Badge::Unread) => Some(hsla(theme.ansi[4])),
        Some(Badge::Working) => Some(hsla(theme.ansi[2])),
        _ => None,
    };
    let dot = div().flex_none().size(px(7.0)).rounded_full();
    let dot = match color {
        Some(color) => dot.bg(color),
        None => dot.border_1().border_color(l.ghost),
    };
    div()
        .flex()
        .items_center()
        .gap(px(6.0))
        .h(px(19.0))
        .px(px(6.0))
        .rounded(px(5.0))
        .border_1()
        .border_color(gpui::transparent_black())
        .when(inside, |d| d.bg(l.selected).border_color(l.faint))
        .text_size(px(11.5))
        .child(dot)
        .child(div().min_w_0().text_ellipsis().child(c.title.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn order(layout: Layout, read: bool) -> Vec<String> {
        let cards = cards(read);
        arrange(&cards, layout).iter().flat_map(|(_, e)| e.iter().flat_map(Entry::cards)).map(|c| c.id.to_string()).collect()
    }

    #[test]
    fn the_card_you_read_goes_first_of_the_rest_in_both_layouts() {
        assert_eq!(order(Layout::ByState, false), ["fiks", "docs", "rydd", "sok", "readme"]);
        assert_eq!(order(Layout::ByState, true), ["fiks", "rydd", "docs", "sok", "readme"]);
        assert_eq!(order(Layout::Inbox, false), ["fiks", "docs", "sok", "rydd", "readme"]);
        assert_eq!(order(Layout::Inbox, true), ["fiks", "docs", "sok", "rydd", "readme"]);
        assert_eq!(order(Layout::ActiveDone, true), ["rydd", "fiks", "docs", "sok", "readme"]);
    }

    #[test]
    fn the_steps_go_round() {
        assert_eq!(step_at(Duration::ZERO).0, 0);
        assert_eq!(step_at(Duration::from_millis(1700)).0, 1);
        assert_eq!(step_at(Duration::from_millis(6700 + 1700)).0, 1);
    }
}
