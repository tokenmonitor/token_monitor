//! A phone that continues a Mac's history counts as the Mac would have.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use chrono::{DateTime, NaiveDate, TimeZone as _, Timelike as _, Utc};
use tokenmon_core::history_sync::{
    HourUsed, Merged, PhoneHistory, ProviderHistory, Reading, SignInMark, SyncDay, SyncKey, merge,
};
use tokenmon_core::settings::{AppSettings, SettingsFile};
use tokenmon_core::storage::{DailyQuotaDeltaStore, HourlyDeltaActivityStore, InMemoryStringStore};
use tokenmon_core::{
    AuthEventListener, AuthSession, AuthSessionState, CapturedSession, Clock, CredentialStoreError,
    ManualClock, ProviderAuthSession, ProviderId, ProviderUsagePoller as _, SessionGeneration,
};
use tokenmon_provider_claude::{
    ClaudePollerDeps, ClaudeUsagePoller, ClaudeUsageResponse, ClaudeUsageWindow, no_code_usage,
};

/// A session that stays signed in.
struct SignedIn(Mutex<AuthSessionState>);

impl SignedIn {
    fn new() -> Arc<Self> {
        let mut state = AuthSessionState::default();
        state.mark_signed_in(None);
        Arc::new(Self(Mutex::new(state)))
    }
}

impl AuthSession for SignedIn {
    fn cookie_header(&self) -> Option<String> {
        Some("sessionKey=live".to_owned())
    }
    fn state(&self) -> AuthSessionState {
        self.0.lock().expect("not poisoned").clone()
    }
    fn record_auth_failure(&self, _reason: &str) -> bool {
        false
    }
    fn record_auth_success(&self) {}
    fn is_current(&self, generation: SessionGeneration) -> bool {
        self.state().is_current(generation)
    }
    fn add_listener(&self, _listener: Arc<dyn AuthEventListener>) {}
}

impl ProviderAuthSession for SignedIn {
    fn set_needs_sign_in(&self, _needs: bool) {}
    fn save_account_email(&self, _email: &str) {}
    fn note_account_identity(&self, _identity: &str) {}
    fn apply_refreshed_cookies(&self, _set_cookie_headers: &[String]) {}
    fn mark_session_invalid(&self, _reason: Option<&str>) {}
    fn sign_out(&self) {}
    fn save(&self, _cookie_header: &str) -> Result<(), CredentialStoreError> {
        Ok(())
    }
    fn adopt(&self, _captured: &CapturedSession) -> Result<(), CredentialStoreError> {
        Ok(())
    }
    fn refresh_from_disk(&self) {}
    fn workspace_id(&self) -> Option<String> {
        None
    }
    fn set_workspace_id(&self, _id: &str) {}
}

/// July 2026, UTC.
fn at(day: u32, hour: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 7, day, hour, 0, 0)
        .single()
        .expect("a real instant")
}

/// The week's and the five hours' figures at one time, and when the week
/// resets.
fn reading(day: u32, hour: u32, week: f64, hours: f64, reset: (u32, u32)) -> Reading {
    Reading {
        at: at(day, hour),
        day_percent: week,
        resets_at: Some(at(reset.0, reset.1)),
        window_starts_at: None,
        hour_percent: Some(hours),
    }
}

/// Sleeps, five-hour resets, midnights, a weekly rollover, an early reset and
/// a day nobody read.
fn readings() -> Vec<Reading> {
    let (first, second, early) = ((17, 9), (24, 9), (26, 12));
    vec![
        reading(14, 10, 10.0, 20.0, first),
        reading(14, 11, 14.0, 45.0, first),
        reading(14, 16, 18.0, 10.0, first),
        reading(15, 14, 25.0, 60.0, first),
        reading(15, 23, 30.0, 5.0, first),
        reading(16, 0, 33.0, 25.0, first),
        reading(16, 8, 41.0, 8.0, first),
        reading(17, 7, 50.0, 90.0, first),
        reading(17, 11, 4.0, 30.0, second),
        reading(17, 15, 9.0, 55.0, second),
        reading(19, 10, 30.0, 10.0, second),
        reading(19, 13, 2.0, 12.0, early),
        reading(19, 16, 6.0, 40.0, early),
        reading(22, 10, 20.0, 50.0, early),
        reading(22, 11, 22.0, 58.0, early),
    ]
}

