//! The log of what the phone read, which a Mac's history is continued with.

mod common;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use chrono::{DateTime, TimeDelta, TimeZone as _, Utc};
use common::{Phone, claude_cookies, fetchers, reset_at, sign_in, sign_in_with};
use tokenmon_core::history_sync::{Reading, SignInMark};
use tokenmon_core::{Clock, ManualClock, ProviderError, ProviderErrorContext};
use tokenmon_ios::reading_log::{LOG_DAYS, MAX_READINGS, ProviderLog, ReadingLog};
use tokenmon_ios::{Fetchers, Plan};
use tokenmon_provider_claude::{ClaudeUsageResponse, ClaudeUsageWindow};

fn noon() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 7, 15, 12, 0, 0)
        .single()
        .expect("a real instant")
}

fn read_back(phone: &Phone, plan: Plan) -> Option<ProviderLog> {
    let dir = phone.data.as_ref().expect("made by new").path();
    ReadingLog::open(dir, Arc::new(ManualClock::new(noon()))).of(plan)
}

fn week(used_percent: f64) -> ClaudeUsageWindow {
    ClaudeUsageWindow {
        used_percent,
        resets_at: Some(reset_at()),
        scope_name: None,
    }
}

/// The usual fetchers, with Claude failing while `refused` is set.
fn claude_refusable(refused: &Arc<AtomicBool>) -> Fetchers {
    let refused = Arc::clone(refused);
    Fetchers {
        claude: Arc::new(move |_| {
            let refused = refused.load(Ordering::SeqCst);
            Box::pin(async move {
                if refused {
                    return Err(ProviderError::Network(
                        ProviderErrorContext::Claude,
                        "offline".to_owned(),
                    ));
                }
                let response = ClaudeUsageResponse {
                    five_hour: Some(week(42.0)),
                    seven_day: Some(week(62.0)),
                    saved_resets: None,
                };
                Ok((response, Utc::now()))
            })
        }),
        ..fetchers()
    }
}

/// Each signed-in plan a Mac's history can continue is logged with the figures
/// its own count uses, and is there after a restart.
#[tokio::test(flavor = "multi_thread")]
async fn a_refresh_logs_what_claude_and_grok_read() {
    let phone = Phone::new();
    let app = phone.open();
    for plan in Plan::ALL {
        sign_in(&app.sign_in(plan), plan);
    }
    app.refresh().await;
    drop(app);
    let claude = read_back(&phone, Plan::Claude).expect("logged");
    let grok = read_back(&phone, Plan::Grok).expect("logged");
    let figures = |log: &ProviderLog| {
        let r = log.readings[0];
        (
            log.readings.len(),
            r.day_percent,
            r.hour_percent,
            r.resets_at,
        )
    };
    assert_eq!(figures(&claude), (1, 62.0, Some(42.0), Some(reset_at())));
    assert_eq!(figures(&grok), (1, 48.0, Some(48.0), Some(reset_at())));
    assert_ne!(claude.sign_in, grok.sign_in);
    assert_eq!(read_back(&phone, Plan::ChatGpt), None);
}

/// Nothing is logged of a plan that is not signed in.
#[tokio::test(flavor = "multi_thread")]
async fn a_signed_out_plan_logs_nothing() {
    let phone = Phone::new();
    let app = phone.open();
    app.refresh().await;
    for plan in Plan::ALL {
        assert_eq!(read_back(&phone, plan), None);
    }
    drop(app);
}

/// Signing out empties the plan's log, and the next sign-in's has its own
/// mark. The other plan's stays.
#[tokio::test(flavor = "multi_thread")]
async fn signing_out_ends_the_log() {
    let phone = Phone::new();
    let app = phone.open();
    sign_in(&app.sign_in(Plan::Claude), Plan::Claude);
    sign_in(&app.sign_in(Plan::Grok), Plan::Grok);
    app.refresh().await;
    let first = read_back(&phone, Plan::Claude).expect("logged");
    app.sign_out(Plan::Claude);
    assert_eq!(read_back(&phone, Plan::Claude), None);
    assert!(read_back(&phone, Plan::Grok).is_some());
    sign_in(&app.sign_in(Plan::Claude), Plan::Claude);
    app.refresh().await;
    let again = read_back(&phone, Plan::Claude).expect("logged");
    assert_ne!(again.sign_in, first.sign_in);
}

