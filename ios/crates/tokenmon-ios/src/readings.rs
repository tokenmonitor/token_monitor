//! The days on which each plan's usage was read. The daily store keeps only
//! growth, so without this a day nobody read looks like an unused one. They
//! follow that store: kept across sign-outs, wiped when another account signs
//! in.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use chrono::{Days, NaiveDate};
use tokenmon_core::storage::{PlatformPermissions, RETENTION_DAYS, write_atomic};
use tokenmon_core::{AuthEvent, AuthEventListener};

use crate::plan::Plan;

const FILE_NAME: &str = "readings.json";

/// The stored days of every plan, by provider id.
type PlanDays = BTreeMap<String, BTreeSet<NaiveDate>>;

pub(crate) struct Readings {
    path: PathBuf,
    plans: Mutex<PlanDays>,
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

    fn plans(&self) -> MutexGuard<'_, PlanDays> {
        self.plans.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn save(&self, plans: &PlanDays) {
        // Dates as `yyyy-mm-dd` strings.
        let written = serde_json::to_vec(plans)
            .map_err(std::io::Error::other)
            .and_then(|json| write_atomic(&self.path, &json, &PlatformPermissions));
        if let Err(e) = written {
            tracing::warn!(error = %e, "the days read were not saved");
        }
    }

    /// Notes that `plan` was read on `day`.
    pub(crate) fn record(&self, plan: Plan, day: NaiveDate) {
        let mut plans = self.plans();
        let days = plans.entry(key(plan)).or_default();
        if days.insert(day) {
            if let Some(oldest) = day.checked_sub_days(Days::new(RETENTION_DAYS.unsigned_abs())) {
                days.retain(|d| *d >= oldest);
            }
            self.save(&plans);
        }
    }

    fn forget(&self, plan: Plan) {
        let mut plans = self.plans();
        if plans.remove(&key(plan)).is_some() {
            self.save(&plans);
        }
    }

    /// Whether `plan` was read on `day`.
    pub(crate) fn was_read(&self, plan: Plan, day: NaiveDate) -> bool {
        self.plans()
            .get(&key(plan))
            .is_some_and(|days| days.contains(&day))
    }
}

fn key(plan: Plan) -> String {
    plan.provider().as_str().to_owned()
}

/// Wipes a plan's days when its session reports another account, the event on
/// which the pollers wipe their daily history.
pub(crate) struct ForgetOnNewAccount {
    pub(crate) readings: Arc<Readings>,
    pub(crate) plan: Plan,
}

impl AuthEventListener for ForgetOnNewAccount {
    fn on_auth_event(&self, event: AuthEvent) {
        if event == AuthEvent::AccountReset {
            self.readings.forget(self.plan);
        }
    }
}
