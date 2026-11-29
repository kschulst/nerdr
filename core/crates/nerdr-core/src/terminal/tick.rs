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
    /// When the last screen was done, not begun: a screen that takes longer than a frame to
    /// make would otherwise leave time for only one read of output before the next.
    made: Option<Instant>,
    dirty: bool,
}

impl Ticker {
    /// Output, a resize or a new display: the screen may differ from the one sent last.
    pub fn touch(&mut self) {
        self.dirty = true;
    }

    /// After `Now` the caller makes the screen and then calls `made`.
    pub fn due(&mut self, now: Instant) -> Tick {
        if !self.dirty {
            return Tick::Idle;
        }
        match self.made.map(|made| now.saturating_duration_since(made)) {
            Some(since) if since < FRAME => Tick::Wait(FRAME - since),
            _ => {
                self.dirty = false;
                Tick::Now
            }
        }
    }

    pub fn made(&mut self, now: Instant) {
        self.made = Some(now);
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
        t.made(start);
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
        t.made(start);
        assert_eq!(t.due(start + Duration::from_secs(1)), Tick::Idle);
    }

    #[test]
    fn a_frame_counts_from_when_the_screen_was_made() {
        let mut t = Ticker::default();
        let start = Instant::now();
        let slow = start + 2 * FRAME;
        t.touch();
        assert_eq!(t.due(start), Tick::Now);
        t.made(slow);
        t.touch();
        assert_eq!(t.due(slow), Tick::Wait(FRAME));
        assert_eq!(t.due(slow + FRAME), Tick::Now);
    }
}
