//! The Gemini typed source: one chart per quota group, fed by a poller over a
//! scripted `agy`.

mod common;

use std::sync::{Arc, Mutex};

use chrono::NaiveDate;
use common::{env, query};
use tokenmon_app::sources::{SnapshotView, gemini_source};
use tokenmon_core::BoxFuture;
use tokenmon_core::settings::Settings;
use tokenmon_core::storage::InMemoryStringStore;
use tokenmon_provider_gemini::{
    GeminiAccess, GeminiPollerConfig, GeminiUsagePoller, RunError, UsageSource,
};
use tokenmon_ui::panels::gemini::GeminiSnapshotInput;

struct Agy(Mutex<String>);

impl UsageSource for Agy {
    fn fetch(&self) -> BoxFuture<'_, Result<String, RunError>> {
        let text = self.0.lock().expect("agy script lock").clone();
        Box::pin(async move { Ok(text) })
    }
}

/// `agy usage --json` for two groups: the Gemini weekly window at `gemini`
/// percent used (reset `gemini_reset`), and the Claude and GPT one at `third`.
fn agy_json(gemini: f64, gemini_reset: &str, third: f64, third_reset: &str) -> String {
    let group = |name: &str, used: f64, reset: &str| {
        format!(
            r#"{{"name":"{name}","buckets":[{{"id":"w","name":"Weekly Limit Remaining","window":"weekly","remaining_fraction":{},"reset_time":"{reset}"}}]}}"#,
            1.0 - used / 100.0
        )
    };
    format!(
        r#"{{"command":{{"name":"usage","data":{{"groups":[{},{}]}}}}}}"#,
        group("Gemini Models", gemini, gemini_reset),
        group("Claude and GPT models", third, third_reset)
    )
}

fn poller(env: &common::Env, agy: &Arc<Agy>) -> Arc<GeminiUsagePoller> {
    GeminiUsagePoller::new(GeminiPollerConfig {
        source: agy.clone(),
        clock: env.dyn_clock(),
        access: GeminiAccess::new(),
        is_enabled: Arc::new(|| true),
        poll_interval: Arc::new(|_| None),
        store: Arc::new(InMemoryStringStore::default()),
    })
}

fn groups(view: SnapshotView) -> GeminiSnapshotInput {
    match view {
        SnapshotView::Gemini(Some(input)) => input,
        other => panic!("expected a Gemini snapshot, got {other:?}"),
    }
}

fn date(m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, m, d).expect("a date")
}

/// A group nobody used shows seven empty days starting today; there is no
/// reset to anchor on, so no earlier page either.
#[tokio::test]
async fn an_unused_group_charts_seven_empty_days_from_today() {
    let e = env();
    let agy = Arc::new(Agy(Mutex::new(agy_json(
        0.0,
        "2026-10-21T15:00:00Z",
        0.0,
        "1970-01-01T00:00:00Z",
    ))));
    let poller = poller(&e, &agy);
    let source = gemini_source(&poller);
    let clock = e.dyn_clock();
    assert_eq!(
        source(&query(clock.as_ref(), 0, Settings::default())),
        SnapshotView::Gemini(None)
    );
    poller.perform_refresh().await;
    let input = groups(source(&query(clock.as_ref(), 0, Settings::default())));
    let chart = input.groups[0].daily.as_ref().expect("a chart");
    assert_eq!(chart.days.len(), 7);
    assert_eq!(chart.days[0].date, date(10, 14));
    assert!(chart.days.iter().all(|d| d.spent == 0.0));
    assert_eq!(chart.arrows.map(|a| a.previous), Some(false));
    assert_eq!(chart.later_days, 0);
}

/// Once a group is in use, its first bar is the day its weekly window began
/// (the reset less seven days) and the usage lands on the day it happened.
#[tokio::test]
async fn a_group_in_use_opens_its_chart_on_the_window_start() {
    let e = env();
    let agy = Arc::new(Agy(Mutex::new(agy_json(
        0.0,
        "2026-10-21T15:00:00Z",
        0.0,
        "1970-01-01T00:00:00Z",
    ))));
    let poller = poller(&e, &agy);
    let source = gemini_source(&poller);
    let clock = e.dyn_clock();
    poller.perform_refresh().await;
    *agy.0.lock().expect("agy script lock") =
        agy_json(10.0, "2026-10-21T15:00:00Z", 0.0, "1970-01-01T00:00:00Z");
    poller.perform_refresh().await;
    let input = groups(source(&query(clock.as_ref(), 0, Settings::default())));
    let gemini = input.groups[0].daily.as_ref().expect("a chart");
    assert_eq!(gemini.days[0].date, date(10, 14));
    assert_eq!(gemini.days[6].date, date(10, 20));
    assert!((gemini.days[0].spent - 10.0).abs() < 1e-9);
    assert!(gemini.pace.is_some());
    assert!(gemini.show_live_footer);
    assert_eq!(gemini.arrows.map(|a| a.next), Some(false));
    // The unused group is not anchored: its own page starts today, empty.
    let other = input.groups[1].daily.as_ref().expect("a chart");
    assert!(other.days.iter().all(|d| d.spent == 0.0));
}

/// Paging back moves every chart one window and turns the live footer off.
#[tokio::test]
async fn paging_back_shows_the_earlier_window() {
    let e = env();
    let agy = Arc::new(Agy(Mutex::new(agy_json(
        5.0,
        "2026-10-21T15:00:00Z",
        0.0,
        "1970-01-01T00:00:00Z",
    ))));
    let poller = poller(&e, &agy);
    let source = gemini_source(&poller);
    let clock = e.dyn_clock();
    poller.perform_refresh().await;
    let input = groups(source(&query(clock.as_ref(), -1, Settings::default())));
    let page = input.groups[0].daily.as_ref().expect("a chart");
    assert_eq!(page.days[0].date, date(10, 7));
    assert!(!page.show_live_footer);
    assert_eq!(page.arrows.map(|a| a.next), Some(true));
}