/// What the Mac keeps after the poller reads `taken`, and what its hourly
/// count holds for the hour of the last one.
async fn mac_keeps(taken: &[Reading]) -> (Merged, Option<HourUsed>) {
    let clock = Arc::new(ManualClock::new(at(14, 0)));
    let text = Arc::new(InMemoryStringStore::default());
    let answer: Arc<Mutex<Option<Reading>>> = Arc::default();
    let next = Arc::clone(&answer);
    let folder = tempfile::tempdir().expect("a temporary folder");
    let settings = SettingsFile::open(folder.path().join("settings.json"));
    let poller = ClaudeUsagePoller::new(ClaudePollerDeps {
        settings: Arc::new(AppSettings::new(Arc::new(settings))),
        auth: SignedIn::new(),
        hourly: HourlyDeltaActivityStore::new(text.clone(), "hours", clock.clone()),
        daily: DailyQuotaDeltaStore::new(text.clone(), "days", clock.clone()),
        clock: clock.clone(),
        fetch_usage: Arc::new(move |_| {
            let read = next.lock().expect("not poisoned").expect("a reading");
            Box::pin(async move {
                let window = |used_percent, resets_at| ClaudeUsageWindow {
                    used_percent,
                    resets_at,
                    scope_name: None,
                };
                let response = ClaudeUsageResponse {
                    five_hour: read.hour_percent.map(|used| window(used, None)),
                    seven_day: Some(window(read.day_percent, read.resets_at)),
                    saved_resets: None,
                };
                Ok((response, read.at))
            })
        }),
        load_code_usage: no_code_usage(),
    });
    let mut kept = Merged::default();
    let mut hour_used = None;
    for read in taken {
        clock.set(read.at);
        *answer.lock().expect("not poisoned") = Some(*read);
        poller.refresh_now().await;
        let hourly = HourlyDeltaActivityStore::new(text.clone(), "hours", clock.clone());
        let day = kept.hours.entry(read.at.date_naive()).or_insert([0.0; 24]);
        for (highest, now) in day.iter_mut().zip(hourly.hour_weights()) {
            *highest = highest.max(now);
        }
        let hour = read.at.hour() as usize;
        hour_used = Some(HourUsed {
            hour: u8::try_from(hour).expect("an hour"),
            used: hourly.hour_weights()[hour],
        });
    }
    let daily = DailyQuotaDeltaStore::new(text, "days", clock.clone());
    kept.days = daily
        .day_totals()
        .iter()
        .map(|(key, used)| (key.parse().expect("a day key"), *used))
        .collect();
    (kept, hour_used)
}

fn used(days: &BTreeMap<NaiveDate, f64>) -> Vec<(NaiveDate, f64)> {
    days.iter()
        .filter(|(_, used)| **used > 0.0)
        .map(|(date, used)| (*date, *used))
        .collect()
}

/// Wherever the Mac stops and the phone takes over, the joined days and hours
/// are the ones a Mac that never slept would have kept.
#[tokio::test]
async fn the_join_counts_as_the_mac_alone_would() {
    let all = readings();
    let (whole, _) = mac_keeps(&all).await;
    assert!(whole.days.len() > 3, "the Mac counted");
    let account = SyncKey::from_bytes(&[1; 32])
        .expect("32 bytes")
        .account_code(ProviderId::Claude, "org");
    let clock: Arc<dyn Clock> = Arc::new(ManualClock::new(at(27, 0)));
    for cut in 1..=all.len() {
        let (kept, hour_used) = mac_keeps(&all[..cut]).await;
        let dates: BTreeSet<NaiveDate> =
            kept.days.keys().chain(kept.hours.keys()).copied().collect();
        let sign_in = SignInMark::generate().expect("random");
        let mac = ProviderHistory {
            provider: ProviderId::Claude,
            account,
            sign_in,
            last: all[cut - 1],
            hour_used,
            days: dates
                .into_iter()
                .map(|date| SyncDay {
                    date,
                    used: kept.days.get(&date).copied().unwrap_or(0.0),
                    hours: kept.hours.get(&date).copied().unwrap_or([0.0; 24]),
                })
                .collect(),
            models: None,
            pooled: false,
        };
        let phone = PhoneHistory {
            account,
            sign_in,
            answer: None,
            days: &BTreeMap::new(),
            readings: &all[cut..],
        };
        let merged = merge(&mac, Some(phone), 7, &clock).expect("one account");
        assert_eq!(used(&merged.days), used(&whole.days), "days, cut at {cut}");
        assert_eq!(merged.hours, whole.hours, "hours, cut at {cut}");
    }
}
