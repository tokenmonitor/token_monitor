//! Shared fixtures: a fixed instant, report builders and a fake source.

#![allow(dead_code)] // Each test binary uses a different subset.

use chrono::{DateTime, NaiveDate, TimeZone, Utc};
use tokenmon_core::ProviderId;
use tokenmon_mcp::handler::ReportSource;
use tokenmon_mcp::report::{
    DataState, HistoryDay, ModelUsage, ProviderHistory, ProviderReport, QuotaReport, QuotaWindow,
    WindowKind,
};

/// 2026-12-14 12:00 UTC.
pub fn now() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 14, 12, 0, 0)
        .single()
        .expect("valid instant")
}

/// `now()` plus `hours`.
pub fn in_hours(hours: i64) -> DateTime<Utc> {
    now() + chrono::Duration::hours(hours)
}

/// A fresh, enabled provider with `windows`.
pub fn fresh(provider: ProviderId, windows: Vec<QuotaWindow>) -> ProviderReport {
    ProviderReport {
        data_state: DataState::Fresh,
        signed_in: Some(true),
        last_refreshed_at: Some(now()),
        windows,
        ..ProviderReport::empty(provider)
    }
}

/// A weekly window at `used` percent resetting in `hours`.
pub fn weekly(used: f64, hours: i64) -> QuotaWindow {
    QuotaWindow::new(WindowKind::Weekly, used).resetting_at(Some(in_hours(hours)))
}

/// A five-hour window at `used` percent resetting in `hours`.
pub fn five_hour(used: f64, hours: i64) -> QuotaWindow {
    QuotaWindow::new(WindowKind::FiveHour, used).resetting_at(Some(in_hours(hours)))
}

/// A report at `now()`.
pub fn report(providers: Vec<ProviderReport>) -> QuotaReport {
    QuotaReport {
        generated_at: now(),
        providers,
    }
}

/// A source over a fixed report; history only for Claude.
pub struct FakeSource(pub QuotaReport);

impl ReportSource for FakeSource {
    fn quota(&self) -> QuotaReport {
        self.0.clone()
    }

    fn history(&self, provider: ProviderId, days: u32) -> Option<ProviderHistory> {
        (provider == ProviderId::Claude).then(|| ProviderHistory {
            provider,
            days: (0..days)
                .map(|i| HistoryDay {
                    date: NaiveDate::from_ymd_opt(2026, 12, 1).expect("valid date")
                        + chrono::Days::new(u64::from(i)),
                    used_percent: Some(f64::from(i)),
                    tokens: Some(1000 * u64::from(i)),
                    cost_usd: None,
                })
                .collect(),
            models: vec![ModelUsage {
                model: "claude-opus-5-5".to_owned(),
                tokens: Some(42),
                cost_usd: None,
                requests: None,
            }],
        })
    }
}

/// Claude 5h at 30% and weekly at 60%, ChatGPT weekly at 10%.
pub fn sample() -> QuotaReport {
    report(vec![
        fresh(
            ProviderId::Claude,
            vec![five_hour(30.0, 2), weekly(60.0, 48)],
        ),
        fresh(ProviderId::ChatGpt, vec![weekly(10.0, 100)]),
    ])
}
