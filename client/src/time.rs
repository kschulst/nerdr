//! Points in time from outside the process: the core, the labels and Claude Code.
//! A duration the process measures itself, is an `Instant`.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// Unix milliseconds, as the core and Claude Code write them. The default is the
/// epoch, which is what an unknown time sorts as.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Timestamp(u64);

impl Timestamp {
    pub const MAX: Timestamp = Timestamp(u64::MAX);

    pub const fn from_millis(millis: u64) -> Timestamp {
        Timestamp(millis)
    }

    pub const fn millis(self) -> u64 {
        self.0
    }

    pub fn now() -> Timestamp {
        Timestamp::from_system(SystemTime::now())
    }

    pub fn from_system(time: SystemTime) -> Timestamp {
        Timestamp(time.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64))
    }

    /// Zero when `earlier` is later, as when another clock wrote it.
    pub fn since(self, earlier: Timestamp) -> Duration {
        Duration::from_millis(self.0.saturating_sub(earlier.0))
    }
}

/// Short enough to stand at the end of a line in a card.
pub fn short_age(age: Duration) -> String {
    match age.as_secs() / 60 {
        0 => "<1m".into(),
        m @ 1..60 => format!("{m}m"),
        m @ 60..1440 => format!("{}t", m / 60),
        m => format!("{}d", m / 1440),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_age_in_minutes_hours_and_days() {
        let ms = Duration::from_millis;
        assert_eq!(short_age(ms(59_000)), "<1m");
        assert_eq!(short_age(ms(14 * 60_000)), "14m");
        assert_eq!(short_age(ms(3 * 3_600_000 + 60_000)), "3t");
        assert_eq!(short_age(ms(2 * 86_400_000)), "2d");
    }

    #[test]
    fn since_an_earlier_time() {
        let (a, b) = (Timestamp::from_millis(1_000), Timestamp::from_millis(3_500));
        assert_eq!(b.since(a), Duration::from_millis(2_500));
        assert_eq!(a.since(b), Duration::ZERO);
        assert_eq!(Timestamp::from_system(UNIX_EPOCH + Duration::from_millis(7)), Timestamp::from_millis(7));
    }
}
