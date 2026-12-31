//! Joining the Mac's history to the phone's own readings.

mod common;

use std::collections::BTreeMap;
use std::sync::Arc;

use chrono::{DateTime, NaiveDate, TimeDelta, TimeZone as _, Utc};
use tokenmon_core::history_sync::{
    AccountCode, HourUsed, KeptApart, Merged, ModelSplit, PhoneHistory, ProviderHistory, Reading,
    ResetEvidence, SameAccountAnswer, SignInMark, Spend, SyncDay, SyncHistory, SyncKey, merge,
    reset_evidence, spend_to_show,
};
use tokenmon_core::{Clock, ManualClock, ProviderId};

/// July 2026, UTC.
fn at(day: u32, hour: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 7, day, hour, 0, 0)
        .single()
        .expect("a real instant")
}

fn date(day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 7, day).expect("a real date")
}

fn clock() -> Arc<dyn Clock> {
    Arc::new(ManualClock::new(at(20, 12)))
}

fn mac_sign_in() -> SignInMark {
    static MARK: std::sync::OnceLock<SignInMark> = std::sync::OnceLock::new();
    *MARK.get_or_init(|| SignInMark::generate().expect("random"))
}

fn phone_sign_in() -> SignInMark {
    static MARK: std::sync::OnceLock<SignInMark> = std::sync::OnceLock::new();
    *MARK.get_or_init(|| SignInMark::generate().expect("random"))
}

fn account(name: &str) -> Option<AccountCode> {
    SyncKey::from_bytes(&[1; 32])
        .expect("32 bytes")
        .account_code(ProviderId::Claude, name)
}

/// A reading of the week, resetting on the 17th, and of the five hours.
fn reading(day: u32, hour: u32, week: f64, hours: f64) -> Reading {
    let reset = if at(day, hour) < at(17, 9) { 17 } else { 24 };
    Reading {
        at: at(day, hour),
        day_percent: week,
        resets_at: Some(at(reset, 9)),
        window_starts_at: None,
        hour_percent: Some(hours),
    }
}

fn sync_day(day: u32, used: f64, hour: usize) -> SyncDay {
    let mut hours = [0.0; 24];
    hours[hour] = used;
    SyncDay {
        date: date(day),
        used,
        hours,
    }
}

/// The Mac read 40% of the week at 14:00 on the 15th, then slept.
fn mac() -> ProviderHistory {
    ProviderHistory {
        provider: ProviderId::Claude,
        account: account("org"),
        sign_in: mac_sign_in(),
        last: reading(15, 14, 40.0, 20.0),
        hour_used: None,
        days: vec![sync_day(14, 8.0, 10), sync_day(15, 10.0, 9)],
        models: None,
        pooled: false,
    }
}

fn joined(days: &[(u32, f64)], readings: &[Reading]) -> Merged {
    let days: BTreeMap<_, _> = days.iter().map(|&(d, used)| (date(d), used)).collect();
    let phone = PhoneHistory {
        account: account("org"),
        sign_in: phone_sign_in(),
        answer: None,
        days: &days,
        readings,
    };
    merge(&mac(), Some(phone), 7, &clock()).expect("one account")
}

fn days_of(merged: &Merged) -> Vec<(u32, f64)> {
    use chrono::Datelike as _;
    merged
        .days
        .iter()
        .map(|(d, used)| (d.day(), *used))
        .collect()
}

/// The phone counts on from the Mac's last reading: earlier readings of its own
/// add nothing, and later ones add only what the Mac did not see.
#[test]
fn a_mac_asleep_from_midday_is_continued_not_added_to() {
    let merged = joined(
        &[(15, 9.0)],
        &[reading(15, 13, 39.0, 18.0), reading(15, 18, 47.0, 35.0)],
    );
    assert_eq!(days_of(&merged), [(14, 8.0), (15, 17.0)]);
    let hours = merged.hours[&date(15)];
    assert_eq!((hours[9], hours[18]), (10.0, 15.0));
    assert_eq!(hours.iter().sum::<f64>(), 25.0);
}

/// Use after midnight is booked on the next day, days and hours alike.
#[test]
fn a_phone_reading_the_next_morning_starts_a_new_day() {
    let merged = joined(&[], &[reading(16, 8, 52.0, 30.0)]);
    assert_eq!(days_of(&merged), [(14, 8.0), (15, 10.0), (16, 12.0)]);
    assert_eq!(merged.hours[&date(16)][8], 10.0);
    assert_eq!(merged.hours[&date(15)][9], 10.0);
}

/// A weekly reset between the two readings counts the new week from zero, as
/// the desktop's own store does.
#[test]
fn a_reset_between_the_readings_counts_the_new_week() {
    let merged = joined(&[], &[reading(17, 11, 5.0, 5.0)]);
    assert_eq!(days_of(&merged), [(14, 8.0), (15, 10.0), (17, 5.0)]);
}

