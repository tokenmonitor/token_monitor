//! A group's daily bars start recording when it is first used and keep their
//! history across restarts.
#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use chrono::{DateTime, Duration, TimeZone, Utc};
use tokenmon_core::ManualClock;
use tokenmon_core::storage::{InMemoryStringStore, TextStore};
use tokenmon_core::usage::{Calendar, WeekOffset};
use tokenmon_provider_gemini::bars::{GeminiBars, storage_key};
use tokenmon_provider_gemini::{GeminiSnapshot, QuotaBucket, QuotaGroup, WindowKind};

fn start() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 14, 12, 0, 0).unwrap()
}

fn group(name: &str, weekly_used: f64, resets_at: Option<DateTime<Utc>>) -> QuotaGroup {
    QuotaGroup {
        name: name.to_owned(),
        description: None,
        buckets: vec![QuotaBucket {
            id: "weekly".to_owned(),
            name: "Weekly Limit Remaining".to_owned(),
            window: WindowKind::Weekly,
            remaining_fraction: 1.0 - weekly_used / 100.0,
            resets_at,
        }],
    }
}

fn snapshot(groups: Vec<QuotaGroup>, at: DateTime<Utc>) -> GeminiSnapshot {
    GeminiSnapshot {
        groups,
        fetched_at: at,
    }
}

struct Rig {
    clock: Arc<ManualClock>,
    text: Arc<dyn TextStore>,
    bars: GeminiBars,
}

fn rig() -> Rig {
    let clock = Arc::new(ManualClock::new(start()));
    let text: Arc<dyn TextStore> = Arc::new(InMemoryStringStore::default());
    let bars = GeminiBars::new(Arc::clone(&text), clock.clone());
    Rig { clock, text, bars }
}

impl Rig {
    /// A poll `after` the start with the group at `used` percent of its week.
    fn poll(&mut self, name: &str, after: Duration, used: f64) -> GeminiSnapshot {
        let at = start() + after;
        self.clock.set(at);
        let resets_at = (used > 0.0).then(|| start() + Duration::days(7));
        let snap = snapshot(vec![group(name, used, resets_at)], at);
        self.bars.record(&snap);
        snap
    }

    fn page(&mut self, snap: &GeminiSnapshot, offset: i32) -> tokenmon_provider_gemini::GroupBars {
        self.bars
            .bars(&snap.groups[0], WeekOffset::new(offset), snap.fetched_at)
            .unwrap()
    }
}

/// The key is the group name in lowercase, one underscore per run of other characters.
#[test]
fn storage_key_slugs_the_group_name() {
    assert_eq!(
        storage_key("Gemini Models"),
        "gemini_daily_usage_gemini_models"
    );
    assert_eq!(
        storage_key("Claude and GPT models"),
        "gemini_daily_usage_claude_and_gpt_models"
    );
    assert_eq!(storage_key("  A -- B! "), "gemini_daily_usage_a_b");
}

/// A group nobody has used has no anchored window: seven empty days from today.
#[test]
fn an_unused_group_shows_seven_empty_days_from_today() {
    let mut r = rig();
    let snap = r.poll("Gemini Models", Duration::zero(), 0.0);
    let clock = Arc::clone(&r.clock);
    let page = r.page(&snap, 0);
    let cal = Calendar::local(clock.as_ref());
    assert_eq!(page.days.len(), 7);
    assert_eq!(cal.date_of(page.days[0].date), cal.date_of(start()));
    assert!(page.days.iter().all(|d| d.spent_usd == 0.0));
    assert!((page.days[0].budget_usd - 100.0 / 7.0).abs() < 1e-9);
    assert_eq!(page.resets_at, None);
    assert!(!page.has_earlier);
    let earlier = r.page(&snap, -1);
    assert_eq!(
        cal.date_of(earlier.days[6].date),
        cal.date_of(start()) - chrono::Days::new(1)
    );
}

