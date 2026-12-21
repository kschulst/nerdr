//! What a terminal stands for when nerdr follows it, and what waits for you.

use std::collections::{HashMap, HashSet};

use nerdr_core_protocol::terminal::{Exit, State, Status};

use crate::id::{ConversationId, TerminalId};
use crate::terminal::{Life, Terminal};
use crate::time::Timestamp;

/// What a Claude reports itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClaudeState {
    Asking,
    Working,
    Ready,
    /// Stopped on an error, like an API error, until someone sends something.
    Failed,
}

impl ClaudeState {
    /// `None` for a state nerdr does not know, so the card is not taken to wait
    /// for you.
    pub fn of(status: &Status) -> Option<ClaudeState> {
        match status.state {
            State::Blocked => Some(ClaudeState::Asking),
            State::Working if in_background(status) => Some(ClaudeState::Ready),
            State::Working => Some(ClaudeState::Working),
            State::Idle | State::Done => Some(ClaudeState::Ready),
            State::Error => Some(ClaudeState::Failed),
            State::Other => None,
        }
    }
}

/// The turn is over and only what Claude started in the background runs, so it waits for
/// you. Claude Code still reports it as working, with «2 shells, 1 monitor still running».
pub fn in_background(status: &Status) -> bool {
    status.state == State::Working && status.message.as_deref().is_some_and(|m| m.ends_with(" still running"))
}

/// What Claude Code's registry knows about a Claude that the core does not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Registered {
    pub conversation: ConversationId,
    pub changed: Option<Timestamp>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Claude {
    pub state: Option<ClaudeState>,
    /// The core's, so it is the same after nerdr restarts, else the registry's.
    pub changed: Timestamp,
    pub conversation: Option<ConversationId>,
}

/// What a Claude nobody has been inside, counts as. The commands take it as
/// seen and the app as unread, and the TUI marks it seen when it first shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unseen {
    AsSeen,
    AsUnread,
}

impl Claude {
    /// `registered` is the registry looked up on `Terminal::claude_pid`.
    pub fn of(t: &Terminal, registered: Option<&Registered>) -> Claude {
        let from_core = t.status().map_or(0, |s| s.changed);
        Claude {
            state: t.status().and_then(ClaudeState::of),
            changed: if from_core > 0 {
                Timestamp::from_millis(from_core)
            } else {
                registered.and_then(|r| r.changed).unwrap_or_default()
            },
            conversation: registered.map(|r| r.conversation.clone()),
        }
    }

