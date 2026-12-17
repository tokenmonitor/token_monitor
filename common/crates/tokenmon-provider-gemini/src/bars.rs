//! Daily bars of Gemini's quota groups.
//!
//! The Antigravity CLI only reports what is left of each window right now, so
//! the history behind the bars is kept here: one [`DailyQuotaDeltaStore`] per
//! group, fed with the group's weekly window on every poll. Nothing can be
//! backfilled; a group's bars start on the day it was first seen in use.
//!
//! An unused window has no fixed reset time (`agy` reports "now plus a week"
//! and moves it on every check), so its reset time is not recorded. The first
//! sample with usage anchors the window.

use std::collections::BTreeMap;
use std::sync::Arc;

use chrono::{DateTime, NaiveDate, Utc};
use tokenmon_core::Clock;
use tokenmon_core::storage::{DailyQuotaDeltaStore, QuotaWindow, TextStore};
use tokenmon_core::usage::budget::SpentByDay;
use tokenmon_core::usage::{Calendar, DailyBudget, DailyBudgetDay, WeekOffset};

use crate::usage::{GeminiSnapshot, QuotaGroup, WindowKind};

/// Days in a weekly window.
pub const DAYS_IN_PERIOD: i64 = 7;

/// Storage key prefix of a group's daily history.
const KEY_PREFIX: &str = "gemini_daily_usage_";

/// The seven bars of one page of a group's weekly window.
#[derive(Debug, Clone, PartialEq)]
pub struct GroupBars {
    /// The page's days, oldest first; the first is the day the window began.
    pub days: Vec<DailyBudgetDay>,
    /// When the window resets, when the window is anchored (in use, or
    /// remembered from earlier use).
    pub resets_at: Option<DateTime<Utc>>,
    /// Whether the history holds anything from before this page.
    pub has_earlier: bool,
}

/// The storage key of a group's daily history: the group name in lowercase
/// with every run of other characters as one underscore.
///
/// # Examples
///
/// ```
/// use tokenmon_provider_gemini::bars::storage_key;
/// assert_eq!(storage_key("Claude and GPT models"), "gemini_daily_usage_claude_and_gpt_models");
/// ```
pub fn storage_key(group_name: &str) -> String {
    let mut slug = String::new();
    for c in group_name.chars() {
        if c.is_alphanumeric() {
            slug.extend(c.to_lowercase());
        } else if !slug.is_empty() && !slug.ends_with('_') {
            slug.push('_');
        }
    }
    format!("{KEY_PREFIX}{}", slug.trim_end_matches('_'))
}

/// The daily history of every quota group seen so far.
pub struct GeminiBars {
    text: Arc<dyn TextStore>,
    clock: Arc<dyn Clock>,
    stores: BTreeMap<String, DailyQuotaDeltaStore>,
}

impl GeminiBars {
    /// An empty set of histories over `text`; each group's history is loaded
    /// when it is first needed.
    pub fn new(text: Arc<dyn TextStore>, clock: Arc<dyn Clock>) -> Self {
        Self {
            text,
            clock,
            stores: BTreeMap::new(),
        }
    }

    fn store(&mut self, group_name: &str) -> &mut DailyQuotaDeltaStore {
        let (text, clock) = (&self.text, &self.clock);
        self.stores.entry(group_name.to_owned()).or_insert_with(|| {
            DailyQuotaDeltaStore::new(Arc::clone(text), storage_key(group_name), Arc::clone(clock))
        })
    }

    /// Records the weekly window of every group of `snapshot`.
    ///
    /// A group that has never been used still gets a zero baseline, so its
    /// first use is credited whole to the day it happens. Only a window in use
    /// reports its reset time to the history.
    pub fn record(&mut self, snapshot: &GeminiSnapshot) {
        for group in &snapshot.groups {
            let Some(weekly) = group.bucket(WindowKind::Weekly) else {
                continue;
            };
            let used = weekly.used_percent();
            let window = weekly
                .resets_at
                .filter(|_| used > 0.0)
                .map(|resets_at| QuotaWindow {
                    start: None,
                    resets_at: Some(resets_at),
                });
            self.store(&group.name)
                .record(used, snapshot.fetched_at, window, DAYS_IN_PERIOD);
        }
    }

    /// The bars of `group`'s weekly window, `week_offset` windows back.
    ///
    /// `None` when the group has no weekly window. A window that has never
    /// been used is not anchored: its page is seven empty days starting today
    /// (and earlier pages seven days before, also empty).
    pub fn bars(
        &mut self,
        group: &QuotaGroup,
        week_offset: WeekOffset,
        now: DateTime<Utc>,
    ) -> Option<GroupBars> {
        let weekly = group.bucket(WindowKind::Weekly)?;
        let in_use = weekly.used_percent() > 0.0;
        let clock = Arc::clone(&self.clock);
        let calendar = Calendar::local(clock.as_ref());
        let store = self.store(&group.name);
        let resets_at = weekly
            .resets_at
            .filter(|_| in_use)
            .or_else(|| DailyBudget::project_weekly_reset(store.window_resets_at(), now));
        let per_day = DailyBudget::budget_per_day(100.0, DAYS_IN_PERIOD);
        let days = match resets_at {
            Some(resets_at) => {
                let spent: SpentByDay = store.spent_by_day().into_iter().collect();
                DailyBudget::build_weekly_window_days(
                    100.0,
                    DAYS_IN_PERIOD,
                    resets_at,
                    &spent,
                    store.window_start(),
                    store.interrupted_window_start(),
                    week_offset,
                    now,
                    &calendar,
                )
            }
            None => (0..DAYS_IN_PERIOD)
                .filter_map(|day| {
                    let first = calendar.start_of_day(now);
                    let shift = i64::from(week_offset.get()) * DAYS_IN_PERIOD + day;
                    let date = calendar.add_days(first, shift)?;
                    Some(DailyBudgetDay::new(date, 0.0, per_day))
                })
                .collect(),
        };
        let earliest = store
            .day_totals()
            .keys()
            .next()
            .and_then(|key| key.parse::<NaiveDate>().ok());
        let has_earlier = days
            .first()
            .zip(earliest)
            .is_some_and(|(first, earliest)| earliest < calendar.date_of(first.date));
        Some(GroupBars {
            days,
            resets_at,
            has_earlier,
        })
    }
}
