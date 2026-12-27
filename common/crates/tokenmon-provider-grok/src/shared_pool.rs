//! How the shared weekly pool of The X Subscription divides between the Grok
//! products. This is the one place shares are read and the one place their
//! colours are named.

use tokenmon_core::Srgb;

use crate::models::{ProductColor, WeeklyUsageSnapshot};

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
        let product = |color: ProductColor| {
            let (r, g, b) = color.srgb();
            Srgb::rgb(r, g, b)
        };
        match self {
            Self::Chat => product(ProductColor::Chat),
            Self::Bot => Srgb::rgb(0.40, 0.55, 0.82),
            Self::Build => product(ProductColor::Build),
            Self::Other => product(ProductColor::Other),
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

/// The shares grok.com reports for a shared pool. Always `None`: no source of
/// per-product shares is confirmed, and a share is never inferred, so the
/// panels show the pool total without a split.
pub fn pool_shares(_snapshot: &WeeklyUsageSnapshot) -> Option<Vec<PoolShare>> {
    None
}
