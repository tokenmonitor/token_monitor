//! Grok's days counted from one reading to the next, so that the first day of a
//! history shows its use.

mod common;

use std::sync::{Arc, Mutex};

use chrono::{DateTime, TimeDelta, TimeZone as _, Utc};
use common::{Phone, fetchers, sign_in};
use tokenmon_core::storage::{FileBackedStringStore, TextStore};
use tokenmon_core::{BoxFuture, Clock, ManualClock, ProviderError};
use tokenmon_ios::grok_days::GrokDays;
use tokenmon_ios::{Column, Fetchers, Plan, TokenMon};
use tokenmon_provider_grok::history::{FileBacking, GrokHistoryStore};
use tokenmon_provider_grok::hourly::GrokHourly;
use tokenmon_provider_grok::models::WeeklyUsageSnapshot;
use tokenmon_provider_grok::poller::{GrokFetch, HourlySink as _};

fn at(day: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 3, day, 12, 0, 0)
        .single()
        .expect("a valid date")
}

/// Grok weeks that reset on Saturdays, the first on 14 March, with the use the
/// test sets.
struct Weekly {
    used: Mutex<f64>,
    clock: Arc<ManualClock>,
}

impl GrokFetch for Weekly {
    fn fetch(
        &self,
        _cookie_header: String,
        _account_email: Option<String>,
    ) -> BoxFuture<'_, Result<WeeklyUsageSnapshot, ProviderError>> {
        let used = *self.used.lock().expect("no test panics holding it");
        let now = self.clock.now();
        let mut resets_at = at(14);
        while resets_at <= now {
            resets_at += TimeDelta::days(7);
        }
        Box::pin(async move {
            let mut snapshot = WeeklyUsageSnapshot::new(now, used);
            snapshot.resets_at = Some(resets_at);
            Ok(snapshot)
        })
    }
}

async fn read(app: &TokenMon, grok: &Weekly, used: f64) {
    *grok.used.lock().expect("no test panics holding it") = used;
    app.refresh().await;
}

/// Tuesday's and Wednesday's columns: the week opens on Saturday.
fn days(app: &TokenMon) -> (Column, Column) {
    let chart = app.daily_chart(Plan::Grok, 0).expect("a chart");
    (chart.columns[3].clone(), chart.columns[4].clone())
}

/// The first day shows what was used while it was watched, and the next day
/// only its own.
#[tokio::test(flavor = "multi_thread")]
async fn the_first_day_counts_from_its_first_reading() {
    let phone = Phone::new();
    let clock = Arc::new(ManualClock::new(at(10)));
    let grok = Arc::new(Weekly {
        used: Mutex::new(0.0),
        clock: Arc::clone(&clock),
    });
    let app = phone.open_at(
        &(Arc::clone(&clock) as Arc<dyn Clock>),
        Fetchers {
            grok: Arc::clone(&grok) as Arc<dyn GrokFetch>,
            ..fetchers()
        },
    );
    sign_in(&app.sign_in(Plan::Grok), Plan::Grok);

    read(&app, &grok, 29.0).await;
    clock.set(at(10) + TimeDelta::minutes(5));
    read(&app, &grok, 31.0).await;
    let (tuesday, _) = days(&app);
    assert_eq!(tuesday.used.as_deref(), Some("2%"));

    clock.set(at(11));
    read(&app, &grok, 34.0).await;
    let (tuesday, wednesday) = days(&app);
    assert_eq!(tuesday.used.as_deref(), Some("2%"));
    assert_eq!(wednesday.used.as_deref(), Some("3%"));
}

/// A reading is on disk when its refresh ends, so the app that opens next
/// finds Grok's history.
#[tokio::test(flavor = "multi_thread")]
async fn a_restarted_app_finds_the_history() {
    let phone = Phone::new();
    let clock = Arc::new(ManualClock::new(at(10)));
    let grok = Arc::new(Weekly {
        used: Mutex::new(0.0),
        clock: Arc::clone(&clock),
    });
    let app = phone.open_at(
        &(Arc::clone(&clock) as Arc<dyn Clock>),
        Fetchers {
            grok: Arc::clone(&grok) as Arc<dyn GrokFetch>,
            ..fetchers()
        },
    );
    sign_in(&app.sign_in(Plan::Grok), Plan::Grok);
    read(&app, &grok, 29.0).await;
    clock.set(at(11));
    read(&app, &grok, 34.0).await;
    drop(app);

    let folder = phone.data.as_ref().expect("the app's folder").path();
    let history = GrokHistoryStore::open(
        Some(Box::new(FileBacking::in_dir(folder))),
        clock as Arc<dyn Clock>,
    );
    let used: Vec<f64> = history
        .all_snapshots()
        .iter()
        .map(|row| row.used_percent)
        .collect();
    assert_eq!(used, [29.0, 34.0]);
}

/// A day with a reading in the history keeps its figure after the list of days
/// read has dropped it, 41 days on; a day nobody read stays blank.
#[tokio::test(flavor = "multi_thread")]
async fn a_day_in_the_history_is_not_blank() {
    let phone = Phone::new();
    let clock = Arc::new(ManualClock::new(at(10)));
    let grok = Arc::new(Weekly {
        used: Mutex::new(0.0),
        clock: Arc::clone(&clock),
    });
    let app = phone.open_at(
        &(Arc::clone(&clock) as Arc<dyn Clock>),
        Fetchers {
            grok: Arc::clone(&grok) as Arc<dyn GrokFetch>,
            ..fetchers()
        },
    );
    sign_in(&app.sign_in(Plan::Grok), Plan::Grok);
    read(&app, &grok, 29.0).await;
    clock.set(at(11));
    read(&app, &grok, 29.0).await;
    clock.set(at(11) + TimeDelta::days(41));
    read(&app, &grok, 5.0).await;

    let march = app.daily_chart(Plan::Grok, -6).expect("a chart");
    let (monday, wednesday) = (&march.columns[2], &march.columns[4]);
    assert_eq!(wednesday.title, "Wednesday, Mar 11");
    assert_eq!(wednesday.used.as_deref(), Some("0%"));
    assert_eq!(monday.used, None);
}

/// Clearing Grok's counts, as a change of account does, forgets the days too.
#[test]
fn clearing_forgets_the_days() {
    let folder = tempfile::tempdir().expect("a temporary folder");
    let clock: Arc<dyn Clock> = Arc::new(ManualClock::new(at(10)));
    let text: Arc<dyn TextStore> = Arc::new(FileBackedStringStore::new(folder.path(), "usage_"));
    let days = GrokDays::open(
        Arc::new(GrokHourly::open(Arc::clone(&text), &clock)),
        text,
        Arc::clone(&clock),
    );
    days.record(29.0, at(10));
    days.record(31.0, at(10) + TimeDelta::minutes(5));
    assert_eq!(days.spent_by_day().values().sum::<f64>(), 2.0);
    days.clear();
    assert!(days.spent_by_day().is_empty());
}