    pub fn badge(&self, seen: Option<Timestamp>, unseen: Unseen) -> Badge {
        let seen = seen.unwrap_or(match unseen {
            Unseen::AsSeen => Timestamp::MAX,
            Unseen::AsUnread => Timestamp::default(),
        });
        match self.state {
            Some(ClaudeState::Asking) => Badge::Asking,
            Some(ClaudeState::Failed) => Badge::Failed,
            Some(ClaudeState::Working) => Badge::Working,
            Some(ClaudeState::Ready) if self.changed > seen => Badge::Unread,
            // Without a state we do not know whether it waits for you.
            Some(ClaudeState::Ready) | None => Badge::Seen,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Agent {
    Claude(Claude),
    /// Started by nerdr, but has not reported a status yet.
    Starting,
    /// The program ended in a way that may have an error message, so the card
    /// stays until you close it and the error can be read.
    Exited(Exit),
    /// The Claude is gone, but a program is left in another terminal in the
    /// session, so the session is not cleaned up.
    Leftover,
}

impl Agent {
    /// `None` when the terminal is not a Claude nerdr shows. `stopped` is a
    /// terminal nerdr has asked the core to remove, which is not shown as exited
    /// while the core answers.
    pub fn of(t: &Terminal, registered: Option<&Registered>, stopped: bool, now: Timestamp) -> Option<Agent> {
        match &t.life {
            // Only what nerdr started is cleaned up, and only what ended without an error.
            Life::Exited(exit) => (t.labels.by_nerdr && exit.code != Some(0) && !stopped).then(|| Agent::Exited(exit.clone())),
            Life::Running(_) if t.is_starting(now) => Some(Agent::Starting),
            Life::Running(_) if t.claude => Some(Agent::Claude(Claude::of(t, registered))),
            Life::Running(_) => None,
        }
    }

    pub fn claude(&self) -> Option<&Claude> {
        match self {
            Agent::Claude(c) => Some(c),
            _ => None,
        }
    }

    pub fn badge(&self, seen: Option<Timestamp>, unseen: Unseen) -> Badge {
        match self {
            Agent::Claude(c) => c.badge(seen, unseen),
            Agent::Starting => Badge::Starting,
            Agent::Exited(_) | Agent::Leftover => Badge::Seen,
        }
    }

    pub fn changed(&self) -> Option<Timestamp> {
        self.claude().map(|c| c.changed)
    }
}

/// Cards for sessions nerdr has started where no terminal has a card, but a
/// program runs in one of them. The card is on the first.
pub fn leftovers(
    terminals: &[Terminal],
    agents: &HashMap<TerminalId, Agent>,
    stopped: &HashSet<TerminalId>,
) -> Vec<(TerminalId, Agent)> {
    let has_card = |t: &Terminal| terminals.iter().any(|o| o.session == t.session && agents.contains_key(&o.id));
    let mut done = HashSet::new();
    terminals
        .iter()
        .filter(|t| t.labels.by_nerdr && t.runs_program() && !stopped.contains(&t.id))
        .filter(|t| !has_card(t) && done.insert(&t.session))
        .map(|t| (t.id.clone(), Agent::Leftover))
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Badge {
    Asking,
    /// Stays until someone sends something, also after you have seen it.
    Failed,
    /// Done with something you have not seen.
    Unread,
    Working,
    Seen,
    /// Started by nerdr and not in the registry yet.
    Starting,
}

/// The colour, and the group in JSON.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Group {
    /// Waits for you.
    Waiting,
    Working,
    Done,
}

/// A Claude becomes idle when you have left it without setting it going again,
/// so the one you are inside, is never idle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Activity {
    Active,
    Idle,
}

impl Badge {
    pub fn group(self) -> Group {
        match self {
            Badge::Asking | Badge::Failed | Badge::Unread => Group::Waiting,
            Badge::Working | Badge::Starting => Group::Working,
            Badge::Seen => Group::Done,
        }
    }

    /// How much it asks of you, for a card that stands for others too. A question and a
    /// failure both stop the Claude until you come.
    pub fn urgency(self) -> u8 {
        match self {
            Badge::Asking | Badge::Failed => 4,
            Badge::Unread => 3,
            Badge::Working => 2,
            Badge::Starting => 1,
            Badge::Seen => 0,
        }
    }

    pub fn activity(self) -> Activity {
        if self == Badge::Seen { Activity::Idle } else { Activity::Active }
    }

    /// The same in the commands, `--help` and the TUI.
    pub fn glyph(self) -> &'static str {
        match self {
            Badge::Asking => "●",
            Badge::Failed => "✕",
            Badge::Unread => "◆",
            Badge::Working => "◐",
            Badge::Seen => "○",
            Badge::Starting => "◌",
        }
    }
}

#[cfg(test)]
mod tests {
    use nerdr_core_protocol::terminal::Process;

    use super::*;
    use crate::terminal::{Foreground, Labels, sample};

    fn claude(state: Option<ClaudeState>, changed: u64) -> Claude {
        Claude { state, changed: Timestamp::from_millis(changed), conversation: None }
    }

    fn seen(ms: u64) -> Option<Timestamp> {
        Some(Timestamp::from_millis(ms))
    }

    fn by_nerdr(id: &str) -> Terminal {
        Terminal { claude: true, labels: Labels { by_nerdr: true, ..Labels::default() }, ..sample(id) }
    }

    fn status(state: State, changed: u64) -> Status {
        Status { state, kind: None, message: None, title: None, app: Some("claude-code".into()), changed }
    }

