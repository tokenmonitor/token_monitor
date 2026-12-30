//! Conversions from the provider crates' snapshot types to the panel inputs.
//!
//! The snapshot alone does not carry everything a panel shows: the daily
//! chart (`daily` / `week`), the persisted expand flags and the poller/auth
//! state come from the app. `From` fills what the snapshot knows and leaves
//! the rest at its "absent" value; use the `with_*` builders to add them.

use std::collections::HashSet;

use chrono::{DateTime, Utc};
use tokenmon_core::usage::Calendar;
use tokenmon_core::{Srgb, tr};
use tokenmon_provider_chatgpt::{ChatGptSnapshot, UsageWindow};
use tokenmon_provider_claude::hover::ClaudeModelHoverDetail;
use tokenmon_provider_claude::{
    ClaudeCodeUsageSummary, ClaudeSnapshot, ClaudeUsageWindow, UsageTotals,
};
use tokenmon_provider_cursor::{CursorCostStats, CursorSnapshot, PoolKind};
use tokenmon_provider_gemini::{GeminiSnapshot, QuotaBucket, WindowKind as GeminiWindow};
use tokenmon_provider_grok::models::{ProductCatalog, ProductUsage, WeeklyUsageSnapshot};
use tokenmon_provider_grok::shared_pool::pool_shares;
use tokenmon_provider_grokbot::{BreakdownUnit, GrokbotSnapshot, GrokbotUsageBreakdown};

use super::claude_chatgpt::{
    ChatGptSnapshotInput, ClaudeCodeInput, ClaudeSnapshotInput, CodeModelInput, CodeTotalsInput,
    WindowInput,
};
use super::common::DailyBudgetInput;
use super::format;
use super::gemini::{GeminiGroupInput, GeminiSnapshotInput, GeminiWindowInput};
use super::grok::{GrokSnapshotInput, ProductInput};
use super::grokbot_cursor::{
    CursorCostInput, CursorPoolInput, CursorSnapshotInput, GrokbotSnapshotInput,
};
use crate::kit::breakdown::BreakdownItem;
use tokenmon_viewmodel::panels::providers::tokens;

// --------------------------------- Grok ------------------------------------

fn product(p: &ProductUsage) -> ProductInput {
    let (r, g, b) = p.color_token.srgb();
    // Grok Bot has no colour token: stored history carries the tokens, and a
    // build that met an unknown one could not read it.
    let color = if p.id == "grokbot" {
        Srgb::POOL_BOT
    } else {
        Srgb::rgb(r, g, b)
    };
    ProductInput {
        short_name: ProductCatalog::short_name(&p.id),
        percent: p.percent_of_pool,
        color,
    }
}

impl GrokSnapshotInput {
    /// Builds the panel input honouring the user's visible-product set.
    pub fn from_snapshot(
        s: &WeeklyUsageSnapshot,
        visible: &HashSet<String>,
        week: Option<DailyBudgetInput>,
    ) -> Self {
        Self {
            used_percent: s.used_percent,
            resets_at: s.resets_at,
            breakdown_products: ProductCatalog::breakdown_products(&s.products, visible)
                .iter()
                .map(product)
                .collect(),
            week,
            saved_resets: None,
            pool_shares: pool_shares(s),
        }
    }
}

/// All known products visible, no daily chart.
impl From<&WeeklyUsageSnapshot> for GrokSnapshotInput {
    fn from(s: &WeeklyUsageSnapshot) -> Self {
        let all = ProductCatalog::normalize_visible_ids(
            &ProductCatalog::KNOWN_IDS
                .iter()
                .map(|s| (*s).to_owned())
                .collect::<Vec<_>>(),
        );
        Self::from_snapshot(s, &all, None)
    }
}

// -------------------------------- Grokbot ----------------------------------

impl GrokbotSnapshotInput {
    /// Builds the panel input; `cal` decides the pool cadence from the span.
    pub fn from_snapshot(
        s: &GrokbotSnapshot,
        cal: &Calendar<'_>,
        daily: Option<DailyBudgetInput>,
    ) -> Self {
        Self {
            pool_name: s.usage_pool(cal).localized_name(),
            used_percent: s.used_percent,
            has_included_allowance: s.has_included_allowance,
            resets_at: s.resets_at,
            breakdown: None,
            daily,
        }
    }
}

/// The Usage Breakdown items for the Grokbot card: one per source, most used
/// first, in the source color. Dollar slices carry their own text; percent
/// slices show their share of the pool. `None` when the breakdown has nothing
/// to show at `now` (no usage, or the period has ended).
pub fn grokbot_breakdown_items(
    breakdown: &GrokbotUsageBreakdown,
    now: DateTime<Utc>,
) -> Option<Vec<BreakdownItem>> {
    breakdown.is_shown(now).then(|| {
        breakdown
            .slices
            .iter()
            .map(|slice| BreakdownItem {
                id: slice.source.raw_value().to_owned(),
                label: tokenmon_core::i18n::tr(slice.source.display_name()).into_owned(),
                color: slice.source.color(),
                amount: slice.value,
                value_text: (breakdown.unit == BreakdownUnit::Usd)
                    .then(|| format::usd(slice.value)),
            })
            .collect()
    })
}

