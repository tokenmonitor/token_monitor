//! Calendar-day budget maths shared by the daily-budget charts.

use std::collections::HashMap;

use chrono::{DateTime, Utc};

use super::{Calendar, DailyTokenUsage, Percent, WeekOffset};

/// Upper bound on bars produced for one period. Server-supplied reset dates can
/// be arbitrary; this keeps a bad date from allocating millions of bars.
pub const MAX_BAR_DAYS: i64 = 3_700;

/// Spend keyed by the start-of-day instant of the local day.
pub type SpentByDay = HashMap<DateTime<Utc>, f64>;

/// One calendar day in a budget chart.
///
/// `spent_usd` / `budget_usd` are nominally USD, but on quota charts they carry
/// percentage points (0..=100); the maths is identical.
#[derive(Debug, Clone, PartialEq)]
pub struct DailyBudgetDay {
    /// Start of the local day.
    pub date: DateTime<Utc>,
    /// Amount spent that day.
    pub spent_usd: f64,
    /// That day's allowance.
    pub budget_usd: f64,
    /// True for a preserved day of a window an early provider reset cut short.
    /// It is history only: pace and elapsed days count the new window alone.
    pub is_prior_window: bool,
    /// Tokens used that day, when the provider can count them.
    pub tokens: Option<DailyTokenUsage>,
}

impl DailyBudgetDay {
    /// A normal (not prior-window) bar without tokens.
    #[must_use]
    pub fn new(date: DateTime<Utc>, spent_usd: f64, budget_usd: f64) -> Self {
        Self {
            date,
            spent_usd,
            budget_usd,
            is_prior_window: false,
            tokens: None,
        }
    }

    /// `clamp(spent / budget * 100)`, or `0` when the budget is not positive.
    #[must_use]
    pub fn percent_of_budget(&self) -> f64 {
        if self.budget_usd > 0.0 {
            Percent::clamp(self.spent_usd / self.budget_usd * 100.0)
        } else {
            0.0
        }
    }

    /// True when spend exceeds a positive budget.
    #[must_use]
    pub fn is_over_budget(&self) -> bool {
        self.spent_usd > self.budget_usd && self.budget_usd > 0.0
    }
}

/// Bounds of a subscription / billing month.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonthBounds {
    /// Start of the cycle.
    pub start: DateTime<Utc>,
    /// End (reset) of the cycle.
    pub end: DateTime<Utc>,
}

/// Namespace for the budget builders.
#[derive(Debug, Clone, Copy)]
pub struct DailyBudget;

fn shift(cal: &Calendar<'_>, from: DateTime<Utc>, days: i64) -> DateTime<Utc> {
    cal.add_days(from, days).unwrap_or(from)
}

fn bar(
    cal: &Calendar<'_>,
    from: DateTime<Utc>,
    offset: i64,
    spent: &SpentByDay,
    per_day: f64,
) -> DailyBudgetDay {
    let key = cal.start_of_day(shift(cal, from, offset));
    DailyBudgetDay::new(key, spent.get(&key).copied().unwrap_or(0.0), per_day)
}

/// Bars a window opening on `start` gets up to a `resets_at` still ahead of
/// `now`: one for each day before the reset day, and one for the reset day once
/// it is today, since the running window still owns it. At least 1, and at
/// most `count` plus that reset day. A past `resets_at` gives `count`.
///
/// An early reset can leave the old reset instant in place: the new window then
/// ends at that instant's day rather than running a full period past it.
fn window_bar_count(
    cal: &Calendar<'_>,
    start: DateTime<Utc>,
    resets_at: DateTime<Utc>,
    count: i64,
    now: DateTime<Utc>,
) -> i64 {
    if resets_at <= now {
        return count;
    }
    let reset_day = cal.start_of_day(resets_at);
    let resets_today = i64::from(cal.start_of_day(now) == reset_day);
    (cal.day_diff(start, reset_day) + resets_today).clamp(1, count + resets_today)
}