    #[test]
    fn the_status_gives_the_state() {
        let of = |s| ClaudeState::of(&status(s, 0));
        assert_eq!(of(State::Blocked), Some(ClaudeState::Asking));
        assert_eq!(of(State::Working), Some(ClaudeState::Working));
        for ready in [State::Idle, State::Done] {
            assert_eq!(of(ready), Some(ClaudeState::Ready));
        }
        assert_eq!(of(State::Error), Some(ClaudeState::Failed));
        assert_eq!(of(State::Other), None);
        assert_eq!(Claude::of(&sample("t1"), None).state, None);
    }

    #[test]
    fn a_turn_that_only_waits_on_the_background_is_ready() {
        let with = |state, message: &str| Status { message: Some(message.into()), ..status(state, 0) };
        let waits = with(State::Working, "2 shells, 1 monitor still running");
        assert!(in_background(&waits));
        assert_eq!(ClaudeState::of(&waits), Some(ClaudeState::Ready));
        let works = with(State::Working, "Running cargo test");
        assert!(!in_background(&works));
        assert_eq!(ClaudeState::of(&works), Some(ClaudeState::Working));
        assert!(!in_background(&with(State::Done, "1 shell still running")));
    }

    #[test]
    fn done_after_you_were_inside_waits_for_you() {
        let u = Unseen::AsSeen;
        assert_eq!(claude(Some(ClaudeState::Ready), 20).badge(seen(10), u), Badge::Unread);
        assert_eq!(claude(Some(ClaudeState::Ready), 10).badge(seen(20), u), Badge::Seen);
        assert_eq!(claude(Some(ClaudeState::Asking), 10).badge(seen(20), u), Badge::Asking);
        assert_eq!(claude(None, 20).badge(seen(10), u), Badge::Seen);
        assert_eq!(Badge::Unread.group(), Group::Waiting);
        assert_eq!(claude(Some(ClaudeState::Failed), 10).badge(seen(20), u), Badge::Failed);
        assert_eq!(Badge::Failed.group(), Group::Waiting);
    }

    #[test]
    fn a_claude_nobody_has_been_inside_is_what_the_caller_says() {
        let ready = claude(Some(ClaudeState::Ready), 20);
        assert_eq!(ready.badge(None, Unseen::AsSeen), Badge::Seen);
        assert_eq!(ready.badge(None, Unseen::AsUnread), Badge::Unread);
        let unknown_time = claude(Some(ClaudeState::Ready), 0);
        assert_eq!(unknown_time.badge(None, Unseen::AsUnread), Badge::Seen);
    }

    #[test]
    fn what_stops_the_claude_asks_most_of_you() {
        let mut badges = [Badge::Seen, Badge::Working, Badge::Unread, Badge::Starting, Badge::Asking];
        badges.sort_by_key(|b| std::cmp::Reverse(b.urgency()));
        assert_eq!(badges, [Badge::Asking, Badge::Unread, Badge::Working, Badge::Starting, Badge::Seen]);
        assert_eq!(Badge::Failed.urgency(), Badge::Asking.urgency());
    }

    #[test]
    fn only_seen_is_idle() {
        for badge in [Badge::Asking, Badge::Failed, Badge::Unread, Badge::Working, Badge::Starting] {
            assert_eq!(badge.activity(), Activity::Active, "{badge:?}");
        }
        assert_eq!(Badge::Seen.activity(), Activity::Idle);
    }

    #[test]
    fn the_claude_gets_its_state_from_the_status_and_the_rest_from_the_registry() {
        let t = Terminal { life: Life::Running(Some(status(State::Blocked, 0))), claude: true, ..sample("t3") };
        let registered = Registered { conversation: ConversationId::parse("abc").unwrap(), changed: Some(Timestamp::from_millis(7)) };
        assert_eq!(
            Claude::of(&t, Some(&registered)),
            Claude {
                state: Some(ClaudeState::Asking),
                changed: Timestamp::from_millis(7),
                conversation: ConversationId::parse("abc")
            }
        );
        assert_eq!(Claude::of(&t, None).conversation, None);
    }

