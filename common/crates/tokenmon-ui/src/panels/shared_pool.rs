//! The Grok panels of an account on one shared weekly pool: the combined tab,
//! Grok Chat and Grok Build. Each leads with the same pool figures; Grok Bot's
//! own panel already shows them.

use chrono::{DateTime, Utc};
use tokenmon_core::usage::SavedResets;
use tokenmon_core::{ProviderId, Srgb, tr, tr_noop};
use tokenmon_provider_grok::shared_pool::{PoolProduct, PoolShare};

use super::common::{
    DailyBudgetInput, FooterVm, HeaderVm, PanelContext, PanelVm, ProviderStatus, SignInAction,
    TrackVm, build_daily_budget, geometry, standard_frame,
};
use super::format;
use super::grok::{GrokSignInVm, GrokUsage, ProductInput};
use super::grokbot_cursor::{CursorCostInput, CursorUsage, cost_metrics};
use crate::kit::breakdown::{BreakdownItem, build_card, pool_percents, segment_percents};
use crate::kit::segments::{ProductShare, SegmentSpec, layout_segments};

/// The pool's weekly figures.
#[derive(Debug, Clone, PartialEq)]
pub struct PoolInput {
    /// Percent of the pool used.
    pub used_percent: f64,
    /// When the pool resets.
    pub resets_at: Option<DateTime<Utc>>,
    /// The pool's Daily Budget page.
    pub daily: Option<DailyBudgetInput>,
}

/// Input of the combined Grok tab and of Grok Chat.
#[derive(Debug, Clone, PartialEq)]
pub struct PoolTabInput {
    /// [`ProviderId::GrokAll`] or [`ProviderId::Grok`].
    pub tab: ProviderId,
    /// Panel title.
    pub name: &'static str,
    /// State of the source of the pool figures.
    pub status: ProviderStatus,
    /// The pool; `None` before a reading.
    pub pool: Option<PoolInput>,
    /// Whether grok.com, which reports the products' shares, is signed in. Its
    /// session is separate from the one the pool is read through.
    pub grok_signed_in: bool,
    /// grok.com's last error, shown when the products' shares are missing.
    pub grok_error: Option<String>,
    /// Whether grok.com has answered at least once; its answer may name no
    /// product, which then leaves `shares` empty.
    pub grok_loaded: bool,
    /// Grok Chat, Imagine and Voice shares.
    pub chat_products: Vec<ProductInput>,
    /// Saved usage-limit resets.
    pub saved_resets: Option<SavedResets>,
    /// The products' shares of the pool; `None` when they are not reported.
    pub shares: Option<Vec<PoolShare>>,
    /// Grok Bot's own breakdown.
    pub bot_items: Vec<BreakdownItem>,
    /// Grok Build's tokens and spend this month.
    pub build_cost: Option<CursorCostInput>,
    /// Tokens and spend of every product this month.
    pub total_cost: Option<CursorCostInput>,
}

/// Input of the Grok Build tab.
#[derive(Debug, Clone, PartialEq)]
pub struct PoolBuildInput {
    /// Panel title.
    pub name: &'static str,
    /// State of Grok Build's source, which shares the pool's session.
    pub status: ProviderStatus,
    /// The pool; `None` before a reading.
    pub pool: Option<PoolInput>,
    /// Grok Build's own tokens and spend this month.
    pub cost: Option<CursorCostInput>,
}

/// The split of the pool between the products.
#[derive(Debug, Clone, PartialEq)]
pub struct PoolSplitVm {
    /// The stacked bar; the products fill it.
    pub segments: Vec<SegmentSpec>,
    /// One block per product.
    pub groups: Vec<PoolGroupVm>,
}

/// One product of the split.
#[derive(Debug, Clone, PartialEq)]
pub struct PoolGroupVm {
    /// The product's colour.
    pub color: Srgb,
    /// The product's name.
    pub title: &'static str,
    /// Its share, `7%`.
    pub value_text: String,
    /// What the share is made of.
    pub items: Vec<PoolItemVm>,
}

/// One line under a product.
#[derive(Debug, Clone, PartialEq)]
pub struct PoolItemVm {
    /// Dot colour.
    pub color: Srgb,
    /// `Chat 4%`.
    pub text: String,
}

fn bar_color(color: Srgb) -> Srgb {
    color.with_alpha(Srgb::PANEL_ACCENT_ALPHA)
}

fn frame<U>(
    header: HeaderVm,
    status: &ProviderStatus,
    has_pool: bool,
) -> Result<PanelVm<U>, HeaderVm> {
    standard_frame(
        header,
        status,
        has_pool,
        tr_noop!("Sign in to load your usage."),
        SignInAction::to_provider(ProviderId::Cursor),
    )
}

/// The pool's bar, captioned with its reset.
fn pool_track(pool: &PoolInput, label: &str, color: Srgb, ctx: &PanelContext) -> TrackVm {
    TrackVm::new(
        label,
        pool.used_percent,
        bar_color(color),
        ctx.limit_reset_caption(pool.resets_at, pool.used_percent),
    )
}

/// The pool's Daily Budget in the tab's colour.
fn pool_daily(
    pool: &PoolInput,
    color: Srgb,
    ctx: &PanelContext,
) -> Option<super::common::DailyBudgetVm> {
    let mut daily = pool.daily.clone()?;
    daily.accent = bar_color(color);
    build_daily_budget(&daily, ctx)
}

