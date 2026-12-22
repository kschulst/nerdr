//! The terminals in the core as nerdr sees them, with the labels nerdr has set.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use nerdr_core_protocol::session::Session;
use nerdr_core_protocol::terminal::{self as proto, Exit, LabelParams, Process, Status};

use crate::id::{ConversationId, SessionId, TerminalId};
use crate::time::Timestamp;

/// Nothing else writes these keys, so the parsing and the writing stay together.
const STARTED_BY_NERDR: &str = "nerdr.startet";
const SEEN: &str = "nerdr.sett";
const FOR_CLAUDE: &str = "nerdr.claude";
const DIFF: &str = "nerdr.diff";
const DIFF_PR: &str = "nerdr.diff.pr";
const DIFF_ASKED: &str = "nerdr.diff.bedt";
pub(crate) const PARENT: &str = "nerdr.forelder";
/// The conversation a Claude runs, so it can continue after a restart.
const CONVERSATION: &str = "nerdr.samtale";
const NAMED: &str = "nerdr.navngitt";

const CLAUDE_CODE: &str = "claude-code";

/// A Claude that has not reported a status by then, likely never will, like an
/// older Claude Code. Then it is a Claude without a state.
const STARTING_AT_MOST: Duration = Duration::from_secs(60);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Terminal {
    pub id: TerminalId,
    /// What groups by session, uses this, for the name can change.
    pub session: SessionId,
    pub session_name: String,
    pub title: String,
    pub folder: PathBuf,
    pub cols: u16,
    pub rows: u16,
    pub started: Timestamp,
    /// The terminal's own process. Claude Code writes the registry on its own,
    /// which is the foreground's, so see `claude_pid`.
    pub pid: u32,
    pub foreground: Foreground,
    pub life: Life,
    /// The label, or Claude Code reported a status. Kept apart from `life`
    /// because the core keeps a `done` status after the program has exited.
    pub claude: bool,
    pub labels: Labels,
}

/// A status only means something while the program runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Life {
    Running(Option<Status>),
    Exited(Exit),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Foreground {
    /// A terminal that has just started, is taken to have its shell there, so
    /// it does not look like it runs something.
    Unknown,
    /// A login shell has a `-` in front, like `-zsh`.
    Shell(Process),
    Program(Process),
}

const SHELLS: [&str; 10] = ["sh", "bash", "zsh", "fish", "dash", "ksh", "tcsh", "csh", "nu", "elvish"];

impl Foreground {
    pub fn of(process: Option<Process>) -> Foreground {
        match process {
            Some(p) if p.name.is_empty() => Foreground::Unknown,
            Some(p) if SHELLS.contains(&p.name.trim_start_matches('-')) => Foreground::Shell(p),
            Some(p) => Foreground::Program(p),
            None => Foreground::Unknown,
        }
    }

    pub fn process(&self) -> Option<&Process> {
        match self {
            Foreground::Unknown => None,
            Foreground::Shell(p) | Foreground::Program(p) => Some(p),
        }
    }
}

/// What nerdr has written on a terminal in the core.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Labels {
    /// So nerdr may clean it up.
    pub by_nerdr: bool,
    /// Started for a Claude, also before it has reported a status.
    pub for_claude: bool,
    /// When you were last inside it.
    pub seen: Option<Timestamp>,
    /// The terminal that ran `nerdr ny`, so the Claudes another Claude starts,
    /// can be shown together.
    pub parent: Option<TerminalId>,
    pub diff: Option<DiffRequest>,
    pub conversation: Option<ConversationId>,
    /// Someone gave the session its name, so it goes before the title Claude Code sets.
    pub named: bool,
}

/// What `nerdr diff` last asked the app to show in the terminal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffRequest {
    pub folder: PathBuf,
    /// A PR in the local repo in `folder`.
    pub pr: Option<String>,
    /// So asking for the same source twice shows it again.
    pub asked: Timestamp,
}

