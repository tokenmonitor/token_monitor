//! How each provider's snapshot divides its All tab card.
#![allow(clippy::unwrap_used, clippy::float_cmp, clippy::assert_is_empty)]

use std::collections::BTreeMap;

use chrono::{DateTime, Duration, NaiveDate, TimeZone, Utc};
use tokenmon_app::insights::*;
use tokenmon_core::storage::tokens::TokenBatch;
use tokenmon_provider_gemini::{GeminiSnapshot, QuotaBucket, QuotaGroup, WindowKind};
use tokenmon_provider_openrouter::{LimitReset, ModelUsage, OpenRouterSnapshot};
use tokenmon_ui::panels::overview::CardDetail;

fn now() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 10, 14, 12, 0, 0).unwrap()
}

fn parts(insight: &ProviderInsight) -> Vec<(&str, f64)> {
    match &insight.detail {
        CardDetail::Split(split) => split
            .parts
            .iter()
            .map(|p| (p.label.as_str(), p.weight))
            .collect(),
        CardDetail::Single | CardDetail::Groups(_) => Vec::new(),
    }
}

/// Each Gemini group with a weekly window is a row on the card.
#[test]
fn test_gemini_groups_become_card_rows() {
    let bucket = |window, remaining, hours| QuotaBucket {
        id: String::new(),
        name: String::new(),
        window,
        remaining_fraction: remaining,
        resets_at: Some(now() + Duration::hours(hours)),
    };
    let group = |name: &str, buckets| QuotaGroup {
        name: name.to_owned(),
        description: None,
        buckets,
    };
    let insight = gemini_values(&GeminiSnapshot {
        groups: vec![
            group(
                "Gemini Models",
                vec![
                    bucket(WindowKind::FiveHour, 1.0, 1),
                    bucket(WindowKind::Weekly, 0.75, 30),
                ],
            ),
            group(
                "Claude and GPT models",
                vec![bucket(WindowKind::Weekly, 0.5, 40)],
            ),
        ],
        fetched_at: now(),
    });
    let CardDetail::Groups(groups) = &insight.detail else {
        panic!("expected group rows");
    };
    let rows: Vec<(&str, f64)> = groups
        .iter()
        .map(|g| (g.title.as_str(), g.used_percent))
        .collect();
    assert_eq!(
        rows,
        [("Gemini Models", 25.0), ("Claude and GPT models", 50.0)]
    );
}

fn openrouter(models: Vec<ModelUsage>) -> OpenRouterSnapshot {
    let day = |m, d| NaiveDate::from_ymd_opt(2026, m, d).unwrap();
    OpenRouterSnapshot {
        daily_tokens: TokenBatch::default(),
        key_label: None,
        is_management_key: false,
        is_free_tier: false,
        account_credits_usd: None,
        account_used_usd: None,
        key_usage_usd: 0.0,
        key_usage_daily_usd: 0.0,
        key_usage_weekly_usd: 0.0,
        key_usage_monthly_usd: 0.0,
        key_limit_usd: None,
        key_limit_remaining_usd: None,
        limit_reset: Some(LimitReset::Daily),
        budget_source: None,
        budget_usd: None,
        used_usd: 0.0,
        remaining_usd: None,
        models,
        spend_by_utc_day: BTreeMap::from([
            (day(9, 30), 7.0),
            (day(10, 1), 2.0),
            (day(10, 14), 3.0),
        ]),
        fetched_at: now(),
    }
}

fn used(id: &str, share: f64) -> ModelUsage {
    ModelUsage {
        model_id: id.to_owned(),
        activity_slug: id.to_owned(),
        requests: 1,
        prompt_tokens: 1,
        completion_tokens: 1,
        cost_usd: share,
        is_cost_estimated: false,
        percent_of_window: share,
    }
}

/// OpenRouter splits by model family, as an estimate.
#[test]
fn test_openrouter_split() {
    let insight = openrouter_values(&openrouter(vec![
        used("anthropic/claude-opus-5.5", 60.0),
        used("openai/gpt-6", 25.0),
        used("anthropic/claude-sonnet-5.6", 15.0),
    ]));
    assert_eq!(parts(&insight), [("Claude", 75.0), ("GPT", 25.0)]);
    assert!(matches!(&insight.detail, CardDetail::Split(s) if s.estimated));
    let none = openrouter_values(&openrouter(Vec::new()));
    assert_eq!(none.detail, CardDetail::Single);
}
