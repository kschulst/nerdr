//! A popup that finds a conversation, running or not, by its title, its folder or what was
//! said in it (Cmd+E and Cmd+R). Enter goes to the Claude that runs it, or continues it.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use gpui::{
    AnyElement, Context, Div, FontWeight, HighlightStyle, Keystroke, MouseButton, MouseDownEvent,
    SharedString, StyledText, Window, div, prelude::*, svg,
};
use nerdr_client::agent::Badge;
use nerdr_client::history::{self, Conversation, Found, Message, Who};
use nerdr_client::id::{ConversationId, TerminalId};
use nerdr_client::launch::{self, Launch};
use nerdr_client::list::Card;
use nerdr_client::text::folder_name;
use nerdr_client::time::Timestamp;

use crate::agents;
use crate::popup::{self, Look, Tab};
use crate::scale::px;
use crate::shortcuts::{self, Command};
use crate::terminal::TerminalView;
use crate::text_field::{Edit, TextField};

const ROWS: usize = 8;
/// The conversations the list has before anything is typed. You look further back by
/// searching.
pub const NEWEST: usize = 50;

#[derive(Default)]
pub struct AgentSearch {
    pub field: TextField,
    pub chosen: usize,
    /// Searches what was written too, which needs every transcript read, so you ask for it.
    pub in_messages: bool,
    /// Why the chosen conversation was not continued.
    pub refused: Option<String>,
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
            _ => match self.field.key(k) {
                Some(Edit::Changed) => self.typed(),
                _ => AgentSearchStep::Unused,
            },
        }
    }

    pub fn paste(&mut self, text: &str) {
        self.field.paste_line(text);
        self.typed();
    }

    pub fn scope(&mut self, in_messages: bool) {
        self.in_messages = in_messages;
        self.refused = None;
        self.chosen = 0;
    }

    /// The row at the end that searches what was written for the same text.
    fn offers_messages(&self) -> bool {
        !self.in_messages && self.query().is_some()
    }

    fn typed(&mut self) -> AgentSearchStep {
        self.chosen = 0;
        self.refused = None;
        AgentSearchStep::Typed
    }

    /// Only spaces is the same as empty, which has every conversation.
    pub fn query(&self) -> Option<&str> {
        Some(self.field.text().trim()).filter(|t| !t.is_empty())
    }
}

/// A conversation, or a terminal the history has nothing on, like a shell or a Claude that
/// has just started.
pub struct Row<'a> {
    card: Option<&'a Card>,
    found: Option<&'a Found>,
    conversation: Option<&'a Conversation>,
    title: String,
    place: String,
    changed: Timestamp,
}

impl Row<'_> {
    fn exists(&self) -> bool {
        self.card.is_some() || self.conversation.is_some_and(|c| c.folder_exists)
    }
}

fn place(project: &str, branch: Option<&str>) -> String {
    match branch.filter(|b| !matches!(*b, "main" | "master") && *b != project) {
        Some(b) => format!("{project} · {b}"),
        None => project.to_string(),
    }
}

/// Without a query the running ones first, by when you last saw them and with the one you
/// are in last, so Enter takes you back to where you were, as Cmd+E in IntelliJ, and then
/// the newest. With one the best hits first, and a running one before an equally good one.
fn rows<'a>(view: &'a TerminalView, found: &'a [Found], query: &str) -> Vec<Row<'a>> {
    let running: HashMap<&ConversationId, &Card> = view
        .terminals
        .iter()
        .filter_map(|c| view.roster.registered(&c.id).map(|r| (&r.conversation, c)))
        .collect();
    let mut shown: HashSet<&TerminalId> = HashSet::new();
    let mut rows: Vec<Row> = Vec::new();
    for f in found {
        let Some(c) = view.history.conversations.get(&f.id) else { continue };
        let card = running.get(&f.id).copied();
        let project = c.folder.as_deref().map(folder_name).unwrap_or_default();
        let (title, place) = match card {
            Some(card) => {
                shown.insert(&card.id);
                (card.title.clone(), place(&card.project, card.branch.as_deref()))
            }
            None => (c.title().unwrap_or_default().to_string(), place(&project, c.branch.as_deref())),
        };
        let changed = card.map_or(c.changed, |k| k.since.max(c.changed));
        rows.push(Row { card, found: Some(f), conversation: Some(c), title, place, changed });
    }
    // The card has the title of the terminal and what Claude said last, which the history does not.
    let others = agents::hits(&view.terminals, query).into_iter().filter(|c| !shown.contains(&c.id));
    rows.extend(others.map(|c| Row {
        card: Some(c),
        found: None,
        conversation: view.roster.registered(&c.id).and_then(|r| view.history.conversations.get(&r.conversation)),
        title: c.title.clone(),
        place: place(&c.project, c.branch.as_deref()),
        changed: c.since,
    }));
    let here = view.here().map(|c| &c.id);
    let seen = |c: &Card| view.roster.get(&c.id).and_then(|t| t.labels.seen).unwrap_or(c.since);
    let empty = query.trim().is_empty();
    // A terminal the history has nothing on was found by its title or folder.
    let score = |r: &Row| if empty { 0 } else { r.found.map_or(30, |f| f.score) };
    rows.sort_by_key(|r| {
        let running = r.card.map(|c| (Some(&c.id) == here, std::cmp::Reverse(seen(c))));
        (std::cmp::Reverse(score(r)), running.is_none(), running)
    });
    if empty {
        rows.truncate(NEWEST);
    }
    rows
}