/// The first use is credited whole to its day and anchors the window there.
#[test]
fn the_first_use_anchors_the_window_and_is_credited_to_its_day() {
    let mut r = rig();
    r.poll("Gemini Models", Duration::zero(), 0.0);
    let snap = r.poll("Gemini Models", Duration::hours(2), 5.0);
    let page = r.page(&snap, 0);
    let cal = Calendar::local(r.clock.as_ref());
    assert_eq!(page.resets_at, Some(start() + Duration::days(7)));
    assert_eq!(cal.date_of(page.days[0].date), cal.date_of(snap.fetched_at));
    assert!((page.days[0].spent_usd - 5.0).abs() < 1e-9);
}

/// Growth on later days is credited to those days.
#[test]
fn growth_is_credited_to_the_day_it_happens() {
    let mut r = rig();
    r.poll("Gemini Models", Duration::zero(), 0.0);
    r.poll("Gemini Models", Duration::hours(2), 5.0);
    let snap = r.poll(
        "Gemini Models",
        Duration::hours(2) + Duration::days(1),
        12.0,
    );
    let page = r.page(&snap, 0);
    assert!((page.days[0].spent_usd - 5.0).abs() < 1e-9);
    assert!((page.days[1].spent_usd - 7.0).abs() < 1e-9);
}

/// The history survives a restart, and an earlier page reports history behind it.
#[test]
fn history_survives_a_restart() {
    let mut r = rig();
    r.poll("Gemini Models", Duration::zero(), 0.0);
    r.poll("Gemini Models", Duration::hours(2), 5.0);
    let mut reopened = GeminiBars::new(Arc::clone(&r.text), r.clock.clone());
    let snap = snapshot(
        vec![group(
            "Gemini Models",
            5.0,
            Some(start() + Duration::days(7)),
        )],
        start() + Duration::days(1),
    );
    let page = reopened
        .bars(&snap.groups[0], WeekOffset::CURRENT, snap.fetched_at)
        .unwrap();
    assert!((page.days[0].spent_usd - 5.0).abs() < 1e-9);
    assert!(!page.has_earlier, "nothing was recorded before the window");
    let next_week = snapshot(
        vec![group("Gemini Models", 0.0, None)],
        start() + Duration::days(9),
    );
    let earlier = reopened
        .bars(
            &next_week.groups[0],
            WeekOffset::new(-1),
            next_week.fetched_at,
        )
        .unwrap();
    assert!(earlier.days.iter().any(|d| d.spent_usd > 0.0));
}

/// A group without a weekly window has no bars.
#[test]
fn a_group_without_a_weekly_window_has_no_bars() {
    let mut r = rig();
    let mut no_weekly = group("Gemini Models", 0.0, None);
    no_weekly.buckets[0].window = WindowKind::FiveHour;
    assert!(
        r.bars
            .bars(&no_weekly, WeekOffset::CURRENT, start())
            .is_none()
    );
}

/// Each group keeps its own history.
#[test]
fn groups_keep_separate_histories() {
    let mut r = rig();
    let at = start() + Duration::hours(1);
    r.clock.set(at);
    let resets = Some(start() + Duration::days(7));
    let zero = snapshot(vec![group("A", 0.0, None), group("B", 0.0, None)], start());
    r.bars.record(&zero);
    let used = snapshot(vec![group("A", 4.0, resets), group("B", 0.0, None)], at);
    r.bars.record(&used);
    let a = r
        .bars
        .bars(&used.groups[0], WeekOffset::CURRENT, at)
        .unwrap();
    let b = r
        .bars
        .bars(&used.groups[1], WeekOffset::CURRENT, at)
        .unwrap();
    assert!((a.days[0].spent_usd - 4.0).abs() < 1e-9);
    assert!(b.days.iter().all(|d| d.spent_usd == 0.0));
    assert!(b.resets_at.is_none());
}
