//! Grok's use as counted from one reading to the next.
//!
//! The provider's history keeps one reading a day, so it cannot say what the
//! first day used. This counts that day as Claude's and `ChatGPT`'s days are
//! counted.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use chrono::{DateTime, Utc};
use tokenmon_core::Clock;
use tokenmon_core::storage::{DailyQuotaDeltaStore, TextStore};
use tokenmon_provider_grok::hourly::GrokHourly;
use tokenmon_provider_grok::poller::HourlySink;

/// The days of a Grok period.
const PERIOD_DAYS: i64 = 7;

/// Takes each good reading for both of Grok's counts: by hour and by day.
pub struct GrokDays {
    hourly: Arc<GrokHourly>,
    daily: Mutex<DailyQuotaDeltaStore>,
}

impl GrokDays {
    /// The counts kept in `text`, beside the hourly ones of `hourly`.
    #[must_use]
    pub fn open(hourly: Arc<GrokHourly>, text: Arc<dyn TextStore>, clock: Arc<dyn Clock>) -> Self {
        Self {
            hourly,
            daily: Mutex::new(DailyQuotaDeltaStore::new(text, "grok_daily_usage", clock)),
        }
    }

    fn daily(&self) -> MutexGuard<'_, DailyQuotaDeltaStore> {
        self.daily.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The share of the pool used on each day, keyed by local midnight.
    #[must_use]
    pub fn spent_by_day(&self) -> BTreeMap<DateTime<Utc>, f64> {
        self.daily().spent_by_day()
    }
}

impl HourlySink for GrokDays {
    fn record(&self, used_percent: f64, at: DateTime<Utc>) {
        self.hourly.record(used_percent, at);
        self.daily().record(used_percent, at, None, PERIOD_DAYS);
    }

    fn clear(&self) {
        self.hourly.clear();
        self.daily().clear();
    }
}