    #[test]
    fn changed_comes_from_the_core_when_it_has_a_time() {
        let t = Terminal { life: Life::Running(Some(status(State::Done, 1_700_000_000_000))), ..sample("t3") };
        let registered = Registered { conversation: ConversationId::parse("abc").unwrap(), changed: Some(Timestamp::from_millis(7)) };
        assert_eq!(Claude::of(&t, Some(&registered)).changed, Timestamp::from_millis(1_700_000_000_000));
    }

    #[test]
    fn the_badge_follows_the_kind() {
        let working = Agent::Claude(claude(Some(ClaudeState::Working), 5));
        assert_eq!(Agent::Starting.badge(seen(0), Unseen::AsSeen), Badge::Starting);
        assert_eq!(Agent::Exited(Exit { code: Some(1), signal: None }).badge(seen(0), Unseen::AsSeen), Badge::Seen);
        assert_eq!(working.badge(seen(0), Unseen::AsSeen), Badge::Working);
    }

    #[test]
    fn a_program_in_a_session_without_a_claude_gets_a_card() {
        let with_program = |id: &str, session: &str, program: &str| Terminal {
            session: session.into(),
            labels: Labels { by_nerdr: true, ..Labels::default() },
            foreground: Foreground::of(Some(Process { pid: 1, name: program.into() })),
            ..sample(id)
        };
        let shell = with_program("t2", "a", "zsh");
        let vim = with_program("t3", "a", "nvim");
        let none = HashMap::new();
        let out = leftovers(&[shell.clone(), vim.clone()], &none, &HashSet::new());
        assert!(matches!(&out[..], [(id, Agent::Leftover)] if id == "t3"));

        let mut with_card = HashMap::new();
        with_card.insert(TerminalId::from("t1"), Agent::Starting);
        let claude = Terminal { session: "a".into(), ..sample("t1") };
        assert!(leftovers(&[claude, shell, vim.clone()], &with_card, &HashSet::new()).is_empty(), "the session has a card");
        assert!(leftovers(std::slice::from_ref(&vim), &none, &HashSet::from([TerminalId::from("t3")])).is_empty(), "stopped");
        let from_outside = Terminal { labels: Labels::default(), ..vim };
        assert!(leftovers(&[from_outside], &none, &HashSet::new()).is_empty(), "not nerdr's");
    }

    #[test]
    fn exited_with_an_error_stays_as_a_card_and_code_zero_is_cleaned_up() {
        let now = Timestamp::default();
        let with_exit = |code, signal| Terminal { life: Life::Exited(Exit { code, signal }), ..by_nerdr("t1") };
        assert!(matches!(
            Agent::of(&with_exit(Some(127), None), None, false, now),
            Some(Agent::Exited(Exit { code: Some(127), .. }))
        ));
        assert!(Agent::of(&with_exit(None, Some(9)), None, false, now).is_some());
        assert!(Agent::of(&with_exit(Some(0), None), None, false, now).is_none());
        assert!(Agent::of(&with_exit(Some(127), None), None, true, now).is_none(), "stopped by nerdr");
        let from_outside = Terminal { labels: Labels::default(), ..with_exit(Some(1), None) };
        assert!(Agent::of(&from_outside, None, false, now).is_none(), "not nerdr's to clean up");
    }

    #[test]
    fn a_claude_starts_until_it_reports_and_a_terminal_without_claude_is_no_agent() {
        let now = Timestamp::from_millis(1_000);
        let t = Terminal { started: now, ..by_nerdr("t1") };
        assert_eq!(Agent::of(&t, None, false, now), Some(Agent::Starting));
        let reported = Terminal { life: Life::Running(Some(status(State::Working, 900))), ..t.clone() };
        assert!(matches!(Agent::of(&reported, None, false, now), Some(Agent::Claude(_))));
        let shell = Terminal { claude: false, ..t };
        assert_eq!(Agent::of(&shell, None, false, now), None);
    }
}
