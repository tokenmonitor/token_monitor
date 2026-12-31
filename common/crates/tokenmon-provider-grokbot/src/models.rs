//! Grokbot snapshot types (spec 02 section 2.4).

use chrono::{DateTime, Utc};
use tokenmon_core::history_sync::Reading;
use tokenmon_core::usage::Percent;
use tokenmon_core::usage::{Calendar, DailyBudget, UsagePool};

/// Fallback period length, in days, when the provider's span is not weekly.
pub const DEFAULT_PERIOD_DAYS: i64 = 7;

/// Who pays for the Grokbot allowance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GrokbotEntitlement {
    /// Included in the user's Cursor plan.
    Cursor,
    /// Funded by a SuperGrok plan; carries the plan label (may be empty).
    SuperGrok(String),
}

/// One successful Grokbot refresh.
#[derive(Debug, Clone, PartialEq)]
pub struct GrokbotSnapshot {
    /// When the data was fetched.
    pub fetched_at: DateTime<Utc>,
    /// Used percent, clamped to 0..=100.
    pub used_percent: f64,
    /// Start of the current allowance period, if reported.
    pub period_start: Option<DateTime<Utc>>,
    /// Reset instant, if reported. Never substituted when missing.
    pub resets_at: Option<DateTime<Utc>>,
    /// Who funds the allowance.
    pub entitlement: GrokbotEntitlement,
    /// Cursor account email.
    pub account_email: Option<String>,
    /// False when the plan has no included allowance (on-demand billing).
    pub has_included_allowance: bool,
    /// True when the account shares one weekly pool across Cursor and Grok
    /// products (The X Subscription) and [`Self::resets_at`] is present.
    pub is_unified: bool,
}

impl GrokbotSnapshot {
    /// What a synced history counts from: days and hours from the one
    /// allowance, whose window starts with its period.
    pub fn reading(&self) -> Reading {
        Reading {
            at: self.fetched_at,
            day_percent: self.used_percent,
            resets_at: self.resets_at,
            window_starts_at: self.period_start,
            hour_percent: Some(self.used_percent),
        }
    }

    /// `clamp(100 - used)`.
    pub fn remaining_percent(&self) -> f64 {
        Percent::clamp(100.0 - self.used_percent)
    }

    /// The raw span between period start and reset in local calendar days;
    /// `None` when either end is missing or the reset is not after the start.
    pub fn reported_span_days(&self, cal: &Calendar<'_>) -> Option<i64> {
        match (self.period_start, self.resets_at) {
            (Some(start), Some(end)) if end > start => {
                Some(DailyBudget::days_in_billing_cycle(start, end, cal))
            }
            _ => None,
        }
    }

    /// The reported span when it is 6 to 8 days, otherwise 7. This covers a
    /// missing end, a same-day collapse, a five-day span and a fortnight.
    pub fn days_in_period(&self, cal: &Calendar<'_>) -> i64 {
        self.reported_span_days(cal)
            .filter(|d| (6..=8).contains(d))
            .unwrap_or(DEFAULT_PERIOD_DAYS)
    }

    /// Pool cadence from the raw span: 25+ days monthly, up to 10 weekly,
    /// otherwise mixed. No span counts as 7 (weekly).
    pub fn usage_pool(&self, cal: &Calendar<'_>) -> UsagePool {
        let days = self.reported_span_days(cal).unwrap_or(DEFAULT_PERIOD_DAYS);
        if days >= 25 {
            UsagePool::Monthly
        } else if days <= 10 {
            UsagePool::Weekly
        } else {
            UsagePool::Mixed
        }
    }
}
