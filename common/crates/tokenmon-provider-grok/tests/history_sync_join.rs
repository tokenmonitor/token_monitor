//! A phone that continues a Mac's Grok history. The Mac draws its days from
//! its history rows; the phone counts on from the Mac's last reading with the
//! daily store, given Grok's reset time.

use std::collections::BTreeMap;
use std::sync::Arc;

use chrono::{DateTime, Datelike as _, NaiveDate, TimeZone as _, Timelike as _, Utc};
use tokenmon_core::history_sync::{
    HourUsed, Merged, PhoneHistory, ProviderHistory, Reading, SignInMark, SyncDay, SyncKey, merge,
};
use tokenmon_core::storage::InMemoryStringStore;
use tokenmon_core::{Clock, ManualClock, ProviderId};
use tokenmon_provider_grok::calendar::LocalCalendar;
use tokenmon_provider_grok::daily::week;
use tokenmon_provider_grok::history::GrokHistoryStore;
use tokenmon_provider_grok::hourly::GrokHourly;
use tokenmon_provider_grok::models::WeeklyUsageSnapshot;
use tokenmon_provider_grok::poller::HourlySink as _;

/// Day and hour of July 2026, the percent used and the day the window resets.
type Read = (u32, u32, f64, u32);

/// Days of the month and their points.
type Days = &'static [(u32, f64)];

fn at(day: u32, hour: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 7, day, hour, 0, 0)
        .single()
        .expect("a real instant")
}

fn reading(&(day, hour, used, resets): &Read) -> Reading {
    Reading {
        at: at(day, hour),
        day_percent: used,
        resets_at: Some(at(resets, 9)),
        window_starts_at: None,
        hour_percent: Some(used),
    }
}

/// What the Mac keeps after reading `taken`: each week's bars from its history
/// rows, the hours of its hourly count, and that count's figure for the hour
/// of the last reading.
fn mac_keeps(taken: &[Read]) -> (Merged, Option<HourUsed>) {
    let clock = Arc::new(ManualClock::new(at(14, 0)));
    let shared = clock.clone() as Arc<dyn Clock>;
    let mut history = GrokHistoryStore::in_memory(shared.clone());
    let hourly = GrokHourly::open(Arc::new(InMemoryStringStore::default()), &shared);
    let mut kept = Merged::default();
    let mut hour_used = None;
    for &(day, hour, used, resets) in taken {
        clock.set(at(day, hour));
        let mut snapshot = WeeklyUsageSnapshot::new(at(day, hour), used);
        snapshot.resets_at = Some(at(resets, 9));
        history.append(snapshot);
        hourly.record(used, at(day, hour));
        let (_, weights) = hourly.read();
        let highest = kept
            .hours
            .entry(at(day, hour).date_naive())
            .or_insert([0.0; 24]);
        for (highest, now) in highest.iter_mut().zip(weights) {
            *highest = highest.max(now);
        }
        let slot = at(day, hour).hour() as usize;
        hour_used = Some(HourUsed {
            hour: u8::try_from(slot).expect("an hour"),
            used: weights[slot],
        });
    }
    let cal = LocalCalendar::new(clock.as_ref());
    let rows = history.all_snapshots().to_vec();
    let current = rows.last();
    // The older week first, so that the newer one wins a shared day.
    for offset in [-1_i64, 0] {
        let resets_at = current.and_then(|row| row.resets_at);
        let shown = week(&rows, current, offset, resets_at, &cal, clock.now()).expect("a week");
        for day in shown.days {
            let used: f64 = day.segments.iter().map(|s| s.percent_of_weekly).sum();
            if used > 0.0 {
                kept.days.insert(day.day_start.date_naive(), used);
            }
        }
    }
    (kept, hour_used)
}

