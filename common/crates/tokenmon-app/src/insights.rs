//! What each provider adds to the All tab's comparisons: how its card divides,
//! what it reports spending this month and when its windows reset.

use std::collections::BTreeMap;
use std::sync::Arc;

use chrono::{DateTime, Datelike, Utc};
use tokenmon_core::usage::Calendar;
use tokenmon_core::{Clock, ProviderId};
use tokenmon_provider_chatgpt::{ChatGptPoller, ChatGptSnapshot};
use tokenmon_provider_claude::ClaudeUsagePoller;
use tokenmon_provider_claude::budget::weekly_model_weights;
use tokenmon_provider_cursor::{CursorSnapshot, CursorUsagePoller};
use tokenmon_provider_gemini::{GeminiSnapshot, GeminiUsagePoller, WindowKind as GeminiWindow};
use tokenmon_provider_grok::provider_poller::GrokProviderPoller;
use tokenmon_provider_grok::shared_pool::{PoolShare, pool_shares};
use tokenmon_provider_grokbot::GrokbotUsagePoller;
use tokenmon_provider_opencode::model_name::display_name;
use tokenmon_provider_opencode::poller::OpenCodeUsagePoller;
use tokenmon_provider_opencode::snapshot::{OpenCodeSnapshot, WindowKind};
use tokenmon_provider_openrouter::{LimitReset, OpenRouterSnapshot, OpenRouterUsagePoller};
use tokenmon_ui::panels::insights::{ResetInput, ResetWindow, SpendInput, SplitInput, SplitPart};
use tokenmon_ui::panels::overview::{CardDetail, CardGroup};

/// The longest ChatGPT window still shown as the five-hour one.
const SHORT_WINDOW_SECONDS: i64 = 24 * 60 * 60;

/// One provider's contribution.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ProviderInsight {
    /// How its card draws usage.
    pub detail: CardDetail,
    /// What it spent this month, when it reports spend.
    pub spend: Option<SpendInput>,
    /// Its reported reset instants.
    pub resets: Vec<ResetInput>,
}

/// Reads a provider's [`ProviderInsight`] at `now`.
pub type InsightSource = Arc<dyn Fn(DateTime<Utc>, &dyn Clock) -> ProviderInsight + Send + Sync>;

fn reset(
    provider: ProviderId,
    window: ResetWindow,
    at: Option<DateTime<Utc>>,
) -> Option<ResetInput> {
    at.map(|at| ResetInput {
        provider,
        window,
        at,
    })
}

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
        of_pool: false,
    })
}

/// Grok's weekly reset.
pub fn grok_insight(poller: &Arc<GrokProviderPoller>) -> InsightSource {
    let poller = Arc::clone(poller);
    Arc::new(move |_, _| ProviderInsight {
        resets: reset(
            ProviderId::Grok,
            ResetWindow::Weekly,
            poller.usage().snapshot().and_then(|s| s.resets_at),
        )
        .into_iter()
        .collect(),
        ..ProviderInsight::default()
    })
}

/// The shared pool: its split between the products where they are reported,
/// one weekly reset, and the month's spend of every product.
pub fn pool_insight(
    grok: &Arc<GrokProviderPoller>,
    grokbot: &Arc<GrokbotUsagePoller>,
    cursor: &Arc<CursorUsagePoller>,
) -> InsightSource {
    let (grok, grokbot, cursor) = (Arc::clone(grok), Arc::clone(grokbot), Arc::clone(cursor));
    Arc::new(move |_, _| {
        pool_values(
            grok.usage().snapshot().and_then(|s| pool_shares(&s)),
            grokbot.snapshot().and_then(|s| s.resets_at),
            cursor.snapshot().as_ref(),
        )
    })
}

/// [`pool_insight`] of these readings.
pub fn pool_values(
    shares: Option<Vec<PoolShare>>,
    resets_at: Option<DateTime<Utc>>,
    cursor: Option<&CursorSnapshot>,
) -> ProviderInsight {
    // Product order, as on the combined tab.
    let mut shares = shares.unwrap_or_default();
    shares.sort_by_key(|s| s.product);
    let parts: Vec<SplitPart> = shares
        .into_iter()
        .filter(|s| s.percent > 0.0)
        .map(|s| SplitPart {
            label: s.product.label().to_owned(),
            weight: s.percent,
            color: Some(s.product.color()),
        })
        .collect();
    ProviderInsight {
        detail: if parts.is_empty() {
            CardDetail::Single
        } else {
            CardDetail::Split(SplitInput {
                parts,
                estimated: false,
                of_pool: true,
            })
        },
        spend: cursor
            .and_then(CursorSnapshot::all_cost_stats)
            .map(|c| SpendInput {
                provider: ProviderId::GrokAll,
                usd: c.metered_cycle_usd,
                estimated: false,
            }),
        resets: reset(ProviderId::GrokAll, ResetWindow::Weekly, resets_at)
            .into_iter()
            .collect(),
    }
}

/// Grok Bot's weekly reset.
pub fn grokbot_insight(poller: &Arc<GrokbotUsagePoller>) -> InsightSource {
    let poller = Arc::clone(poller);
    Arc::new(move |_, _| ProviderInsight {
        resets: reset(
            ProviderId::Grokbot,
            ResetWindow::Weekly,
            poller.snapshot().and_then(|s| s.resets_at),
        )
        .into_iter()
        .collect(),
        ..ProviderInsight::default()
    })
}

/// Cursor's metered spend and billing-cycle reset.
pub fn cursor_values(s: &CursorSnapshot) -> ProviderInsight {
    ProviderInsight {
        spend: s.cost_stats.map(|c| SpendInput {
            provider: ProviderId::Cursor,
            usd: c.metered_cycle_usd,
            estimated: false,
        }),
        resets: reset(ProviderId::Cursor, ResetWindow::Monthly, s.resets_at())
            .into_iter()
            .collect(),
        ..ProviderInsight::default()
    }
}

