//! The panel's leaderboard button: one send per five minutes.

use std::time::{Duration, Instant};

use tokenmon_app::leaderboard::cooldown::{Cooldown, REPORT_COOLDOWN};

/// A fresh button is available and a press locks it for five minutes.
#[test]
fn press_locks_for_five_minutes() {
    let (c, t) = (Cooldown::default(), Instant::now());
    assert_eq!(REPORT_COOLDOWN, Duration::from_secs(300));
    assert_eq!(c.remaining_secs(t), 0);
    assert!(c.try_start(t));
    assert_eq!(c.remaining_secs(t), 300);
    assert!(!c.try_start(t + Duration::from_secs(1)));
    assert!(!c.try_start(t + Duration::from_secs(299)));
    assert_eq!(c.remaining_secs(t + Duration::from_secs(299)), 1);
}

/// A refused press does not extend the lock.
#[test]
fn refused_press_keeps_the_original_deadline() {
    let (c, t) = (Cooldown::default(), Instant::now());
    assert!(c.try_start(t));
    assert!(!c.try_start(t + Duration::from_secs(200)));
    assert_eq!(
        c.remaining(t + Duration::from_secs(200)),
        Duration::from_secs(100)
    );
    assert!(c.try_start(t + REPORT_COOLDOWN));
    assert_eq!(c.remaining_secs(t + REPORT_COOLDOWN), 300);
}

/// Partial seconds round up, so the label never says 0 while locked.
#[test]
fn partial_seconds_round_up() {
    let (c, t) = (Cooldown::default(), Instant::now());
    assert!(c.try_start(t));
    let almost = t + Duration::from_millis(299_999);
    assert_eq!(c.remaining_secs(almost), 1);
    assert!(!c.try_start(almost));
    assert_eq!(c.remaining_secs(t + Duration::from_millis(500)), 300);
}

/// An instant before the press (clock read out of order) reads as fully locked.
#[test]
fn earlier_instant_reads_as_locked() {
    let t = Instant::now() + Duration::from_secs(10);
    let c = Cooldown::default();
    assert!(c.try_start(t));
    assert_eq!(
        c.remaining(t.checked_sub(Duration::from_secs(5)).unwrap()),
        REPORT_COOLDOWN
    );
}
