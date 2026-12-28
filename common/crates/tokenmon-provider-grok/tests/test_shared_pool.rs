//! The shared pool's shares and product colours.

use chrono::{TimeZone, Utc};
use tokenmon_provider_grok::models::{ProductUsage, WeeklyUsageSnapshot};
use tokenmon_provider_grok::shared_pool::{PoolProduct, pool_shares};

/// A pool that is partly used but names no product has no shares.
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

fn reported(products: &[(&str, f64)]) -> WeeklyUsageSnapshot {
    let at = Utc.with_ymd_and_hms(2026, 12, 27, 12, 0, 0).single();
    WeeklyUsageSnapshot::new(at.unwrap_or_default(), 48.0).with_products(
        products
            .iter()
            .map(|(id, percent)| ProductUsage::new(id, *id, *percent))
            .collect(),
    )
}

fn shares(products: &[(&str, f64)]) -> Option<Vec<(PoolProduct, f64)>> {
    pool_shares(&reported(products)).map(|s| s.iter().map(|s| (s.product, s.percent)).collect())
}

/// The reported figures are summed by pool product and left as they are,
/// short of the headline or not.
#[test]
fn test_reported_products_become_shares() {
    assert_eq!(
        shares(&[
            ("chat", 4.0),
            ("imagine", 2.0),
            ("voice", 1.0),
            ("api", 1.0),
            ("other", 1.0),
            ("build", 3.0),
            ("grokbot", 20.0),
            ("product-12", 5.0),
        ]),
        Some(vec![
            (PoolProduct::Chat, 9.0),
            (PoolProduct::Bot, 20.0),
            (PoolProduct::Build, 3.0),
            (PoolProduct::Other, 5.0),
        ])
    );
    assert_eq!(
        shares(&[("grokbot", 20.0)]),
        Some(vec![(PoolProduct::Bot, 20.0)])
    );
}

/// A reply without a breakdown is given one `other` slice, which is no share.
#[test]
fn test_the_stand_in_slice_is_not_a_share() {
    assert_eq!(shares(&[("other", 48.0)]), None);
    assert_eq!(shares(&[]), None);
}
