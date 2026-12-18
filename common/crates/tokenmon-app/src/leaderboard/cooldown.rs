//! Rate limit for the panel's "send leaderboard report" button.
//!
//! A press starts a send and locks the button for [`REPORT_COOLDOWN`],
//! whatever the outcome. The shell shows the remaining time on hover.

use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How long the panel button stays unavailable after a press.
pub const REPORT_COOLDOWN: Duration = Duration::from_mins(5);

/// When the panel button last started a send.
#[derive(Debug, Default)]
pub struct Cooldown {
    last: Mutex<Option<Instant>>,
}

impl Cooldown {
    /// Time left before [`try_start`](Self::try_start) succeeds again; zero
    /// when the button is available.
    ///
    /// ```
    /// use std::time::{Duration, Instant};
    /// use tokenmon_app::leaderboard::cooldown::{Cooldown, REPORT_COOLDOWN};
    /// let (c, t) = (Cooldown::default(), Instant::now());
    /// assert_eq!(c.remaining(t), Duration::ZERO);
    /// assert!(c.try_start(t));
    /// assert_eq!(c.remaining(t), REPORT_COOLDOWN);
    /// ```
    pub fn remaining(&self, now: Instant) -> Duration {
        self.last
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .map_or(Duration::ZERO, |at| {
                REPORT_COOLDOWN.saturating_sub(now.saturating_duration_since(at))
            })
    }

    /// Whole seconds left, rounded up so the label never reads 0 while the
    /// button is still locked.
    pub fn remaining_secs(&self, now: Instant) -> u64 {
        let left = self.remaining(now);
        left.as_secs() + u64::from(left.subsec_nanos() > 0)
    }

    /// Records a press at `now` and returns true, or returns false while the
    /// previous press is still cooling down.
    pub fn try_start(&self, now: Instant) -> bool {
        let mut last = self
            .last
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if last.is_some_and(|at| now.saturating_duration_since(at) < REPORT_COOLDOWN) {
            return false;
        }
        *last = Some(now);
        true
    }
}
