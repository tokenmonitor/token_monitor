//! What each provider's snapshot adds to the All tab's comparisons.
#![allow(clippy::unwrap_used, clippy::float_cmp, clippy::assert_is_empty)]

use std::collections::BTreeMap;

use chrono::{DateTime, Duration, NaiveDate, TimeZone, Utc};
use tokenmon_app::insights::*;
use tokenmon_core::ProviderId;
use tokenmon_core::storage::tokens::TokenBatch;
use tokenmon_provider_chatgpt::{ChatGptSnapshot, UsageWindow};
use tokenmon_provider_cursor::{CursorCostStats, CursorSnapshot};
use tokenmon_provider_gemini::{GeminiSnapshot, QuotaBucket, QuotaGroup, WindowKind};
use tokenmon_provider_openrouter::{LimitReset, ModelUsage, OpenRouterSnapshot};
use tokenmon_ui::panels::insights::{ResetWindow, SpendInput};
use tokenmon_ui::panels::overview::CardDetail;

fn now() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 10, 14, 12, 0, 0).unwrap()
}

fn resets(insight: &ProviderInsight) -> Vec<ResetWindow> {
    insight.resets.iter().map(|r| r.window).collect()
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

/// Each Gemini group with a weekly window is a row on the card, and every
/// window with a reset is listed.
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
    assert_eq!(
        resets(&insight),
        [
            ResetWindow::FiveHour,
            ResetWindow::Weekly,
            ResetWindow::Weekly
        ]
    );
    assert_eq!(insight.spend, None);
}

/// ChatGPT's short window is the five-hour one; the other is weekly.
#[test]
fn test_chatgpt_names_windows_by_length() {
    let window = |seconds| {
        Some(UsageWindow {
            used_percent: 10.0,
            resets_at: Some(now() + Duration::hours(1)),
            window_seconds: seconds,
        })
    };
    let insight = chatgpt_values(&ChatGptSnapshot {
        fetched_at: now(),
        plan_name: None,
        allowed: true,
        limit_reached: false,
        primary: window(Some(18_000)),
        secondary: window(Some(604_800)),
        saved_resets: None,
    });
    assert_eq!(
        resets(&insight),
        [ResetWindow::FiveHour, ResetWindow::Weekly]
    );
    assert_eq!(insight.detail, CardDetail::Single);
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

/// OpenRouter splits by model family as an estimate, sums this month's spend
/// and lists no daily reset.
#[test]
fn test_openrouter_split_spend_and_resets() {
    let insight = openrouter_values(
        &openrouter(vec![
            used("anthropic/claude-opus-5.5", 60.0),
            used("openai/gpt-6", 25.0),
            used("anthropic/claude-sonnet-5.6", 15.0),
        ]),
        now(),
    );
    assert_eq!(parts(&insight), [("Claude", 75.0), ("GPT", 25.0)]);
    assert!(matches!(&insight.detail, CardDetail::Split(s) if s.estimated));
    assert_eq!(
        insight.spend,
        Some(SpendInput {
            provider: ProviderId::OpenRouter,
            usd: 5.0,
            estimated: false
        })
    );
    assert!(insight.resets.is_empty());
    let none = openrouter_values(&openrouter(Vec::new()), now());
    assert_eq!(none.detail, CardDetail::Single);
}

/// Cursor reports its metered cycle spend and billing-cycle reset.
#[test]
fn test_cursor_spend_and_cycle_reset() {
    let insight = cursor_values(&CursorSnapshot {
        fetched_at: now(),
        used_percent: 10.0,
        pools: Vec::new(),
        billing_cycle_start: None,
        billing_cycle_end: Some(now() + Duration::days(9)),
        membership_type: None,
        plan_used_usd: None,
        plan_limit_usd: None,
        on_demand_enabled: false,
        on_demand_used_usd: None,
        on_demand_limit_usd: None,
        bot_cost_stats: None,
        cost_stats: Some(CursorCostStats {
            metered_cycle_usd: 12.5,
            cycle_tokens: 0,
            cycle_input_tokens: 0,
            cycle_output_tokens: 0,
        }),
        account_email: None,
        utc_tokens: TokenBatch::default(),
        daily_tokens: BTreeMap::new(),
    });
    assert_eq!(insight.spend.as_ref().unwrap().usd, 12.5);
    assert_eq!(resets(&insight), [ResetWindow::Monthly]);
}

/// Gemini groups with no weekly window leave the card its single bar; their
/// other resets are still listed.
#[test]
fn test_gemini_without_weekly_windows_keeps_one_bar() {
    let insight = gemini_values(&GeminiSnapshot {
        groups: vec![QuotaGroup {
            name: "Gemini Models".to_owned(),
            description: None,
            buckets: vec![QuotaBucket {
                id: String::new(),
                name: String::new(),
                window: WindowKind::FiveHour,
                remaining_fraction: 0.5,
                resets_at: Some(now() + Duration::hours(1)),
            }],
        }],
        fetched_at: now(),
    });
    assert_eq!(insight.detail, CardDetail::Single);
    assert_eq!(resets(&insight), [ResetWindow::FiveHour]);
}
