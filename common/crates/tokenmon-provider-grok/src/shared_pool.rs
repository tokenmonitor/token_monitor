//! How the shared weekly pool of The X Subscription divides between the Grok
//! products. This is the one place shares are read and the one place their
//! colours are named.

use tokenmon_core::Srgb;

use crate::models::{ProductColor, WeeklyUsageSnapshot};

/// The pool product grok.com's product `id` counts towards.
fn pool_product(id: &str) -> PoolProduct {
    match id {
        "grokbot" => PoolProduct::Bot,
        "build" => PoolProduct::Build,
        "chat" | "imagine" | "voice" | "api" | "other" => PoolProduct::Chat,
        _ => PoolProduct::Other,
    }
}

/// A product drawing on the shared pool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PoolProduct {
    /// Grok on grok.com: Chat, Imagine, Voice and the rest without Build.
    Chat,
    /// Grok Bot.
    Bot,
    /// Grok Build.
    Build,
    /// A product TokenMon cannot name.
    Other,
}

impl PoolProduct {
    /// Display name.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Chat => "Grok",
            Self::Bot => "Grok Bot",
            Self::Build => "Grok Build",
            Self::Other => "Other",
        }
    }

    /// Colour in the combined split and chart.
    pub fn color(self) -> Srgb {
        match self {
            Self::Chat => Srgb::POOL_GROK,
            Self::Bot => Srgb::POOL_BOT,
            Self::Build => Srgb::POOL_BUILD,
            Self::Other => {
                let (r, g, b) = ProductColor::Other.srgb();
                Srgb::rgb(r, g, b)
            }
        }
    }
}

/// One product's share of the pool.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PoolShare {
    /// Product.
    pub product: PoolProduct,
    /// Percent of the pool, `0..=100`.
    pub percent: f64,
}

/// The shares grok.com reports for a shared pool, as whole percents of the
/// limit: they need not add up to the pool's total, and none is worked out
/// from the others. `None` when the reply names no product, which leaves the
/// lone `other` slice standing in for the total.
pub fn pool_shares(snapshot: &WeeklyUsageSnapshot) -> Option<Vec<PoolShare>> {
    if snapshot.products.iter().all(|p| p.id == "other") {
        return None;
    }
    let products = [
        PoolProduct::Chat,
        PoolProduct::Bot,
        PoolProduct::Build,
        PoolProduct::Other,
    ];
    let shares = products.into_iter().filter_map(|product| {
        let percent: f64 = snapshot
            .products
            .iter()
            .filter(|p| pool_product(&p.id) == product)
            .map(|p| p.percent_of_pool)
            .sum();
        (percent > 0.0).then_some(PoolShare {
            product,
            percent: percent.min(100.0),
        })
    });
    Some(shares.collect())
}
