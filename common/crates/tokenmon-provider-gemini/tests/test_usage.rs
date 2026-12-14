//! Parsing `agy usage --json` into a snapshot.
#![allow(clippy::unwrap_used)]

use chrono::{TimeZone, Utc};
use tokenmon_provider_gemini::{ParseError, WindowKind, parse_usage};

const REAL: &str = include_str!("fixtures/usage.json");

fn now() -> chrono::DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 8, 14, 0, 0).unwrap()
}

/// The recorded real output has both groups, in order, with both windows.
#[test]
fn test_real_output_has_both_groups_and_windows() {
    let snap = parse_usage(REAL, now()).unwrap();
    assert_eq!(snap.fetched_at, now());
    let names: Vec<_> = snap.groups.iter().map(|g| g.name.as_str()).collect();
    assert_eq!(names, ["Gemini Models", "Claude and GPT models"]);
    let gemini = &snap.groups[0];
    assert!(
        gemini
            .description
            .as_ref()
            .unwrap()
            .contains("Gemini 4 Neon")
    );
    let five = gemini.bucket(WindowKind::FiveHour).unwrap();
    assert!((five.used_percent() - 26.17).abs() < 0.01);
    assert_eq!(
        five.resets_at,
        Some(Utc.with_ymd_and_hms(2026, 12, 8, 18, 22, 1).unwrap())
    );
    let week = gemini.bucket(WindowKind::Weekly).unwrap();
    assert!((week.used_percent() - 8.25).abs() < 0.01);
}

/// An unused group reports the Unix epoch as its reset: that means no reset
/// time, and the group counts as untouched.
#[test]
fn test_epoch_reset_means_none_and_group_is_untouched() {
    let snap = parse_usage(REAL, now()).unwrap();
    let other = &snap.groups[1];
    assert!(other.buckets.iter().all(|b| b.resets_at.is_none()));
    assert!(other.is_untouched());
    assert!(!snap.groups[0].is_untouched());
}

/// The headline follows the Gemini group's 5-hour window, the Overview its
/// weekly one.
#[test]
fn test_headline_is_five_hour_and_overview_is_weekly() {
    let snap = parse_usage(REAL, now()).unwrap();
    assert!((snap.headline_used_percent().unwrap() - 26.17).abs() < 0.01);
    assert_eq!(
        snap.headline_resets_at(),
        Some(Utc.with_ymd_and_hms(2026, 12, 8, 18, 22, 1).unwrap())
    );
    assert!((snap.overview_used_percent().unwrap() - 8.25).abs() < 0.01);
    assert_eq!(
        snap.overview_resets_at(),
        Some(Utc.with_ymd_and_hms(2026, 12, 15, 3, 37, 35).unwrap())
    );
}

/// A bucket with no `remaining_fraction` is an untouched window, not an error.
#[test]
fn test_missing_fraction_means_full() {
    let json = r#"{"status":"SUCCESS","command":{"data":{"groups":[{"name":"Gemini Models","buckets":[{"id":"gemini-5h","window":"5h"}]}]}}}"#;
    let snap = parse_usage(json, now()).unwrap();
    let b = &snap.groups[0].buckets[0];
    assert!((b.remaining_fraction - 1.0).abs() < f64::EPSILON);
    assert!(b.used_percent().abs() < f64::EPSILON);
}

/// Fractions outside 0..=1 are clamped; non-numbers drop the bucket.
#[test]
fn test_fraction_is_clamped_and_garbage_is_dropped() {
    let json = r#"{"groups":[{"name":"G","buckets":[
        {"id":"a","window":"5h","remaining_fraction":-0.5},
        {"id":"b","window":"weekly","remaining_fraction":7},
        {"id":"c","window":"weekly","remaining_fraction":"lots"}]}]}"#;
    let snap = parse_usage(json, now()).unwrap();
    let g = &snap.groups[0];
    assert_eq!(g.buckets.len(), 2);
    assert!((g.buckets[0].used_percent() - 100.0).abs() < f64::EPSILON);
    assert!(g.buckets[1].used_percent().abs() < f64::EPSILON);
}

