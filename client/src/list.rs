//! The order of the agent list: which terminals get a card, what a card shows,
//! and how the cards are placed in sections and batches. Nothing here draws.

use std::cmp::Ordering;
use std::collections::HashSet;
use std::path::PathBuf;

use crate::agent::{Activity, Agent, Badge, Claude, Unseen, in_background};
use crate::id::{SessionId, TerminalId};
use crate::repo::Repo;
use crate::terminal::{DiffRequest, Terminal};
use crate::text;
use crate::time::Timestamp;

/// A terminal that is not the one that leads its session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tab {
    pub id: TerminalId,
    pub program: String,
}

/// Active ones first and idle ones under, the last changed on top.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub activity: Activity,
    pub since: Timestamp,
}

impl Place {
    pub fn order(a: &Place, b: &Place) -> Ordering {
        a.activity.cmp(&b.activity).then(b.since.cmp(&a.since))
    }
}

/// What a card shows, worked out once per list instead of on every frame.
#[derive(Clone, Debug)]
pub struct Card {
    pub id: TerminalId,
    pub session: SessionId,
    pub title: String,
    /// `None` for a terminal that is not a Claude.
    pub badge: Option<Badge>,
    /// When it last changed, or when it started while it has not reported anything.
    pub since: Timestamp,
    pub project: String,
    pub branch: Option<String>,
    pub folder: PathBuf,
    pub claude_pid: Option<u32>,
    pub diff: Option<DiffRequest>,
    /// The other terminals in the session, in a tree under the agent.
    pub tabs: Vec<Tab>,
    /// The first line of what the Claude last said, filled in by the view.
    pub said: Option<String>,
    /// The turn is over, but something the Claude started runs in the background.
    pub background: bool,
    /// The terminal that started it with `nerdr ny`.
    pub parent: Option<TerminalId>,
    /// The card at the top of the ones that started it, or the terminal when that is
    /// gone. The card at the top has its own id.
    pub batch: Option<TerminalId>,
    listed: Place,
    batch_place: Option<Place>,
}

impl Card {
    /// Claudes you have seen, and terminals that are not Claudes.
    pub fn activity(&self) -> Activity {
        self.badge.map_or(Activity::Idle, Badge::activity)
    }

    pub fn place(&self) -> Place {
        Place { activity: self.activity(), since: self.since }
    }

    /// The place the card is listed at, which for the one you are in is the place it
    /// had when you went in.
    pub fn listed(&self) -> Place {
        self.listed
    }

    /// Whether the terminal is the agent's or one of the tabs with it.
    pub fn has(&self, id: &str) -> bool {
        self.id == *id || self.tabs.iter().any(|t| t.id == *id)
    }
}

/// The places the card and the batch you are in had when you went in, so they do not move
/// while you work there.
#[derive(Default)]
pub struct Pins {
    card: Option<(TerminalId, Place)>,
    batch: Option<(TerminalId, Place)>,
}

impl Pins {
    /// Before being the current one counts as seen. Going between the agent and its tabs,
    /// or between those in a batch, keeps the place it had when you came.
    pub fn enter(&mut self, cards: &[Card], c: &Card) {
        if self.card.as_ref().is_none_or(|(id, _)| *id != c.id) {
            self.card = Some((c.id.clone(), c.place()));
        }
        match &c.batch {
            Some(b) if self.batch.as_ref().is_none_or(|(id, _)| id != b) => {
                self.batch = Some((b.clone(), batch_place(cards, b, Card::place)));
            }
            Some(_) => {}
            None => self.batch = None,
        }
    }
}

/// With the one that does most: active while one of them is, from when that last changed.
fn batch_place(cards: &[Card], id: &TerminalId, place: impl Fn(&Card) -> Place) -> Place {
    let members: Vec<Place> = cards.iter().filter(|c| c.batch.as_ref() == Some(id)).map(place).collect();
    let activity = if members.iter().all(|p| p.activity == Activity::Idle) { Activity::Idle } else { Activity::Active };
    let since = members.iter().filter(|p| p.activity == activity).map(|p| p.since).max().unwrap_or_default();
    Place { activity, since }
}

