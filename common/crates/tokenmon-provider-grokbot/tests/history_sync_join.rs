//! A phone that continues a Mac's history counts as the Mac would have.

use std::collections::BTreeMap;
use std::sync::Arc;

use chrono::{DateTime, NaiveDate, TimeZone as _, Timelike as _, Utc};
use tokenmon_core::history_sync::{
    HourUsed, Merged, PhoneHistory, ProviderHistory, Reading, SignInMark, SyncDay, SyncKey, merge,
};
use tokenmon_core::storage::{InMemoryStringStore, TextStore};
use tokenmon_core::{Clock, ManualClock, ProviderId};
use tokenmon_provider_grokbot::publish::GrokbotPublisher;
use tokenmon_provider_grokbot::{GrokbotEntitlement, GrokbotSnapshot};

/// July (or, past the 31st, August) 2026, UTC.
fn at(day: u32, hour: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 7, day, hour, 0, 0)
        .single()
        .expect("a real instant")
}

fn snapshot(read: (u32, u32), used: f64, window: (u32, u32)) -> GrokbotSnapshot {
    let start = at(window.0, window.1);
    GrokbotSnapshot {
        fetched_at: at(read.0, read.1),
        used_percent: used,
        period_start: Some(start),
        resets_at: Some(start + chrono::TimeDelta::days(7)),
        entitlement: GrokbotEntitlement::Cursor,
        account_email: None,
        has_included_allowance: true,
        is_unified: false,
    }
}

/// Sleeps, a midnight, a rollover, an early reset, and a rollover whose new
/// window is already past the old one's figure.
fn readings() -> Vec<GrokbotSnapshot> {
    let (first, second, early, last) = ((10, 9), (17, 9), (19, 12), (26, 12));
    vec![
        snapshot((14, 10), 10.0, first),
        snapshot((14, 11), 14.0, first),
        snapshot((14, 20), 18.0, first),
        snapshot((15, 14), 25.0, first),
        snapshot((15, 23), 30.0, first),
        snapshot((16, 0), 33.0, first),
        snapshot((16, 8), 41.0, first),
        snapshot((17, 7), 50.0, first),
        snapshot((17, 11), 4.0, second),
        snapshot((17, 15), 9.0, second),
        snapshot((19, 10), 30.0, second),
        snapshot((19, 13), 2.0, early),
        snapshot((19, 16), 6.0, early),
        snapshot((26, 10), 7.0, early),
        snapshot((26, 13), 8.0, last),
        snapshot((26, 15), 11.0, last),
    ]
}

/// What the Mac keeps after reading `taken`: the days of its own store and
/// each day's hours at their highest, as its 30-day history does.
fn mac_keeps(taken: &[GrokbotSnapshot]) -> (Merged, Option<HourUsed>) {
    let clock = Arc::new(ManualClock::new(at(10, 9)));
    let backing: Arc<dyn TextStore> = Arc::new(InMemoryStringStore::default());
    let mut mac = GrokbotPublisher::new(&backing, clock.clone() as Arc<dyn Clock>);
    let mut kept = Merged::default();
    for reading in taken {
        clock.set(reading.fetched_at);
        mac.publish(reading.clone());
        let hours = kept
            .hours
            .entry(reading.fetched_at.date_naive())
            .or_insert([0.0; 24]);
        for (highest, now) in hours.iter_mut().zip(mac.hourly().hour_weights()) {
            *highest = highest.max(now);
        }
    }
    kept.days = mac
        .daily()
        .day_totals()
        .iter()
        .map(|(key, used)| (key.parse().expect("a day key"), *used))
        .collect();
    let hour_used = taken.last().map(|last| {
        let hour = last.fetched_at.hour() as usize;
        HourUsed {
            hour: u8::try_from(hour).expect("an hour"),
            used: mac.hourly().hour_weights()[hour],
        }
    });
    (kept, hour_used)
}

fn reading(s: &GrokbotSnapshot) -> Reading {
    Reading {
        at: s.fetched_at,
        day_percent: s.used_percent,
        resets_at: s.resets_at,
        window_starts_at: s.period_start,
        hour_percent: Some(s.used_percent),
    }
}

/// Wherever the Mac stops and the phone takes over, the joined days and hours
/// are the ones a Mac that never slept would have kept.
#[test]
fn the_join_counts_as_the_mac_alone_would() {
    joins_at_every_cut(&readings());
}

/// The same when the Mac stops in the very hour of a rollover, where the
/// history still shows the old window's use and the Mac's count does not.
#[test]
fn a_stop_in_the_rollover_hour_counts_the_old_window_once() {
    // The first window resets at half past nine.
    let half = chrono::TimeDelta::minutes(30);
    let old = |read: (u32, u32), minutes, used| GrokbotSnapshot {
        fetched_at: at(read.0, read.1) + chrono::TimeDelta::minutes(minutes),
        period_start: Some(at(10, 9) + half),
        resets_at: Some(at(17, 9) + half),
        ..snapshot(read, used, (10, 9))
    };
    let new = |minutes, used| GrokbotSnapshot {
        fetched_at: at(17, 9) + chrono::TimeDelta::minutes(minutes),
        period_start: Some(at(17, 9) + half),
        resets_at: Some(at(24, 9) + half),
        ..snapshot((17, 9), used, (17, 9))
    };
    joins_at_every_cut(&[
        old((17, 7), 0, 45.0),
        old((17, 9), 10, 50.0),
        new(40, 4.0),
        new(50, 9.0),
    ]);
}

fn joins_at_every_cut(all: &[GrokbotSnapshot]) {
    let (whole, _) = mac_keeps(all);
    let account = SyncKey::from_bytes(&[1; 32])
        .expect("32 bytes")
        .account_code(ProviderId::Grokbot, "a@example.com");
    let clock: Arc<dyn Clock> = Arc::new(ManualClock::new(at(27, 0)));
    for cut in 1..=all.len() {
        let (kept, hour_used) = mac_keeps(&all[..cut]);
        let dates: std::collections::BTreeSet<NaiveDate> =
            kept.days.keys().chain(kept.hours.keys()).copied().collect();
        let sign_in = SignInMark::generate().expect("random");
        let mac = ProviderHistory {
            provider: ProviderId::Grokbot,
            account,
            sign_in,
            last: reading(&all[cut - 1]),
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
        let later: Vec<Reading> = all[cut..].iter().map(reading).collect();
        let phone = PhoneHistory {
            account,
            sign_in,
            answer: None,
            days: &BTreeMap::new(),
            readings: &later,
        };
        let merged = merge(&mac, Some(phone), 7, &clock).expect("one account");
        let used = |days: &BTreeMap<NaiveDate, f64>| {
            days.iter()
                .filter(|(_, used)| **used > 0.0)
                .map(|(date, used)| (*date, *used))
                .collect::<Vec<_>>()
        };
        assert_eq!(used(&merged.days), used(&whole.days), "days, cut at {cut}");
        assert_eq!(merged.hours, whole.hours, "hours, cut at {cut}");
    }
}
