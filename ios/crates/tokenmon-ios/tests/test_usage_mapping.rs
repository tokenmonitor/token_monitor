//! Fetched usage as the app's limits.

mod common;

use common::{Phone, reset_at, sign_in, state_of};
use tokenmon_ios::{Limit, Plan, Share};

fn limit(label: &str, used_percent: f64, weekly: bool) -> Limit {
    Limit {
        label: label.to_owned(),
        used_percent,
        resets_at: Some(reset_at().timestamp()),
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
    let share = |name: &str, percent| Share {
        name: name.to_owned(),
        percent,
    };
    assert_eq!(grok.breakdown, [share("Chat", 21.0), share("Build", 14.0)]);
    drop(app);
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