// --------------------------------- Cursor ----------------------------------

fn cost_input(c: CursorCostStats) -> CursorCostInput {
    CursorCostInput {
        metered_cycle_usd: c.metered_cycle_usd,
        cycle_tokens: tokens(c.cycle_tokens),
        cycle_input_tokens: tokens(c.cycle_input_tokens),
        cycle_output_tokens: tokens(c.cycle_output_tokens),
    }
}

impl From<&CursorSnapshot> for CursorSnapshotInput {
    fn from(s: &CursorSnapshot) -> Self {
        Self {
            plan_name: s.display_plan_name(),
            pools: s
                .pools
                .iter()
                .map(|p| CursorPoolInput {
                    label: pool_label(p.kind),
                    used_percent: p.used_percent,
                    resets_at: p.resets_at,
                })
                .collect(),
            resets_at: s.resets_at(),
            daily: None,
            cost: s.cost_stats.map(cost_input),
            pool_cost: s.all_cost_stats().map(cost_input),
        }
    }
}

fn pool_label(kind: PoolKind) -> String {
    tokenmon_core::i18n::tr(kind.track_label()).into_owned()
}

// --------------------------------- Claude ----------------------------------

fn claude_window(w: &ClaudeUsageWindow) -> WindowInput {
    WindowInput {
        label: w.scope_name.clone(),
        used_percent: Some(w.used_percent),
        resets_at: w.resets_at,
    }
}

impl ClaudeSnapshotInput {
    /// Builds the panel input. `weekly_resets_at` is the poller's live or
    /// projected weekly reset; `None` falls back to the window's own.
    pub fn from_snapshot(
        s: &ClaudeSnapshot,
        weekly_resets_at: Option<chrono::DateTime<chrono::Utc>>,
        daily: Option<DailyBudgetInput>,
    ) -> Self {
        Self {
            pool_name: s.usage_pool().localized_name(),
            five_hour: s.five_hour.as_ref().map(claude_window),
            seven_day: s.seven_day.as_ref().map(claude_window),
            weekly_label: s.weekly_label(),
            weekly_resets_at: weekly_resets_at
                .or_else(|| s.seven_day.as_ref().and_then(|w| w.resets_at)),
            daily,
            saved_resets: s.saved_resets,
        }
    }
}

impl From<&ClaudeSnapshot> for ClaudeSnapshotInput {
    fn from(s: &ClaudeSnapshot) -> Self {
        Self::from_snapshot(s, None, None)
    }
}

fn totals(t: &UsageTotals) -> CodeTotalsInput {
    CodeTotalsInput {
        tokens: tokens(t.tokens),
        cost_usd: t.cost_usd,
        has_unpriced: t.has_unpriced,
    }
}

impl ClaudeCodeInput {
    /// Builds the Claude Code section; `models_expanded` is the persisted flag.
    pub fn from_summary(s: &ClaudeCodeUsageSummary, models_expanded: bool) -> Self {
        Self {
            month: totals(&s.month),
            all_time: totals(&s.all_time),
            month_models: s
                .month_models
                .iter()
                .map(|m| CodeModelInput {
                    name: m.display_name(),
                    is_unpriced: m.is_unpriced,
                    cost_usd: m.cost_usd,
                    share_percent: m.share_percent,
                    hover: Some(ClaudeModelHoverDetail::new(m, s)),
                })
                .collect(),
            models_expanded,
        }
    }
}

// --------------------------------- ChatGPT ---------------------------------

fn gpt_window(w: &UsageWindow, fallback: &str) -> WindowInput {
    WindowInput {
        label: Some(w.label(fallback)),
        used_percent: Some(w.used_percent),
        resets_at: w.resets_at,
    }
}

impl From<&ChatGptSnapshot> for ChatGptSnapshotInput {
    fn from(s: &ChatGptSnapshot) -> Self {
        Self {
            plan_name: s.display_plan_name(),
            pool_name: s.usage_pool().localized_name(),
            primary: s
                .primary
                .as_ref()
                .map(|w| gpt_window(w, &tr!("5-Hour Window"))),
            secondary: s.secondary.as_ref().map(|w| gpt_window(w, &tr!("Weekly"))),
            limit_reached: s.limit_reached,
            allowed: s.allowed,
            saved_resets: s.saved_resets,
            daily: None,
        }
    }
}

// --------------------------------- Gemini ----------------------------------

fn gemini_window(b: Option<&QuotaBucket>) -> Option<GeminiWindowInput> {
    b.map(|b| GeminiWindowInput {
        used_percent: b.used_percent(),
        resets_at: b.resets_at,
    })
}

impl From<&GeminiSnapshot> for GeminiSnapshotInput {
    fn from(s: &GeminiSnapshot) -> Self {
        Self {
            groups: s
                .groups
                .iter()
                .map(|g| GeminiGroupInput {
                    name: g.name.clone(),
                    description: g.description.clone(),
                    five_hour: gemini_window(g.bucket(GeminiWindow::FiveHour)),
                    weekly: gemini_window(g.bucket(GeminiWindow::Weekly)),
                    untouched: g.is_untouched(),
                    daily: None,
                })
                .collect(),
        }
    }
}
