//! The order of the agent list: which terminals get a card, what a card shows,
//! and how the cards are placed in sections and batches. Nothing here draws.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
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

/// The card you leave keeps its place this long, so the list does not move the moment you
/// land on another.
pub const LEFT_FOR_MS: u64 = 200;

/// Active ones first and idle ones under, the last changed on top. The rest is what the
/// inbox layout places by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub activity: Activity,
    pub since: Timestamp,
    pub badge: Option<Badge>,
    /// When the card last changed state, as when it went to work, was done or was read.
    /// Being in it or its status line changing while it works is not a change.
    pub active: Timestamp,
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
    active: Timestamp,
    /// The terminal that started it with `nerdr ny`.
    pub parent: Option<TerminalId>,
    /// The card at the top of the ones that started it, or the terminal when that is
    /// gone. The card at the top has its own id.
    pub batch: Option<TerminalId>,
    listed: Place,
    batch_place: Option<Place>,
}

impl Card {
    /// A card without a terminal behind it, for showing how the layouts place cards.
    pub fn sample(id: &str, title: &str, badge: Badge, since: Timestamp, active: Timestamp) -> Card {
        let mut card = Card {
            id: TerminalId::from(id),
            session: SessionId::from(id),
            title: title.to_string(),
            badge: Some(badge),
            since,
            project: String::new(),
            branch: None,
            folder: PathBuf::new(),
            claude_pid: None,
            diff: None,
            tabs: Vec::new(),
            said: None,
            background: false,
            active,
            parent: None,
            batch: None,
            listed: Place { activity: Activity::Idle, since, badge: None, active },
            batch_place: None,
        };
        card.listed = card.place();
        card
    }

    /// Claudes you have seen, and terminals that are not Claudes.
    pub fn activity(&self) -> Activity {
        self.badge.map_or(Activity::Idle, Badge::activity)
    }

    pub fn place(&self) -> Place {
        Place { activity: self.activity(), since: self.since, badge: self.badge, active: self.active }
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
    left: Option<(TerminalId, Place, Timestamp)>,
    /// The places of those in the batch you are in, since the inbox layout places a batch
    /// by its members.
    members: HashMap<TerminalId, Place>,
    /// The inbox layout, which alone places a batch by its members.
    pub inbox: bool,
    /// The card you leave keeps its place for `LEFT_FOR_MS`.
    pub linger: bool,
    held: Option<HashMap<TerminalId, Place>>,
    states: HashMap<TerminalId, (Option<Badge>, Timestamp)>,
}

impl Pins {
    /// Before being the current one counts as seen. Going between the agent and its tabs,
    /// or between those in a batch, keeps the place it had when you came.
    pub fn enter(&mut self, cards: &[Card], c: &Card, now: Timestamp) {
        // Where it is shown, which is the held place while the cards are held, so going in
        // does not move it.
        let shown = |c: &Card| self.held.as_ref().and_then(|h| h.get(&c.id)).copied().unwrap_or_else(|| c.listed());
        if self.card.as_ref().is_none_or(|(id, _)| *id != c.id) {
            let place = match &self.left {
                Some((id, p, _)) if *id == c.id => *p,
                _ => shown(c),
            };
            let left = self.card.replace((c.id.clone(), place));
            self.left = left.filter(|_| self.linger).map(|(id, p)| (id, p, now));
        }
        match &c.batch {
            Some(b) if self.batch.as_ref().is_none_or(|(id, _)| id != b) => {
                let place = batch_place(cards, b, shown);
                self.members = cards.iter().filter(|m| m.batch.as_ref() == Some(b)).map(|m| (m.id.clone(), shown(m))).collect();
                self.batch = Some((b.clone(), place));
            }
            Some(_) => {}
            None => {
                self.batch = None;
                self.members.clear();
            }
        }
    }

    /// Every card keeps the place it has, while you aim at one. New cards still get theirs.
    pub fn hold(&mut self, cards: &[Card]) {
        if self.held.is_none() {
            self.held = Some(cards.iter().map(|c| (c.id.clone(), c.listed)).collect());
        }
    }