/// The window kind falls back to the id and name when `window` is missing or
/// unknown, and stays `Other` when nothing says.
#[test]
fn test_window_kind_falls_back_to_id_and_name() {
    let json = r#"{"groups":[{"name":"G","buckets":[
        {"id":"x-5h","name":"n","remaining_fraction":0.5},
        {"id":"y","name":"Weekly Limit","window":"???","remaining_fraction":0.5},
        {"id":"z","name":"Monthly","remaining_fraction":0.5}]}]}"#;
    let snap = parse_usage(json, now()).unwrap();
    let kinds: Vec<_> = snap.groups[0].buckets.iter().map(|b| b.window).collect();
    assert_eq!(
        kinds,
        [WindowKind::FiveHour, WindowKind::Weekly, WindowKind::Other]
    );
}

/// Unknown fields, a missing description and extra groups are ignored; a
/// group without name or buckets is skipped.
#[test]
fn test_unknown_fields_ignored_and_empty_groups_skipped() {
    let json = r#"{"future":1,"groups":[
        {"name":"","buckets":[{"id":"a","window":"5h","remaining_fraction":1}]},
        {"name":"Empty","buckets":[]},
        {"name":"Real","extra":true,"buckets":[{"id":"a","window":"5h","remaining_fraction":0.4,"more":[]}]}]}"#;
    let snap = parse_usage(json, now()).unwrap();
    assert_eq!(snap.groups.len(), 1);
    assert_eq!(snap.groups[0].name, "Real");
    assert!(snap.groups[0].description.is_none());
}

/// The primary group is the one named Gemini, whatever the order, else the
/// first.
#[test]
fn test_primary_group_prefers_gemini_by_name() {
    let json = r#"{"groups":[
        {"name":"Other","buckets":[{"id":"a","window":"5h","remaining_fraction":0.1}]},
        {"name":"Gemini Models","buckets":[{"id":"b","window":"5h","remaining_fraction":0.9}]}]}"#;
    let snap = parse_usage(json, now()).unwrap();
    assert_eq!(snap.primary_group().unwrap().name, "Gemini Models");
    let json = r#"{"groups":[{"name":"Only","buckets":[{"id":"a","window":"weekly","remaining_fraction":0.5}]}]}"#;
    let snap = parse_usage(json, now()).unwrap();
    assert_eq!(snap.primary_group().unwrap().name, "Only");
    // No 5-hour window: the headline falls back to the weekly one.
    assert!((snap.headline_used_percent().unwrap() - 50.0).abs() < f64::EPSILON);
}

/// A failure status, non-JSON and a payload without groups are errors with a
/// reason.
#[test]
fn test_errors_carry_a_reason() {
    assert_eq!(
        parse_usage(r#"{"status":"ERROR","groups":[]}"#, now()),
        Err(ParseError::Status("ERROR".into()))
    );
    assert!(matches!(
        parse_usage("not json", now()),
        Err(ParseError::NotJson(_))
    ));
    assert_eq!(parse_usage("{}", now()), Err(ParseError::NoGroups));
    assert_eq!(
        parse_usage(r#"{"groups":[{"name":"x","buckets":[]}]}"#, now()),
        Err(ParseError::NoGroups)
    );
    assert!(ParseError::NoGroups.to_string().contains("no usage groups"));
    assert!(ParseError::Status("E".into()).to_string().contains('E'));
    assert!(ParseError::NotJson("x".into()).to_string().contains('x'));
}

/// Every spelling of the 5-hour window agy might use ("5h", "five", "5-hour",
/// "5 hour") maps to `FiveHour`, case and spaces aside.
#[test]
fn test_five_hour_window_spellings() {
    let json = r#"{"groups":[{"name":"G","buckets":[
        {"id":"a","window":" 5H ","remaining_fraction":0.5},
        {"id":"b","window":"Five Hour","remaining_fraction":0.5},
        {"id":"c","window":"rolling 5-hour","remaining_fraction":0.5},
        {"id":"d","window":"5 hour","remaining_fraction":0.5},
        {"id":"e","window":"WEEK","remaining_fraction":0.5}]}]}"#;
    let snap = parse_usage(json, now()).unwrap();
    let kinds: Vec<_> = snap.groups[0].buckets.iter().map(|b| b.window).collect();
    assert_eq!(
        kinds,
        [
            WindowKind::FiveHour,
            WindowKind::FiveHour,
            WindowKind::FiveHour,
            WindowKind::FiveHour,
            WindowKind::Weekly
        ]
    );
}
