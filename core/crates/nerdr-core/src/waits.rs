use crate::hub::ConnId;
use nerdr_core_protocol::terminal::{State, Status};
use std::time::Instant;

struct Waiter<R> {
    terminal: u64,
    conn: ConnId,
    states: Vec<State>,
    since_input: bool,
    deadline: Option<Instant>,
    reply: R,
}

/// The calls to `terminal.wait` that have not been answered. Generic over the reply so it
/// tests without channels.
pub struct Waits<R> {
    waiting: Vec<Waiter<R>>,
}

impl<R> Default for Waits<R> {
    fn default() -> Self {
        Waits {
            waiting: Vec::new(),
        }
    }
}

pub fn holds(states: &[State], status: Option<&Status>) -> bool {
    status.is_some_and(|s| states.contains(&s.state))
}

impl<R> Waits<R> {
    pub fn add(
        &mut self,
        terminal: u64,
        conn: ConnId,
        states: Vec<State>,
        since_input: bool,
        deadline: Option<Instant>,
        reply: R,
    ) {
        self.waiting.push(Waiter {
            terminal,
            conn,
            states,
            since_input,
            deadline,
            reply,
        });
    }

    /// The waiters on `terminal` that `status` answers, taken out. `after_input` says the
    /// status came after the latest input, which the waiters that asked for `since_input` need.
    pub fn reached(&mut self, terminal: u64, status: Option<&Status>, after_input: bool) -> Vec<R> {
        self.take(|w| {
            w.terminal == terminal && holds(&w.states, status) && (after_input || !w.since_input)
        })
    }

    pub fn take_terminal(&mut self, terminal: u64) -> Vec<R> {
        self.take(|w| w.terminal == terminal)
    }

    pub fn expired(&mut self, now: Instant) -> Vec<(u64, bool, R)> {
        let mut out = Vec::new();
        let mut i = 0;
        while i < self.waiting.len() {
            if self.waiting[i].deadline.is_some_and(|d| d <= now) {
                let w = self.waiting.remove(i);
                out.push((w.terminal, w.since_input, w.reply));
            } else {
                i += 1;
            }
        }
        out
    }

    pub fn next_deadline(&self) -> Option<Instant> {
        self.waiting.iter().filter_map(|w| w.deadline).min()
    }

    pub fn forget(&mut self, conn: ConnId) {
        self.waiting.retain(|w| w.conn != conn);
    }

    fn take(&mut self, mut wanted: impl FnMut(&Waiter<R>) -> bool) -> Vec<R> {
        let mut out = Vec::new();
        let mut i = 0;
        while i < self.waiting.len() {
            if wanted(&self.waiting[i]) {
                out.push(self.waiting.remove(i).reply);
            } else {
                i += 1;
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn status(state: State) -> Status {
        Status {
            state,
            kind: None,
            message: None,
            title: None,
            app: None,
            changed: 0,
        }
    }

    #[test]
    fn a_status_holds_when_it_is_one_of_the_states() {
        let idle = status(State::Idle);
        assert!(holds(&[State::Done, State::Idle], Some(&idle)));
        assert!(!holds(&[State::Done], Some(&idle)));
        assert!(!holds(&[State::Idle], None));
    }

    #[test]
    fn reached_takes_only_the_waiters_the_status_answers() {
        let mut waits = Waits::default();
        waits.add(1, 1, vec![State::Idle], false, None, "idle on 1");
        waits.add(1, 2, vec![State::Done], false, None, "done on 1");
        waits.add(2, 1, vec![State::Idle], false, None, "idle on 2");
        assert_eq!(
            waits.reached(1, Some(&status(State::Idle)), true),
            ["idle on 1"]
        );
        assert!(waits
            .reached(1, Some(&status(State::Idle)), true)
            .is_empty());
        assert_eq!(waits.take_terminal(2), ["idle on 2"]);
        assert_eq!(waits.take_terminal(1), ["done on 1"]);
    }

    #[test]
    fn a_status_from_before_the_input_does_not_answer_since_input() {
        let mut waits = Waits::default();
        waits.add(1, 1, vec![State::Idle], true, None, "since input");
        waits.add(1, 1, vec![State::Idle], false, None, "any");
        let idle = status(State::Idle);
        assert_eq!(waits.reached(1, Some(&idle), false), ["any"]);
        assert_eq!(waits.reached(1, Some(&idle), true), ["since input"]);
    }

    #[test]
    fn expired_takes_what_is_due_and_next_deadline_is_the_earliest() {
        let now = Instant::now();
        let at = |ms| Some(now + Duration::from_millis(ms));
        let mut waits = Waits::default();
        waits.add(1, 1, vec![State::Idle], false, at(300), "late");
        waits.add(2, 1, vec![State::Idle], false, at(100), "early");
        waits.add(3, 1, vec![State::Idle], false, None, "never");
        assert_eq!(waits.next_deadline(), at(100));
        assert_eq!(
            waits.expired(now + Duration::from_millis(100)),
            [(2, false, "early")]
        );
        assert_eq!(waits.next_deadline(), at(300));
        assert_eq!(
            waits.expired(now + Duration::from_secs(9)),
            [(1, false, "late")]
        );
        assert_eq!(waits.next_deadline(), None);
    }

    #[test]
    fn a_closed_connection_is_forgotten() {
        let mut waits = Waits::default();
        waits.add(1, 1, vec![State::Idle], false, None, "gone");
        waits.add(1, 2, vec![State::Idle], false, None, "stays");
        waits.forget(1);
        assert_eq!(waits.take_terminal(1), ["stays"]);
    }
}
