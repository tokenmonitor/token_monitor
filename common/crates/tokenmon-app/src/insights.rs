//! How each provider's All tab card divides its usage.

use std::collections::BTreeMap;
use std::sync::Arc;

use chrono::{DateTime, Utc};
use tokenmon_core::Clock;
use tokenmon_core::usage::Calendar;
use tokenmon_provider_claude::ClaudeUsagePoller;
use tokenmon_provider_claude::budget::weekly_model_weights;
use tokenmon_provider_gemini::{GeminiSnapshot, GeminiUsagePoller, WindowKind as GeminiWindow};
use tokenmon_provider_opencode::model_name::display_name;
use tokenmon_provider_opencode::poller::OpenCodeUsagePoller;
use tokenmon_provider_opencode::snapshot::OpenCodeSnapshot;
use tokenmon_provider_openrouter::{OpenRouterSnapshot, OpenRouterUsagePoller};
use tokenmon_ui::panels::insights::{SplitInput, SplitPart};
use tokenmon_ui::panels::overview::{CardDetail, CardGroup};

/// One provider's contribution.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ProviderInsight {
    /// How its card draws usage.
    pub detail: CardDetail,
}

/// Reads a provider's [`ProviderInsight`] at `now`.
pub type InsightSource = Arc<dyn Fn(DateTime<Utc>, &dyn Clock) -> ProviderInsight + Send + Sync>;

/// A model name's family: `Opus 5.5` is `Opus`, `GLM-5.1` is `GLM`.
fn family(name: &str) -> &str {
    name.split([' ', '-']).next().unwrap_or(name)
}

/// A split by model family from `(model id, share)` pairs.
fn family_split<'a>(models: impl Iterator<Item = (&'a str, f64)>, estimated: bool) -> CardDetail {
    let mut weights: BTreeMap<String, f64> = BTreeMap::new();
    for (model_id, weight) in models {
        let slug = model_id.rsplit('/').next().unwrap_or(model_id);
        *weights
            .entry(family(&display_name(slug)).to_owned())
            .or_default() += weight;
    }
    split(weights.into_iter().collect(), estimated)
}

fn split(weights: Vec<(String, f64)>, estimated: bool) -> CardDetail {
    if weights.is_empty() {
        return CardDetail::Single;
    }
    CardDetail::Split(SplitInput {
        parts: weights
            .into_iter()
            .map(|(label, weight)| SplitPart {
                label,
                weight,
                color: None,
            })
            .collect(),
        estimated,
    })
}

/// Claude's split from this computer's Claude Code logs.
pub fn claude_insight(poller: &Arc<ClaudeUsagePoller>) -> InsightSource {
    let poller = Arc::clone(poller);
    Arc::new(move |now, clock| {
        let weights = weekly_model_weights(
            &poller.local_daily_tokens(),
            poller.weekly_resets_at(now),
            &Calendar::local(clock),
        );
        ProviderInsight {
            detail: split(weights, true),
        }
    })
}

/// Gemini's group bars.
pub fn gemini_values(s: &GeminiSnapshot) -> ProviderInsight {
    let groups: Vec<CardGroup> = s
        .groups
        .iter()
        .filter_map(|g| {
            let weekly = g.bucket(GeminiWindow::Weekly)?;
            Some(CardGroup {
                title: g.name.clone(),
                used_percent: weekly.used_percent(),
                resets_at: weekly.resets_at,
            })
        })
        .collect();
    ProviderInsight {
        detail: if groups.is_empty() {
            CardDetail::Single
        } else {
            CardDetail::Groups(groups)
        },
    }
}

/// [`gemini_values`] of the latest snapshot.
pub fn gemini_insight(poller: &Arc<GeminiUsagePoller>) -> InsightSource {
    let poller = Arc::clone(poller);
    Arc::new(move |_, _| {
        poller
            .snapshot()
            .map_or_else(ProviderInsight::default, |s| gemini_values(&s))
    })
}

/// OpenCode's split by model family.
pub fn opencode_values(s: &OpenCodeSnapshot) -> ProviderInsight {
    ProviderInsight {
        detail: family_split(
            s.headline_models()
                .iter()
                .map(|m| (m.model_id.as_str(), m.percent_of_window)),
            true,
        ),
    }
}

/// [`opencode_values`] of the latest snapshot.
pub fn opencode_insight(poller: &Arc<OpenCodeUsagePoller>) -> InsightSource {
    let poller = Arc::clone(poller);
    Arc::new(move |_, _| {
        poller
            .snapshot()
            .map_or_else(ProviderInsight::default, |s| opencode_values(&s))
    })
}

/// OpenRouter's split by model family.
pub fn openrouter_values(s: &OpenRouterSnapshot) -> ProviderInsight {
    ProviderInsight {
        detail: family_split(
            s.models
                .iter()
                .map(|m| (m.model_id.as_str(), m.percent_of_window)),
            true,
        ),
    }
}

/// [`openrouter_values`] of the latest snapshot.
pub fn openrouter_insight(poller: &Arc<OpenRouterUsagePoller>) -> InsightSource {
    let poller = Arc::clone(poller);
    Arc::new(move |_, _| {
        poller
            .snapshot()
            .map_or_else(ProviderInsight::default, |s| openrouter_values(&s))
    })
}
