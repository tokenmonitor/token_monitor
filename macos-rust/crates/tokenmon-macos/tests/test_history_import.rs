//! The one-time Swift history import: which files, under which names, and that
//! the shared stores read what the Swift app wrote (the Daily Budget bars).

use std::sync::Arc;

use tokenmon_core::storage::{DailyQuotaDeltaStore, FileBackedStringStore};
use tokenmon_core::{Clock, SystemClock};
use tokenmon_macos::history_import::{MAX_FILE_BYTES, destination_name, import_history};

/// Only history files are accepted; the `activity_` prefix is dropped for the
/// per-provider stores; credentials, labels, SQLite and path tricks are refused.
#[test]
fn test_destination_names() {
    let ok = |s: &str| destination_name(s);
    assert_eq!(
        ok("activity_claude_daily_usage.dat").as_deref(),
        Some("claude_daily_usage.dat")
    );
    assert_eq!(
        ok("activity_grok_hourly_today.dat").as_deref(),
        Some("grok_hourly_today.dat")
    );
    assert_eq!(
        ok("claude_code_daily_tokens.dat").as_deref(),
        Some("claude_code_daily_tokens.dat")
    );
    assert_eq!(ok("grok_history.dat").as_deref(), Some("grok_history.dat"));
    assert_eq!(
        ok("activity_overview_hourly_history.dat").as_deref(),
        Some("activity_overview_hourly_history.dat")
    );
    for refused in [
        "claude_auth_account.dat",
        "claude_auth_session.dat",
        "history.store",
        "history.store-wal",
        "activity_overview_daily_usage.dat",
        "activity_x.dat",
        "../activity_claude_daily_usage.dat",
        "a/activity_claude_daily_usage.dat",
    ] {
        assert_eq!(destination_name(refused), None, "{refused}");
    }
}

/// Files are copied under their beta names, the source is untouched, and
/// non-history files stay behind.
#[test]
fn test_import_copies_history_only_and_leaves_the_source_alone() {
    let (src, dst) = (
        tempfile::tempdir().expect("src"),
        tempfile::tempdir().expect("dst"),
    );
    std::fs::write(
        src.path().join("activity_claude_daily_usage.dat"),
        b"history",
    )
    .expect("w");
    std::fs::write(src.path().join("claude_auth_session.dat"), b"SECRET").expect("w");
    std::fs::write(dst.path().join("claude_daily_usage.dat"), b"fresh").expect("w");
    let report = import_history(src.path(), dst.path()).expect("imported");
    assert_eq!(report.copied, ["claude_daily_usage.dat"]);
    assert_eq!(
        std::fs::read(dst.path().join("claude_daily_usage.dat")).expect("r"),
        b"history"
    );
    assert!(!dst.path().join("claude_auth_session.dat").exists());
    assert_eq!(
        std::fs::read(src.path().join("activity_claude_daily_usage.dat")).expect("r"),
        b"history"
    );
    assert_eq!(
        std::fs::read_dir(dst.path()).expect("ls").count(),
        1,
        "no temp file left"
    );
}

/// Oversized files are reported, not copied; a missing source is an error.
#[test]
fn test_oversized_and_missing_sources() {
    let (src, dst) = (
        tempfile::tempdir().expect("src"),
        tempfile::tempdir().expect("dst"),
    );
    let big = vec![b'x'; usize::try_from(MAX_FILE_BYTES).expect("fits") + 1];
    std::fs::write(src.path().join("grok_history.dat"), big).expect("w");
    let report = import_history(src.path(), dst.path()).expect("ok");
    assert_eq!(report.failed, ["grok_history.dat"]);
    assert_eq!(report.copied.len(), 0);
    assert!(import_history(&src.path().join("nope"), dst.path()).is_err());
}

/// Regression for the empty Daily Budget bars: a Swift-format daily file, copied
/// under the beta's name, is read by the shared store as per-day percentages.
#[test]
fn test_imported_swift_daily_file_fills_the_shared_store() {
    let (src, dst) = (
        tempfile::tempdir().expect("src"),
        tempfile::tempdir().expect("dst"),
    );
    // Swift format: `days` is a flat [reference-seconds-of-local-midnight, percent, ...] array.
    let swift = r#"{"windowStart":817405199.7,"windowResetsAt":818009999.7,"days":[817110000,24,817196400,5],"lastUsedPercent":41}"#;
    std::fs::write(src.path().join("activity_claude_daily_usage.dat"), swift).expect("w");
    import_history(src.path(), dst.path()).expect("imported");
    let text = Arc::new(FileBackedStringStore::new(dst.path(), ""));
    let clock: Arc<dyn Clock> = Arc::new(SystemClock);
    let store = DailyQuotaDeltaStore::new(text, "claude_daily_usage", clock);
    let totals: Vec<f64> = store.day_totals().values().copied().collect();
    assert_eq!(totals.len(), 2, "{totals:?}");
    assert!(totals.contains(&24.0) && totals.contains(&5.0));
    assert_eq!(store.last_used_percent(), Some(41.0));
}