/// The cards for the running terminals, active first and idle under, the last changed
/// on top. The current one and its batch keep their place (`pins`) so they do not move
/// while you work in them. `unseen` is what a Claude nobody has been inside counts as.
/// A terminal that has exited gets no card.
pub fn cards(
    terminals: &[Terminal],
    repo: impl Fn(&Terminal) -> Option<Repo>,
    current: Option<&str>,
    batches: bool,
    unseen: Unseen,
    pins: &mut Pins,
    now: Timestamp,
) -> Vec<Card> {
    let mut running: Vec<&Terminal> = terminals.iter().filter(|t| t.exit().is_none()).collect();
    running.sort_by(|a, b| a.session.cmp(&b.session).then_with(|| a.id.cmp(&b.id)));
    let mut cards: Vec<Card> = lead_each_session(&running)
        .into_iter()
        .map(|(t, tabs)| Card {
            tabs: tabs.into_iter().map(|s| Tab { id: s.id.clone(), program: s.tab_name().to_string() }).collect(),
            parent: t.labels.parent.clone().filter(|_| batches),
            ..card(t, repo(t).as_ref(), current == Some(t.id.as_str()), unseen, now)
        })
        .collect();
    place_cards(&mut cards, current, pins);
    cards
}

fn place_cards(cards: &mut [Card], current: Option<&str>, pins: &mut Pins) {
    let batches: Vec<Option<TerminalId>> = cards.iter().map(|c| batch_of(cards, c)).collect();
    let tops: HashSet<TerminalId> = batches.iter().flatten().cloned().collect();
    for (c, b) in cards.iter_mut().zip(batches) {
        c.batch = b.or_else(|| tops.contains(&c.id).then(|| c.id.clone()));
    }
    match cards.iter().find(|c| current.is_some_and(|id| c.has(id))) {
        Some(c) => pins.enter(cards, c),
        None => pins.batch = None,
    }
    let place = |c: &Card| match &pins.card {
        Some((id, p)) if *id == c.id => *p,
        _ => c.place(),
    };
    // Stable, so equal times keep the order above.
    cards.sort_by(|a, b| Place::order(&place(a), &place(b)));
    for c in cards.iter_mut() {
        c.listed = place(c);
        // You are looking at it, but it keeps its color while it keeps its place.
        if c.listed.activity == Activity::Active && c.badge == Some(Badge::Seen) && current == Some(c.id.as_str()) {
            c.badge = Some(Badge::Unread);
        }
    }
    let places: Vec<Option<Place>> = cards
        .iter()
        .map(|c| {
            let b = c.batch.as_ref()?;
            Some(match &pins.batch {
                Some((id, p)) if id == b => *p,
                _ => batch_place(cards, b, Card::listed),
            })
        })
        .collect();
    for (c, p) in cards.iter_mut().zip(places) {
        c.batch_place = p;
    }
}

/// Those a Claude started, and those they started in turn, are one batch under the first.
fn batch_of(cards: &[Card], c: &Card) -> Option<TerminalId> {
    let mut at = c.parent.clone()?;
    for _ in 0..8 {
        let Some(p) = cards.iter().find(|p| p.has(at.as_str())) else { break };
        if p.id == c.id {
            return None;
        }
        match &p.parent {
            Some(next) => at = next.clone(),
            None => return Some(p.id.clone()),
        }
    }
    Some(at)
}

