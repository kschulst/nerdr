use std::time::{Duration, Instant};

const KILL_AFTER: Duration = Duration::from_secs(2);
/// The group's other members are not our children, so nothing tells us when they die.
const POLL: Duration = Duration::from_millis(50);

pub struct Stopping {
    kill_at: Instant,
    killed: bool,
}

#[derive(Debug, PartialEq)]
pub enum Step {
    Wait(Duration),
    Kill,
    Done,
}

impl Stopping {
    pub fn new(now: Instant) -> Stopping {
        Stopping {
            kill_at: now + KILL_AFTER,
            killed: false,
        }
    }

    pub fn step(&mut self, now: Instant, leader_exited: bool, members_alive: bool) -> Step {
        if leader_exited && (self.killed || !members_alive) {
            return Step::Done;
        }
        if !self.killed && now >= self.kill_at {
            self.killed = true;
            return Step::Kill;
        }
        let until_kill = self.kill_at.saturating_duration_since(now);
        Step::Wait(if self.killed {
            POLL
        } else {
            POLL.min(until_kill)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_waits_while_members_live_before_the_deadline() {
        let t = Instant::now();
        let mut s = Stopping::new(t);
        assert_eq!(s.step(t, true, true), Step::Wait(POLL));
        assert_eq!(s.step(t, false, true), Step::Wait(POLL));
    }

    #[test]
    fn it_is_done_when_the_leader_is_gone_and_the_group_is_empty() {
        let t = Instant::now();
        assert_eq!(Stopping::new(t).step(t, true, false), Step::Done);
    }

    #[test]
    fn it_waits_for_the_leader_even_when_the_group_looks_empty() {
        let t = Instant::now();
        assert_eq!(Stopping::new(t).step(t, false, false), Step::Wait(POLL));
    }

    #[test]
    fn it_kills_once_at_the_deadline() {
        let t = Instant::now();
        let mut s = Stopping::new(t);
        let late = t + KILL_AFTER;
        assert_eq!(s.step(late, false, true), Step::Kill);
        assert_eq!(s.step(late, false, true), Step::Wait(POLL));
    }

    #[test]
    fn after_the_kill_it_is_done_as_soon_as_the_leader_is_gone() {
        let t = Instant::now();
        let mut s = Stopping::new(t);
        let late = t + KILL_AFTER;
        assert_eq!(s.step(late, true, true), Step::Kill);
        assert_eq!(s.step(late, true, true), Step::Done);
    }
}
