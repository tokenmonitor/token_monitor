//! Cursor snapshot types (spec 02 section 3.3).

use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDate, Utc};

use tokenmon_core::usage::{DailyTokenUsage, Percent, UsagePool};

/// Which Cursor quota a pool tracks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PoolKind {
    /// The headline total.
    Total,
    /// Auto + Composer.
    Auto,
    /// API (other models).
    Api,
}

impl PoolKind {
    /// Label on the usage track.
    pub const fn track_label(self) -> &'static str {
        match self {
            Self::Total => tokenmon_core::tr_noop!("Total"),
            Self::Auto => tokenmon_core::tr_noop!("Auto + Composer"),
            Self::Api => tokenmon_core::tr_noop!("API (Other Models)"),
        }
    }

    /// Short label for compact UI.
    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Total => tokenmon_core::tr_noop!("Total"),
            Self::Auto => tokenmon_core::tr_noop!("Auto"),
            Self::Api => tokenmon_core::tr_noop!("API"),
        }
    }
}

/// One pool's usage.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CursorPoolUsage {
    /// Pool kind.
    pub kind: PoolKind,
    /// Used percent, clamped to 0..=100.
    pub used_percent: f64,
    /// When the pool resets.
    pub resets_at: Option<DateTime<Utc>>,
}

impl CursorPoolUsage {
    /// `clamp(100 - used)`.
    pub fn remaining_percent(&self) -> f64 {
        Percent::clamp(100.0 - self.used_percent)
    }
}

/// Billing-cycle figures derived from usage events.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct CursorCostStats {
    /// Metered spend this cycle in USD.
    pub metered_cycle_usd: f64,
    /// Total tokens in the cycle.
    pub cycle_tokens: i64,
    /// Input tokens in the cycle.
    pub cycle_input_tokens: i64,
    /// Output tokens in the cycle.
    pub cycle_output_tokens: i64,
}

impl CursorCostStats {
    /// The figures of both sets of events together.
    #[must_use]
    pub fn plus(self, other: Self) -> Self {
        Self {
            metered_cycle_usd: self.metered_cycle_usd + other.metered_cycle_usd,
            cycle_tokens: self.cycle_tokens.saturating_add(other.cycle_tokens),
            cycle_input_tokens: self
                .cycle_input_tokens
                .saturating_add(other.cycle_input_tokens),
            cycle_output_tokens: self
                .cycle_output_tokens
                .saturating_add(other.cycle_output_tokens),
        }
    }
}

/// What one successful Cursor refresh publishes.
#[derive(Debug, Clone, PartialEq)]
pub struct CursorSnapshot {
    /// When the data was fetched.
    pub fetched_at: DateTime<Utc>,
    /// The total pool's used percent.
    pub used_percent: f64,
    /// Total first, then Auto and API when present.
    pub pools: Vec<CursorPoolUsage>,
    /// Billing cycle start.
    pub billing_cycle_start: Option<DateTime<Utc>>,
    /// Billing cycle end (the reset).
    pub billing_cycle_end: Option<DateTime<Utc>>,
    /// Raw membership type, for example `ultra`.
    pub membership_type: Option<String>,
    /// Plan spend in USD.
    pub plan_used_usd: Option<f64>,
    /// Plan limit in USD.
    pub plan_limit_usd: Option<f64>,
    /// Whether on-demand billing is enabled.
    pub on_demand_enabled: bool,
    /// On-demand spend in USD.
    pub on_demand_used_usd: Option<f64>,
    /// On-demand limit in USD.
    pub on_demand_limit_usd: Option<f64>,
    /// Event-derived cycle figures; `None` when events were unavailable.
    /// Grok Bot events are not counted.
    pub cost_stats: Option<CursorCostStats>,
    /// The same figures for Grok Bot events alone.
    pub bot_cost_stats: Option<CursorCostStats>,
    /// Account email from `/api/auth/me`.
    pub account_email: Option<String>,
    /// UTC daily counts for history.
    pub utc_tokens: tokenmon_core::storage::tokens::TokenBatch,
    /// Local day breakdown for hover labels.
    pub daily_tokens: BTreeMap<NaiveDate, DailyTokenUsage>,
}

impl CursorSnapshot {
    /// Cycle figures over every event, Grok Bot included: what the whole
    /// shared pool spent.
    pub fn all_cost_stats(&self) -> Option<CursorCostStats> {
        let own = self.cost_stats?;
        Some(own.plus(self.bot_cost_stats.unwrap_or_default()))
    }

    /// Cursor's allowance is always a monthly (billing-cycle) pool.
    pub fn usage_pool(&self) -> UsagePool {
        UsagePool::Monthly
    }

    /// The headline reset: the billing cycle end.
    pub fn resets_at(&self) -> Option<DateTime<Utc>> {
        self.billing_cycle_end
    }

    /// `Cursor`, `Cursor Ultra`, `Cursor pro`, ... from the membership type.
    pub fn display_plan_name(&self) -> String {
        display_plan_name(self.membership_type.as_deref())
    }
}

/// The plan name shown beside the provider: `Grok Build` and the membership,
/// without the membership's own `cursor` prefix.
///
/// # Examples
///
/// ```
/// use tokenmon_provider_cursor::display_plan_name;
/// assert_eq!(display_plan_name(None), "Grok Build");
/// assert_eq!(display_plan_name(Some("ultra")), "Grok Build Ultra");
/// assert_eq!(display_plan_name(Some("PRO")), "Grok Build Pro");
/// assert_eq!(display_plan_name(Some("cursor pro")), "Grok Build Pro");
/// ```
pub fn display_plan_name(membership: Option<&str>) -> String {
    let mut tier = membership.map(str::trim).unwrap_or_default();
    if tier
        .get(..6)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("cursor"))
    {
        tier = tier[6..].trim_start_matches([' ', '_', '-']);
    }
    if tier.is_empty() {
        return "Grok Build".to_owned();
    }
    format!("Grok Build {}", capitalize_first(tier))
}

fn capitalize_first(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first
            .to_uppercase()
            .chain(chars.flat_map(char::to_lowercase))
            .collect()
    })
}