impl DailyBudget {
    /// Advances `resets_at` by whole weeks until it is after `now`, so a weekly
    /// reset instant remembered from an earlier payload still estimates the
    /// current window. Returns `resets_at` unchanged when it is still ahead;
    /// `resets_at == now` gives one week later.
    ///
    /// # Examples
    ///
    /// ```
    /// use chrono::{TimeZone, Utc};
    /// use tokenmon_core::usage::DailyBudget;
    /// let r = Utc.with_ymd_and_hms(2026, 9, 13, 8, 0, 0).unwrap();
    /// let now = Utc.with_ymd_and_hms(2026, 10, 10, 9, 0, 0).unwrap();
    /// assert_eq!(
    ///     DailyBudget::project_weekly_reset(Some(r), now),
    ///     Some(Utc.with_ymd_and_hms(2026, 10, 11, 8, 0, 0).unwrap())
    /// );
    /// ```
    #[must_use]
    pub fn project_weekly_reset(
        resets_at: Option<DateTime<Utc>>,
        now: DateTime<Utc>,
    ) -> Option<DateTime<Utc>> {
        const WEEK_SECONDS: i64 = 604_800;
        let resets_at = resets_at?;
        if resets_at > now {
            return Some(resets_at);
        }
        let weeks = (now - resets_at).num_seconds().div_euclid(WEEK_SECONDS) + 1;
        chrono::Duration::try_seconds(weeks.checked_mul(WEEK_SECONDS)?)
            .and_then(|d| resets_at.checked_add_signed(d))
    }

    /// Daily allowance from a limit, `0` unless both are positive.
    #[must_use]
    pub fn budget_per_day(limit: f64, days_in_period: i64) -> f64 {
        if limit > 0.0 && days_in_period > 0 {
            limit / days_in_period as f64
        } else {
            0.0
        }
    }

    /// Days in a billing cycle: whole local days between the two days, at least 1.
    #[must_use]
    pub fn days_in_billing_cycle(
        start: DateTime<Utc>,
        end: DateTime<Utc>,
        cal: &Calendar<'_>,
    ) -> i64 {
        cal.day_diff(start, end).max(1)
    }

    /// One bar per calendar day of the period.
    ///
    /// When `now` falls on the `period_end` day *before* the reset instant, that
    /// day is included as an extra bar; the daily share stays at the regular day count.
    #[must_use]
    pub fn build_days(
        period_start: DateTime<Utc>,
        period_end: DateTime<Utc>,
        limit: f64,
        spent_by_day: &SpentByDay,
        now: Option<DateTime<Utc>>,
        cal: &Calendar<'_>,
    ) -> Vec<DailyBudgetDay> {
        let start = cal.start_of_day(period_start);
        let end_day = cal.start_of_day(period_end);
        let include_end_day =
            now.is_some_and(|n| n >= start && n < period_end && cal.start_of_day(n) == end_day);
        let exclusive_end = if include_end_day {
            shift(cal, end_day, 1)
        } else {
            end_day
        };
        let total = Self::days_in_billing_cycle(start, exclusive_end, cal).min(MAX_BAR_DAYS);
        let period_days = Self::days_in_billing_cycle(start, end_day, cal);
        let per_day = Self::budget_per_day(limit, period_days);
        (0..total)
            .map(|o| bar(cal, start, o, spent_by_day, per_day))
            .collect()
    }

    /// Start of the running weekly pool. Before `resets_at` that is one period
    /// before the reset day; a stale `resets_at` advances by whole periods
    /// (at most 520 steps) so the window still contains today.
    #[must_use]
    pub fn weekly_period_start(
        resets_at: DateTime<Utc>,
        days_in_period: i64,
        now: DateTime<Utc>,
        cal: &Calendar<'_>,
    ) -> DateTime<Utc> {
        let count = days_in_period.max(1);
        let reset_day = cal.start_of_day(resets_at);
        let base = if now >= resets_at {
            let today = cal.start_of_day(now);
            let mut base = reset_day;
            for _ in 0..520 {
                let window_end = shift(cal, base, count - 1);
                if cal.start_of_day(window_end) >= today {
                    break;
                }
                match cal.add_days(base, count) {
                    Some(next) => base = next,
                    None => break,
                }
            }
            base
        } else {
            shift(cal, reset_day, -count)
        };
        cal.start_of_day(base)
    }