/// After a day without any reading the hours have no baseline, so the first
/// reading counts no hour; the day counter still carries over.
#[test]
fn hours_restart_after_a_day_unread() {
    let merged = joined(
        &[],
        &[reading(17, 1, 44.0, 40.0), reading(17, 2, 45.0, 46.0)],
    );
    let hours = merged.hours[&date(17)];
    assert_eq!((hours[1], hours[2]), (0.0, 6.0));
}

/// Days before the Mac's first stay the phone's; from then on the Mac's count.
#[test]
fn older_days_stay_the_phones() {
    let merged = joined(&[(1, 3.0), (14, 99.0), (15, 99.0)], &[]);
    assert_eq!(days_of(&merged), [(1, 3.0), (14, 8.0), (15, 10.0)]);
}

/// The result is worked out from the file and the whole log each time, so a
/// file that arrives late, or twice, gives the same days.
#[test]
fn a_late_or_repeated_file_gives_the_same_days() {
    let log = [
        reading(15, 18, 47.0, 35.0),
        reading(16, 8, 52.0, 10.0),
        reading(16, 20, 60.0, 30.0),
    ];
    let first = joined(&[], &log);
    assert_eq!(joined(&[], &log), first);
    assert_eq!(days_of(&first), [(14, 8.0), (15, 17.0), (16, 13.0)]);
}

/// A phone west of the Mac has not reached the Mac's new day, but the Mac's
/// last reading already counts its points: they go on the phone's day.
#[test]
fn a_mac_day_the_phone_has_not_reached_is_kept_on_its_day() {
    let mut ahead = mac();
    ahead.last = reading(16, 0, 43.0, 23.0);
    ahead.days.push(sync_day(16, 3.0, 0));
    let west = common::offset_clock(at(16, 0), -7) as Arc<dyn Clock>;
    let merged = merge(&ahead, None, 7, &west).expect("nothing to compare");
    assert_eq!(days_of(&merged), [(14, 8.0), (15, 13.0)]);
    let hours = merged.hours[&date(15)];
    assert_eq!((hours[9], hours[0]), (10.0, 3.0));
    assert_eq!(merged.hours.len(), 2);
}

/// A phone an hour west of the Mac draws the Mac's hour once, in the Mac's
/// slot, and counts its own later points in its own.
#[test]
fn a_phone_in_another_time_zone_does_not_draw_the_macs_hour_twice() {
    let mut east = mac();
    east.hour_used = Some(HourUsed {
        hour: 14,
        used: 10.0,
    });
    east.days = vec![sync_day(15, 10.0, 14)];
    let later = [Reading {
        at: at(15, 14) + TimeDelta::minutes(20),
        ..reading(15, 14, 42.0, 22.0)
    }];
    let days = BTreeMap::new();
    let phone = PhoneHistory {
        account: account("org"),
        sign_in: phone_sign_in(),
        answer: None,
        days: &days,
        readings: &later,
    };
    let west = common::offset_clock(at(15, 16), -1) as Arc<dyn Clock>;
    let hours = merge(&east, Some(phone), 7, &west)
        .expect("one account")
        .hours[&date(15)];
    assert_eq!((hours[13], hours[14]), (2.0, 10.0));
}

fn join_of(
    theirs: Option<AccountCode>,
    ours: Option<AccountCode>,
    answer: Option<SameAccountAnswer>,
) -> Option<KeptApart> {
    let mac = ProviderHistory {
        account: theirs,
        ..mac()
    };
    let days = BTreeMap::new();
    let phone = PhoneHistory {
        account: ours,
        sign_in: phone_sign_in(),
        answer,
        days: &days,
        readings: &[],
    };
    merge(&mac, Some(phone), 7, &clock()).err()
}

fn answered(same: bool) -> SameAccountAnswer {
    SameAccountAnswer {
        mac: mac_sign_in(),
        phone: phone_sign_in(),
        same,
    }
}

/// Two codes settle it: the same account joins without a question, and no
/// answer joins two different ones.
#[test]
fn account_codes_decide_where_both_devices_have_one() {
    let (org, other) = (account("org"), account("other"));
    assert_eq!(join_of(org, org, None), None);
    assert_eq!(join_of(org, org, Some(answered(false))), None);
    for answer in [None, Some(answered(true))] {
        assert_eq!(join_of(org, other, answer), Some(KeptApart::OtherAccount));
    }
}