enum Target {
    Terminal(TerminalId),
    Resume(PathBuf, ConversationId),
}

fn target(r: &Row) -> Option<Target> {
    if let Some(card) = r.card {
        return Some(Target::Terminal(card.id.clone()));
    }
    let (f, c) = (r.found?, r.conversation?);
    let folder = c.folder.clone().filter(|_| c.folder_exists)?;
    Some(Target::Resume(folder, f.id.clone()))
}

impl TerminalView {
    /// The search is drawn again on every frame while a card pulses, so it is only done again
    /// when the query or the history changes.
    fn found(&self, query: &str, in_messages: bool) -> std::rc::Rc<Vec<Found>> {
        let key = (query.to_string(), in_messages, self.history_version);
        let mut cache = self.search_cache.borrow_mut();
        match &*cache {
            Some((k, found)) if *k == key => found.clone(),
            _ => {
                let found = std::rc::Rc::new(self.history.find(query, in_messages));
                *cache = Some((key, found.clone()));
                found
            }
        }
    }

    /// Keeps what is typed, so the search can be tried in the other popup.
    pub fn open_tab(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        let typed = match (&self.search, &self.picker) {
            (Some(s), _) => s.field.text().to_string(),
            (_, Some(p)) => p.field.text().to_string(),
            _ => String::new(),
        };
        match tab {
            Tab::Sessions | Tab::Resume => {
                let in_messages = tab == Tab::Resume;
                match &mut self.search {
                    Some(s) => s.scope(in_messages),
                    None => {
                        self.picker = None;
                        self.task = None;
                        self.settings = None;
                        self.help = None;
                        self.news = None;
                        self.search = Some(AgentSearch { field: TextField::new(typed), in_messages, ..AgentSearch::default() });
                        self.read_summaries(cx);
                        self.leave_list(window, cx);
                        // The keys come here, also from the diff.
                        self.focus.focus(window, cx);
                    }
                }
                if in_messages {
                    self.read_history(cx);
                }
            }
            Tab::New => match &mut self.picker {
                Some(_) => {}
                None => {
                    self.open_picker(cx);
                    if let Some(p) = &mut self.picker
                        && !typed.is_empty()
                    {
                        p.type_text(&typed);
                    }
                }
            },
        }
    }

    pub fn search_key(&mut self, k: &Keystroke, window: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = &self.search else { return };
        let n = self.choices(s);
        let Some(s) = &mut self.search else { return };
        match s.key(k, n) {
            AgentSearchStep::Close => self.search = None,
            // As `render` shows it, also when agents have gone while the popup was open.
            AgentSearchStep::Choose => {
                let i = s.chosen.min(n.saturating_sub(1));
                self.choose(i, window, cx);
            }
            AgentSearchStep::Typed | AgentSearchStep::Unused => {}
        }
    }

    /// The rows, and the one that searches what was written.
    fn choices(&self, s: &AgentSearch) -> usize {
        let query = s.query().unwrap_or_default();
        rows(self, &self.found(query, s.in_messages), query).len() + usize::from(s.offers_messages())
    }

    fn choose(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = &self.search else { return };
        let query = s.query().unwrap_or_default().to_string();
        let found = self.found(&query, s.in_messages);
        let rows = rows(self, &found, &query);
        if i == rows.len() && s.offers_messages() {
            if let Some(s) = &mut self.search {
                s.scope(true);
            }
            self.read_history(cx);
            return;
        }
        let Some(target) = rows.get(i).and_then(target) else { return };
        match target {
            Target::Terminal(id) => {
                self.search = None;
                self.switch_to(id, window, cx);
            }
            Target::Resume(folder, id) => self.resume_unless_running(folder, id, window, cx),
        }
    }
}

