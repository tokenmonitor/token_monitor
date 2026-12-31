//! The hourly activity store of Grok's pool, which the poller records into and
//! the Overview reads.

use std::sync::{Arc, Mutex, PoisonError};

use chrono::{DateTime, Utc};
use tokenmon_core::Clock;
use tokenmon_core::storage::{HourlyDeltaActivityStore, TextStore};

use crate::poller::HourlySink;

/// Today's Grok use by hour.
pub struct GrokHourly {
    store: Mutex<HourlyDeltaActivityStore>,
    clock: Arc<dyn Clock>,
}

impl GrokHourly {
    /// The store kept in `text`.
    pub fn open(text: Arc<dyn TextStore>, clock: &Arc<dyn Clock>) -> Self {
        Self {
            store: Mutex::new(HourlyDeltaActivityStore::new(
                text,
                "grok_hourly_today",
                Arc::clone(clock),
            )),
            clock: Arc::clone(clock),
        }
    }

    /// The store's day start and its 24 hourly weights.
    pub fn read(&self) -> (DateTime<Utc>, [f64; 24]) {
        let store = self.store.lock().unwrap_or_else(PoisonError::into_inner);
        (store.day_start(), store.hour_weights())
    }
}

impl HourlySink for GrokHourly {
    fn record(&self, used_percent: f64, at: DateTime<Utc>) {
        self.store
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .record(used_percent, at);
    }

    fn clear(&self) {
        self.store
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear(self.clock.now());
    }
}