/// Each Claude is an agent, and so is a session without one, on the first terminal that
/// runs a program. The rest of the session goes with its first agent. `running` is in
/// session order.
fn lead_each_session<'a>(running: &[&'a Terminal]) -> Vec<(&'a Terminal, Vec<&'a Terminal>)> {
    let mut out = Vec::new();
    for session in running.chunk_by(|a, b| a.session == b.session) {
        let claudes: Vec<&Terminal> = session.iter().copied().filter(|t| t.claude).collect();
        let lead = claudes.first().copied().or_else(|| session.iter().copied().find(|t| t.runs_program())).unwrap_or(session[0]);
        out.push((lead, session.iter().copied().filter(|t| !t.claude && t.id != lead.id).collect()));
        out.extend(claudes.into_iter().skip(1).map(|t| (t, Vec::new())));
    }
    out
}

fn card(t: &Terminal, repo: Option<&Repo>, current: bool, unseen: Unseen, now: Timestamp) -> Card {
    let badge = Agent::of(t, None, false, now).map(|a| match a.badge(t.labels.seen, unseen) {
        // You are looking at it, so it is not unread.
        Badge::Unread if current => Badge::Seen,
        b => b,
    });
    let changed = Claude::of(t, None).changed;
    let status_title = t.status().and_then(|s| s.title.clone()).filter(|s| !s.is_empty());
    let project = text::place(t, repo);
    let mut card = Card {
        id: t.id.clone(),
        session: t.session.clone(),
        title: text::own_name(t, repo)
            .map(str::to_string)
            .or_else(|| task(t))
            .or(status_title)
            .unwrap_or_else(|| t.tab_name().to_string()),
        badge,
        since: if changed > Timestamp::default() { changed } else { t.started },
        project,
        branch: repo.and_then(|r| r.branch.clone()),
        folder: t.folder.clone(),
        claude_pid: t.claude.then(|| t.claude_pid()),
        diff: t.labels.diff.clone(),
        tabs: Vec::new(),
        said: None,
        background: t.status().is_some_and(in_background),
        parent: t.labels.parent.clone(),
        batch: None,
        listed: Place { activity: Activity::Idle, since: Timestamp::default() },
        batch_place: None,
    };
    card.listed = card.place();
    card
}

/// A Claude that reports its state to the core titles itself without the spinner in
/// front, which `Terminal::task` looks for.
fn task(t: &Terminal) -> Option<String> {
    if let Some(task) = t.task() {
        return Some(task.to_string());
    }
    let title = t.title.trim();
    (t.claude && !title.is_empty() && title != t.tab_name()).then(|| title.to_string())
}

/// A card of its own, or the Claudes another Claude started.
pub enum Entry<'a> {
    Card(&'a Card),
    Batch(Batch<'a>),
}

pub struct Batch<'a> {
    pub id: TerminalId,
    /// The Claude that started them, as their heading while it is at work.
    pub lead: Option<&'a Card>,
    /// The words the titles start with. The view says something else when there are none.
    pub name: Option<String>,
    pub cards: Vec<&'a Card>,
}

impl Entry<'_> {
    pub fn cards(&self) -> Vec<&Card> {
        match self {
            Entry::Card(c) => vec![c],
            Entry::Batch(b) => b.lead.into_iter().chain(b.cards.iter().copied()).collect(),
        }
    }

    pub fn has(&self, id: &str) -> bool {
        self.cards().iter().any(|c| c.has(id))
    }
}

/// The words the titles start with, as «Stegsjekk» for «Stegsjekk newCustomer».
fn common_start(titles: &[&str]) -> Option<String> {
    let mut words: Vec<&str> = titles.first()?.split_whitespace().collect();
    for t in &titles[1..] {
        let n = words.iter().zip(t.split_whitespace()).take_while(|(a, b)| **a == *b).count();
        words.truncate(n);
    }
    let name = words.join(" ");
    let name = name.trim_end_matches([':', '-', '–', '·']).trim();
    (!name.is_empty() && titles.len() > 1).then(|| name.to_string())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    ActiveDone,
    ByState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Active,
    Done,
    Waiting,
    Working,
    Idle,
}

