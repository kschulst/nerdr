//! A popup that finds an agent in the list (Cmd+E), and Enter goes to it. It is the first tab
//! of the picker, which has Cmd+R and Cmd+N.

use gpui::{
    Context, Div, FontWeight, HighlightStyle, Keystroke, MouseButton, MouseDownEvent, SharedString, StyledText, Window, div,
    prelude::*,
};

use crate::agents;
use crate::popup::{self, Look, Tab};
use crate::scale::px;
use crate::shortcuts::{self, Command};
use crate::terminal::TerminalView;

const ROWS: usize = 12;

#[derive(Default)]
pub struct AgentSearch {
    pub text: String,
    pub chosen: usize,
}

#[derive(Debug, PartialEq)]
pub enum AgentSearchStep {
    Close,
    Choose,
    Typed,
    Unused,
}

impl AgentSearch {
    pub fn key(&mut self, k: &Keystroke, rows: usize) -> AgentSearchStep {
        let ctrl = k.modifiers.control;
        match (k.key.as_str(), ctrl) {
            ("escape", _) | ("c", true) => AgentSearchStep::Close,
            ("enter", _) => AgentSearchStep::Choose,
            ("up", _) | ("k" | "p", true) => {
                self.chosen = self.chosen.saturating_sub(1);
                AgentSearchStep::Unused
            }
            ("down", _) | ("j" | "n", true) => {
                self.chosen = (self.chosen + 1).min(rows.saturating_sub(1));
                AgentSearchStep::Unused
            }
            ("backspace", _) if k.modifiers.alt => {
                let kept = self.text.trim_end().rfind(char::is_whitespace).map_or(0, |i| i + 1);
                self.text.truncate(kept);
                self.typed()
            }
            ("backspace", _) => {
                self.text.pop();
                self.typed()
            }
            ("u", true) => {
                self.text.clear();
                self.typed()
            }
            (_, false) if !k.modifiers.platform => match &k.key_char {
                Some(c) => {
                    self.text.extend(c.chars().filter(|c| !c.is_control()));
                    self.typed()
                }
                None => AgentSearchStep::Unused,
            },
            _ => AgentSearchStep::Unused,
        }
    }

    pub fn paste(&mut self, text: &str) {
        self.text.extend(text.chars().map(|c| if c.is_control() { ' ' } else { c }));
        self.typed();
    }

    fn typed(&mut self) -> AgentSearchStep {
        self.chosen = 0;
        AgentSearchStep::Typed
    }

    /// Only spaces is the same as empty, which has every agent.
    pub fn query(&self) -> Option<&str> {
        Some(self.text.trim()).filter(|t| !t.is_empty())
    }
}

impl TerminalView {
    /// Keeps what is typed, so the search can be tried in the next tab.
    pub fn open_tab(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        let typed = match (&self.search, &self.picker) {
            (Some(s), _) => s.text.clone(),
            (_, Some(p)) => p.field.text.clone(),
            _ => String::new(),
        };
        match tab {
            Tab::Sessions if self.search.is_some() => {}
            Tab::Sessions => {
                self.picker = None;
                self.task = None;
                self.settings = None;
                self.help = None;
                self.search = Some(AgentSearch { text: typed, chosen: 0 });
                self.leave_list();
                // The keys come here, also from the diff.
                self.focus.focus(window);
            }
            Tab::Resume | Tab::New => {
                let resume = tab == Tab::Resume;
                match &mut self.picker {
                    Some(p) if p.search.conversations_mode != resume => p.toggle_mode(),
                    Some(_) => {}
                    None => {
                        self.open_picker(resume, cx);
                        if let Some(p) = &mut self.picker
                            && !typed.is_empty()
                        {
                            p.type_text(&typed);
                        }
                    }
                }
            }
        }
    }

    pub fn search_key(&mut self, k: &Keystroke, window: &mut Window) {
        let Some(s) = &mut self.search else { return };
        let hits = agents::hits(&self.terminals, s.query().unwrap_or_default()).len();
        match s.key(k, hits) {
            AgentSearchStep::Close => self.search = None,
            AgentSearchStep::Choose => {
                // As `render` shows it, also when agents have gone while the popup was open.
                let i = s.chosen.min(hits.saturating_sub(1));
                self.choose(i, window);
            }
            AgentSearchStep::Typed | AgentSearchStep::Unused => {}
        }
    }

