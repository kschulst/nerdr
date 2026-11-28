use std::time::{Duration, Instant};

/// Changes are sent at most once per frame.
pub const FRAME: Duration = Duration::from_millis(16);

#[derive(Debug, PartialEq, Eq)]
pub enum Tick {
    /// Make the screen now.
    Now,
    /// Something changed inside the current frame; ask again after this long.
    Wait(Duration),
    Idle,
}

#[derive(Default)]
pub struct Ticker {
    last: Option<Instant>,
    dirty: bool,
}

impl Ticker {
    /// Output, a resize or a new display: the screen may differ from the one sent last.
    pub fn touch(&mut self) {
        self.dirty = true;
    }

    /// `Now` counts as sent, so the caller must make the screen when it gets it.
    pub fn due(&mut self, now: Instant) -> Tick {
        if !self.dirty {
            return Tick::Idle;
        }
        match self.last.map(|last| now.saturating_duration_since(last)) {
            Some(since) if since < FRAME => Tick::Wait(FRAME - since),
            _ => {
                self.last = Some(now);
                self.dirty = false;
                Tick::Now
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_after_a_quiet_period_is_sent_now() {
        let mut t = Ticker::default();
        let start = Instant::now();
        t.touch();
        assert_eq!(t.due(start), Tick::Now);
        t.touch();
        assert_eq!(t.due(start + Duration::from_secs(1)), Tick::Now);
    }

    #[test]
    fn changes_within_a_frame_wait_for_the_rest_of_it() {
        let mut t = Ticker::default();
        let start = Instant::now();
        t.touch();
        t.due(start);
        t.touch();
        t.touch();
        assert_eq!(
            t.due(start + Duration::from_millis(5)),
            Tick::Wait(Duration::from_millis(11))
        );
        assert_eq!(t.due(start + FRAME), Tick::Now);
    }

    #[test]
    fn nothing_changed_is_idle() {
        let mut t = Ticker::default();
        let start = Instant::now();
        assert_eq!(t.due(start), Tick::Idle);
        t.touch();
        t.due(start);
        assert_eq!(t.due(start + Duration::from_secs(1)), Tick::Idle);
    }
}
