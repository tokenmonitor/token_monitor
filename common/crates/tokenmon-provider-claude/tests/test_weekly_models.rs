//! The current weekly window's local usage divided by model family.
#![allow(clippy::unwrap_used, clippy::float_cmp, clippy::assert_is_empty)]

use chrono::{DateTime, TimeZone, Utc};
use tokenmon_core::usage::Calendar;
use tokenmon_provider_claude::budget::weekly_model_weights;
use tokenmon_provider_claude::{DailyTokens, DayKey, ModelTokens, cost};

fn reset() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 10, 14, 12, 0, 0).unwrap()
}

fn key(day: u32) -> DayKey {
    let at = Utc.with_ymd_and_hms(2026, 10, day, 12, 0, 0).unwrap();
    DayKey::for_instant(at, &Calendar::utc())
}

fn tokens(output: i64) -> ModelTokens {
    ModelTokens {
        output_tokens: output,
        ..ModelTokens::default()
    }
}

fn days(entries: &[(u32, &str, i64)]) -> DailyTokens {
    let mut days = DailyTokens::new();
    for (day, model, output) in entries {
        days.entry(key(*day))
            .or_default()
            .insert((*model).to_owned(), tokens(*output));
    }
    days
}

/// Versions of one family add up, weighed by price, and days before the
/// window are left out.
#[test]
fn test_weights_group_priced_models_by_family() {
    let days = days(&[
        (1, "claude-opus-4-6", 9_000),
        (8, "claude-opus-4-6", 1_000),
        (9, "claude-opus-5-6", 2_000),
        (10, "claude-sonnet-5-6", 4_000),
    ]);
    let weights = weekly_model_weights(&days, Some(reset()), &Calendar::utc());
    let opus = cost(&tokens(1_000), "claude-opus-4-6").unwrap()
        + cost(&tokens(2_000), "claude-opus-5-6").unwrap();
    let sonnet = cost(&tokens(4_000), "claude-sonnet-5-6").unwrap();
    assert_eq!(
        weights,
        [("Opus".to_owned(), opus), ("Sonnet".to_owned(), sonnet)]
    );
}

/// A model without a price makes the whole split count tokens.
#[test]
fn test_weights_fall_back_to_tokens_when_a_price_is_missing() {
    let days = days(&[
        (1, "claude-opus-4-6", 1),
        (9, "mystery-model", 30),
        (10, "claude-opus-4-6", 10),
    ]);
    let weights = weekly_model_weights(&days, Some(reset()), &Calendar::utc());
    assert_eq!(weights.iter().map(|(_, w)| w).sum::<f64>(), 40.0);
}

/// No split without a reset, or when the data starts after the window does.
#[test]
fn test_weights_need_the_whole_window() {
    let partial = days(&[(9, "claude-opus-4-6", 5)]);
    assert!(weekly_model_weights(&partial, Some(reset()), &Calendar::utc()).is_empty());
    let whole = days(&[(7, "claude-opus-4-6", 5)]);
    assert!(!weekly_model_weights(&whole, Some(reset()), &Calendar::utc()).is_empty());
    assert!(weekly_model_weights(&whole, None, &Calendar::utc()).is_empty());
    assert!(weekly_model_weights(&DailyTokens::new(), Some(reset()), &Calendar::utc()).is_empty());
}
