//! What the phone read of each plan, kept so that a Mac's history can be
//! continued with it.
//!
//! A plan's log belongs to one sign-in: signing in or out empties it, so one
//! account's readings never continue another's history.

use std::collections::BTreeMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use chrono::{DateTime, TimeDelta, Timelike as _, Utc};
use serde::{Deserialize, Serialize};
use tokenmon_core::history_sync::{Reading, SignInMark};
use tokenmon_core::storage::{PlatformPermissions, day_key, write_atomic};
use tokenmon_core::{AuthEvent, AuthEventListener, Clock};
use tokenmon_provider_claude::ClaudeSnapshot;
use tokenmon_provider_grok::models::WeeklyUsageSnapshot;

use crate::plan::Plan;

const FILE_NAME: &str = "reading_log.json";
/// How long a reading is kept.
pub const LOG_DAYS: i64 = 40;
/// The most readings kept of one plan; the oldest go first.
pub const MAX_READINGS: usize = 2_000;

/// The readings of one sign-in to a plan.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderLog {
    /// The mark of the sign-in they were made with.
    pub sign_in: SignInMark,
    /// In the order they were made.
    pub readings: Vec<Reading>,
}

/// Which sign-in a reading is being made with, taken before it is made. A
/// reading whose sign-in has ended meanwhile is not logged.
#[derive(Debug, Clone, Copy)]
pub struct Ticket {
    plan: Plan,
    sign_in: u64,
}

#[derive(Default)]
struct State {
    /// By provider id.
    plans: BTreeMap<String, ProviderLog>,
    /// How many sign-ins of each plan have ended since the app started.
    ended: BTreeMap<String, u64>,
}

/// Every plan's log, saved at each change.
pub struct ReadingLog {
    path: PathBuf,
    clock: Arc<dyn Clock>,
    state: Mutex<State>,
}

impl ReadingLog {
    /// The log kept in `dir`; empty when there is no readable file.
    #[must_use]
    pub fn open(dir: &Path, clock: Arc<dyn Clock>) -> Self {
        let path = dir.join(FILE_NAME);
        let plans = std::fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        Self {
            path,
            clock,
            state: Mutex::new(State {
                plans,
                ended: BTreeMap::new(),
            }),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn save(&self, plans: &BTreeMap<String, ProviderLog>) {
        let written = serde_json::to_vec(plans)
            .map_err(std::io::Error::other)
            .and_then(|json| write_atomic(&self.path, &json, &PlatformPermissions));
        if let Err(e) = written {
            tracing::warn!(error = %e, "the reading log was not saved");
        }
    }

    /// The log of `plan`, `None` when nothing has been read since its sign-in.
    #[must_use]
    pub fn of(&self, plan: Plan) -> Option<ProviderLog> {
        self.state().plans.get(&key(plan)).cloned()
    }

    /// Stands for the sign-in `plan` has now.
    #[must_use]
    pub fn ticket(&self, plan: Plan) -> Ticket {
        let sign_in = self.state().ended.get(&key(plan)).copied();
        Ticket {
            plan,
            sign_in: sign_in.unwrap_or(0),
        }
    }

    /// Ends the log of `plan`'s sign-in.
    pub fn forget(&self, plan: Plan) {
        let mut state = self.state();
        *state.ended.entry(key(plan)).or_default() += 1;
        if state.plans.remove(&key(plan)).is_some() {
            self.save(&state.plans);
        }
    }

    /// Logs `reading`, unless `ticket`'s sign-in has ended. A reading that says
    /// what the last one of the same hour said adds nothing and is left out, as
    /// is one with a figure that is not a count.
    pub fn record(&self, ticket: Ticket, reading: Reading) {
        let counts = |x: f64| x.is_finite() && x >= 0.0;
        if !counts(reading.day_percent) || !reading.hour_percent.is_none_or(counts) {
            return;
        }
        let key = key(ticket.plan);
        let mut state = self.state();
        if state.ended.get(&key).copied().unwrap_or(0) != ticket.sign_in {
            return;
        }
        let log = match state.plans.entry(key) {
            std::collections::btree_map::Entry::Occupied(log) => log.into_mut(),
            std::collections::btree_map::Entry::Vacant(slot) => {
                let Ok(sign_in) = SignInMark::generate() else {
                    tracing::warn!("no random bytes for a sign-in mark");
                    return;
                };
                slot.insert(ProviderLog {
                    sign_in,
                    readings: Vec::new(),
                })
            }
        };
        if log
            .readings
            .last()
            .is_some_and(|l| self.repeats(l, &reading))
        {
            return;
        }
        let oldest = reading.at - TimeDelta::days(LOG_DAYS);
        log.readings.push(reading);
        log.readings.retain(|r| r.at >= oldest);
        let over = log.readings.len().saturating_sub(MAX_READINGS);
        log.readings.drain(..over);
        self.save(&state.plans);
    }

    /// Whether `next` adds nothing to `last`: the same figures in the same hour
    /// of the phone's clock.
    fn repeats(&self, last: &Reading, next: &Reading) -> bool {
        let hour = |at: DateTime<Utc>| {
            let local = at.with_timezone(&self.clock.local_offset_at(at));
            (day_key(self.clock.as_ref(), at), local.hour())
        };
        *last
            == Reading {
                at: last.at,
                ..*next
            }
            && hour(last.at) == hour(next.at)
    }

    /// Runs `refresh` for `plan` and logs what `read` then holds, if the
    /// refresh is what read it.
    pub(crate) async fn during(
        &self,
        plan: Plan,
        refresh: impl Future<Output = ()>,
        read: impl FnOnce() -> Option<Reading>,
    ) {
        let ticket = self.ticket(plan);
        let started = self.clock.now();
        refresh.await;
        // A refresh that failed leaves the figures of an earlier one, which may
        // be another account's.
        if let Some(reading) = read().filter(|r| r.at >= started) {
            self.record(ticket, reading);
        }
    }
}

fn key(plan: Plan) -> String {
    plan.provider().as_str().to_owned()
}

/// Claude's figures as the Mac counts them: days from the week, hours from the
/// five hours. `None` without a week, which there is nothing to count from.
pub(crate) fn claude_reading(snapshot: ClaudeSnapshot) -> Option<Reading> {
    let week = snapshot.seven_day?;
    Some(Reading {
        at: snapshot.fetched_at,
        day_percent: week.used_percent,
        resets_at: week.resets_at,
        window_starts_at: None,
        hour_percent: snapshot.five_hour.map(|five| five.used_percent),
    })
}

/// Grok's figures: days and hours are counted from the one pool.
pub(crate) fn grok_reading(snapshot: &WeeklyUsageSnapshot) -> Reading {
    Reading {
        at: snapshot.fetched_at,
        day_percent: snapshot.used_percent,
        resets_at: snapshot.resets_at,
        window_starts_at: None,
        hour_percent: Some(snapshot.used_percent),
    }
}

/// Ends a plan's log when it is signed out or another account signs in.
pub(crate) struct EndLog {
    pub(crate) log: Arc<ReadingLog>,
    pub(crate) plan: Plan,
}

impl AuthEventListener for EndLog {
    fn on_auth_event(&self, event: AuthEvent) {
        match event {
            AuthEvent::AccountReset | AuthEvent::SignedOut => self.log.forget(self.plan),
        }
    }
}
