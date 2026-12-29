//! Small public surfaces of the Grokbot crate: source labels and colors, the
//! production client constructor and date-key handling.

#![allow(clippy::unwrap_used, clippy::assert_is_empty)]

use std::sync::Arc;

use chrono::{TimeZone, Utc};
use tokenmon_core::storage::{InMemoryStringStore, TextStore};
use tokenmon_core::{Clock, FixedClock, ManualClock};
use tokenmon_provider_grokbot::{
    GrokbotPublisher, GrokbotUsageClient, GrokbotUsageSource, parse_usage_status,
};

const ALL: [GrokbotUsageSource; 5] = [
    GrokbotUsageSource::User,
    GrokbotUsageSource::Automation,
    GrokbotUsageSource::Agent,
    GrokbotUsageSource::Group,
    GrokbotUsageSource::Other,
];

/// Every source has a distinct raw name, a distinct label and a distinct
/// color, and the raw name round-trips through the wire parser.
#[test]
fn test_every_source_has_distinct_name_label_and_color() {
    let raws: Vec<&str> = ALL.iter().map(|s| s.raw_value()).collect();
    assert_eq!(raws, ["user", "automation", "agent", "group", "other"]);
    let labels: Vec<&str> = ALL.iter().map(|s| s.display_name()).collect();
    assert_eq!(
        labels,
        ["You", "Routines", "Bot to Bot", "Group chats", "Other"]
    );
    for (i, a) in ALL.iter().enumerate() {
        assert_eq!(GrokbotUsageSource::from_wire(a.raw_value()), *a);
        for b in &ALL[i + 1..] {
            assert_ne!(a.color(), b.color(), "{a:?} and {b:?} share a color");
        }
    }
}

/// Protobuf names and numbers map to sources; unknown values are `Other`.
#[test]
fn test_from_wire_accepts_enum_names_and_numbers() {
    assert_eq!(
        GrokbotUsageSource::from_wire("GROK_BOT_USAGE_SOURCE_GROUP"),
        GrokbotUsageSource::Group
    );
    assert_eq!(
        GrokbotUsageSource::from_wire("3"),
        GrokbotUsageSource::Agent
    );
    assert_eq!(
        GrokbotUsageSource::from_wire("mystery"),
        GrokbotUsageSource::Other
    );
}

/// The production constructor targets the real host without any I/O.
#[test]
fn test_production_client_builds_without_network() {
    let client = GrokbotUsageClient::production(Some("1.2.3"), Arc::new(FixedClock::from_unix(0)));
    assert!(client.is_ok());
}

/// The publisher exposes its hourly activity store, which starts empty.
#[test]
fn test_publisher_exposes_hourly_store() {
    let clock = Arc::new(ManualClock::new(
        Utc.with_ymd_and_hms(2026, 8, 25, 15, 0, 0).unwrap(),
    ));
    let store: Arc<dyn TextStore> = Arc::new(InMemoryStringStore::default());
    let publisher = GrokbotPublisher::new(&store, Arc::clone(&clock) as Arc<dyn Clock>);
    let hourly = publisher.hourly();
    assert_eq!(hourly.last_used_percent(), None);
    assert!(hourly.hour_weights().iter().all(|w| *w == 0.0));
}

/// A reset key holding a number (neither a string nor an object) is ignored
/// rather than misread as a date.
#[test]
fn test_numeric_reset_value_is_not_a_date() {
    let now = Utc.with_ymd_and_hms(2026, 8, 25, 15, 0, 0).unwrap();
    let s = parse_usage_status(
        br#"{"usagePercent":5,"nextResetTimestampUtc":1787000000}"#,
        None,
        now,
    )
    .unwrap();
    assert_eq!(s.resets_at, None);
}
