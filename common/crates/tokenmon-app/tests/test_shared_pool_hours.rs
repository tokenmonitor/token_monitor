//! Usage Today on a shared pool, with all three Grok products reporting hours.
//! Every figure is made up.

mod common;

use std::sync::Arc;

use common::{Env, env, t0};
use tokenmon_app::overview::{OverviewStore, hour_columns, record_live};
use tokenmon_app::registry::ProviderRegistry;
use tokenmon_app::sources::{HourlySource, TodayPart};
use tokenmon_core::ProviderId;
use tokenmon_core::overview::{CursorDay, DayHourly, OverviewDaySeries};
use tokenmon_core::usage::Calendar;
use tokenmon_ui::panels::overview::HourSeries;

/// `value` in `hour`, zero in every other.
fn one_hour(hour: usize, value: f64) -> Vec<f64> {
    (0..24)
        .map(|h| if h == hour { value } else { 0.0 })
        .collect()
}

/// Grok, Grok Bot and Grok Build each report a rise in `hour`.
fn registry(env: &Env, hour: usize) -> ProviderRegistry {
    let day = Calendar::local(env.clock.as_ref()).date_of(t0());
    let hourly = move |percent| DayHourly {
        day,
        weights: one_hour(hour, percent),
    };
    let grok: HourlySource = Arc::new(move |_| Some(TodayPart::Grok(hourly(2.0))));
    let bot: HourlySource = Arc::new(move |_| Some(TodayPart::Grokbot(hourly(3.0))));
    let build: HourlySource = Arc::new(move |_| {
        Some(TodayPart::Cursor(CursorDay {
            day,
            quota_weights: one_hour(hour, 5.0),
            hour_tokens: (0..24).map(|h| i64::from(h == hour) * 900).collect(),
        }))
    });
    ProviderRegistry::new(Vec::new())
        .with_hourly(ProviderId::Grok, grok)
        .with_hourly(ProviderId::Grokbot, bot)
        .with_hourly(ProviderId::Cursor, build)
}

fn signed_in(shared: bool) -> Env {
    let env = env();
    env.sign_in(ProviderId::Grok);
    env.sign_in(ProviderId::Cursor);
    env.settings.set_shared_pool(shared);
    env
}

/// An empty history in a directory of its own.
fn store() -> (tempfile::TempDir, OverviewStore) {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = OverviewStore::open(dir.path());
    (dir, store)
}

fn record(env: &Env, store: &OverviewStore, hour: usize) -> OverviewDaySeries {
    record_live(
        store,
        &registry(env, hour),
        &env.settings.snapshot(),
        &env.sessions,
        t0(),
        env.clock.as_ref(),
    );
    let day = Calendar::local(env.clock.as_ref()).date_of(t0());
    store.series(day).unwrap_or_default()
}

fn drawn(series: &OverviewDaySeries, hour: usize) -> Vec<(HourSeries, f64, Option<u64>)> {
    hour_columns(series)
        .get(hour)
        .into_iter()
        .flatten()
        .map(|a| (a.series, a.quota_percent, a.tokens))
        .collect()
}

/// A shared pool's hour is drawn once, as Grok, from Grok Bot's readings.
#[test]
fn test_shared_pool_hour_counts_the_pool_once() {
    let env = signed_in(true);
    for p in [ProviderId::Grok, ProviderId::Grokbot, ProviderId::Cursor] {
        assert!(env.settings.set_provider_enabled(p, true).is_ok());
    }
    let (_dir, store) = store();
    let series = record(&env, &store, 9);
    assert_eq!(drawn(&series, 9), [(HourSeries::Grok, 3.0, None)]);
    assert!(series.weights.is_empty());
}

/// The combined tab alone records the pool's hours.
#[test]
fn test_combined_tab_alone_records_the_pool_hours() {
    let env = signed_in(true);
    let (_dir, store) = store();
    assert_eq!(
        drawn(&record(&env, &store, 9), 9),
        [(HourSeries::Grok, 3.0, None)]
    );
}

/// On the day of the switch, the hours recorded before it keep their products
/// and later hours draw the pool.
#[test]
fn test_switch_day_keeps_the_hours_recorded_before_the_pool() {
    let env = signed_in(false);
    for p in [ProviderId::Grok, ProviderId::Grokbot, ProviderId::Cursor] {
        assert!(env.settings.set_provider_enabled(p, true).is_ok());
    }
    let (_dir, store) = store();
    let before = [
        (HourSeries::Grok, 2.0, None),
        (HourSeries::Grokbot, 3.0, None),
        (HourSeries::Cursor, 5.0, Some(900)),
    ];
    assert_eq!(drawn(&record(&env, &store, 8), 8), before);
    env.settings.set_shared_pool(true);
    let series = record(&env, &store, 11);
    assert_eq!(drawn(&series, 8), before);
    assert_eq!(drawn(&series, 11), [(HourSeries::Grok, 3.0, None)]);
}