    /// A card is active when its badge changes, so reading one that was done counts, and
    /// going between those you have read does not. The first time a card is seen, its
    /// status time stands in. Reading the one you are in waits until you leave it, for it
    /// counts as seen while you pass it, and it is read only if you stayed. Going to work
    /// counts at once, so one that worked and was done while you were in it is the last to
    /// change when you leave.
    fn note_states(&mut self, cards: &mut [Card], current: Option<&str>, now: Timestamp) {
        self.states.retain(|id, _| cards.iter().any(|c| c.id == *id));
        for c in cards.iter_mut() {
            let state = self.states.entry(c.id.clone()).or_insert((c.badge, c.since));
            let in_it = current.is_some_and(|id| c.has(id));
            if state.0 != c.badge && (!in_it || c.badge == Some(Badge::Working)) {
                *state = (c.badge, now);
            }
            c.active = state.1;
        }
    }

    /// True when the card you left has had its time, so the list has to be placed again.
    pub fn let_go(&mut self, now: Timestamp) -> bool {
        let over = self.left.as_ref().is_some_and(|(_, _, at)| now.millis().saturating_sub(at.millis()) >= LEFT_FOR_MS);
        if over {
            self.left = None;
        }
        over
    }

    /// True when the cards were held, so the list has to be placed again.
    pub fn release(&mut self) -> bool {
        self.held.take().is_some()
    }
}

/// With the one that does most: active while one of them is, from when that last changed.
fn batch_place(cards: &[Card], id: &TerminalId, place: impl Fn(&Card) -> Place) -> Place {
    let members: Vec<Place> = cards.iter().filter(|c| c.batch.as_ref() == Some(id)).map(place).collect();
    let activity = if members.iter().all(|p| p.activity == Activity::Idle) { Activity::Idle } else { Activity::Active };
    let since = members.iter().filter(|p| p.activity == activity).map(|p| p.since).max().unwrap_or_default();
    let active = members.iter().map(|p| p.active).max().unwrap_or_default();
    Place { activity, since, badge: None, active }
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
    pins.note_states(&mut cards, current, now);
    place_cards(&mut cards, current, pins, now);
    cards
}

fn place_cards(cards: &mut [Card], current: Option<&str>, pins: &mut Pins, now: Timestamp) {
    let batches: Vec<Option<TerminalId>> = cards.iter().map(|c| batch_of(cards, c)).collect();
    let tops: HashSet<TerminalId> = batches.iter().flatten().cloned().collect();
    for (c, b) in cards.iter_mut().zip(batches) {
        c.batch = b.or_else(|| tops.contains(&c.id).then(|| c.id.clone()));
    }
    match cards.iter().find(|c| current.is_some_and(|id| c.has(id))) {
        Some(c) => pins.enter(cards, c, now),
        None => {
            pins.batch = None;
            pins.members.clear();
        }
    }
    pins.let_go(now);
    let place = |c: &Card| match (&pins.card, &pins.left) {
        (Some((id, p)), _) | (_, Some((id, p, _))) if *id == c.id => *p,
        _ if pins.inbox && pins.members.contains_key(&c.id) => pins.members[&c.id],
        _ => pins.held.as_ref().and_then(|h| h.get(&c.id)).copied().unwrap_or_else(|| c.place()),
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
    let since = if changed > Timestamp::default() { changed } else { t.started };
    let status_title = t.status().and_then(|s| s.title.clone()).filter(|s| !s.is_empty());
    let project = text::place(t, repo);
    let mut card = Card {
        id: t.id.clone(),
        session: t.session.clone(),
        title: text::own_name(t)
            .map(str::to_string)
            .or_else(|| task(t))
            .or(status_title)
            .unwrap_or_else(|| t.tab_name().to_string()),
        badge,
        since,
        project,
        branch: repo.and_then(|r| r.branch.clone()),
        folder: t.folder.clone(),
        claude_pid: t.claude.then(|| t.claude_pid()),
        diff: t.labels.diff.clone(),
        tabs: Vec::new(),
        said: None,
        background: t.status().is_some_and(in_background),
        active: since,
        parent: t.labels.parent.clone(),
        batch: None,
        listed: Place { activity: Activity::Idle, since: Timestamp::default(), badge: None, active: since },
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
    /// What waits for you on top, then the rest by when it last changed state.
    Inbox,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Active,
    Done,
    Waiting,
    Working,
    Idle,
    Recent,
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
            Section::Recent => "recent",
        }
    }

    fn of(activity: Activity, badge: Option<Badge>, layout: Layout) -> Section {
        match (layout, activity, badge) {
            (Layout::Inbox, _, _) => unreachable!("the inbox layout places by the whole place"),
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
    match layout {
        Layout::Inbox => inbox_section(&c.listed),
        _ => Section::of(c.listed.activity, c.badge, layout),
    }
}

fn inbox_section(p: &Place) -> Section {
    match p.badge {
        Some(Badge::Asking | Badge::Failed | Badge::Unread) => Section::Waiting,
        _ => Section::Recent,
    }
}

/// What a section is sorted by: waiting oldest first, and the rest by when they last
/// changed state, so one you have just read is the first of them. The inbox layout places
/// a batch by its members, the others by the place of the batch.
fn sort_key(section: Section, layout: Layout, place: Place, places: &[Place]) -> Timestamp {
    match (section, layout) {
        (Section::Waiting, Layout::Inbox) => places.iter().filter(|p| inbox_section(p) == Section::Waiting).map(|p| p.since).min().unwrap_or_default(),
        (_, Layout::Inbox) => places.iter().map(|p| p.active).max().unwrap_or_default(),
        (Section::Waiting, _) => place.since,
        _ => place.active,
    }
}

/// The sections that have cards, with their entries in the order of the list. The lead of
/// a batch heads it in every state, so the batch keeps its shape while the lead comes and
/// goes between working and idle.
pub fn arrange(cards: &[Card], layout: Layout) -> Vec<(Section, Vec<Entry<'_>>)> {
    let sections: &[Section] = match layout {
        Layout::ByState => &[Section::Waiting, Section::Working, Section::Idle],
        Layout::ActiveDone => &[Section::Active, Section::Done],
        Layout::Inbox => &[Section::Waiting, Section::Recent],
    };
    let mut placed = HashSet::new();
    let mut all: Vec<(Section, Timestamp, Entry)> = Vec::new();
    for c in cards {
        let Some(id) = c.batch.as_ref() else {
            let section = section_of(c, layout);
            let key = sort_key(section, layout, c.listed, &[c.listed]);
            all.push((section, key, Entry::Card(c)));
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
        let places: Vec<Place> = lead.into_iter().chain(members.iter().copied()).map(Card::listed).collect();
        let section = match (layout, place.activity) {
            (Layout::Inbox, _) if places.iter().any(|p| inbox_section(p) == Section::Waiting) => Section::Waiting,
            (Layout::Inbox, _) => Section::Recent,
            (Layout::ByState, Activity::Active) if waits => Section::Waiting,
            (Layout::ByState, Activity::Active) => Section::Working,
            (layout, activity) => Section::of(activity, None, layout),
        };
        let key = sort_key(section, layout, place, &places);
        let titles: Vec<&str> = members.iter().map(|c| c.title.as_str()).collect();
        let name = common_start(&titles);
        all.push((section, key, Entry::Batch(Batch { id: id.clone(), lead, name, cards: members })));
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
        let mut c = Card { badge: Some(badge), since: ms(since), active: ms(since), ..card_of(&t) };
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
            place_cards(&mut cards, current, pins, ms(0));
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
        place_cards(&mut cards, Some("t1"), &mut pins, ms(0));
        assert_eq!(find(&cards).badge, Some(Badge::Unread));
        // Going in marks it seen, but the place from before stays.
        let mut cards = vec![card_at("t1", None, Badge::Seen, 100), other()];
        place_cards(&mut cards, Some("t1"), &mut pins, ms(0));
        let t1 = find(&cards);
        assert_eq!(t1.badge, Some(Badge::Unread));
        assert_eq!(section_of(&t1, Layout::ActiveDone), Section::Active);
        // Out of it, it is seen and idle.
        let mut cards = vec![card_at("t1", None, Badge::Seen, 100), other()];
        place_cards(&mut cards, None, &mut Pins::default(), ms(0));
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
        place_cards(&mut cards, None, &mut Pins::default(), ms(0));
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

    fn inbox_card(id: &str, badge: Badge, since: u64, active: u64) -> Card {
        let mut c = Card { active: ms(active), ..card_at(id, None, badge, since) };
        c.listed = c.place();
        c
    }

    fn inbox_order(cards: &[Card]) -> Vec<String> {
        order(cards, Layout::Inbox)
    }

    #[test]
    fn the_work_layout_puts_what_waits_on_top_and_the_rest_by_when_they_did_something() {
        let mut cards = vec![
            inbox_card("t1", Badge::Unread, 300, 0),
            inbox_card("t2", Badge::Asking, 100, 0),
            inbox_card("t3", Badge::Working, 900, 50),
            inbox_card("t4", Badge::Seen, 100, 400),
            inbox_card("t5", Badge::Seen, 100, 10),
            inbox_card("t6", Badge::Working, 950, 20),
        ];
        place_cards(&mut cards, None, &mut Pins::default(), ms(0));
        // However long ago, one you have read stays in the list, under those that did something since.
        assert_eq!(inbox_order(&cards), ["waiting:t2", "waiting:t1", "recent:t4", "recent:t3", "recent:t6", "recent:t5"]);
    }

    #[test]
    fn the_other_layouts_also_put_the_one_you_just_read_first_of_the_rest() {
        let mut cards = vec![
            inbox_card("t1", Badge::Seen, 900, 100),
            inbox_card("t2", Badge::Seen, 100, 800),
            inbox_card("t3", Badge::Asking, 300, 0),
            inbox_card("t4", Badge::Asking, 200, 0),
        ];
        place_cards(&mut cards, None, &mut Pins::default(), ms(0));
        assert_eq!(order(&cards, Layout::ActiveDone), ["active:t3", "active:t4", "done:t2", "done:t1"]);
        assert_eq!(order(&cards, Layout::ByState), ["waiting:t4", "waiting:t3", "idle:t2", "idle:t1"]);
    }

    #[test]
    fn the_card_you_leave_is_first_under_those_that_wait() {
        let list = |current: Option<&str>, t1: Card, pins: &mut Pins| {
            let mut cards = vec![t1, inbox_card("t2", Badge::Asking, 100, 0), inbox_card("t3", Badge::Working, 900, 300)];
            place_cards(&mut cards, current, pins, ms(0));
            inbox_order(&cards)
        };
        let mut pins = Pins::default();
        // Done while you are in it, it keeps its place.
        assert_eq!(list(Some("t1"), inbox_card("t1", Badge::Working, 200, 200), &mut pins), ["waiting:t2", "recent:t3", "recent:t1"]);
        assert_eq!(list(Some("t1"), inbox_card("t1", Badge::Seen, 500, 200), &mut pins), ["waiting:t2", "recent:t3", "recent:t1"]);
        // Left, it was the last to change.
        assert_eq!(list(None, inbox_card("t1", Badge::Seen, 500, 600), &mut Pins::default()), ["waiting:t2", "recent:t1", "recent:t3"]);
    }

    #[test]
    fn the_card_you_leave_keeps_its_place_for_a_moment() {
        let list = |t1: Badge, current: &str, pins: &mut Pins, now: u64| {
            let mut cards = vec![inbox_card("t1", t1, 100, 100), inbox_card("t2", Badge::Unread, 200, 200)];
            place_cards(&mut cards, Some(current), pins, ms(now));
            inbox_order(&cards)
        };
        let mut pins = Pins { inbox: true, linger: true, ..Pins::default() };
        assert_eq!(list(Badge::Unread, "t1", &mut pins, 1000), ["waiting:t1", "waiting:t2"]);
        assert_eq!(list(Badge::Seen, "t2", &mut pins, 2000), ["waiting:t1", "waiting:t2"]);
        assert!(!pins.let_go(ms(2000 + LEFT_FOR_MS - 1)));
        assert!(pins.let_go(ms(2000 + LEFT_FOR_MS)));
        assert_eq!(list(Badge::Seen, "t2", &mut pins, 2000 + LEFT_FOR_MS), ["waiting:t2", "recent:t1"]);
    }

    #[test]
    fn a_card_is_active_when_its_badge_changes_and_not_when_you_go_in() {
        let t = |badge, since| inbox_card("t1", badge, since, 0);
        let mut pins = Pins::default();
        let active = |cards: &mut Vec<Card>, pins: &mut Pins, now| {
            pins.note_states(cards, None, ms(now));
            cards[0].active
        };
        assert_eq!(active(&mut vec![t(Badge::Working, 100)], &mut pins, 150), ms(100), "the first time, the status time");
        assert_eq!(active(&mut vec![t(Badge::Working, 140)], &mut pins, 200), ms(100), "a new status line while it works");
        assert_eq!(active(&mut vec![t(Badge::Unread, 300)], &mut pins, 310), ms(310));
        assert_eq!(active(&mut vec![t(Badge::Seen, 300)], &mut pins, 400), ms(400), "read");
        assert_eq!(active(&mut vec![t(Badge::Seen, 300)], &mut pins, 500), ms(400), "in it again");
        // Passed on the way to another: seen while you are on it, unread again after.
        let mut passed = Pins::default();
        passed.note_states(&mut [t(Badge::Unread, 300)], None, ms(310));
        let mut on_it = vec![t(Badge::Seen, 300)];
        passed.note_states(&mut on_it, Some("t1"), ms(320));
        assert_eq!(on_it[0].active, ms(300));
        let mut after = vec![t(Badge::Unread, 300)];
        passed.note_states(&mut after, None, ms(330));
        assert_eq!(after[0].active, ms(300));
    }

    #[test]
    fn a_card_that_works_while_you_are_in_it_is_active_when_you_leave() {
        let t = |badge| inbox_card("t1", badge, 100, 0);
        let mut pins = Pins::default();
        pins.note_states(&mut [t(Badge::Seen)], None, ms(100));
        pins.note_states(&mut [t(Badge::Working)], Some("t1"), ms(200));
        pins.note_states(&mut [t(Badge::Seen)], Some("t1"), ms(300));
        let mut left = [t(Badge::Seen)];
        pins.note_states(&mut left, None, ms(400));
        assert_eq!(left[0].active, ms(400));
    }

    #[test]
    fn the_card_you_go_to_while_they_are_held_keeps_the_place_it_is_shown_at() {
        let mut pins = Pins::default();
        let mut cards = vec![inbox_card("t1", Badge::Working, 100, 200), inbox_card("t2", Badge::Working, 100, 100)];
        place_cards(&mut cards, None, &mut pins, ms(0));
        pins.hold(&cards);
        // t2 has since been read, which would put it on top.
        let mut changed = vec![inbox_card("t1", Badge::Working, 100, 200), inbox_card("t2", Badge::Seen, 100, 900)];
        place_cards(&mut changed, None, &mut pins, ms(0));
        pins.enter(&changed, &changed[1].clone(), ms(0));
        place_cards(&mut changed, Some("t2"), &mut pins, ms(0));
        assert_eq!(inbox_order(&changed), ["recent:t1", "recent:t2"]);
    }

    #[test]
    fn held_cards_keep_their_places_until_they_are_released() {
        let mut pins = Pins::default();
        let mut cards = vec![inbox_card("t1", Badge::Working, 100, 100), inbox_card("t2", Badge::Working, 100, 50)];
        place_cards(&mut cards, None, &mut pins, ms(0));
        assert_eq!(inbox_order(&cards), ["recent:t1", "recent:t2"]);
        pins.hold(&cards);
        let mut changed = vec![inbox_card("t1", Badge::Working, 100, 100), inbox_card("t2", Badge::Unread, 700, 50)];
        place_cards(&mut changed, None, &mut pins, ms(0));
        assert_eq!(inbox_order(&changed), ["recent:t1", "recent:t2"]);
        assert_eq!(changed[1].badge, Some(Badge::Unread), "the dot shows the change while the place waits");
        assert!(pins.release());
        place_cards(&mut changed, None, &mut pins, ms(0));
        assert_eq!(inbox_order(&changed), ["waiting:t2", "recent:t1"]);
        assert!(!pins.release());
    }

    #[test]
    fn an_idle_batch_is_placed_by_the_one_of_it_read_last() {
        let child = |id: &str, active| Card { active: ms(active), ..card_at(id, Some("t1"), Badge::Seen, 100) };
        let mut cards = vec![inbox_card("t1", Badge::Seen, 100, 100), child("t2", 900), inbox_card("t3", Badge::Seen, 500, 500)];
        place_cards(&mut cards, None, &mut Pins::default(), ms(0));
        assert_eq!(order(&cards, Layout::ByState), ["idle:[t1]", "  t2", "idle:t3"]);
    }

    #[test]
    fn a_batch_in_the_inbox_layout_waits_when_one_of_it_does() {
        let child = |id: &str, badge| {
            let mut c = card_at(id, Some("t1"), badge, 100);
            c.listed = c.place();
            c
        };
        let mut cards = vec![inbox_card("t1", Badge::Seen, 100, 100), child("t2", Badge::Unread), child("t3", Badge::Seen)];
        place_cards(&mut cards, None, &mut Pins::default(), ms(0));
        assert_eq!(inbox_order(&cards)[0], "waiting:[t1]");
        let mut read = vec![inbox_card("t1", Badge::Seen, 100, 100), child("t2", Badge::Seen), child("t3", Badge::Seen)];
        place_cards(&mut read, None, &mut Pins::default(), ms(0));
        assert_eq!(inbox_order(&read)[0], "recent:[t1]");
    }

    #[test]
    fn the_batch_you_are_in_keeps_its_place_in_the_inbox_layout() {
        let child = |id: &str, badge| {
            let mut c = card_at(id, Some("t1"), badge, 100);
            c.listed = c.place();
            c
        };
        let batch = |t3| vec![inbox_card("t9", Badge::Seen, 100, 900), inbox_card("t1", Badge::Seen, 100, 100), child("t2", Badge::Working), child("t3", t3)];
        let mut pins = Pins { inbox: true, ..Pins::default() };
        let mut cards = batch(Badge::Working);
        place_cards(&mut cards, Some("t2"), &mut pins, ms(0));
        let before = inbox_order(&cards);
        // Another in the batch is done, which would put the batch in what waits.
        let mut cards = batch(Badge::Unread);
        place_cards(&mut cards, Some("t2"), &mut pins, ms(0));
        assert_eq!(inbox_order(&cards), before);
        let mut cards = batch(Badge::Unread);
        place_cards(&mut cards, None, &mut pins, ms(0));
        assert_eq!(inbox_order(&cards)[0], "waiting:[t1]", "out of it, it goes where it is");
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
            ("state", None, Layout::ByState),
            ("inbox", None, Layout::Inbox),
            ("state-in-t2", Some("t2"), Layout::ByState),
            ("inbox-in-t2", Some("t2"), Layout::Inbox),
        ] {
            out += &format!("# {name}\n{}\n", fixture_list(current, layout));
        }
        let fasit = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../fasit/app-liste.txt")).unwrap();
        assert!(out == fasit, "Got:\n{out}\nFasit:\n{fasit}");
    }
}
