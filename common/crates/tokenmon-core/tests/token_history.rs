//! Persistence, export and report contracts for the shared token archive.
use chrono::NaiveDate;
use std::sync::Arc;
use tokenmon_core::{
    ProviderId::{Claude, Cursor},
    storage::{
        NoopPermissions,
        tokens::{Period, TokenBatch, TokenHistory, TokenRow, csv, json, report},
    },
};

fn day(s: &str) -> NaiveDate {
    s.parse().expect("valid date")
}
fn batch(n: i64) -> TokenBatch {
    let mut b = TokenBatch::default();
    b.add(day("2026-12-31"), "m", n);
    b
}

/// Overlapping scans, disappearing logs and restarts cannot double count a day.
#[test]
fn durable_high_water_marks() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("history");
    let open = || TokenHistory::open(path.clone(), Arc::new(NoopPermissions));
    let h = open();
    h.flush();
    assert!(!path.exists());
    let mut b = batch(10);
    b.add(day("2026-12-31"), "m", 5);
    b.add(day("2026-12-31"), "ignore", -1);
    h.record(Claude, b);
    h.record(Cursor, batch(8));
    assert!(h.is_dirty());
    h.flush();
    let h = open();
    for n in [15, 5, 0] {
        h.record(Claude, batch(n));
    }
    assert!(!h.is_dirty());
    assert_eq!(report(&h.rows(), None, Period::Day).total, 23);
    h.record(Claude, batch(20));
    h.flush();
    assert_eq!(open().rows(), h.rows());
    assert_eq!(report(&h.rows(), Some(Claude), Period::Day).total, 20);
}

/// Retry transient write failures without overwriting malformed archives.
#[test]
fn recoverable_failures() {
    let dir = tempfile::tempdir().unwrap();
    let parent = dir.path().join("pending");
    let path = parent.join("history");
    let h = TokenHistory::open(path.clone(), Arc::new(NoopPermissions));
    h.record(Claude, batch(4));
    h.flush();
    assert!(h.failed() && h.is_dirty());
    std::fs::create_dir(parent).unwrap();
    h.flush();
    assert!(!h.failed() && !h.is_dirty());
    std::fs::write(&path, "broken").unwrap();
    let h = TokenHistory::open(path.clone(), Arc::new(NoopPermissions));
    h.record(Claude, batch(5));
    h.flush();
    assert!(h.failed() && !h.is_dirty());
    assert_eq!(std::fs::read_to_string(path).unwrap(), "broken");
}

/// A Monday week can cross New Year. Unnamed usage counts only toward totals.
#[test]
fn calendar_and_rankings() {
    let rows = [
        ("2026-12-31", "a", 5),
        ("2027-01-03", "z", 9),
        ("2027-01-04", "a", 4),
        ("2027-01-04", "", 11),
    ]
    .map(|(d, m, t)| TokenRow {
        day: day(d),
        model: m.into(),
        provider: Cursor,
        tokens: t,
    });
    let r = report(&rows, None, Period::Week);
    assert_eq!(r.trend[&day("2026-12-28")], 14);
    assert_eq!(r.trend[&day("2027-01-04")], 15);
    assert_eq!(r.models, [("a".into(), 9), ("z".into(), 9)]);
    assert_eq!(
        report(&rows, None, Period::Month).trend[&day("2027-01-01")],
        24
    );
    assert_eq!(report(&rows, None, Period::Day).trend.len(), 3);
    assert_eq!(report(&rows, Some(Claude), Period::Day).total, 0);
}

/// CSV protects spreadsheet users, JSON preserves the exact model identifier.
#[test]
fn portable_exports() {
    let rows = [TokenRow {
        day: day("2026-12-14"),
        model: " =x,\"y\"\nz".into(),
        provider: Claude,
        tokens: 42,
    }];
    assert_eq!(
        serde_json::from_slice::<Vec<TokenRow>>(&json(&rows).unwrap()).unwrap(),
        rows
    );
    assert_eq!(
        csv(&rows),
        b"day,provider,model,tokens\r\n2026-12-14,claude,\"' =x,\"\"y\"\"\nz\",42\r\n"
    );
}

/// Spreadsheet-safe quoting must distinguish ordinary slugs from leading control characters.
#[test]
fn csv_model_prefixes() {
    for (name, guard) in [
        ("model", ""),
        ("  safe", ""),
        ("\tmodel", "'"),
        ("\rname", "'"),
        ("\nname", "'"),
        (" @name", "'"),
        ("+123", "'"),
        ("-1", "'"),
    ] {
        let row = TokenRow {
            day: day("2026-12-14"),
            provider: Claude,
            model: name.into(),
            tokens: 7,
        };
        let expected =
            format!("day,provider,model,tokens\r\n2026-12-14,claude,\"{guard}{name}\",7\r\n");
        assert_eq!(csv(&[row]), expected.as_bytes());
    }
}