/// The join of the file a Mac wrote after `seen` readings with the phone's
/// log of all of them.
fn joined(all: &[Read], seen: usize) -> Merged {
    let account = SyncKey::from_bytes(&[1; 32])
        .expect("32 bytes")
        .account_code(ProviderId::Grok, "a@example.com");
    let (kept, hour_used) = mac_keeps(&all[..seen]);
    let dates: std::collections::BTreeSet<NaiveDate> =
        kept.days.keys().chain(kept.hours.keys()).copied().collect();
    let sign_in = SignInMark::generate().expect("random");
    let mac = ProviderHistory {
        provider: ProviderId::Grok,
        account,
        sign_in,
        last: reading(&all[seen - 1]),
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
    let log: Vec<Reading> = all.iter().map(reading).collect();
    let phone = PhoneHistory {
        account,
        sign_in,
        answer: None,
        days: &BTreeMap::new(),
        readings: &log,
    };
    let clock: Arc<dyn Clock> = Arc::new(ManualClock::new(at(27, 0)));
    merge(&mac, Some(phone), 7, &clock).expect("one account")
}

fn used(days: &BTreeMap<NaiveDate, f64>) -> Vec<(u32, f64)> {
    days.iter()
        .filter(|(_, used)| **used > 0.0)
        .map(|(date, used)| (date.day(), *used))
        .collect()
}

/// Runs of readings the join counts as the Mac does, wherever the Mac stops.
const ALIKE: [(&str, &[Read]); 5] = [
    (
        "a plain week",
        &[(14, 10, 10.0, 17), (15, 10, 25.0, 17), (16, 10, 41.0, 17)],
    ),
    (
        "a new week lower",
        &[(15, 10, 20.0, 17), (16, 10, 40.0, 17), (17, 11, 4.0, 24)],
    ),
    (
        "a new week higher",
        &[(15, 10, 1.0, 17), (16, 10, 3.0, 17), (17, 11, 6.0, 24)],
    ),
    (
        "use on both sides of the reset",
        &[(16, 10, 30.0, 17), (17, 7, 50.0, 17), (17, 11, 4.0, 24)],
    ),
    (
        "an early reset",
        &[(18, 10, 20.0, 24), (19, 10, 30.0, 24), (19, 13, 2.0, 26)],
    ),
];

/// Runs the two count differently: what the phone shows while the Mac has seen
/// only the first reading, and what the Mac shows.
const APART: [(&str, &[Read], Days, Days); 4] = [
    (
        "the first read of a week a day late",
        &[(16, 10, 3.0, 17), (18, 11, 6.0, 24)],
        &[(18, 6.0)],
        &[],
    ),
    (
        "an early reset with a higher figure",
        &[(18, 10, 1.0, 24), (19, 10, 3.0, 24), (19, 13, 8.0, 26)],
        &[(19, 7.0)],
        &[(19, 8.0)],
    ),
    (
        "a correction down within the week",
        &[(14, 10, 20.0, 17), (15, 10, 40.0, 17), (16, 10, 10.0, 17)],
        &[(15, 20.0), (16, 10.0)],
        &[(16, 10.0)],
    ),
    (
        "a figure that wobbles",
        &[
            (14, 10, 10.0, 17),
            (15, 9, 12.0, 17),
            (15, 12, 11.5, 17),
            (15, 15, 12.5, 17),
        ],
        &[(15, 3.0)],
        &[(15, 2.5)],
    ),
];

/// Wherever the Mac stops, the joined days and hours are the Mac's own.
#[test]
fn an_ordinary_week_and_its_resets_join_as_the_mac_counts() {
    for (name, all) in ALIKE {
        let (whole, _) = mac_keeps(all);
        for seen in 1..=all.len() {
            let merged = joined(all, seen);
            assert_eq!(used(&merged.days), used(&whole.days), "{name}, seen {seen}");
            assert_eq!(merged.hours, whole.hours, "{name}, seen {seen}");
        }
    }
}

/// The known differences, with today's figures, and the Mac's next file
/// putting its own days back.
#[test]
fn a_newer_file_replaces_what_the_phone_counted_differently() {
    for (name, all, phone, mac) in APART {
        assert_eq!(used(&mac_keeps(all).0.days), mac, "{name}: the Mac");
        assert_eq!(used(&joined(all, 1).days), phone, "{name}: the phone");
        assert_eq!(
            used(&joined(all, all.len()).days),
            mac,
            "{name}: newer file"
        );
        assert_eq!(
            joined(all, 1).hours,
            mac_keeps(all).0.hours,
            "{name}: hours"
        );
    }
}