impl TerminalView {
    /// Running here, the row goes to its card. This finds the one running in another core,
    /// which a second `--resume` would write to at the same time.
    fn resume_unless_running(&mut self, folder: std::path::PathBuf, id: ConversationId, window: &mut Window, cx: &mut Context<Self>) {
        let claude_code = self.claude_code.clone();
        let wanted = id.clone();
        let running = cx.background_executor().spawn(async move { claude_code.running().contains(&wanted) });
        cx.spawn_in(window, async move |this, cx| {
            let running = running.await;
            let _ = this.update_in(cx, |view, window, cx| {
                if running {
                    if let Some(s) = &mut view.search {
                        s.refused = Some("Samtalen kjører allerede i en annen Claude".into());
                    }
                    cx.notify();
                } else {
                    view.search = None;
                    view.start(launch::claude(&folder, Launch { conversation: Some(&id), ..Launch::default() }), window, cx)
                }
            });
        })
        .detach();
    }
}

/// The chars of `text` each word of the query starts, and the ones after it.
fn marks(text: &str, query: &str) -> Vec<usize> {
    let lower = history::lowercase(text);
    let mut marks: Vec<usize> = query
        .split_whitespace()
        .map(history::lowercase)
        .flat_map(|w| {
            let len = w.chars().count();
            lower.match_indices(w.as_str()).map(|(b, _)| lower[..b].chars().count()).flat_map(move |at| at..at + len).collect::<Vec<_>>()
        })
        .collect();
    marks.sort_unstable();
    marks.dedup();
    marks
}

fn styled(text: &str, marks: &[usize], l: &Look) -> StyledText {
    let bold = HighlightStyle { color: Some(l.accent), font_weight: Some(FontWeight::BOLD), ..Default::default() };
    let highlights: Vec<_> = crate::picker::runs(text, marks, 0).into_iter().map(|(r, _)| (r, bold)).collect();
    StyledText::new(SharedString::from(text.to_string())).with_highlights(highlights)
}

fn who(w: Who) -> &'static str {
    match w {
        Who::You => "du",
        Who::Claude => "Claude",
        Who::Agent => "en annen Claude",
    }
}

// Set here and not left to GPUI, whose 1.618 leaves the two lines of a row far apart.
fn title_line() -> Div {
    div().h(px(18.0)).line_height(px(18.0))
}

fn place_line() -> Div {
    div().h(px(15.0)).line_height(px(15.0))
}

fn small(l: &Look, text: impl Into<SharedString>) -> Div {
    div().flex_none().text_color(l.dim).text_size(px(11.5)).whitespace_nowrap().child(text.into())
}

fn dot(view: &TerminalView, window: &Window, r: &Row, l: &Look) -> AnyElement {
    match r.card {
        Some(card) => agents::dot(view, window.scale_factor(), card),
        None => div()
            .flex_none()
            .size(px(8.0))
            .rounded_full()
            .border(px(1.5))
            .border_color(if r.exists() { l.ghost } else { l.faint })
            .into_any_element(),
    }
}

