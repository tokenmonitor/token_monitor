//! Reset boundaries (UTC calendar): weekly bars
//! around a reset instant that an early reset left in place (upstream #55).

#![allow(clippy::unwrap_used, clippy::float_cmp)]

use chrono::{DateTime, FixedOffset, Offset, TimeZone, Utc};
use tokenmon_core::Clock;
use tokenmon_core::usage::budget::SpentByDay;
use tokenmon_core::usage::{Calendar, DailyBudget, WeekOffset};

const CAL: Calendar<'static> = Calendar::Fixed(chrono::FixedOffset::east_opt(0).unwrap());

fn date(m: u32, d: u32, h: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, m, d, h, 0, 0).unwrap()
}

fn sod(m: u32, d: u32) -> DateTime<Utc> {
    CAL.start_of_day(date(m, d, 12))
}

/// Grokbot, Nov 2026: the provider began a new period on Sunday Nov 8 but kept
/// the old reset instant (Wednesday Nov 11). The new window's bars stop before
/// the reset day: the original Wed-Tue week with the days before the early
/// reset as prior-window history, not 11 bars running past the reset.
#[test]
fn test_early_reset_with_unchanged_reset_instant_stops_bars_at_reset() {
    let spent: SpentByDay = [(sod(11, 4), 8.0), (sod(11, 7), 53.0), (sod(11, 9), 37.0)]
        .into_iter()
        .collect();
    let days = DailyBudget::build_weekly_window_days(
        100.0,
        7,
        date(11, 11, 12),
        &spent,
        Some(date(11, 8, 23)),
        Some(date(11, 4, 12)),
        WeekOffset::CURRENT,
        date(11, 9, 11),
        &CAL,
    );

    assert_eq!(days.len(), 7);
    assert_eq!(days.first().unwrap().date, sod(11, 4));
    assert_eq!(days.last().unwrap().date, sod(11, 10));
    let prior: Vec<bool> = days.iter().map(|d| d.is_prior_window).collect();
    assert_eq!(prior, [true, true, true, true, false, false, false]);
    let spent: Vec<f64> = days.iter().map(|d| d.spent_usd).collect();
    assert_eq!(spent, [8.0, 0.0, 0.0, 53.0, 0.0, 37.0, 0.0]);
    assert_eq!(
        DailyBudget::weekly_pace_period_start(&days, &CAL),
        Some(sod(11, 8))
    );
}

/// A window start on the reset day itself still gets one bar.
#[test]
fn test_window_start_on_reset_day_keeps_one_bar() {
    let days = DailyBudget::build_weekly_window_days(
        100.0,
        7,
        date(11, 11, 18),
        &SpentByDay::new(),
        Some(date(11, 11, 6)),
        None,
        WeekOffset::CURRENT,
        date(11, 11, 9),
        &CAL,
    );
    let dates: Vec<_> = days.iter().map(|d| d.date).collect();
    assert_eq!(dates, [sod(11, 11)]);
}

/// The weekly bars for a reset at `resets_at`, seen at `now`.
fn bar_dates(
    resets_at: DateTime<Utc>,
    window_start: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
) -> Vec<DateTime<Utc>> {
    DailyBudget::build_weekly_window_days(
        100.0,
        7,
        resets_at,
        &SpentByDay::new(),
        window_start,
        None,
        WeekOffset::CURRENT,
        now,
        &CAL,
    )
    .iter()
    .map(|d| d.date)
    .collect()
}

/// On the reset day, until the reset, the running window still owns today: it
/// has a bar for today, whether or not the window's start was observed.
#[test]
fn test_reset_day_has_a_bar_until_the_reset() {
    for window_start in [Some(date(11, 4, 18)), None] {
        let dates = bar_dates(date(11, 11, 18), window_start, date(11, 11, 9));

        assert_eq!(dates.len(), 8, "{window_start:?}");
        assert_eq!(dates.first(), Some(&sod(11, 4)), "{window_start:?}");
        assert_eq!(dates.last(), Some(&sod(11, 11)), "{window_start:?}");
    }
}