    /// Bars for the full weekly window; see the spec (1.4.5) for the anchoring
    /// and prior-window lead-in rules. On the reset day, until the reset, the
    /// running window has a bar for today as well, one more than the period
    /// is long. A non-zero `week_offset` returns exactly `days_in_period` bars
    /// from a full period earlier per step.
    #[must_use]
    #[allow(clippy::too_many_arguments)]
    pub fn build_weekly_window_days(
        limit: f64,
        days_in_period: i64,
        resets_at: DateTime<Utc>,
        spent_by_day: &SpentByDay,
        window_start: Option<DateTime<Utc>>,
        interrupted_window_start: Option<DateTime<Utc>>,
        week_offset: WeekOffset,
        now: DateTime<Utc>,
        cal: &Calendar<'_>,
    ) -> Vec<DailyBudgetDay> {
        let count = days_in_period.clamp(1, MAX_BAR_DAYS);
        let per_day = Self::budget_per_day(limit, count);
        let mut week_start = Self::weekly_period_start(resets_at, count, now, cal);
        if week_offset != WeekOffset::CURRENT {
            let shifted = shift(cal, week_start, i64::from(week_offset.get()) * count);
            return (0..count)
                .map(|o| bar(cal, shifted, o, spent_by_day, per_day))
                .collect();
        }
        let anchored = match window_start {
            Some(ws) if ws <= now && cal.start_of_day(ws) >= week_start => {
                week_start = cal.start_of_day(ws);
                true
            }
            _ => false,
        };
        let mut days = Vec::new();
        if let (true, Some(interrupted)) = (anchored, interrupted_window_start) {
            let earliest = shift(cal, week_start, -(count - 1));
            let first = cal.start_of_day(interrupted).max(earliest);
            let prior = cal.day_diff(first, week_start).max(0);
            days.extend((0..prior).map(|o| DailyBudgetDay {
                is_prior_window: true,
                ..bar(cal, first, o, spent_by_day, per_day)
            }));
        }
        let window_days = window_bar_count(cal, week_start, resets_at, count, now);
        days.extend((0..window_days).map(|o| bar(cal, week_start, o, spent_by_day, per_day)));
        days
    }

    /// Monday of the local calendar week containing `now`.
    #[must_use]
    pub fn monday_of_week(now: DateTime<Utc>, cal: &Calendar<'_>) -> DateTime<Utc> {
        let today = cal.start_of_day(now);
        let from_monday = (i64::from(cal.weekday_sunday_first(today)) + 5) % 7;
        shift(cal, today, -from_monday)
    }

    /// Start of the seven-day page `week_offset` pages from the one holding
    /// `now`, for a cycle of `cycle_days` days opening on `cycle_start`.
    ///
    /// Pages count from the cycle's first day: days 1 to 7, 8 to 14, and so on.
    /// The last page ends on the cycle's last day, so every page of the cycle
    /// shows seven days of it. Pages before the cycle continue backwards in
    /// whole weeks.
    fn cycle_page_start(
        cycle_start: DateTime<Utc>,
        cycle_days: i64,
        week_offset: WeekOffset,
        now: DateTime<Utc>,
        cal: &Calendar<'_>,
    ) -> DateTime<Utc> {
        let pages = (cycle_days.max(1) + 6) / 7;
        let elapsed = cal.day_diff(cycle_start, cal.start_of_day(now)).max(0);
        let current = (elapsed / 7).min(pages - 1);
        let page = current.saturating_add(i64::from(week_offset.get()));
        let first_day = if page < 0 {
            page.saturating_mul(7)
        } else {
            page.saturating_mul(7).min((cycle_days - 7).max(0))
        };
        shift(cal, cycle_start, first_day)
    }

