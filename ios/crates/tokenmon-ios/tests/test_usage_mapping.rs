//! Fetched usage as the app's limits.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use chrono::Utc;
use common::{Phone, desktop_caption, fetchers, reset_at, sign_in, state_of};
use tokenmon_core::usage::SavedResets;
use tokenmon_core::{ProviderError, ProviderErrorContext};
use tokenmon_ios::{Fetchers, Limit, Plan};
use tokenmon_provider_claude::ClaudeUsageResponse;

fn limit(label: &str, used_percent: f64, weekly: bool) -> Limit {
    Limit {
        label: label.to_owned(),
        used_percent,
        resets_at: Some(reset_at().timestamp()),
        caption: desktop_caption(used_percent),
        weekly,
        short: !weekly,
    }
}

/// Each signed-in plan lists its short window and its weekly window, and the
/// weekly one stands for the plan.
#[tokio::test(flavor = "multi_thread")]
async fn a_refresh_lists_both_windows_of_each_plan() {
    let phone = Phone::new();
    let app = phone.open();
    for plan in Plan::ALL {
        sign_in(&app.sign_in(plan), plan);
    }
    let dashboard = app.refresh().await;
    let claude = state_of(&dashboard.plans, Plan::Claude);
    assert_eq!(
        claude.limits,
        [
            limit("5-Hour Window", 42.0, false),
            limit("Weekly", 62.0, true)
        ]
    );
    assert_eq!(claude.headline(), claude.limits.last());
    assert!(claude.updated_at.is_some());
    assert_eq!(claude.error, None);
    let chatgpt = state_of(&dashboard.plans, Plan::ChatGpt);
    assert_eq!(chatgpt.plan_name.as_deref(), Some("Plus"));
    assert_eq!(
        chatgpt.limits,
        [
            limit("5-Hour Window", 8.0, false),
            limit("Weekly", 24.0, true)
        ]
    );
    drop(app);
}

/// Grok has one weekly window and lists what used it, most first, leaving out
/// products that used nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_refresh_lists_the_grok_pool_and_its_products() {
    let phone = Phone::new();
    let app = phone.open();
    sign_in(&app.sign_in(Plan::Grok), Plan::Grok);
    let dashboard = app.refresh().await;
    let grok = state_of(&dashboard.plans, Plan::Grok);
    assert_eq!(grok.limits, [limit("Weekly", 48.0, true)]);
    let breakdown = grok.breakdown.as_ref().expect("products were used");
    let legend: Vec<_> = breakdown
        .legend
        .iter()
        .map(|s| (&*s.name, &*s.value))
        .collect();
    assert_eq!(legend, [("Chat", "21%"), ("Build", "14%")]);
    let filled: Vec<_> = breakdown.bar.iter().filter(|p| p.color.is_some()).collect();
    assert_eq!(filled.len(), 2);
    let whole: f64 = breakdown.bar.iter().map(|p| p.fraction).sum();
    assert!((whole - 1.0).abs() < 1e-9, "{whole}");
    assert_eq!(grok.pool_title.as_deref(), Some("Usage Pool Weekly"));
    drop(app);
}

/// The pool heading names the pool as the desktop does.
#[tokio::test(flavor = "multi_thread")]
async fn a_plan_page_is_headed_by_its_pool() {
    let phone = Phone::new();
    let app = phone.open();
    sign_in(&app.sign_in(Plan::Claude), Plan::Claude);
    let dashboard = app.refresh().await;
    let claude = state_of(&dashboard.plans, Plan::Claude);
    assert_eq!(claude.pool_title.as_deref(), Some("Usage Pool Mixed"));
    assert_eq!(claude.resets, None);
}

/// An account with saved limit resets gets the desktop's pill.
#[tokio::test(flavor = "multi_thread")]
async fn saved_resets_show_as_a_pill() {
    let app = Phone::new().open_with(Fetchers {
        claude: Arc::new(|_| {
            Box::pin(async {
                let response = ClaudeUsageResponse {
                    five_hour: None,
                    seven_day: None,
                    saved_resets: SavedResets::new(2, None),
                };
                Ok((response, Utc::now()))
            })
        }),
        ..fetchers()
    });
    sign_in(&app.sign_in(Plan::Claude), Plan::Claude);
    let dashboard = app.refresh().await;
    let pill = state_of(&dashboard.plans, Plan::Claude)
        .resets
        .clone()
        .expect("two are saved");
    assert_eq!((&*pill.label, &*pill.count), ("Resets available", "2"));
    assert!(!pill.expires_soon);
}

/// A signed-out plan has no figures and no error.
#[tokio::test(flavor = "multi_thread")]
async fn a_signed_out_plan_is_not_an_error() {
    let phone = Phone::new();
    let app = phone.open();
    let dashboard = app.refresh().await;
    for state in &dashboard.plans {
        assert!(!state.signed_in);
        assert_eq!(state.limits, []);
        assert_eq!(state.error, None);
    }
    drop(app);
}

/// A failed refresh keeps the plan's figures and says why it failed, which the
/// page shows in place of a time.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_refresh_keeps_the_limits_and_says_why() {
    let phone = Phone::new();
    let fail = Arc::new(AtomicBool::new(false));
    let failing = Arc::clone(&fail);
    let working = fetchers().claude;
    let app = phone.open_with(Fetchers {
        claude: Arc::new(move |cookies| {
            if failing.load(Ordering::SeqCst) {
                return Box::pin(async {
                    Err(ProviderError::Unauthorized(ProviderErrorContext::Claude))
                });
            }
            working(cookies)
        }),
        ..fetchers()
    });
    sign_in(&app.sign_in(Plan::Claude), Plan::Claude);
    app.refresh().await;
    let read = state_of(&app.dashboard().plans, Plan::Claude).clone();
    assert_eq!(read.error, None);
    fail.store(true, Ordering::SeqCst);
    app.refresh().await;
    let state = state_of(&app.dashboard().plans, Plan::Claude).clone();
    assert!(state.signed_in && state.error.is_some(), "{state:?}");
    assert_eq!(state.limits.len(), read.limits.len());
}
