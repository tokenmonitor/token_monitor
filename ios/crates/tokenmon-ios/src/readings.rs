//! The days on which each plan's usage was read. The daily store keeps only
//! growth, so without this a day nobody read looks like an unused one.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use chrono::{Days, NaiveDate};
use serde::{Deserialize, Serialize};
use tokenmon_core::storage::{PlatformPermissions, RETENTION_DAYS, write_atomic};

use crate::plan::Plan;

const FILE_NAME: &str = "readings.json";

/// One account's days.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Days_ {
    /// The account they belong to, when the provider names it.
    account: Option<String>,
    days: BTreeSet<NaiveDate>,
}

/// The stored days of every plan, by provider id.
pub(crate) struct Readings {
    path: PathBuf,
    plans: Mutex<BTreeMap<String, Days_>>,
}

impl Readings {
    /// The days kept in `dir`; none when there is no readable file.
    pub(crate) fn open(dir: &Path) -> Self {
        let path = dir.join(FILE_NAME);
        let plans = std::fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        Self {
            path,
            plans: Mutex::new(plans),
        }
    }

    fn plans(&self) -> MutexGuard<'_, BTreeMap<String, Days_>> {
        self.plans.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn save(&self, plans: &BTreeMap<String, Days_>) {
        let written = serde_json::to_vec(plans)
            .map_err(std::io::Error::other)
            .and_then(|json| write_atomic(&self.path, &json, &PlatformPermissions));
        if let Err(e) = written {
            tracing::warn!(error = %e, "the days read were not saved");
        }
    }

    /// Notes that `plan` was read on `day`. Another account starts over.
    pub(crate) fn record(&self, plan: Plan, account: Option<&str>, day: NaiveDate) {
        let mut plans = self.plans();
        let entry = plans.entry(key(plan)).or_default();
        let other = entry.account.as_deref() != account;
        if other {
            entry.days.clear();
            entry.account = account.map(str::to_owned);
        }
        if entry.days.insert(day) || other {
            if let Some(oldest) = day.checked_sub_days(Days::new(RETENTION_DAYS.unsigned_abs())) {
                entry.days.retain(|d| *d >= oldest);
            }
            self.save(&plans);
        }
    }

    /// Forgets the plan's days.
    pub(crate) fn forget(&self, plan: Plan) {
        let mut plans = self.plans();
        if plans.remove(&key(plan)).is_some() {
            self.save(&plans);
        }
    }

    /// Whether `plan` was read on `day`.
    pub(crate) fn was_read(&self, plan: Plan, day: NaiveDate) -> bool {
        self.plans()
            .get(&key(plan))
            .is_some_and(|entry| entry.days.contains(&day))
    }
}

fn key(plan: Plan) -> String {
    plan.provider().as_str().to_owned()
}
