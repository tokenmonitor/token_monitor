//! The daily budget chart the phone draws from its own readings.

mod common;

use std::sync::{Arc, Mutex, PoisonError};

use chrono::{DateTime, TimeZone as _, Utc};
use common::{Phone, fetchers, sign_in};
use tokenmon_core::{Clock, ManualClock};
use tokenmon_ios::{DailyChart, Fetchers, Plan, TokenMon, Tone};
use tokenmon_provider_claude::{ClaudeUsageResponse, ClaudeUsageWindow};

fn at(day: u32, hour: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 3, day, hour, 0, 0)
        .single()
        .expect("a valid date")
}

/// A week of Claude usage that resets on Saturday 14 March at 09:00, read on a
/// clock the test moves.
struct Week {
    phone: Phone,
    clock: Arc<ManualClock>,
    used: Arc<Mutex<f64>>,
}

impl Week {
    /// Wednesday 11 March.
    fn new() -> Self {
        Self {
            phone: Phone::new(),
            clock: Arc::new(ManualClock::new(at(11, 12))),
            used: Arc::new(Mutex::new(20.0)),
        }
    }

    fn open(&self) -> Arc<TokenMon> {
        let (clock, used) = (Arc::clone(&self.clock), Arc::clone(&self.used));
        let claude = Fetchers {
            claude: Arc::new(move |_| {
                let now = clock.now();
                let used = *used.lock().unwrap_or_else(PoisonError::into_inner);
                Box::pin(async move {
                    let window = ClaudeUsageWindow {
                        used_percent: used,
                        resets_at: Some(at(14, 9)),
                        scope_name: None,
                    };
                    let response = ClaudeUsageResponse {
                        five_hour: None,
                        seven_day: Some(window),
                        saved_resets: None,
                    };
                    Ok((response, now))
                })
            }),
            ..fetchers()
        };
        self.phone
            .open_at(&(Arc::clone(&self.clock) as Arc<dyn Clock>), claude)
    }

    async fn read(&self, app: &TokenMon, when: DateTime<Utc>, used: f64) -> DailyChart {
        self.clock.set(when);
        *self.used.lock().unwrap_or_else(PoisonError::into_inner) = used;
        app.refresh().await;
        app.daily_chart(Plan::Claude, 0).expect("a chart")
    }
}

fn used(chart: &DailyChart) -> Vec<Option<&str>> {
    chart
        .columns
        .iter()
        .filter(|c| !c.future)
        .map(|c| c.used.as_deref())
        .collect()
}

/// Days before the first reading are blank, not zero; the pace line still
/// speaks for the whole week, from the window's percentage.
#[tokio::test(flavor = "multi_thread")]
async fn days_never_read_are_blank() {
    let week = Week::new();
    let app = week.open();
    sign_in(&app.sign_in(Plan::Claude), Plan::Claude);
    let chart = week.read(&app, at(11, 12), 20.0).await;
    // Saturday to Tuesday were not read; Wednesday was.
    assert_eq!(used(&chart), [None, None, None, None, Some("0%")]);
    assert_eq!(chart.columns.len(), 7);
    assert_eq!(chart.tone, Some(Tone::Good));
    assert!(chart.footer.is_some(), "a pace line");
    assert!(chart.can_forecast);
}

/// Growth is credited to the day it was seen, a skipped day stays blank and the
/// days read are kept across a restart.
#[tokio::test(flavor = "multi_thread")]
async fn growth_lands_on_the_day_of_the_reading() {
    let week = Week::new();
    let app = week.open();
    sign_in(&app.sign_in(Plan::Claude), Plan::Claude);
    week.read(&app, at(11, 12), 20.0).await;
    drop(app);
    let app = week.open();
    let chart = week.read(&app, at(13, 12), 32.0).await;
    assert_eq!(
        used(&chart),
        [None, None, None, None, Some("0%"), None, Some("12%")]
    );
}

/// Signing out forgets the days read, and there is no chart without a session.
#[tokio::test(flavor = "multi_thread")]
async fn signing_out_forgets_the_days_read() {
    let week = Week::new();
    let app = week.open();
    sign_in(&app.sign_in(Plan::Claude), Plan::Claude);
    week.read(&app, at(10, 12), 20.0).await;
    app.sign_out(Plan::Claude);
    assert_eq!(app.daily_chart(Plan::Claude, 0), None);
    sign_in(&app.sign_in(Plan::Claude), Plan::Claude);
    let chart = week.read(&app, at(11, 12), 20.0).await;
    let before_today = &used(&chart)[..4];
    assert_eq!(before_today, [None; 4]);
}

/// Grok gets the chart from its own history.
#[tokio::test(flavor = "multi_thread")]
async fn grok_has_a_chart() {
    let phone = Phone::new();
    let app = phone.open();
    sign_in(&app.sign_in(Plan::Grok), Plan::Grok);
    assert_eq!(app.daily_chart(Plan::Grok, 0), None);
    app.refresh().await;
    let chart = app.daily_chart(Plan::Grok, 0).expect("a chart");
    assert_eq!(chart.columns.len(), 7);
}