/// An early reset that kept the old reset instant gets today's bar on that day
/// and still nothing past it.
#[test]
fn test_reset_day_bar_stops_at_a_kept_reset_instant() {
    let dates = bar_dates(date(11, 11, 18), Some(date(11, 8, 23)), date(11, 11, 9));

    assert_eq!(dates, [sod(11, 8), sod(11, 9), sod(11, 10), sod(11, 11)]);
}

/// The reset day's bar lasts until the reset instant. From then the day opens
/// the next window, and the day left out returns on the previous page.
#[test]
fn test_reset_day_before_at_and_after_the_reset() {
    let reset = date(11, 11, 18);

    let before = bar_dates(reset, None, date(11, 11, 17));
    assert_eq!((before.len(), before[7]), (8, sod(11, 11)));

    let at = bar_dates(reset, None, reset);
    assert_eq!((at.len(), at[0]), (7, sod(11, 11)));

    let previous: Vec<_> = DailyBudget::build_weekly_window_days(
        100.0,
        7,
        reset,
        &SpentByDay::new(),
        None,
        None,
        WeekOffset::CURRENT.previous(),
        date(11, 11, 19),
        &CAL,
    )
    .iter()
    .map(|d| d.date)
    .collect();
    assert_eq!((previous.len(), previous[0]), (7, sod(11, 4)));
    assert_eq!(previous[6], sod(11, 10));
}

/// A reset at midnight leaves the running window nothing of that day, so no
/// bar is added; a reset late at night gives the day its bar from the start.
#[test]
fn test_reset_at_either_end_of_the_day() {
    let midnight = date(11, 11, 0);
    let eve = bar_dates(midnight, None, date(11, 10, 23));
    assert_eq!((eve.len(), eve[6]), (7, sod(11, 10)));
    let rolled = bar_dates(midnight, None, midnight);
    assert_eq!((rolled.len(), rolled[0]), (7, sod(11, 11)));

    let late = Utc.with_ymd_and_hms(2026, 11, 11, 23, 59, 0).unwrap();
    let dates = bar_dates(late, None, sod(11, 11));
    assert_eq!((dates.len(), dates[7]), (8, sod(11, 11)));
}

/// Denver local time, with its real daylight saving changes.
struct Denver;

impl Clock for Denver {
    fn now(&self) -> DateTime<Utc> {
        date(3, 1, 0)
    }
    fn local_offset_at(&self, at: DateTime<Utc>) -> FixedOffset {
        chrono_tz::America::Denver
            .offset_from_utc_datetime(&at.naive_utc())
            .fix()
    }
}

/// A window that spans a daylight saving change, or resets on the day of one,
/// still has one bar for each local day through the reset day.
#[test]
fn test_reset_day_bar_across_a_dst_change() {
    let cal = Calendar::local(&Denver);
    // 6 pm local: Tuesday 10 March, then Sunday 8 March, the 23-hour day.
    for (reset, first, last) in [
        (date(3, 11, 0), (3, 3), (3, 10)),
        (date(3, 9, 0), (3, 1), (3, 8)),
    ] {
        let days = DailyBudget::build_weekly_window_days(
            100.0,
            7,
            reset,
            &SpentByDay::new(),
            None,
            None,
            WeekOffset::CURRENT,
            reset - chrono::Duration::hours(3),
            &cal,
        );
        let dates: Vec<_> = days.iter().map(|d| cal.date_of(d.date)).collect();
        let on = |(m, d)| chrono::NaiveDate::from_ymd_opt(2026, m, d).unwrap();
        assert_eq!(dates.len(), 8, "{reset}");
        assert_eq!((dates[0], dates[7]), (on(first), on(last)), "{reset}");
    }
}