    fn choose(&mut self, i: usize, window: &mut Window) {
        let Some(s) = self.search.take() else { return };
        let hit = agents::hits(&self.terminals, s.query().unwrap_or_default()).get(i).map(|h| h.card.id.clone());
        if let Some(id) = hit {
            self.switch_to(id, window);
        }
    }
}

pub fn render(view: &TerminalView, s: &AgentSearch, window: &Window, cx: &mut Context<TerminalView>) -> Div {
    let theme = view.theme;
    let l = Look::new(theme);
    let query = s.query();
    let field = l.field().child(
        l.field_text()
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(px(1.0))
            .whitespace_nowrap()
            .overflow_hidden()
            .when(!s.text.is_empty(), |d| d.child(s.text.clone()))
            .child(l.cursor())
            .when(s.text.is_empty(), |d| d.child(l.placeholder("Søk i sesjonene"))),
    )
    .child(popup::tabs(&l, Tab::Sessions, cx));

    let hits = agents::hits(&view.terminals, query.unwrap_or_default());
    let chosen = s.chosen.min(hits.len().saturating_sub(1));
    let start = chosen.saturating_sub(ROWS - 1);
    let now = nerdr_client::time::Timestamp::now().millis();
    let row = |i: usize| {
        div()
            .id(("search-row", i))
            .relative()
            .flex()
            .items_center()
            .gap(px(10.0))
            .px(px(12.0))
            .py(px(6.0))
            .rounded(px(8.0))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |view, _: &MouseDownEvent, window, cx| {
                    view.choose(i, window);
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
    };
    let mut list = div().flex().flex_col().gap(px(1.0)).p(px(6.0)).border_t_1().border_color(l.line);
    for (i, h) in hits.iter().enumerate().skip(start).take(ROWS) {
        let c = h.card;
        let bold = HighlightStyle { color: Some(l.accent), font_weight: Some(FontWeight::BOLD), ..Default::default() };
        let highlights: Vec<_> = crate::picker::runs(&c.title, &h.title, 0).into_iter().map(|(r, _)| (r, bold)).collect();
        let place = match c.branch.as_deref().filter(|b| !matches!(*b, "main" | "master")) {
            Some(b) => format!("{} · {b}", c.project),
            None => c.project.clone(),
        };
        let row = row(i)
            .child(agents::dot(view, window.scale_factor(), c))
            .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(StyledText::new(SharedString::from(c.title.clone())).with_highlights(highlights)))
            .child(div().flex_none().max_w(px(220.0)).overflow_hidden().whitespace_nowrap().text_ellipsis().text_color(l.dim).text_size(px(11.5)).child(place))
            .child(div().flex_none().w(px(28.0)).text_right().text_color(l.dim).text_size(px(11.5)).child(agents::ago(c.since.millis(), now)));
        list = list.child(row.when(i == chosen, |d| d.bg(l.selected)));
    }

    let status: SharedString = match (query, hits.len()) {
        (None, n) => format!("{n} agenter").into(),
        (Some(_), 0) => "Ingen treff".into(),
        (Some(_), n) => format!("{n} treff").into(),
    };
    let hints = if hits.is_empty() && query.is_some() {
        vec![l.hint(shortcuts::keys(Command::Resume), "Fortsett", false), l.hint(shortcuts::keys(Command::New), "Ny", false)]
    } else if hits.is_empty() {
        vec![l.hint(&["⎋"], "Lukk", false)]
    } else {
        vec![l.hint(&["↑", "↓"], "Velg", false), l.hint(&["⏎"], "Gå til", true)]
    };
    let panel = l.panel(theme).child(field).when(!hits.is_empty(), |d| d.child(list)).child(l.meta(status, hints));
    popup::overlay(theme, panel, |view| view.search = None, cx)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(s: &str) -> Keystroke {
        Keystroke::parse(s).unwrap()
    }

    #[test]
    fn the_arrows_stop_at_the_last_row_and_typing_goes_back_to_the_top() {
        let mut s = AgentSearch::default();
        for _ in 0..5 {
            s.key(&key("down"), 3);
        }
        assert_eq!(s.chosen, 2);
        s.key(&key("ctrl-p"), 3);
        assert_eq!(s.chosen, 1);
        s.paste("ny\nkunde");
        assert_eq!((s.text.as_str(), s.chosen), ("ny kunde", 0));
    }

    #[test]
    fn only_spaces_is_no_search() {
        assert_eq!(AgentSearch { text: "  ".into(), chosen: 0 }.query(), None);
    }
}
