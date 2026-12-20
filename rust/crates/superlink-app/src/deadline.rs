//! An Instant can pause during suspend. Wall time may shorten a timeout after
//! a forward clock adjustment, but must never extend an existing deadline.
use std::time::{Duration, Instant, SystemTime};

#[derive(Clone, Copy)]
pub(crate) struct Deadline {
    start: Instant,
    wall: SystemTime,
    budget: Duration,
}

impl Deadline {
    pub(crate) fn seconds(seconds: u32) -> Self {
        Self {
            start: Instant::now(),
            wall: SystemTime::now(),
            budget: Duration::from_secs(seconds.into()),
        }
    }

    pub(crate) fn remaining(&self) -> Duration {
        let elapsed = self
            .start
            .elapsed()
            .max(self.wall.elapsed().unwrap_or_default());
        self.budget.saturating_sub(elapsed)
    }

    pub(crate) fn expired(&self) -> bool {
        self.remaining().is_zero()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn suspend_and_backward_clock_changes_do_not_extend_the_lease() {
        let mut deadline = Deadline::seconds(180);
        assert!(!deadline.expired());
        deadline.wall -= Duration::from_secs(181);
        assert!(deadline.expired());
        deadline.wall = SystemTime::now() + Duration::from_secs(180);
        deadline.start -= Duration::from_secs(181);
        assert!(deadline.expired());
    }
}