/// [`cursor_values`] of the latest snapshot.
pub fn cursor_insight(poller: &Arc<CursorUsagePoller>) -> InsightSource {
    let poller = Arc::clone(poller);
    Arc::new(move |_, _| {
        poller
            .snapshot()
            .map_or_else(ProviderInsight::default, |s| cursor_values(&s))
    })
}

/// Claude's split and spend from this computer's Claude Code logs, and both
/// its resets.
pub fn claude_insight(poller: &Arc<ClaudeUsagePoller>) -> InsightSource {
    let poller = Arc::clone(poller);
    Arc::new(move |now, clock| {
        let snapshot = poller.snapshot();
        let weekly = poller.weekly_resets_at(now);
        let weights = weekly_model_weights(
            &poller.local_daily_tokens(),
            weekly,
            &Calendar::local(clock),
        );
        ProviderInsight {
            detail: split(weights, true),
            spend: poller.code_usage().map(|c| SpendInput {
                provider: ProviderId::Claude,
                usd: c.month.cost_usd,
                estimated: true,
            }),
            resets: [
                reset(
                    ProviderId::Claude,
                    ResetWindow::FiveHour,
                    snapshot
                        .as_ref()
                        .and_then(|s| s.five_hour.as_ref())
                        .and_then(|w| w.resets_at),
                ),
                reset(ProviderId::Claude, ResetWindow::Weekly, weekly),
            ]
            .into_iter()
            .flatten()
            .collect(),
        }
    })
}

/// ChatGPT's resets; a window of up to a day counts as the five-hour one.
pub fn chatgpt_values(s: &ChatGptSnapshot) -> ProviderInsight {
    ProviderInsight {
        resets: [&s.primary, &s.secondary]
            .into_iter()
            .flatten()
            .filter_map(|w| {
                let window = match w.window_seconds {
                    Some(seconds) if seconds <= SHORT_WINDOW_SECONDS => ResetWindow::FiveHour,
                    _ => ResetWindow::Weekly,
                };
                reset(ProviderId::ChatGpt, window, w.resets_at)
            })
            .collect(),
        ..ProviderInsight::default()
    }
}

/// [`chatgpt_values`] of the latest snapshot.
pub fn chatgpt_insight(poller: &Arc<ChatGptPoller>) -> InsightSource {
    let poller = Arc::clone(poller);
    Arc::new(move |_, _| {
        poller
            .snapshot()
            .map_or_else(ProviderInsight::default, |s| chatgpt_values(&s))
    })
}

/// Gemini's group bars and resets.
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
    let resets = s
        .groups
        .iter()
        .flat_map(|g| {
            [
                (ResetWindow::FiveHour, GeminiWindow::FiveHour),
                (ResetWindow::Weekly, GeminiWindow::Weekly),
            ]
            .into_iter()
            .filter_map(|(window, kind)| {
                reset(ProviderId::Gemini, window, g.bucket(kind)?.resets_at)
            })
        })
        .collect();
    ProviderInsight {
        detail: if groups.is_empty() {
            CardDetail::Single
        } else {
            CardDetail::Groups(groups)
        },
        spend: None,
        resets,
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

/// OpenCode's split by model family, its locally priced month and its resets.
pub fn opencode_values(s: &OpenCodeSnapshot) -> ProviderInsight {
    ProviderInsight {
        detail: family_split(
            s.headline_models()
                .iter()
                .map(|m| (m.model_id.as_str(), m.percent_of_window)),
            true,
        ),
        spend: s.has_local_stats().then_some(SpendInput {
            provider: ProviderId::OpenCode,
            usd: s.monthly_estimated_usd,
            estimated: true,
        }),
        resets: s
            .windows
            .iter()
            .filter_map(|w| {
                let window = match w.kind {
                    WindowKind::Rolling5h => ResetWindow::FiveHour,
                    WindowKind::Weekly => ResetWindow::Weekly,
                    WindowKind::Monthly => ResetWindow::Monthly,
                };
                reset(ProviderId::OpenCode, window, w.resets_at)
            })
            .collect(),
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

/// OpenRouter's split by model family, this UTC month's spend and the key
/// limit's reset.
pub fn openrouter_values(s: &OpenRouterSnapshot, now: DateTime<Utc>) -> ProviderInsight {
    let month: f64 = s
        .spend_by_utc_day
        .iter()
        .filter(|(day, _)| (day.year(), day.month()) == (now.year(), now.month()))
        .map(|(_, usd)| usd)
        .sum();
    let window = match s.limit_reset {
        Some(LimitReset::Weekly) => Some(ResetWindow::Weekly),
        Some(LimitReset::Monthly) => Some(ResetWindow::Monthly),
        Some(LimitReset::Daily | LimitReset::Other) | None => None,
    };
    ProviderInsight {
        detail: family_split(
            s.models
                .iter()
                .map(|m| (m.model_id.as_str(), m.percent_of_window)),
            true,
        ),
        spend: Some(SpendInput {
            provider: ProviderId::OpenRouter,
            usd: month,
            estimated: false,
        }),
        resets: window
            .and_then(|w| reset(ProviderId::OpenRouter, w, s.resets_at()))
            .into_iter()
            .collect(),
    }
}

/// [`openrouter_values`] of the latest snapshot.
pub fn openrouter_insight(poller: &Arc<OpenRouterUsagePoller>) -> InsightSource {
    let poller = Arc::clone(poller);
    Arc::new(move |now, _| {
        poller
            .snapshot()
            .map_or_else(ProviderInsight::default, |s| openrouter_values(&s, now))
    })
}