impl Labels {
    pub fn parse(labels: &BTreeMap<String, String>) -> Labels {
        Labels {
            by_nerdr: labels.contains_key(STARTED_BY_NERDR),
            for_claude: labels.contains_key(FOR_CLAUDE),
            seen: labels.get(SEEN).and_then(|s| s.parse().ok()).map(Timestamp::from_millis),
            parent: labels.get(PARENT).filter(|p| !p.is_empty()).map(|p| TerminalId::from(p.as_str())),
            diff: labels.get(DIFF).map(|folder| DiffRequest {
                folder: PathBuf::from(folder),
                pr: labels.get(DIFF_PR).cloned(),
                asked: Timestamp::from_millis(labels.get(DIFF_ASKED).and_then(|s| s.parse().ok()).unwrap_or(0)),
            }),
            conversation: labels.get(CONVERSATION).and_then(|c| ConversationId::parse(c)),
            named: labels.contains_key(NAMED),
        }
    }

    /// For `terminal.start` with a Claude.
    pub fn for_claude_start(parent: Option<&TerminalId>, named: bool) -> BTreeMap<String, String> {
        let mut labels = Labels::for_shell_start();
        labels.insert(FOR_CLAUDE.into(), "1".into());
        if named {
            labels.insert(NAMED.into(), "1".into());
        }
        if let Some(parent) = parent {
            labels.insert(PARENT.into(), parent.to_string());
        }
        labels
    }

    /// For `terminal.start` with a tab that has only a shell.
    pub fn for_shell_start() -> BTreeMap<String, String> {
        BTreeMap::from([(STARTED_BY_NERDR.into(), "1".into())])
    }
}

/// For `terminal.label`: you were inside the terminal at `at`.
pub fn mark_seen(id: &TerminalId, at: Timestamp) -> LabelParams {
    LabelParams { id: id.to_string(), set: BTreeMap::from([(SEEN.into(), at.millis().to_string())]), remove: Vec::new() }
}

/// For `terminal.label`: someone gave the session the terminal is in, its name.
pub fn mark_named(id: &TerminalId) -> LabelParams {
    LabelParams { id: id.to_string(), set: BTreeMap::from([(NAMED.into(), "1".into())]), remove: Vec::new() }
}

/// For `terminal.label`: the conversation the terminal runs, or none.
pub fn mark_conversation(id: &TerminalId, conversation: Option<&ConversationId>) -> LabelParams {
    let (set, remove) = match conversation {
        Some(c) => (BTreeMap::from([(CONVERSATION.into(), c.to_string())]), Vec::new()),
        None => (BTreeMap::new(), vec![CONVERSATION.into()]),
    };
    LabelParams { id: id.to_string(), set, remove }
}

/// For `terminal.label`: show the diff of `folder`, or of `pr` in it.
pub fn ask_diff(id: &TerminalId, folder: &Path, pr: Option<&str>, at: Timestamp) -> LabelParams {
    let mut set = BTreeMap::from([(DIFF.into(), folder.display().to_string()), (DIFF_ASKED.into(), at.millis().to_string())]);
    let mut remove = Vec::new();
    match pr {
        Some(pr) => {
            set.insert(DIFF_PR.into(), pr.to_string());
        }
        None => remove.push(DIFF_PR.into()),
    }
    LabelParams { id: id.to_string(), set, remove }
}

/// The core counts «1 shell still running» after «2 shells still running» as a new status,
/// but the Claude has said nothing new, so a card you have read must not turn unread.
fn keep_background_since(old: Option<&Status>, new: &mut Option<Status>) {
    if let (Some(old), Some(new)) = (old, new.as_mut())
        && crate::agent::in_background(old)
        && crate::agent::in_background(new)
    {
        new.changed = old.changed;
    }
}

fn reports_claude_code(status: Option<&Status>) -> bool {
    status.and_then(|s| s.app.as_deref()) == Some(CLAUDE_CODE)
}