pub fn render(view: &TerminalView, s: &AgentSearch, window: &Window, cx: &mut Context<TerminalView>) -> Div {
    let theme = view.theme;
    let l = Look::new(theme);
    let query = s.query().unwrap_or_default();
    let placeholder = if s.in_messages { "Søk i samtaler" } else { "Finn en sesjon" };
    let field = l
        .field()
        .when(!s.in_messages, |d| d.pr(px(12.0)))
        .child(l.field_text().flex().flex_1().min_w_0().child(s.field.render(&l, placeholder)))
        .when(!s.in_messages, |d| d.child(popup::tabs(&l, Tab::Sessions, cx)));

    let found = view.found(query, s.in_messages);
    let rows = rows(view, &found, query);
    let offer = s.offers_messages();
    let choices = rows.len() + usize::from(offer);
    let chosen = s.chosen.min(choices.saturating_sub(1));
    let now = Timestamp::now();
    let start = chosen.saturating_sub(ROWS - 1);
    let shell = || div().flex().flex_col().px(px(12.0)).py(px(5.0)).rounded(px(8.0));
    let row = |i: usize| {
        shell()
            .id(("search-row", i))
            .when(i == chosen, |d| d.bg(l.selected))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |view, _: &MouseDownEvent, window, cx| {
                    view.choose(i, window, cx);
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
    };

    let mut list = div().flex().flex_col().gap(px(1.0)).p(px(6.0)).min_w_0();
    let mut shown = 0;
    for (i, r) in rows.iter().enumerate().skip(start).take(ROWS) {
        shown += 1;
        let title = styled(&r.title, &marks(&r.title, query), &l);
        list = list.child(
            row(i)
                .child(
                    title_line().flex().items_center().gap(px(10.0)).child(dot(view, window, r, &l)).child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .when(!r.exists(), |d| d.text_color(l.dim))
                            .child(title),
                    )
                    // On the line of the dot and the title, so the three read as one.
                    .child(small(&l, history::when(r.changed, now))),
                )
                .child(
                    // In a row, or the text gets no width and is only the ellipsis.
                    place_line().flex().pl(px(18.0)).child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_color(l.dim)
                            .text_size(px(11.5))
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(styled(&r.place, &marks(&r.place, query), &l)),
                    ),
                ),
        );
    }

    let i = rows.len();
    let mut pinned = None;
    if offer && (start..start + ROWS).contains(&i) {
        shown += 1;
        let label = format!("Søk i samtaler etter «{query}»");
        let found = (label.len() - query.len() - "»".len(), label.len() - "»".len());
        let bold = HighlightStyle { color: Some(l.accent), font_weight: Some(FontWeight::BOLD), ..Default::default() };
        // Last in the list and not under the hits, or it reads as a second chosen row.
        pinned = Some(
            row(i)
                .relative()
                .cursor_pointer()
                .text_color(gpui::transparent_black())
                .child(title_line().child("·"))
                .child(place_line().child(small(&l, "·").text_color(gpui::transparent_black())))
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .px(px(12.0))
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .text_color(if i == chosen { l.fg } else { l.dim })
                        .child(svg().path("search.svg").flex_none().size(px(10.0)).text_color(l.dim))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .child(StyledText::new(SharedString::from(label)).with_highlights([(found.0..found.1, bold)])),
                        )
                        .child(div().flex().flex_none().gap(px(3.0)).children(shortcuts::keys(Command::Resume).iter().map(|k| l.key(k)))),
                ),
        );
    }
    // Rows without text keep the height, so the popup neither jumps nor has a gap at the end.
    let clear = gpui::transparent_black();
    for _ in shown..ROWS {
        list = list.child(shell().text_color(clear).child(title_line().child("·")).child(place_line().child(small(&l, "·").text_color(clear))));
    }
    list = list.children(pinned);

    let status: SharedString = if let Some(refused) = &s.refused {
        refused.clone().into()
    } else if s.in_messages {
        let reading = if view.reading_messages() { " · leser samtalene …" } else { "" };
        match (s.query(), rows.len()) {
            (_, 0) if view.reading_messages() => "leser samtalene …".into(),
            (None, _) => format!("Skriv det du leter etter{reading}").into(),
            (Some(_), 0) => "Ingen treff i samtalene".into(),
            (Some(_), n) => {
                let hits: usize = rows.iter().filter_map(|r| r.found).map(|f| f.hit_count).sum();
                format!("{n} samtaler · {hits} meldinger{reading}").into()
            }
        }
    } else {
        let reading = if view.reading_summaries() { " · leser …" } else { "" };
        match rows.len() {
            0 if view.reading_summaries() => "leser …".into(),
            0 if offer => "Ingen sesjoner med det navnet".into(),
            0 => "Ingen sesjoner".into(),
            1 => format!("1 sesjon{reading}").into(),
            n => format!("{n} sesjoner{reading}").into(),
        }
    };
    let chosen_row = rows.get(chosen);
    let verb = match chosen_row {
        Some(r) if r.card.is_some() => "Gå til",
        Some(r) if r.exists() => "Fortsett",
        None if offer => "Søk",
        _ => "",
    };
    let mut hints = Vec::new();
    if choices == 0 {
        hints.push(l.hint(shortcuts::keys(Command::New), "Ny", false));
    } else {
        hints.push(l.hint(&["↑", "↓"], "Velg", false));
        if !verb.is_empty() {
            hints.push(l.hint(&["⏎"], verb, true));
        }
    }
    // The key you learn from the row.
    hints.push(if s.in_messages {
        l.hint(shortcuts::keys(Command::Sessions), "Finn en sesjon", false)
    } else {
        l.hint(shortcuts::keys(Command::Resume), "Søk i samtaler", false)
    });

    // The title says which session it is. What was written is only shown where it is searched.
    let look = Preview { l: &l, query, now };
    let preview = chosen_row.filter(|_| s.in_messages).map(|r| look.render(view, window, r));
    let body = div()
        .relative()
        .border_t_1()
        .border_color(l.line)
        .min_h_0()
        .overflow_hidden()
        .child(if s.in_messages { list.w(px(400.0)).border_r_1().border_color(l.line) } else { list })
        // Beside the list, so a long message does not make the popup taller.
        .children(preview.map(|p| div().absolute().top_0().bottom_0().left(px(400.0)).right_0().flex().child(p)));
    // Wide only when what was written is searched, so the change of shape says which search it is.
    let panel = l.panel(theme).when(s.in_messages, |d| d.w(px(1080.0))).child(field).child(body).child(l.meta(status, hints));
    popup::overlay(theme, panel, |view| view.search = None, cx)
}