fn group_items(product: PoolProduct, input: &PoolTabInput) -> Vec<PoolItemVm> {
    match product {
        PoolProduct::Chat => input
            .chat_products
            .iter()
            .map(|p| PoolItemVm {
                color: p.color,
                text: format!("{} {}", p.short_name, format::percent_label(p.percent)),
            })
            .collect(),
        PoolProduct::Bot => input
            .bot_items
            .iter()
            .map(|item| PoolItemVm {
                color: item.color,
                text: format!(
                    "{} {}",
                    item.label,
                    item.value_text
                        .clone()
                        .unwrap_or_else(|| format::percent_label(item.amount))
                ),
            })
            .collect(),
        PoolProduct::Build => input.build_cost.as_ref().map_or_else(Vec::new, |cost| {
            [
                tr!("{} tokens", format::tokens(cost.cycle_tokens)),
                tr!("{} this month", format::usd(cost.metered_cycle_usd)),
            ]
            .into_iter()
            .map(|text| PoolItemVm {
                color: PoolProduct::Build.color(),
                text,
            })
            .collect()
        }),
        PoolProduct::Other => Vec::new(),
    }
}

/// The split card; `None` without a reported, non-zero share.
fn build_split(input: &PoolTabInput) -> Option<PoolSplitVm> {
    let mut shares = input.shares.clone()?;
    shares.retain(|s| s.percent > 0.0);
    if shares.is_empty() {
        return None;
    }
    shares.sort_by_key(|s| s.product);
    let amounts: Vec<f64> = shares.iter().map(|s| s.percent).collect();
    let parts: Vec<ProductShare> = shares
        .iter()
        .zip(segment_percents(&amounts))
        .map(|(share, percent)| ProductShare {
            name: share.product.label().to_owned(),
            percent_of_pool: percent,
            color: share.product.color(),
        })
        .collect();
    let groups = shares
        .iter()
        .zip(pool_percents(&amounts))
        .map(|(share, percent)| PoolGroupVm {
            color: share.product.color(),
            title: share.product.label(),
            value_text: format!("{percent}%"),
            items: group_items(share.product, input),
        })
        .collect();
    Some(PoolSplitVm {
        segments: layout_segments(
            &parts,
            geometry::CARD_INNER_WIDTH,
            PoolProduct::Other.color(),
        ),
        groups,
    })
}

/// Why a signed-in combined tab has no split: grok.com's last error, which
/// wins over an older answer; an answer that names no product used; or no
/// answer yet.
fn split_note(input: &PoolTabInput) -> String {
    let site = "grok.com";
    if let Some(error) = &input.grok_error {
        tr!(
            "Couldn't read each product's share from {}: {}",
            site,
            error
        )
    } else if input.grok_loaded || input.shares.is_some() {
        tr!("{} shows no product using the pool this week.", site)
    } else {
        tr!("Waiting for {} to report each product's share.", site)
    }
}

/// The combined Grok tab, or Grok Chat.
pub fn build_pool_tab(input: &PoolTabInput, ctx: &PanelContext) -> PanelVm<GrokUsage> {
    let header = HeaderVm::new(input.tab, input.name);
    let header = match frame(header, &input.status, input.pool.is_some()) {
        Ok(frame) => return frame,
        Err(h) => h,
    };
    let Some(pool) = &input.pool else {
        unreachable!("standard_frame handles the no-snapshot case")
    };
    let combined = input.tab == ProviderId::GrokAll;
    let color = Srgb::POOL_GROK;
    let chat: Vec<BreakdownItem> = input
        .chat_products
        .iter()
        .filter(|_| !combined)
        .map(|p| BreakdownItem {
            id: p.short_name.clone(),
            label: p.short_name.clone(),
            color: p.color,
            amount: p.percent,
            value_text: None,
        })
        .collect();
    let split = combined.then(|| build_split(input)).flatten();
    // Signed in but nothing to split: say why rather than drop the card.
    let grok_note =
        (combined && input.grok_signed_in && split.is_none()).then(|| split_note(input));
    PanelVm::with_usage(
        header,
        GrokUsage {
            pooled: true,
            pool_title: tr!("Usage Pool Weekly"),
            pool_used_text: format::percent_used(pool.used_percent),
            track: pool_track(pool, "", color, ctx).without_label(),
            split,
            grok_note,
            breakdown: (!chat.is_empty()).then(|| build_card(&chat, geometry::CARD_INNER_WIDTH)),
            daily: pool_daily(pool, color, ctx),
            grok_sign_in: (!input.grok_signed_in).then(|| GrokSignInVm {
                message: tr!("Sign in to {} to see each product's share.", "grok.com"),
                action: SignInAction::to_provider(ProviderId::Grok),
            }),
            metrics: input
                .total_cost
                .as_ref()
                .filter(|_| combined)
                .map(cost_metrics),
            footer: FooterVm::standard(&input.status, ctx, ProviderId::Cursor, ProviderId::Cursor)
                .with_saved_resets(input.saved_resets, ProviderId::Grok, ctx),
        },
    )
}

/// The Grok Build tab: the pool, then Grok Build's own month.
pub fn build_pool_build(input: &PoolBuildInput, ctx: &PanelContext) -> PanelVm<CursorUsage> {
    let header = HeaderVm::new(ProviderId::Cursor, input.name);
    let header = match frame(header, &input.status, input.pool.is_some()) {
        Ok(frame) => return frame,
        Err(h) => h,
    };
    let Some(pool) = &input.pool else {
        unreachable!("standard_frame handles the no-snapshot case")
    };
    let color = Srgb::POOL_BUILD;
    PanelVm::with_usage(
        header,
        CursorUsage {
            pool_title: tr!("Usage Pool Weekly"),
            tracks: vec![pool_track(pool, &tr!("Total"), color, ctx)],
            daily: pool_daily(pool, color, ctx),
            metrics: input.cost.as_ref().map(cost_metrics),
            footer: FooterVm::standard(&input.status, ctx, ProviderId::Cursor, ProviderId::Cursor),
        },
    )
}