impl Terminal {
    pub fn from_core(t: &proto::Terminal, sessions: &[Session]) -> Terminal {
        let labels = Labels::parse(&t.labels);
        let session = SessionId::from(if t.session.is_empty() { t.id.as_str() } else { t.session.as_str() });
        Terminal {
            id: TerminalId::from(t.id.as_str()),
            session_name: sessions.iter().find(|s| session == s.id.as_str()).map_or_else(|| session.to_string(), |s| s.name.clone()),
            session,
            title: t.title.clone(),
            folder: PathBuf::from(&t.cwd),
            cols: t.cols,
            rows: t.rows,
            started: Timestamp::from_millis(t.started),
            pid: t.pid,
            foreground: Foreground::of(t.foreground.clone()),
            claude: labels.for_claude || reports_claude_code(t.status.as_ref()),
            life: match &t.exit {
                Some(exit) => Life::Exited(exit.clone()),
                None => Life::Running(t.status.clone()),
            },
            labels,
        }
    }

    pub fn status(&self) -> Option<&Status> {
        match &self.life {
            Life::Running(status) => status.as_ref(),
            Life::Exited(_) => None,
        }
    }

    pub fn exit(&self) -> Option<&Exit> {
        match &self.life {
            Life::Running(_) => None,
            Life::Exited(exit) => Some(exit),
        }
    }

    /// Ignored after the program has exited, since the core sends none then.
    pub fn set_status(&mut self, mut status: Option<Status>) {
        if let Life::Running(old) = &mut self.life {
            self.claude = self.labels.for_claude || reports_claude_code(status.as_ref());
            keep_background_since(old.as_ref(), &mut status);
            *old = status;
        }
    }

    /// The status as it was before the core sent this terminal again.
    pub fn keep_since(&mut self, before: &Terminal) {
        if let Life::Running(status) = &mut self.life {
            keep_background_since(before.status(), status);
        }
    }

    pub fn set_labels(&mut self, labels: Labels) {
        let reported = match &self.life {
            Life::Running(status) => reports_claude_code(status.as_ref()),
            Life::Exited(_) => self.claude,
        };
        self.claude = labels.for_claude || reported;
        self.labels = labels;
    }

    /// The pid Claude Code writes its registry file on.
    pub fn claude_pid(&self) -> u32 {
        self.foreground.process().map_or(self.pid, |p| p.pid)
    }

    pub fn runs_program(&self) -> bool {
        matches!(self.life, Life::Running(_)) && matches!(self.foreground, Foreground::Program(_))
    }

    /// A Claude nerdr has started that has not reported a status yet.
    pub fn is_starting(&self, now: Timestamp) -> bool {
        self.claude
            && self.labels.by_nerdr
            && matches!(self.life, Life::Running(None))
            && now.since(self.started) < STARTING_AT_MOST
    }

    /// A Claude is called «claude» also while the shell it was started from is
    /// in the foreground.
    pub fn tab_name(&self) -> &str {
        match self.foreground.process() {
            _ if self.claude => "claude",
            None => "terminal",
            Some(p) => p.name.trim_start_matches('-'),
        }
    }

    /// What Claude Code writes in the title after the sign that shows whether it
    /// works (`✳ Fiks testene`). Without such a sign, something else set the
    /// title, like the host name.
    pub fn task(&self) -> Option<&str> {
        let mut chars = self.title.chars();
        let first = chars.next()?;
        let rest = chars.as_str().strip_prefix(' ')?.trim();
        (!first.is_alphanumeric() && !rest.is_empty()).then_some(rest)
    }
}