/// Signing in again, to another account or the same, ends the log even without
/// a sign-out, and the figures the app still holds of the old sign-in are not
/// logged while the new one cannot be read.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_sign_in_ends_the_log_and_takes_no_old_figures() {
    let phone = Phone::new();
    let refused = Arc::new(AtomicBool::new(false));
    let app = phone.open_with(claude_refusable(&refused));
    for organization in [Some("org-two"), Some("org-two"), None] {
        sign_in(&app.sign_in(Plan::Claude), Plan::Claude);
        refused.store(false, Ordering::SeqCst);
        app.refresh().await;
        assert!(read_back(&phone, Plan::Claude).is_some());
        let cookies = claude_cookies(organization);
        sign_in_with(&app.sign_in(Plan::Claude), Plan::Claude, &cookies);
        refused.store(true, Ordering::SeqCst);
        app.refresh().await;
        assert_eq!(read_back(&phone, Plan::Claude), None, "{organization:?}");
    }
}

fn reading(at: DateTime<Utc>, used: f64) -> Reading {
    Reading {
        at,
        day_percent: used,
        resets_at: Some(at + TimeDelta::days(3)),
        window_starts_at: None,
        hour_percent: Some(used),
    }
}

/// A reading whose reset time stays put, so only the figures tell two apart.
fn steady(minutes: i64, used: f64) -> Reading {
    Reading {
        resets_at: Some(reset_at()),
        ..reading(noon() + TimeDelta::minutes(minutes), used)
    }
}

fn log_in(dir: &std::path::Path) -> ReadingLog {
    let clock: Arc<dyn Clock> = Arc::new(ManualClock::new(noon()));
    ReadingLog::open(dir, clock)
}

fn kept(log: &ReadingLog) -> Vec<Reading> {
    log.of(Plan::Claude).map_or_else(Vec::new, |l| l.readings)
}

/// The same figures are kept once an hour; a change is always kept.
#[test]
fn a_reading_that_says_nothing_new_is_left_out() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let log = log_in(dir.path());
    let ticket = log.ticket(Plan::Claude);
    for (minutes, used) in [(0, 5.0), (10, 5.0), (20, 6.0), (30, 6.0), (60, 6.0)] {
        log.record(ticket, steady(minutes, used));
    }
    assert_eq!(
        kept(&log),
        [steady(0, 5.0), steady(20, 6.0), steady(60, 6.0)]
    );
}

/// The log reaches back forty days.
#[test]
fn readings_older_than_forty_days_are_dropped() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let log = log_in(dir.path());
    let ticket = log.ticket(Plan::Claude);
    let oldest = noon() - TimeDelta::days(LOG_DAYS);
    log.record(ticket, reading(oldest - TimeDelta::seconds(1), 1.0));
    log.record(ticket, reading(oldest, 2.0));
    log.record(ticket, reading(noon(), 3.0));
    let used: Vec<f64> = kept(&log).iter().map(|r| r.day_percent).collect();
    assert_eq!(used, [2.0, 3.0]);
}

/// A full log stays its size, the oldest reading making room.
#[test]
fn the_log_holds_a_bounded_number_of_readings() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let at = |i: usize| noon() + TimeDelta::seconds(i64::try_from(i).expect("small"));
    let full = ProviderLog {
        sign_in: SignInMark::generate().expect("random bytes"),
        readings: (0..MAX_READINGS).map(|i| reading(at(i), 4.0)).collect(),
    };
    let file = serde_json::to_vec(&BTreeMap::from([("claude", &full)])).expect("json");
    std::fs::write(dir.path().join("reading_log.json"), file).expect("writes");
    let log = log_in(dir.path());
    log.record(log.ticket(Plan::Claude), reading(at(MAX_READINGS), 4.0));
    let readings = kept(&log);
    assert_eq!(readings.len(), MAX_READINGS);
    assert_eq!(readings[0].at, at(1));
}

/// A reading made with a sign-in that has ended is not logged, and neither is
/// a figure that is not a count, which the file could not hold.
#[test]
fn an_ended_sign_in_and_a_broken_figure_are_not_logged() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let log = log_in(dir.path());
    let before = log.ticket(Plan::Claude);
    log.forget(Plan::Claude);
    log.record(before, steady(0, 5.0));
    assert_eq!(log.of(Plan::Claude), None);
    let now = log.ticket(Plan::Claude);
    log.record(now, steady(0, f64::NAN));
    log.record(now, steady(0, -1.0));
    let hours = Reading {
        hour_percent: Some(f64::INFINITY),
        ..steady(0, 1.0)
    };
    log.record(now, hours);
    assert_eq!(log.of(Plan::Claude), None);
}

/// A damaged file is read as an empty log, which the next reading replaces.
#[test]
fn a_damaged_log_starts_again() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    std::fs::write(dir.path().join("reading_log.json"), b"{\"claude\":").expect("writes");
    let log = log_in(dir.path());
    assert_eq!(log.of(Plan::Claude), None);
    log.record(log.ticket(Plan::Claude), steady(0, 5.0));
    assert_eq!(kept(&log_in(dir.path())), [steady(0, 5.0)]);
}