    /// Seven bars of a subscription month, in pages that open on the cycle's
    /// first day (see [`Self::cycle_page_start`]). The page holding `now` is
    /// the current one; `week_offset` pages back from it. Days before the
    /// billing period appear only on pages before the cycle: they carry spend
    /// from `prior_window_spent_by_day`, else `history_by_day`, else 0.
    #[must_use]
    #[allow(clippy::too_many_arguments)]
    pub fn build_cycle_week_days(
        period_start: DateTime<Utc>,
        period_end: DateTime<Utc>,
        limit: f64,
        spent_by_day: &SpentByDay,
        prior_window_spent_by_day: &SpentByDay,
        history_by_day: &SpentByDay,
        week_offset: WeekOffset,
        now: DateTime<Utc>,
        cal: &Calendar<'_>,
    ) -> Vec<DailyBudgetDay> {
        let period_days = Self::build_days(
            period_start,
            period_end,
            limit,
            spent_by_day,
            Some(now),
            cal,
        );
        let per_day = period_days.first().map_or_else(
            || {
                Self::budget_per_day(
                    limit,
                    i64::try_from(period_days.len()).unwrap_or(i64::MAX).max(1),
                )
            },
            |d| d.budget_usd,
        );
        let spent_in_period: SpentByDay = period_days
            .iter()
            .map(|d| (cal.start_of_day(d.date), d.spent_usd))
            .collect();
        let period_start_day = cal.start_of_day(period_start);
        let cycle_days = i64::try_from(period_days.len()).unwrap_or(i64::MAX);
        let week_start =
            Self::cycle_page_start(period_start_day, cycle_days, week_offset, now, cal);
        (0..7)
            .map(|o| {
                let key = cal.start_of_day(shift(cal, week_start, o));
                let spent = if key < period_start_day {
                    prior_window_spent_by_day
                        .get(&key)
                        .or_else(|| history_by_day.get(&key))
                        .copied()
                        .unwrap_or(0.0)
                } else {
                    spent_in_period.get(&key).copied().unwrap_or(0.0)
                };
                DailyBudgetDay::new(key, spent, per_day)
            })
            .collect()
    }

    /// Inclusive local days from `period_start` through today; `0` if today is before the start.
    #[must_use]
    pub fn elapsed_days_through_today(
        period_start: DateTime<Utc>,
        now: DateTime<Utc>,
        cal: &Calendar<'_>,
    ) -> i64 {
        let start = cal.start_of_day(period_start);
        let today = cal.start_of_day(now);
        if today < start {
            0
        } else {
            cal.day_diff(start, today) + 1
        }
    }

    /// Subscription / billing month bounds anchored to the billing cycle.
    ///
    /// With one side known the other is inferred a calendar month away. With
    /// `now`, a stale cycle advances month by month (at most 520 steps), each
    /// boundary computed from the anchor so a Jan 31 anchor gives Feb 28 then Mar 31.
    #[must_use]
    pub fn subscription_month(
        known_start: Option<DateTime<Utc>>,
        resets_at: Option<DateTime<Utc>>,
        now: Option<DateTime<Utc>>,
        cal: &Calendar<'_>,
    ) -> Option<MonthBounds> {
        let (mut start, mut end, anchor, mut end_offset) = match (known_start, resets_at) {
            (Some(s), Some(r)) if r > s => (s, r, r, 0_i32),
            (Some(s), _) => {
                let e = cal.add_months(s, 1).filter(|e| *e > s)?;
                (s, e, s, 1)
            }
            (None, Some(r)) => {
                let s = cal.add_months(r, -1).filter(|s| r > *s)?;
                (s, r, r, 0)
            }
            (None, None) => return None,
        };
        if let Some(now) = now {
            for _ in 0..520 {
                if end > now {
                    break;
                }
                let Some(advanced) = cal
                    .add_months(anchor, end_offset.saturating_add(1))
                    .filter(|a| *a > end)
                else {
                    break;
                };
                start = end;
                end = advanced;
                end_offset += 1;
            }
        }
        Some(MonthBounds { start, end })
    }

    /// Seven-day pages of a subscription month (see [`Self::build_cycle_week_days`]);
    /// `None` when neither the cycle start nor the reset is known. Returns the bars and the start of the cycle's first day.
    #[must_use]
    #[allow(clippy::too_many_arguments)]
    pub fn build_subscription_month_week_days(
        limit: f64,
        spent_by_day: &SpentByDay,
        known_start: Option<DateTime<Utc>>,
        resets_at: Option<DateTime<Utc>>,
        history_by_day: &SpentByDay,
        week_offset: WeekOffset,
        now: DateTime<Utc>,
        cal: &Calendar<'_>,
    ) -> Option<(Vec<DailyBudgetDay>, DateTime<Utc>)> {
        let bounds = Self::subscription_month(known_start, resets_at, Some(now), cal)?;
        let days = Self::build_cycle_week_days(
            bounds.start,
            bounds.end,
            limit,
            spent_by_day,
            &SpentByDay::new(),
            history_by_day,
            week_offset,
            now,
            cal,
        );
        Some((days, cal.start_of_day(bounds.start)))
    }
}
