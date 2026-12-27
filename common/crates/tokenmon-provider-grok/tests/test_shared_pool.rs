//! The shared pool's shares and product colours.

use chrono::{TimeZone, Utc};
use tokenmon_provider_grok::models::WeeklyUsageSnapshot;
use tokenmon_provider_grok::shared_pool::{PoolProduct, pool_shares};

/// No source of shares is confirmed, so none are reported even for a pool
/// that is partly used.
#[test]
fn test_shares_are_never_inferred() {
    let at = Utc.with_ymd_and_hms(2026, 12, 27, 12, 0, 0).single();
    let snapshot = WeeklyUsageSnapshot::new(at.unwrap_or_default(), 48.0);
    assert_eq!(pool_shares(&snapshot), None);
}

/// The three products are told apart by colour and name.
#[test]
fn test_products_have_distinct_colours_and_names() {
    let products = [PoolProduct::Chat, PoolProduct::Bot, PoolProduct::Build];
    for (index, product) in products.iter().enumerate() {
        for other in &products[index + 1..] {
            assert_ne!(product.color(), other.color());
            assert_ne!(product.label(), other.label());
        }
    }
}
