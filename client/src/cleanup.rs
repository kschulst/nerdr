//! Terminals nerdr has started that have nothing more to show: where Claude ended
//! without an error, and sessions where only shells are left.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use crate::id::{SessionId, TerminalId};
use crate::terminal::{Life, Terminal};

/// How long a session must have had nothing but shells, so a program that has just
/// ended in a tab does not take the session with it.
pub const SHELL_ONLY_FOR: Duration = Duration::from_secs(10);

/// Remembers since when each session has had only shells, so the same value must
/// be kept from call to call.
#[derive(Default)]
pub struct Cleanup {
    shell_only_since: HashMap<SessionId, Instant>,
}

impl Cleanup {
    /// The terminals to stop, sorted.
    pub fn to_stop(&mut self, terminals: &[Terminal], stopped: &HashSet<TerminalId>, now: Instant) -> Vec<TerminalId> {
        let mut shell_only: HashMap<&SessionId, Vec<&TerminalId>> = HashMap::new();
        let mut other: HashSet<&SessionId> = HashSet::new();
        let mut out = Vec::new();
        for t in terminals.iter().filter(|t| t.labels.by_nerdr && !stopped.contains(&t.id)) {
            // One with an error has a card.
            let is_shell = matches!(t.life, Life::Running(_)) && !t.claude && !t.runs_program();
            match is_shell {
                true => shell_only.entry(&t.session).or_default().push(&t.id),
                false if t.exit().is_some_and(|e| e.code == Some(0)) => out.push(t.id.clone()),
                false => {
                    other.insert(&t.session);
                }
            }
        }
        shell_only.retain(|session, _| !other.contains(session));
        self.shell_only_since.retain(|session, _| shell_only.contains_key(session));
        for (session, ids) in shell_only {
            let since = *self.shell_only_since.entry(session.clone()).or_insert(now);
            if now.duration_since(since) >= SHELL_ONLY_FOR {
                out.extend(ids.into_iter().cloned());
            }
        }
        out.sort();
        out
    }
}

#[cfg(test)]
mod tests {
    use nerdr_core_protocol::terminal::{Exit, Process};

    use super::*;
    use crate::terminal::{Foreground, Labels, sample};

    fn t(id: &str, session: &str, foreground: &str) -> Terminal {
        Terminal {
            session: session.into(),
            labels: Labels { by_nerdr: true, ..Labels::default() },
            foreground: Foreground::of(Some(Process { pid: 1, name: foreground.into() })),
            life: Life::Running(None),
            ..sample(id)
        }
    }

    fn claude(id: &str, session: &str) -> Terminal {
        Terminal { claude: true, ..t(id, session, "zsh") }
    }

    fn exited(t: Terminal, code: i32) -> Terminal {
        Terminal { life: Life::Exited(Exit { code: Some(code), signal: None }), ..t }
    }

    fn run(cleanup: &mut Cleanup, terminals: &[Terminal], after: u64, start: Instant) -> Vec<TerminalId> {
        cleanup.to_stop(terminals, &HashSet::new(), start + Duration::from_secs(after))
    }

    #[test]
    fn shells_alone_for_ten_seconds_stop_the_whole_session() {
        let start = Instant::now();
        let mut cleanup = Cleanup::default();
        let shells = [t("t2", "a", "zsh"), t("t3", "a", "-bash")];
        assert!(run(&mut cleanup, &shells, 0, start).is_empty());
        assert!(run(&mut cleanup, &shells, 9, start).is_empty());
        assert_eq!(run(&mut cleanup, &shells, 10, start), ["t2", "t3"]);
    }

    #[test]
    fn a_program_or_a_claude_keeps_the_session_alive_and_resets_the_time() {
        let start = Instant::now();
        let mut cleanup = Cleanup::default();
        let shells = [t("t2", "a", "zsh")];
        run(&mut cleanup, &shells, 0, start);
        let with_program = [t("t2", "a", "zsh"), t("t3", "a", "nvim")];
        assert!(run(&mut cleanup, &with_program, 8, start).is_empty() && cleanup.shell_only_since.is_empty());
        assert!(run(&mut cleanup, &shells, 12, start).is_empty(), "the time starts again");
        let with_claude = [claude("t1", "a"), t("t2", "a", "zsh")];
        assert!(run(&mut cleanup, &with_claude, 40, start).is_empty());
    }

    #[test]
    fn a_session_with_an_error_and_sessions_from_outside_are_left_alone() {
        let start = Instant::now();
        let mut cleanup = Cleanup::default();
        let failed = exited(claude("t1", "a"), 1);
        let ok = exited(claude("t4", "b"), 0);
        let outside = Terminal { labels: Labels::default(), ..t("t9", "c", "zsh") };
        let all = [failed, t("t2", "a", "zsh"), ok, t("t3", "b", "zsh"), outside];
        run(&mut cleanup, &all, 0, start);
        assert_eq!(run(&mut cleanup, &all, 60, start), ["t3", "t4"], "Claude ended without an error, so it and the shell are cleaned up");
    }

    #[test]
    fn a_terminal_that_is_being_stopped_is_left_out() {
        let start = Instant::now();
        let mut cleanup = Cleanup::default();
        let shells = [t("t2", "a", "zsh")];
        let stopped = HashSet::from([TerminalId::from("t2")]);
        assert!(cleanup.to_stop(&shells, &stopped, start + SHELL_ONLY_FOR).is_empty());
    }
}