/// The lines of a message the preview has room for.
const MESSAGE_LINES: usize = 6;
/// A line without breaks can wrap to many, so it is cut too.
const LINE_CHARS: usize = 300;

struct Preview<'a> {
    l: &'a Look,
    query: &'a str,
    now: Timestamp,
}

impl Preview<'_> {
    /// What tells you it is the conversation: where, when and how long, and how the Claude
    /// is doing. Then the hits, or where it was left without a query.
    fn render(&self, view: &TerminalView, window: &Window, r: &Row) -> Div {
        let l = self.l;
        let mut d = div().flex().flex_col().flex_1().min_w_0().gap(px(10.0)).p(px(16.0)).overflow_hidden();
        let mut head = div()
            .flex()
            .flex_col()
            .gap(px(3.0))
            .child(div().text_size(px(15.0)).font_weight(FontWeight::MEDIUM).child(r.title.clone()))
            .child(div().text_size(px(12.5)).child(r.place.clone()));
        if let Some(c) = r.conversation {
            let mut when = history::when(c.started.unwrap_or(c.changed), self.now);
            if let Some(s) = c.started.filter(|s| c.changed.millis() > s.millis() + 60_000) {
                let day = history::local_day;
                let end = if day(s) == day(c.changed) {
                    history::when(c.changed, c.changed)
                } else if day(c.changed) == day(self.now) {
                    format!("i dag {}", history::when(c.changed, self.now))
                } else {
                    history::when(c.changed, self.now)
                };
                when = format!("{when} – {end} · {}", duration(c.changed.millis() - s.millis()));
            }
            head = head.child(small(l, when));
        }
        if let Some(card) = r.card {
            let state = card.badge.map_or("Kjører", state);
            head = head.child(
                div().flex().items_center().gap(px(6.0)).child(agents::dot(view, window.scale_factor(), card)).child(small(l, state)),
            );
        }
        if let Some(c) = r.conversation.filter(|c| !c.folder_exists && r.card.is_none()) {
            let folder = c.folder.as_deref().map(nerdr_client::text::with_tilde).unwrap_or_default();
            head = head.child(small(l, format!("{folder} finnes ikke, så samtalen kan ikke fortsettes")));
        }
        d = d.child(head).child(div().h(px(1.0)).bg(l.line));
        let Some(c) = r.conversation else { return d };
        let shown = shown_messages(c, r.found, self.query);
        let mut last = None;
        for i in shown {
            if last.is_some_and(|j| j + 1 != i) {
                d = d.child(self.gap());
            }
            last = Some(i);
            let m = &c.messages[i];
            d = d.child(self.message(m));
        }
        d
    }

    fn gap(&self) -> Div {
        div().flex().justify_center().text_color(self.l.ghost).text_size(px(11.0)).child("· · ·")
    }

    fn message(&self, m: &Message) -> Div {
        let l = self.l;
        let query = self.query;
        let (lines, cut_before, cut_after) = excerpt(&m.text, query);
        let cut = || div().text_color(l.ghost).child("…");
        let text = div()
            .flex()
            .flex_col()
            .text_size(px(12.5))
            .line_height(px(18.0))
            .when(cut_before, |d| d.child(cut()))
            .children(lines.iter().map(|line| div().min_h(px(18.0)).child(styled(line, &marks(line, query), l))))
            .when(cut_after, |d| d.child(cut()));
        let label = div()
            .flex()
            .gap(px(8.0))
            .text_size(px(11.0))
            .text_color(if m.who == Who::You { l.accent } else { l.dim })
            .child(who(m.who))
            .child(div().text_color(l.ghost).child(history::when(m.at, self.now)));
        div().flex().flex_col().gap(px(3.0)).child(label).child(text)
    }
}

