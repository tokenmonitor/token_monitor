//! The days read belong to an account, as the daily history does. Claude names
//! its account with an organization cookie, which a sign-in may or may not
//! carry.

mod common;

use std::sync::Arc;

use chrono::{DateTime, TimeZone as _, Utc};
use common::{Phone, claude_cookies, fetchers, sign_in_with};
use tokenmon_core::{Clock, ManualClock};
use tokenmon_ios::{Fetchers, Plan, TokenMon};
use tokenmon_provider_claude::{ClaudeUsageResponse, ClaudeUsageWindow};

fn at(day: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 3, day, 12, 0, 0)
        .single()
        .expect("a valid date")
}

/// A Claude week that resets on Saturday 14 March, read on the test's clock.
fn weekly(clock: &Arc<ManualClock>) -> Fetchers {
    let clock = Arc::clone(clock);
    Fetchers {
        claude: Arc::new(move |_| {
            let now = clock.now();
            Box::pin(async move {
                let week = ClaudeUsageWindow {
                    used_percent: 20.0,
                    resets_at: Some(at(14)),
                    scope_name: None,
                };
                let response = ClaudeUsageResponse {
                    five_hour: None,
                    seven_day: Some(week),
                    saved_resets: None,
                };
                Ok((response, now))
            })
        }),
        ..fetchers()
    }
}

fn sign_in_as(app: &TokenMon, account: Option<&str>) {
    let cookies = claude_cookies(account);
    sign_in_with(&app.sign_in(Plan::Claude), Plan::Claude, &cookies);
}

/// Reads on Tuesday as `first`, signs out, reads on Wednesday as `second` and
/// says whether Tuesday still counts as read.
async fn tuesday_is_kept(first: Option<&str>, second: Option<&str>) -> bool {
    let phone = Phone::new();
    let clock = Arc::new(ManualClock::new(at(10)));
    let app = phone.open_at(&(Arc::clone(&clock) as Arc<dyn Clock>), weekly(&clock));
    sign_in_as(&app, first);
    app.refresh().await;
    app.sign_out(Plan::Claude);
    clock.set(at(11));
    sign_in_as(&app, second);
    app.refresh().await;
    let chart = app.daily_chart(Plan::Claude, 0).expect("a chart");
    // The week opens on Saturday, so Tuesday is the fourth column.
    assert!(chart.columns[4].used.is_some(), "Wednesday was read");
    chart.columns[3].used.is_some()
}

const ONE: Option<&str> = Some("organization-one");

/// Signing out and back in to the same account keeps the days.
#[tokio::test(flavor = "multi_thread")]
async fn the_same_account_keeps_its_days() {
    assert!(tuesday_is_kept(ONE, ONE).await);
}

/// A sign-in that names no account does not count as another one.
#[tokio::test(flavor = "multi_thread")]
async fn a_sign_in_without_an_account_name_keeps_the_days() {
    assert!(tuesday_is_kept(ONE, None).await);
}

/// An account named for the first time does not count as another one.
#[tokio::test(flavor = "multi_thread")]
async fn an_account_named_for_the_first_time_keeps_the_days() {
    assert!(tuesday_is_kept(None, ONE).await);
}

/// Another account starts with no days read.
#[tokio::test(flavor = "multi_thread")]
async fn another_account_starts_over() {
    assert!(!tuesday_is_kept(ONE, Some("organization-two")).await);
}
