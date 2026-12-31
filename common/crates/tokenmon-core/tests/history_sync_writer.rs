//! When the Mac writes the file, and what it leaves alone.

use std::fs;
use std::path::Path;
use std::sync::Arc;

use chrono::{DateTime, TimeDelta, TimeZone as _, Utc};
use tokenmon_core::history_sync::{
    FOLDER, HistoryWriter, Offered, ProviderHistory, Reading, SignInMark, SyncHistory, SyncKey,
    Urgency, WriteError, open,
};
use tokenmon_core::{Clock, ManualClock, ProviderId};

fn noon() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 7, 15, 12, 0, 0).unwrap()
}

fn key() -> SyncKey {
    SyncKey::from_bytes(&[7; 32]).expect("32 bytes")
}

/// One Claude reading of `used`, taken at `at`.
fn history(used: f64, at: DateTime<Utc>) -> SyncHistory {
    SyncHistory {
        written_at: at,
        providers: vec![ProviderHistory {
            provider: ProviderId::Claude,
            account: None,
            pooled: false,
            sign_in: serde_json::from_str::<SignInMark>("[1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1]")
                .expect("a mark"),
            last: Reading {
                at,
                day_percent: used,
                resets_at: Some(noon() + TimeDelta::days(3)),
                window_starts_at: None,
                hour_percent: None,
            },
            hour_used: None,
            days: Vec::new(),
            models: None,
        }],
        spend: Vec::new(),
    }
}

fn writer(drive: &Path) -> (HistoryWriter, Arc<ManualClock>) {
    let clock = Arc::new(ManualClock::new(noon()));
    let shared: Arc<dyn Clock> = Arc::clone(&clock) as Arc<dyn Clock>;
    (HistoryWriter::new(drive, key(), shared), clock)
}

/// The history the phone would read.
fn held(writer: &HistoryWriter, now: DateTime<Utc>) -> SyncHistory {
    let file = fs::read(writer.path()).expect("a file");
    open(&file, &key(), now, None).expect("it opens")
}

/// The first history makes the folder and a file the phone can open, stamped
/// with the time of writing.
#[test]
fn the_first_history_is_written() {
    let drive = tempfile::tempdir().expect("a temp dir");
    let (mut writer, clock) = writer(drive.path());
    assert_eq!(writer.last_written(), None);

    let offered = writer.offer(history(10.0, noon() - TimeDelta::hours(1)), Urgency::Paced);

    assert_eq!(offered.expect("written"), Offered::Written);
    assert_eq!(writer.last_written(), Some(noon()));
    assert_eq!(held(&writer, clock.now()).written_at, noon());
    assert!(writer.path().starts_with(drive.path().join(FOLDER)));
}

/// A later reading of the same figures, with the reset time a little off,
/// rewrites nothing, also after a restart.
#[test]
fn unchanged_figures_are_not_rewritten() {
    let drive = tempfile::tempdir().expect("a temp dir");
    let (mut first, clock) = writer(drive.path());
    first
        .offer(history(10.0, noon()), Urgency::Now)
        .expect("written");
    let file = fs::read(first.path()).expect("a file");
    clock.advance(std::time::Duration::from_secs(3600));
    let mut again = history(10.0, clock.now());
    again.providers[0].last.resets_at = Some(noon() + TimeDelta::days(3) + TimeDelta::seconds(2));

    let offered = first.offer(again.clone(), Urgency::Now);
    assert_eq!(offered.expect("unchanged"), Offered::Unchanged);

    let shared: Arc<dyn Clock> = Arc::clone(&clock) as Arc<dyn Clock>;
    let mut restarted = HistoryWriter::new(drive.path(), key(), shared);
    let offered = restarted.offer(again, Urgency::Now);
    assert_eq!(offered.expect("unchanged"), Offered::Unchanged);
    assert_eq!(restarted.last_written(), Some(noon()));
    assert_eq!(fs::read(restarted.path()).expect("a file"), file);
}

/// A changed history waits out the gap unless it is urgent.
#[test]
fn paced_writes_keep_their_distance() {
    let drive = tempfile::tempdir().expect("a temp dir");
    let (mut writer, clock) = writer(drive.path());
    writer
        .offer(history(10.0, noon()), Urgency::Paced)
        .expect("written");
    clock.advance(std::time::Duration::from_secs(59));
    let offered = writer.offer(history(11.0, clock.now()), Urgency::Paced);
    assert_eq!(offered.expect("too soon"), Offered::TooSoon);
    assert_eq!(held(&writer, clock.now()).written_at, noon());

    clock.advance(std::time::Duration::from_secs(1));
    let offered = writer.offer(history(11.0, clock.now()), Urgency::Paced);
    assert_eq!(offered.expect("written"), Offered::Written);

    let offered = writer.offer(history(12.0, clock.now()), Urgency::Now);
    assert_eq!(offered.expect("written"), Offered::Written);
    assert_eq!(
        held(&writer, clock.now()).providers[0].last.day_percent,
        12.0
    );
}