/// Without both codes the histories stay apart until the user says yes.
#[test]
fn the_user_is_asked_where_a_device_cannot_name_the_account() {
    let org = account("org");
    for (theirs, ours) in [(None, org), (org, None), (None, None)] {
        assert_eq!(join_of(theirs, ours, None), Some(KeptApart::Unanswered));
        assert_eq!(join_of(theirs, ours, Some(answered(true))), None);
        assert_eq!(
            join_of(theirs, ours, Some(answered(false))),
            Some(KeptApart::Declined)
        );
    }
}

/// An answer covers the two sign-ins it was given for: a new sign-in on
/// either device asks again, after a yes or a no.
#[test]
fn an_answer_lapses_when_either_sign_in_changes() {
    for same in [true, false] {
        let given = answered(same);
        let new_on_mac = SameAccountAnswer {
            mac: SignInMark::generate().expect("random"),
            ..given
        };
        let new_on_phone = SameAccountAnswer {
            phone: SignInMark::generate().expect("random"),
            ..given
        };
        for stale in [new_on_mac, new_on_phone] {
            assert_eq!(
                join_of(None, None, Some(stale)),
                Some(KeptApart::Unanswered)
            );
        }
    }
}

/// The reset times word the question: the same within the usual skew, clearly
/// different, or no evidence once a window has ended.
#[test]
fn reset_times_are_evidence_only_while_both_windows_run() {
    let now = at(15, 14);
    let resetting = |at| Reading {
        resets_at: at,
        ..reading(15, 14, 40.0, 20.0)
    };
    let mac = resetting(Some(at(17, 9)));
    let evidence = |phone| reset_evidence(&mac, &resetting(phone), now);
    let off = |seconds| Some(at(17, 9) + TimeDelta::seconds(seconds));
    assert_eq!(evidence(off(300)), ResetEvidence::Agrees);
    assert_eq!(evidence(off(-301)), ResetEvidence::Differs);
    assert_eq!(evidence(Some(at(19, 9))), ResetEvidence::Differs);
    assert_eq!(evidence(None), ResetEvidence::Unknown);
    assert_eq!(evidence(Some(at(15, 9))), ResetEvidence::Unknown);
}

/// A provider the phone is not signed in to is drawn from the Mac alone.
#[test]
fn a_mac_only_provider_keeps_the_macs_days() {
    let merged = merge(&mac(), None, 7, &clock()).expect("nothing to compare");
    assert_eq!(days_of(&merged), [(14, 8.0), (15, 10.0)]);
    assert_eq!(merged.hours.len(), 2);
}

fn split_mac() -> ProviderHistory {
    ProviderHistory {
        models: ModelSplit::from_weights([("Opus", 3.0), ("Sonnet", 1.0)], true),
        ..mac()
    }
}

fn models_after(readings: &[Reading], clock: &Arc<dyn Clock>) -> Option<ModelSplit> {
    let days = BTreeMap::new();
    let phone = PhoneHistory {
        account: account("org"),
        sign_in: phone_sign_in(),
        answer: None,
        days: &days,
        readings,
    };
    let merged = merge(&split_mac(), Some(phone), 7, clock).expect("one account");
    merged.models
}

/// The Mac's model split is drawn only while the week it read still runs: not
/// after its reset time, and not once the phone has seen the week turn.
#[test]
fn a_model_split_lasts_as_long_as_the_week_it_was_read_in() {
    let during: Arc<dyn Clock> = Arc::new(ManualClock::new(at(16, 12)));
    let after: Arc<dyn Clock> = Arc::new(ManualClock::new(at(17, 10)));
    let whole = split_mac().models;
    assert_eq!(models_after(&[reading(16, 8, 45.0, 10.0)], &during), whole);
    assert_eq!(models_after(&[], &after), None);
    let early = Reading {
        resets_at: Some(at(22, 9)),
        ..reading(16, 9, 2.0, 5.0)
    };
    assert_eq!(models_after(&[early], &during), None);
}

fn spend(provider: ProviderId) -> Spend {
    Spend {
        provider,
        usd: 10.0,
        estimated: false,
    }
}

fn spenders(
    written_at: DateTime<Utc>,
    kept_apart: &[ProviderId],
    own_openrouter: bool,
    clock: &Arc<dyn Clock>,
) -> Vec<ProviderId> {
    let history = SyncHistory {
        written_at,
        providers: Vec::new(),
        spend: [
            ProviderId::Claude,
            ProviderId::GrokAll,
            ProviderId::OpenCode,
            ProviderId::OpenRouter,
        ]
        .map(spend)
        .to_vec(),
    };
    spend_to_show(&history, kept_apart, own_openrouter, clock)
        .iter()
        .map(|row| row.provider)
        .collect()
}

