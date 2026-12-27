//! The models behind the headline percent: the month's Go models, else the
//! week's.
#![allow(clippy::unwrap_used)]

use chrono::{DateTime, Duration, TimeZone, Utc};
use tokenmon_provider_opencode::db::{MessageRow, Scan};
use tokenmon_provider_opencode::pricing::Tokens;
use tokenmon_provider_opencode::snapshot::{OpenCodeSnapshot, WindowKind};
use tokenmon_provider_opencode::stats::snapshot;

fn now() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 10, 28, 12, 0, 0).unwrap()
}

fn row(days_ago: i64, provider: &str, model: &str) -> MessageRow {
    MessageRow {
        date: now() - Duration::days(days_ago),
        session_id: "s".to_owned(),
        provider_id: provider.to_owned(),
        model_id: model.to_owned(),
        cost_usd: 1.0,
        tokens: Tokens {
            input: 1,
            output: 1,
            cache_read: 0,
            cache_write: 0,
        },
    }
}

fn ids(models: &[tokenmon_provider_opencode::snapshot::ModelUsage]) -> Vec<&str> {
    let mut ids: Vec<&str> = models.iter().map(|m| m.model_id.as_str()).collect();
    ids.sort_unstable();
    ids
}

fn sample() -> OpenCodeSnapshot {
    let scan = Scan {
        subscribed_at: Some(Utc.with_ymd_and_hms(2026, 10, 1, 0, 0, 0).unwrap()),
        rows: vec![
            row(0, "opencode-go", "glm"),
            row(20, "opencode-go", "kimi"),
            row(0, "opencode", "zen-model"),
            row(40, "opencode-go", "last-month"),
        ],
    };
    snapshot(&scan, now())
}

/// With a monthly window the headline covers the month's Go rows only.
#[test]
fn test_monthly_headline_uses_the_months_go_models() {
    let snap = sample();
    assert_eq!(ids(snap.headline_models()), ["glm", "kimi"]);
}

/// Without one the headline is weekly, and so are its models; a console
/// snapshot takes the local monthly list.
#[test]
fn test_weekly_fallback_and_console_merge() {
    let local = sample();
    let mut weekly = local.clone();
    weekly.windows.retain(|w| w.kind != WindowKind::Monthly);
    assert_eq!(ids(weekly.headline_models()), ["glm", "zen-model"]);
    let console = OpenCodeSnapshot {
        windows: local.windows.clone(),
        ..OpenCodeSnapshot::default()
    };
    let merged = console.merged_with_local(Some(&local));
    assert_eq!(ids(merged.headline_models()), ["glm", "kimi"]);
}