/// A file deleted behind the writer's back comes back.
#[test]
fn a_missing_file_is_written_again() {
    let drive = tempfile::tempdir().expect("a temp dir");
    let (mut writer, _clock) = writer(drive.path());
    writer
        .offer(history(10.0, noon()), Urgency::Now)
        .expect("written");
    fs::remove_file(writer.path()).expect("removed");

    let offered = writer.offer(history(10.0, noon()), Urgency::Paced);

    assert_eq!(offered.expect("written"), Offered::Written);
    assert!(writer.path().is_file());
}

/// Without iCloud Drive nothing is written and its folder is not made.
#[test]
fn a_missing_drive_is_left_missing() {
    let root = tempfile::tempdir().expect("a temp dir");
    let drive = root.path().join("CloudDocs");
    let (mut writer, _clock) = writer(&drive);

    let offered = writer.offer(history(10.0, noon()), Urgency::Now);

    assert!(matches!(offered, Err(WriteError::NoDrive)), "{offered:?}");
    assert!(!drive.exists());
}

/// A refused write is told, and the next offer tries again.
#[test]
fn a_refused_write_is_reported_and_retried() {
    let drive = tempfile::tempdir().expect("a temp dir");
    let (mut writer, _clock) = writer(drive.path());
    fs::write(drive.path().join(FOLDER), b"in the way").expect("a file");

    let offered = writer.offer(history(10.0, noon()), Urgency::Now);
    assert!(matches!(offered, Err(WriteError::Io(_))), "{offered:?}");
    assert_eq!(writer.last_written(), None);

    fs::remove_file(drive.path().join(FOLDER)).expect("removed");
    let offered = writer.offer(history(10.0, noon()), Urgency::Now);
    assert_eq!(offered.expect("written"), Offered::Written);
}

/// Deleting takes the writer's own file only, and twice is no fault.
#[test]
fn only_its_own_file_is_deleted() {
    let drive = tempfile::tempdir().expect("a temp dir");
    let (mut writer, _clock) = writer(drive.path());
    writer
        .offer(history(10.0, noon()), Urgency::Now)
        .expect("written");
    let other = drive.path().join(FOLDER).join("history-another.tmsync");
    fs::write(&other, b"another Mac's").expect("a file");

    writer.delete_file().expect("deleted");
    writer.delete_file().expect("nothing left to delete");

    assert!(!writer.path().exists());
    assert!(other.is_file());
}

/// A new sign-in, a change of counter and a provider signed out are not made
/// to wait out the gap.
#[test]
fn a_change_of_counter_is_written_at_once() {
    let drive = tempfile::tempdir().expect("a temp dir");
    let (mut writer, clock) = writer(drive.path());
    let mut held_now = history(10.0, noon());
    held_now.providers[0].provider = ProviderId::Grok;
    writer
        .offer(held_now.clone(), Urgency::Paced)
        .expect("written");

    let mut pooled = held_now.clone();
    pooled.providers[0].pooled = true;
    let offered = writer.offer(pooled.clone(), Urgency::Paced);
    assert_eq!(offered.expect("written"), Offered::Written);

    let mut signed_in_anew = pooled;
    signed_in_anew.providers[0].sign_in =
        serde_json::from_str("[2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2]").expect("a mark");
    let offered = writer.offer(signed_in_anew.clone(), Urgency::Paced);
    assert_eq!(offered.expect("written"), Offered::Written);

    signed_in_anew.providers.clear();
    let offered = writer.offer(signed_in_anew, Urgency::Paced);
    assert_eq!(offered.expect("written"), Offered::Written);
    assert_eq!(held(&writer, clock.now()).providers.len(), 0);
}

/// The next start removes what a cut-off write left of its own file, and
/// leaves another Mac's alone.
#[test]
fn only_its_own_leftovers_are_removed() {
    let drive = tempfile::tempdir().expect("a temp dir");
    let (mut writer, _clock) = writer(drive.path());
    let folder = drive.path().join(FOLDER);
    fs::create_dir(&folder).expect("a folder");
    let name = writer.path().file_name().expect("a name").to_owned();
    let own = folder.join(format!(".{}.12-0-ff.tmp", name.to_string_lossy()));
    let other = folder.join(".history-another.tmsync.12-0-ff.tmp");
    fs::write(&own, b"half").expect("a file");
    fs::write(&other, b"half").expect("a file");

    writer
        .offer(history(10.0, noon()), Urgency::Now)
        .expect("written");

    assert!(!own.exists());
    assert!(other.is_file());
}
