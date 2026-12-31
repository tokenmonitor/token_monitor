//! What turns `OpenCode` and `OpenRouter` data into their panels' inputs:
//! the snapshot conversions, under the same rules as the desktop's others,
//! and the price catalogue for models that report no cost.

use tokenmon_core::Srgb;
use tokenmon_provider_grok::models::ProductUsage;
use tokenmon_provider_opencode::pricing::{Tokens, catalog_rates};
use tokenmon_provider_opencode::snapshot::{
    ModelUsage as OpenCodeModel, OpenCodeSnapshot, WindowKind, WindowUsage,
};
use tokenmon_provider_openrouter::{
    BudgetSource as ProviderBudgetSource, CostEstimator, LimitReset, ModelUsage as OpenRouterModel,
    OpenRouterSnapshot,
};

use super::common::DailyBudgetInput;
use super::insights::ResetWindow;
use super::opencode_openrouter::{
    BudgetSource, ORANGE, OpenCodeLocalStatsInput, OpenCodeModelInput, OpenCodeSnapshotInput,
    OpenCodeWindowInput, OpenCodeWindowKind, OpenRouterModelInput, OpenRouterSnapshotInput,
};

/// The color a Grok product is drawn in.
#[must_use]
pub fn product_color(p: &ProductUsage) -> Srgb {
    // Grok Bot has no colour token: stored history carries the tokens, and a
    // build that met an unknown one could not read it.
    if p.id == "grokbot" {
        return Srgb::POOL_BOT;
    }
    let (r, g, b) = p.color_token.srgb();
    Srgb::rgb(r, g, b)
}

/// A provider's token count as a panel shows it: never negative.
pub fn tokens(n: i64) -> u64 {
    u64::try_from(n).unwrap_or(0)
}

// --------------------------------- OpenCode --------------------------------

fn window_kind(k: WindowKind) -> OpenCodeWindowKind {
    match k {
        WindowKind::Rolling5h => OpenCodeWindowKind::FiveHour,
        WindowKind::Weekly => OpenCodeWindowKind::Weekly,
        WindowKind::Monthly => OpenCodeWindowKind::Monthly,
    }
}

fn window(w: &WindowUsage) -> OpenCodeWindowInput {
    OpenCodeWindowInput {
        kind: window_kind(w.kind),
        used_percent: w.used_percent(),
        resets_at: w.resets_at,
    }
}

fn opencode_model(m: &OpenCodeModel) -> OpenCodeModelInput {
    OpenCodeModelInput {
        name: tokenmon_provider_opencode::model_name::display_name(&m.model_id),
        cost_usd: m.cost_usd,
        is_cost_estimated: m.is_cost_estimated,
        is_cost_unpriced: m.is_cost_unpriced,
        percent_of_window: m.percent_of_window,
        color: tokenmon_provider_opencode::model_name::color_for_provider(
            &m.provider_id,
            &format!("{}/{}", m.provider_id, m.model_id),
            ORANGE,
        ),
    }
}

impl OpenCodeSnapshotInput {
    /// Builds the panel input. The caller supplies the persisted UI flags and
    /// the daily chart.
    pub fn from_snapshot(
        s: &OpenCodeSnapshot,
        show_all_models: bool,
        models_expanded: bool,
        daily: Option<DailyBudgetInput>,
    ) -> Self {
        Self {
            pool_name: s.usage_pool().localized_name(),
            windows: s.windows.iter().map(window).collect(),
            is_estimated: s.is_estimated,
            daily,
            models: s.models.iter().map(opencode_model).collect(),
            show_all_models,
            models_expanded,
            local_stats: s.has_local_stats().then(|| OpenCodeLocalStatsInput {
                monthly_usd: s.monthly_estimated_usd,
                tokens: tokens(s.monthly_tokens),
                input_tokens: tokens(s.monthly_input_tokens),
                output_tokens: tokens(s.monthly_output_tokens),
            }),
        }
    }
}

impl From<&OpenCodeSnapshot> for OpenCodeSnapshotInput {
    fn from(s: &OpenCodeSnapshot) -> Self {
        Self::from_snapshot(s, false, true, None)
    }
}

// -------------------------------- OpenRouter -------------------------------

fn or_model(m: &OpenRouterModel) -> OpenRouterModelInput {
    OpenRouterModelInput {
        model_id: m.model_id.clone(),
        is_revealed: m.model_id != m.activity_slug,
        cost_usd: m.cost_usd,
        is_cost_estimated: m.is_cost_estimated,
        percent_of_window: m.percent_of_window,
    }
}

impl OpenRouterSnapshotInput {
    /// Builds the panel input; `show_all_models` is the UI toggle.
    pub fn from_snapshot(s: &OpenRouterSnapshot, show_all_models: bool) -> Self {
        let used_percent = s
            .budget_usd
            .filter(|b| *b > 0.0)
            .map(|b| (s.used_usd / b * 100.0).clamp(0.0, 100.0));
        Self {
            budget_source: s.budget_source.map(|b| match b {
                ProviderBudgetSource::AccountCredits => BudgetSource::AccountCredits,
                ProviderBudgetSource::KeyLimit => BudgetSource::KeyLimit,
            }),
            budget_usd: s.budget_usd,
            used_percent,
            used_usd: s.used_usd,
            remaining_usd: s.remaining_usd,
            resets_at: s.resets_at(),
            account_used_usd: s.account_used_usd,
            key_usage_usd: s.key_usage_usd,
            key_usage_daily_usd: s.key_usage_daily_usd,
            models: s.models.iter().map(or_model).collect(),
            show_all_models,
            daily: None,
        }
    }
}

impl From<&OpenRouterSnapshot> for OpenRouterSnapshotInput {
    fn from(s: &OpenRouterSnapshot) -> Self {
        Self::from_snapshot(s, false)
    }
}

/// Prices zero-cost OpenRouter models from the OpenCode Zen catalogue.
#[derive(Debug, Clone, Copy, Default)]
pub struct ZenEstimator;

impl CostEstimator for ZenEstimator {
    fn estimate(&self, bare_model_id: &str, prompt: i64, completion: i64) -> Option<f64> {
        catalog_rates(bare_model_id).map(|r| {
            r.value(Tokens {
                input: prompt,
                output: completion,
                cache_read: 0,
                cache_write: 0,
            })
        })
    }
}

/// The window a key limit's reset is listed under; a daily or unknown reset is
/// not listed.
pub fn reset_window(reset: Option<LimitReset>) -> Option<ResetWindow> {
    match reset {
        Some(LimitReset::Weekly) => Some(ResetWindow::Weekly),
        Some(LimitReset::Monthly) => Some(ResetWindow::Monthly),
        Some(LimitReset::Daily | LimitReset::Other) | None => None,
    }
}