/// A kept-apart provider's spend is left out, and the shared pool's when
/// either of its readers is. The rest are the Mac's to show, but for
/// `OpenRouter` where the phone has its own figure.
#[test]
fn spend_follows_the_join() {
    let all = [
        ProviderId::Claude,
        ProviderId::GrokAll,
        ProviderId::OpenCode,
        ProviderId::OpenRouter,
    ];
    let shown = |apart: &[ProviderId], own| spenders(at(20, 11), apart, own, &clock());
    assert_eq!(shown(&[], false), all);
    assert_eq!(shown(&[ProviderId::Claude], false), all[1..]);
    for reader in [ProviderId::Grok, ProviderId::Grokbot] {
        assert_eq!(shown(&[reader], false), [all[0], all[2], all[3]]);
    }
    assert_eq!(shown(&[], true), all[..3]);
}

/// The month is the phone's for both times: a file written late on the 31st is
/// still July's where the phone is, or already August's.
#[test]
fn spend_of_another_month_is_not_shown() {
    let written = Utc
        .with_ymd_and_hms(2026, 7, 31, 23, 50, 0)
        .single()
        .expect("a real instant");
    let now = written + TimeDelta::minutes(20);
    let count = |hours| {
        let clock = common::offset_clock(now, hours) as Arc<dyn Clock>;
        spenders(written, &[], false, &clock).len()
    };
    assert_eq!(count(0), 0, "written in July, read in August");
    assert_eq!(count(-7), 4, "both in July");
    assert_eq!(count(1), 4, "both in August");
}

/// A Mac whose figures are the pool's fractions, last reading `used`.
fn pooled_mac(used: f64) -> ProviderHistory {
    ProviderHistory {
        provider: ProviderId::Grok,
        account: account("org"),
        pooled: true,
        last: reading(15, 9, used, used),
        ..mac()
    }
}

/// What the phone's whole percents add to the Mac's day.
fn booked(mac: &ProviderHistory, readings: &[Reading]) -> f64 {
    let days = BTreeMap::new();
    let phone = PhoneHistory {
        account: account("org"),
        sign_in: phone_sign_in(),
        answer: None,
        days: &days,
        readings,
    };
    let clock: Arc<dyn Clock> = Arc::new(ManualClock::new(at(16, 12)));
    let merged = merge(mac, Some(phone), 7, &clock).expect("one account");
    let total: f64 = merged.days.values().sum();
    total - mac.days.iter().map(|d| d.used).sum::<f64>()
}

/// The Mac's pool is read in fractions and the phone's in whole percents. A
/// whole figure just under the Mac's is the same usage, so the next percent
/// books only what is new, unless the file is not the pool's.
#[test]
fn a_whole_percent_just_under_the_pools_fraction_is_the_same_usage() {
    let mac = pooled_mac(37.92);
    let phone = [reading(15, 10, 37.0, 37.0), reading(15, 11, 38.0, 38.0)];
    assert!((booked(&mac, &phone) - 0.08).abs() < 1e-9);
    let plain = ProviderHistory {
        pooled: false,
        ..mac
    };
    assert!((booked(&plain, &phone) - 1.0).abs() < 1e-9);
}

/// A figure a point or more under is a real drop and is counted as one.
#[test]
fn a_real_drop_is_not_raised() {
    let phone = [reading(15, 10, 36.0, 36.0), reading(15, 11, 37.0, 37.0)];
    assert!((booked(&pooled_mac(37.92), &phone) - 1.0).abs() < 1e-9);
}

/// After the window turns, a low figure is the new window's and is never raised
/// to the old one's.
#[test]
fn a_reading_of_the_next_window_is_not_raised() {
    let next = |day, hour, used| Reading {
        resets_at: Some(at(27, 9)),
        ..reading(day, hour, used, used)
    };
    let mac = pooled_mac(0.5);
    let nothing = booked(&mac, &[next(20, 10, 0.0)]);
    let one = booked(&mac, &[next(20, 10, 0.0), next(20, 11, 1.0)]);
    assert!(nothing.abs() < 1e-9, "{nothing}");
    assert!((one - 1.0).abs() < 1e-9, "{one}");
}

/// Turning the shared pool on or off changes which counter the file holds. The
/// join starts from the file in hand, so the difference between the counters
/// is never booked as use.
#[test]
fn a_change_of_counter_books_no_use() {
    let phone = [reading(15, 10, 37.0, 37.0), reading(15, 11, 38.0, 38.0)];
    let own = ProviderHistory {
        provider: ProviderId::Grok,
        last: reading(15, 9, 37.0, 37.0),
        ..mac()
    };
    assert!((booked(&own, &phone) - 1.0).abs() < 1e-9);
    assert!((booked(&pooled_mac(37.92), &phone) - 0.08).abs() < 1e-9);
    assert!((booked(&own, &phone) - 1.0).abs() < 1e-9);
}