/// A Claude nerdr has just started, without a status, in a session of its own.
#[cfg(test)]
pub(crate) fn sample(id: &str) -> Terminal {
    Terminal {
        id: id.into(),
        session: format!("s{}", id.trim_start_matches('t')).into(),
        session_name: String::new(),
        title: String::new(),
        folder: PathBuf::from(format!("/finnes/ikke/{id}")),
        cols: 80,
        rows: 24,
        started: Timestamp::default(),
        pid: 0,
        foreground: Foreground::Unknown,
        life: Life::Running(None),
        claude: false,
        labels: Labels::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proto::State;

    fn core_terminal(labels: &[(&str, &str)]) -> proto::Terminal {
        proto::Terminal {
            id: "t3".into(),
            session: "s2".into(),
            command: vec!["claude".into()],
            cwd: "/a/nerdr".into(),
            start_cwd: "/a".into(),
            pid: 10,
            cols: 80,
            rows: 24,
            labels: labels.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
            started: 0,
            exit: None,
            title: "✳ Fiks testene".into(),
            foreground: None,
            status: None,
        }
    }

    fn without_sessions(t: &proto::Terminal) -> Terminal {
        Terminal::from_core(t, &[])
    }

    fn status(state: State, app: Option<&str>) -> Status {
        Status { state, kind: None, message: None, title: None, app: app.map(String::from), changed: 0 }
    }

    #[test]
    fn without_labels_the_terminal_is_not_from_nerdr() {
        let t = without_sessions(&core_terminal(&[]));
        assert!(!t.labels.by_nerdr && !t.claude);
        assert_eq!((t.labels.seen, t.claude_pid(), &t.foreground), (None, 10, &Foreground::Unknown));
        assert_eq!(t.folder, PathBuf::from("/a/nerdr"));
    }

    #[test]
    fn the_session_is_the_id_and_the_name_comes_from_the_sessions() {
        let sessions = [Session { id: "s2".into(), name: "nerdr-2".into() }];
        let t = Terminal::from_core(&core_terminal(&[]), &sessions);
        assert_eq!((t.session.as_str(), t.session_name.as_str()), ("s2", "nerdr-2"));
        let unknown = without_sessions(&core_terminal(&[]));
        assert_eq!(unknown.session_name, "s2");
        let no_session = without_sessions(&proto::Terminal { session: String::new(), ..core_terminal(&[]) });
        assert_eq!(no_session.session, "t3");
    }

    #[test]
    fn the_labels_give_started_seen_and_claude() {
        let t = without_sessions(&core_terminal(&[(STARTED_BY_NERDR, "1"), (SEEN, "1234"), (FOR_CLAUDE, "1")]));
        assert_eq!(t.labels.seen, Some(Timestamp::from_millis(1234)));
        assert!(t.labels.by_nerdr && t.claude);
        assert_eq!(without_sessions(&core_terminal(&[(SEEN, "ikke et tall")])).labels.seen, None);
        assert_eq!(without_sessions(&core_terminal(&[(PARENT, "t3")])).labels.parent, Some(TerminalId::from("t3")));
        assert_eq!(without_sessions(&core_terminal(&[(PARENT, "")])).labels.parent, None);
    }

    #[test]
    fn the_labels_nerdr_writes_are_the_ones_it_reads() {
        let id = TerminalId::from("t3");
        let parent = TerminalId::from("t1");
        let started = Labels::parse(&Labels::for_claude_start(Some(&parent), false));
        assert!(started.by_nerdr && started.for_claude);
        assert_eq!(started.parent, Some(parent));
        let shell = Labels::parse(&Labels::for_shell_start());
        assert!(shell.by_nerdr && !shell.for_claude);

        assert_eq!(Labels::parse(&mark_seen(&id, Timestamp::from_millis(5)).set).seen, Some(Timestamp::from_millis(5)));
        let diff = ask_diff(&id, Path::new("/a/nerdr"), Some("https://github.com/o/r/pull/1"), Timestamp::from_millis(9));
        assert_eq!(
            Labels::parse(&diff.set).diff,
            Some(DiffRequest {
                folder: "/a/nerdr".into(),
                pr: Some("https://github.com/o/r/pull/1".into()),
                asked: Timestamp::from_millis(9)
            })
        );
        assert_eq!(ask_diff(&id, Path::new("/a"), None, Timestamp::from_millis(9)).remove, [DIFF_PR]);
    }

    #[test]
    fn a_claude_that_never_reports_a_status_does_not_start_forever() {
        let now = Timestamp::from_millis(1_700_000_000_000);
        let started_at = |started: Timestamp| {
            without_sessions(&proto::Terminal {
                started: started.millis(),
                ..core_terminal(&[(STARTED_BY_NERDR, "1"), (FOR_CLAUDE, "1")])
            })
        };
        assert!(started_at(now).is_starting(now));
        let a_minute_ago = Timestamp::from_millis(now.millis() - STARTING_AT_MOST.as_millis() as u64);
        assert!(!started_at(a_minute_ago).is_starting(now));
    }

    #[test]
    fn claude_code_in_the_status_is_enough_to_be_claude() {
        let mut k = core_terminal(&[]);
        k.status = Some(status(State::Idle, Some("claude-code")));
        assert!(without_sessions(&k).claude);
        k.status = Some(status(State::Idle, Some("annet")));
        assert!(!without_sessions(&k).claude);
    }

    #[test]
    fn an_exited_claude_from_outside_is_still_claude() {
        let mut k = core_terminal(&[]);
        k.status = Some(status(State::Done, Some("claude-code")));
        k.exit = Some(Exit { code: Some(0), signal: None });
        let mut t = without_sessions(&k);
        assert!(t.claude && t.status().is_none());
        t.set_labels(Labels::parse(&Labels::for_shell_start()));
        assert!(t.claude, "the labels do not undo what Claude Code reported");
    }

    #[test]
    fn a_status_from_claude_code_and_a_cleared_one_change_claude() {
        let mut t = without_sessions(&core_terminal(&[]));
        t.set_status(Some(status(State::Working, Some("claude-code"))));
        assert!(t.claude && t.status().is_some());
        t.set_status(None);
        assert!(!t.claude && t.status().is_none());
        t.set_labels(Labels::parse(&Labels::for_claude_start(None, false)));
        assert!(t.claude);
    }

    #[test]
    fn the_task_is_the_title_after_the_sign_claude_puts_first() {
        let with = |title: &str| without_sessions(&proto::Terminal { title: title.into(), ..core_terminal(&[]) });
        assert_eq!(with("✳ Fiks testene").task(), Some("Fiks testene"));
        assert_eq!(with("⠐ Fiks testene").task(), Some("Fiks testene"));
        assert_eq!(with("min-maskin.local").task(), None);
        assert_eq!(with("").task(), None);
    }

    /// An empty `foreground` is a terminal without a known foreground process.
    fn with_foreground(foreground: &str, labels: &[(&str, &str)]) -> Terminal {
        let mut k = core_terminal(labels);
        k.foreground = (!foreground.is_empty()).then(|| Process { pid: 1, name: foreground.into() });
        without_sessions(&k)
    }

    #[test]
    fn a_shell_also_when_it_is_a_login_shell() {
        let shell = |name: &str| matches!(with_foreground(name, &[]).foreground, Foreground::Shell(_));
        assert!(shell("zsh") && shell("-zsh"));
        assert!(!shell("nvim") && !shell("claude"));
    }

    #[test]
    fn the_tab_of_a_claude_is_called_claude_also_when_the_shell_is_in_front() {
        let with = with_foreground;
        assert_eq!(with("zsh", &[(FOR_CLAUDE, "1")]).tab_name(), "claude");
        assert_eq!(with("-zsh", &[]).tab_name(), "zsh");
        assert_eq!(with("nvim", &[]).tab_name(), "nvim");
        assert_eq!(with("", &[]).tab_name(), "terminal");
    }

    #[test]
    fn a_program_runs_only_when_the_foreground_is_known_and_not_a_shell() {
        let with = |foreground: &str| with_foreground(foreground, &[]);
        assert!(with("nvim").runs_program());
        assert!(!with("-zsh").runs_program() && !with("").runs_program());
        let mut exited = with("nvim");
        exited.life = Life::Exited(Exit { code: Some(0), signal: None });
        assert!(!exited.runs_program());
    }

    #[test]
    fn the_registry_pid_is_the_foreground_when_the_core_knows_it() {
        assert_eq!(with_foreground("claude", &[]).claude_pid(), 1);
        assert_eq!(with_foreground("", &[]).claude_pid(), 10);
    }
}