impl Section {
    /// Also how the settings file names them, so they cannot change.
    pub fn key(self) -> &'static str {
        match self {
            Section::Active => "active",
            Section::Done => "done",
            Section::Waiting => "waiting",
            Section::Working => "working",
            Section::Idle => "idle",
        }
    }

    fn of(activity: Activity, badge: Option<Badge>, layout: Layout) -> Section {
        match (layout, activity, badge) {
            (Layout::ActiveDone, Activity::Active, _) => Section::Active,
            (Layout::ActiveDone, Activity::Idle, _) => Section::Done,
            (Layout::ByState, Activity::Idle, _) => Section::Idle,
            (Layout::ByState, Activity::Active, Some(Badge::Working | Badge::Starting)) => Section::Working,
            (Layout::ByState, Activity::Active, _) => Section::Waiting,
        }
    }
}

/// A question, a failure and an unread answer all wait for you, and until you look you
/// cannot tell which of them stops the work.
pub fn section_of(c: &Card, layout: Layout) -> Section {
    Section::of(c.listed.activity, c.badge, layout)
}

/// The sections that have cards, with their entries in the order of the list. The lead of
/// a batch heads it in every state, so the batch keeps its shape while the lead comes and
/// goes between working and idle.
pub fn arrange(cards: &[Card], layout: Layout) -> Vec<(Section, Vec<Entry<'_>>)> {
    let sections: &[Section] = match layout {
        Layout::ByState => &[Section::Waiting, Section::Working, Section::Idle],
        Layout::ActiveDone => &[Section::Active, Section::Done],
    };
    let mut placed = HashSet::new();
    let mut all: Vec<(Section, Timestamp, Entry)> = Vec::new();
    for c in cards {
        let Some(id) = c.batch.as_ref() else {
            all.push((section_of(c, layout), c.listed.since, Entry::Card(c)));
            continue;
        };
        if !placed.insert(id) {
            continue;
        }
        let lead = cards.iter().find(|c| c.id == *id);
        let mut members: Vec<&Card> = cards.iter().filter(|c| c.batch.as_ref() == Some(id) && c.id != *id).collect();
        members.sort_by(|a, b| a.id.cmp(&b.id));
        let place = c.batch_place.unwrap_or(c.place());
        let waits = lead.into_iter().chain(members.iter().copied()).any(|m| section_of(m, Layout::ByState) == Section::Waiting);
        let section = match (layout, place.activity) {
            (Layout::ByState, Activity::Active) if waits => Section::Waiting,
            (Layout::ByState, Activity::Active) => Section::Working,
            (layout, activity) => Section::of(activity, None, layout),
        };
        let titles: Vec<&str> = members.iter().map(|c| c.title.as_str()).collect();
        let name = common_start(&titles);
        all.push((section, place.since, Entry::Batch(Batch { id: id.clone(), lead, name, cards: members })));
    }
    let mut out = Vec::new();
    for &section in sections {
        let (mut mine, rest): (Vec<_>, Vec<_>) = all.into_iter().partition(|(s, _, _)| *s == section);
        all = rest;
        // A new one goes in under the one you were about to click.
        if section == Section::Waiting {
            mine.sort_by_key(|(_, since, _)| *since);
        } else {
            mine.sort_by_key(|(_, since, _)| std::cmp::Reverse(*since));
        }
        if !mine.is_empty() {
            out.push((section, mine.into_iter().map(|(_, _, e)| e).collect()));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use nerdr_core_protocol::terminal::{ListResult, Process, State, Status};

    use super::*;
    use crate::terminal::{Foreground, Labels, Life, sample};

    fn ms(ms: u64) -> Timestamp {
        Timestamp::from_millis(ms)
    }

    /// A running terminal in a session of its own.
    fn terminal(id: &str, session: &str, claude: bool, program: &str) -> Terminal {
        Terminal {
            session: session.into(),
            session_name: session.into(),
            claude,
            foreground: Foreground::of(Some(Process { pid: 1, name: program.into() })),
            life: Life::Running(None),
            ..sample(id)
        }
    }

    fn status(state: State, changed: u64) -> Status {
        Status { state, kind: None, message: None, title: None, app: Some("claude-code".into()), changed }
    }

    fn card_of(t: &Terminal) -> Card {
        card(t, None, false, Unseen::AsUnread, Timestamp::now())
    }

    /// A card with the badge and time of the test, and the place that follows from them.
    fn card_at(id: &str, parent: Option<&str>, badge: Badge, since: u64) -> Card {
        let t = Terminal { labels: Labels { parent: parent.map(TerminalId::from), ..Labels::default() }, ..terminal(id, id, true, "claude") };
        let mut c = Card { badge: Some(badge), since: ms(since), ..card_of(&t) };
        c.listed = c.place();
        c
    }

    #[test]
    fn those_started_from_a_batch_join_the_batch_of_the_first() {
        let with = |id: &str, parent: Option<&str>| {
            let t = Terminal { labels: Labels { parent: parent.map(TerminalId::from), ..Labels::default() }, ..terminal(id, id, true, "claude") };
            card_of(&t)
        };
        let mut lead = with("t1", None);
        lead.tabs.push(Tab { id: "t2".into(), program: "zsh".into() });
        let cards = [lead, with("t3", Some("t2")), with("t4", Some("t3")), with("t5", Some("t9")), with("t6", Some("t6"))];
        let batches: Vec<Option<TerminalId>> = cards.iter().map(|c| batch_of(&cards, c)).collect();
        assert_eq!(batches, [None, Some("t1".into()), Some("t1".into()), Some("t9".into()), None]);
    }

    /// The ids top to bottom, with a batch as its lead or its name and then the rest of it.
    fn order(cards: &[Card], layout: Layout) -> Vec<String> {
        let mut out = Vec::new();
        for (section, entries) in arrange(cards, layout) {
            for e in entries {
                match e {
                    Entry::Card(c) => out.push(format!("{}:{}", section.key(), c.id)),
                    Entry::Batch(b) => {
                        let head = b.lead.map_or_else(|| b.name.clone().unwrap_or_default(), |l| format!("[{}]", l.id));
                        out.push(format!("{}:{head}", section.key()));
                        out.extend(b.cards.iter().map(|c| format!("  {}", c.id)));
                    }
                }
            }
        }
        out
    }

    #[test]
    fn the_batch_you_are_in_keeps_its_shape_and_place_while_the_lead_changes() {
        let list = |lead: (Badge, u64), child: u64, current: Option<&str>, pins: &mut Pins| {
            let mut cards = vec![
                card_at("t1", None, lead.0, lead.1),
                card_at("t2", Some("t1"), Badge::Working, child),
                card_at("t3", Some("t1"), Badge::Seen, 10),
                card_at("t9", None, Badge::Working, 120),
            ];
            place_cards(&mut cards, current, pins);
            order(&cards, Layout::ActiveDone)
        };
        let mut pins = Pins::default();
        let first = list((Badge::Working, 100), 50, Some("t2"), &mut pins);
        assert_eq!(first, ["active:t9", "active:[t1]", "  t2", "  t3"]);
        // The lead goes idle and the child changes, which would put the batch on top.
        assert_eq!(list((Badge::Seen, 200), 300, Some("t2"), &mut pins), first);
        assert_eq!(list((Badge::Working, 400), 500, Some("t2"), &mut pins), first);
        // Out of it, the batch goes where the one that does most is.
        let mut outside = Pins::default();
        assert_eq!(list((Badge::Seen, 200), 300, None, &mut outside)[0], "active:[t1]");
    }

    #[test]
    fn a_batch_is_named_after_the_words_its_titles_start_with() {
        assert_eq!(common_start(&["Stegsjekk newCustomer", "Stegsjekk recurringAML"]).as_deref(), Some("Stegsjekk"));
        assert_eq!(common_start(&["Camunda: ett", "Camunda: to"]).as_deref(), Some("Camunda"));
        assert_eq!(common_start(&["Fiks testene", "Rydd"]), None);
        assert_eq!(common_start(&["Alene"]), None);
    }

    fn ids<'a>(groups: &[(&'a Terminal, Vec<&'a Terminal>)]) -> Vec<(&'a str, Vec<&'a str>)> {
        groups.iter().map(|(t, rest)| (t.id.as_str(), rest.iter().map(|r| r.id.as_str()).collect())).collect()
    }

    #[test]
    fn tabs_go_with_the_first_claude_in_their_session() {
        let running = [
            terminal("t1", "s1", true, "claude"),
            terminal("t4", "s1", false, "zsh"),
            terminal("t5", "s1", true, "claude"),
            terminal("t6", "s1", false, "nvim"),
            terminal("t2", "s2", true, "claude"),
        ];
        let running: Vec<&Terminal> = running.iter().collect();
        assert_eq!(ids(&lead_each_session(&running)), [("t1", vec!["t4", "t6"]), ("t5", vec![]), ("t2", vec![])]);
    }

    #[test]
    fn a_session_without_a_claude_is_one_agent_on_its_first_program() {
        let running = [terminal("t3", "s1", false, "zsh"), terminal("t4", "s1", false, "nvim"), terminal("t7", "s2", false, "-zsh")];
        let running: Vec<&Terminal> = running.iter().collect();
        assert_eq!(ids(&lead_each_session(&running)), [("t4", vec!["t3"]), ("t7", vec![])]);
    }

    #[test]
    fn the_card_you_are_in_is_never_unread() {
        let t = Terminal {
            life: Life::Running(Some(status(State::Idle, 3000))),
            labels: Labels { seen: Some(ms(2000)), ..Labels::default() },
            ..terminal("t2", "s2", true, "claude")
        };
        let at = |current: Option<&str>| {
            cards(std::slice::from_ref(&t), |_| None, current, true, Unseen::AsUnread, &mut Pins::default(), ms(10_000))[0].badge
        };
        assert_eq!(at(None), Some(Badge::Unread));
        assert_eq!(at(Some("t2")), Some(Badge::Seen));
    }

    #[test]
    fn a_pinned_card_that_is_seen_keeps_its_place_and_goes_from_seen_to_unread() {
        let other = || card_at("t2", None, Badge::Working, 500);
        let find = |cards: &[Card]| cards.iter().find(|c| c.id == "t1").unwrap().clone();
        let mut pins = Pins::default();
        let mut cards = vec![card_at("t1", None, Badge::Unread, 100), other()];
        place_cards(&mut cards, Some("t1"), &mut pins);
        assert_eq!(find(&cards).badge, Some(Badge::Unread));
        // Going in marks it seen, but the place from before stays.
        let mut cards = vec![card_at("t1", None, Badge::Seen, 100), other()];
        place_cards(&mut cards, Some("t1"), &mut pins);
        let t1 = find(&cards);
        assert_eq!(t1.badge, Some(Badge::Unread));
        assert_eq!(section_of(&t1, Layout::ActiveDone), Section::Active);
        // Out of it, it is seen and idle.
        let mut cards = vec![card_at("t1", None, Badge::Seen, 100), other()];
        place_cards(&mut cards, None, &mut Pins::default());
        let t1 = find(&cards);
        assert_eq!(t1.badge, Some(Badge::Seen));
        assert_eq!(section_of(&t1, Layout::ActiveDone), Section::Done);
    }

    #[test]
    fn waiting_is_oldest_first_and_the_other_sections_newest_first() {
        let mut cards = vec![
            card_at("t1", None, Badge::Unread, 300),
            card_at("t2", None, Badge::Asking, 100),
            card_at("t3", None, Badge::Unread, 200),
            card_at("t4", None, Badge::Working, 100),
            card_at("t5", None, Badge::Working, 400),
            card_at("t6", None, Badge::Seen, 100),
            card_at("t7", None, Badge::Seen, 600),
        ];
        place_cards(&mut cards, None, &mut Pins::default());
        let sections: Vec<(Section, Vec<&str>)> = arrange(&cards, Layout::ByState)
            .into_iter()
            .map(|(s, entries)| (s, entries.iter().map(|e| if let Entry::Card(c) = e { c.id.as_str() } else { "" }).collect()))
            .collect();
        assert_eq!(
            sections,
            [
                (Section::Waiting, vec!["t2", "t3", "t1"]),
                (Section::Working, vec!["t5", "t4"]),
                (Section::Idle, vec!["t7", "t6"]),
            ]
        );
    }

    fn fixture_list(current: Option<&str>, layout: Layout) -> String {
        let root = "/fasit-rot";
        let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../fasit/fixture.json")).unwrap().replace("$ROT", root);
        let fixture: serde_json::Value = serde_json::from_str(&text).unwrap();
        let list: ListResult = serde_json::from_value(fixture["terminal_list"].clone()).unwrap();
        let terminals: Vec<Terminal> = list
            .terminals
            .iter()
            .map(|t| Terminal::from_core(&proto_started_now(t), &list.sessions))
            .collect();
        let repo = |t: &Terminal| {
            t.folder.starts_with(format!("{root}/nerdr")).then(|| Repo { name: "nerdr".into(), branch: Some("main".into()), root: format!("{root}/nerdr").into() })
        };
        let cards = cards(&terminals, repo, current, true, Unseen::AsUnread, &mut Pins::default(), Timestamp::now());
        let mut exited: Vec<&Terminal> = terminals.iter().filter(|t| t.exit().is_some()).collect();
        exited.sort_by(|a, b| a.session.cmp(&b.session).then_with(|| a.id.cmp(&b.id)));
        let mut out = vec![format!("exited: {}", exited.iter().map(|t| t.id.as_str()).collect::<Vec<_>>().join(" "))];
        let name = |c: &Card| match c.badge {
            None => "None",
            Some(Badge::Asking) => "Some(Spør)",
            Some(Badge::Failed) => "Some(Feil)",
            Some(Badge::Unread) => "Some(Ulest)",
            Some(Badge::Working) => "Some(Jobber)",
            Some(Badge::Seen) => "Some(Sett)",
            Some(Badge::Starting) => "Some(Starter)",
        };
        for (section, entries) in arrange(&cards, layout) {
            out.push(section.key().to_string());
            for e in entries {
                let line = |c: &Card| format!("{} {} {} | {} | {}", c.id, name(c), c.title, c.project, c.branch.as_deref().unwrap_or("-"));
                match e {
                    Entry::Card(c) => out.push(format!("  {}", line(c))),
                    Entry::Batch(b) => {
                        out.push(format!("  batch {}", b.id));
                        out.extend(b.lead.into_iter().chain(b.cards.iter().copied()).map(|c| format!("    {}", line(c))));
                    }
                }
            }
        }
        out.join("\n") + "\n"
    }

    fn proto_started_now(t: &nerdr_core_protocol::terminal::Terminal) -> nerdr_core_protocol::terminal::Terminal {
        let mut t = t.clone();
        if t.started == 0 {
            t.started = Timestamp::now().millis();
        }
        t
    }

    /// The same list as the app made before it moved here, in `fasit/app-liste.txt`.
    #[test]
    fn the_list_of_the_fixture_is_the_same_as_the_apps_fasit() {
        let mut out = String::new();
        for (name, current, layout) in [
            ("active", None, Layout::ActiveDone),
            ("state", None, Layout::ByState),
            ("active-in-t2", Some("t2"), Layout::ActiveDone),
            ("state-in-t2", Some("t2"), Layout::ByState),
        ] {
            out += &format!("# {name}\n{}\n", fixture_list(current, layout));
        }
        let fasit = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../fasit/app-liste.txt")).unwrap();
        assert!(out == fasit, "Got:\n{out}\nFasit:\n{fasit}");
    }
}