fn state(b: Badge) -> &'static str {
    match b {
        Badge::Asking => "Spør deg",
        Badge::Failed => "Stoppet med en feil",
        Badge::Unread => "Ferdig, ikke sett",
        Badge::Working => "Jobber",
        Badge::Seen => "Ferdig",
        Badge::Starting => "Starter",
    }
}

fn duration(ms: u64) -> String {
    match ms / 60_000 {
        0 => "under ett minutt".into(),
        m @ 1..60 => format!("{m} min"),
        m @ 60..1440 => format!("{} t {} min", m / 60, m % 60),
        // «1 d» for 29 hours reads as a whole day.
        m @ 1440..4320 => format!("{} t", m / 60),
        m => format!("{} d", m / 1440),
    }
}

/// Without a query your last message and the last answer, which is where it was left.
/// With one the messages with hits, in the order they came.
fn shown_messages(c: &Conversation, found: Option<&Found>, query: &str) -> Vec<usize> {
    let mut shown: Vec<usize> = if query.is_empty() {
        let last = |mine: bool| c.messages.iter().rposition(|m| (m.who == Who::You) == mine);
        [last(true), last(false)].into_iter().flatten().collect()
    } else {
        found.map(|f| f.snippets.iter().map(|s| s.message).collect()).unwrap_or_default()
    };
    shown.sort_unstable();
    shown.dedup();
    shown
}

/// The lines around the first hit, and whether lines are left out before and after. The
/// fences of code blocks are only noise when the markdown is not shown.
fn excerpt(text: &str, query: &str) -> (Vec<String>, bool, bool) {
    let blank = |l: &str| l.trim().is_empty();
    let mut kept: Vec<String> = Vec::new();
    for line in text.lines().filter(|l| !l.trim_start().starts_with("```")) {
        if blank(line) && kept.last().is_none_or(|l| blank(l)) {
            continue;
        }
        kept.push(match line.char_indices().nth(LINE_CHARS) {
            Some((b, _)) => format!("{}…", &line[..b]),
            None => line.to_string(),
        });
    }
    while kept.last().is_some_and(|l| blank(l)) {
        kept.pop();
    }
    let words: Vec<String> = query.split_whitespace().map(history::lowercase).collect();
    let hit = kept.iter().position(|l| {
        let lower = history::lowercase(l);
        words.iter().any(|w| lower.contains(w.as_str()))
    });
    let start = hit.map_or(0, |h| h.saturating_sub(1)).min(kept.len().saturating_sub(MESSAGE_LINES));
    let end = (start + MESSAGE_LINES).min(kept.len());
    let (before, after) = (start > 0, end < kept.len());
    let mut shown: Vec<String> = kept.drain(start..end).collect();
    // A paragraph break at the edge of the excerpt only pushes the `…` away.
    while shown.last().is_some_and(|l| blank(l)) {
        shown.pop();
    }
    let lead = shown.iter().take_while(|l| blank(l)).count();
    shown.drain(..lead);
    (shown, before, after)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(s: &'static str) -> Keystroke {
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
        assert_eq!((s.field.text(), s.chosen), ("ny kunde", 0));
    }

    #[test]
    fn the_excerpt_has_the_lines_around_the_hit_without_fences_and_double_blanks() {
        let text = "en\n\n\nto\n```rust\ntre\n```\nfire\nfem\nseks\nsju treff\nåtte\nni";
        let (lines, before, after) = excerpt(text, "treff");
        assert_eq!(lines, ["fire", "fem", "seks", "sju treff", "åtte", "ni"]);
        assert_eq!((before, after), (true, false));
        assert_eq!(excerpt("a\n\nb\n\n", "").0, ["a", "", "b"]);
        assert_eq!(excerpt("1\n2\n3\n4\n5\n\n7\n8", "").0, ["1", "2", "3", "4", "5"]);
    }

    #[test]
    fn only_spaces_is_no_search() {
        assert_eq!(AgentSearch { field: TextField::new("  "), ..AgentSearch::default() }.query(), None);
    }

    #[test]
    fn what_you_write_next_takes_away_why_it_was_refused() {
        let mut s = AgentSearch { refused: Some("nei".into()), ..AgentSearch::default() };
        s.paste("a");
        assert_eq!(s.refused, None);
    }
}
