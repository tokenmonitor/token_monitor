//! The All tab's comparisons across providers: how a card's usage divides,
//! which providers cost the most this month and which limits reset next.

use chrono::{DateTime, Utc};
use tokenmon_core::{ProviderId, Srgb, tr, tr_noop};
use tokenmon_provider_grok::shared_pool::PoolShare;

use super::common::{PanelContext, geometry};
use super::format;
use crate::kit::breakdown::{BreakdownCardVm, BreakdownItem, build_split};

/// Named parts a split bar shows before the rest become `Other`.
const MAX_NAMED_PARTS: usize = 3;
/// Rows the Next resets card lists.
pub const MAX_RESETS: usize = 5;

/// One part of a card's usage, such as a model.
#[derive(Debug, Clone, PartialEq)]
pub struct SplitPart {
    /// Legend name.
    pub label: String,
    /// The part's size relative to the other parts, in any unit.
    pub weight: f64,
    /// Its colour; `None` takes a shade of the card's colour. Parts that all
    /// name their colour keep the order given; otherwise the biggest is first.
    pub color: Option<Srgb>,
}

/// How a card's used percent divides.
#[derive(Debug, Clone, PartialEq)]
pub struct SplitInput {
    /// The parts; their weights share out the used percent.
    pub parts: Vec<SplitPart>,
    /// The parts are estimates, so each figure is marked `~`.
    pub estimated: bool,
    /// The weights are percents of the whole limit as the provider reports
    /// them, and are shown as they are. Otherwise they share out the used
    /// percent.
    pub of_pool: bool,
}

/// The split of a shared pool's card: each product that was used, in product
/// order, with its share of the whole limit. `None` without one.
pub fn pool_split(shares: Option<Vec<PoolShare>>) -> Option<SplitInput> {
    let mut shares = shares.unwrap_or_default();
    shares.sort_by_key(|s| s.product);
    let parts: Vec<SplitPart> = shares
        .into_iter()
        .filter(|s| s.percent > 0.0)
        .map(|s| SplitPart {
            label: s.product.label().to_owned(),
            weight: s.percent,
            color: Some(s.product.color()),
        })
        .collect();
    (!parts.is_empty()).then_some(SplitInput {
        parts,
        estimated: false,
        of_pool: true,
    })
}

/// The bar and legend of a split card, or `None` when nothing was used or
/// there are no parts. The parts fill the used portion of the track, most
/// used first, and everything past the third is `Other`.
pub fn split_bar(input: &SplitInput, used_percent: f64, base: Srgb) -> Option<BreakdownCardVm> {
    let used = format::clamp_percent(used_percent);
    let mut parts: Vec<&SplitPart> = input.parts.iter().filter(|p| p.weight > 0.0).collect();
    if parts.iter().any(|p| p.color.is_none()) {
        parts.sort_by(|a, b| b.weight.total_cmp(&a.weight));
    }
    let total: f64 = parts.iter().map(|p| p.weight).sum();
    if used <= 0.0 || total <= 0.0 || !total.is_finite() {
        return None;
    }
    let mut named: Vec<(String, f64, Option<Srgb>)> = parts
        .iter()
        .take(MAX_NAMED_PARTS)
        .map(|p| (p.label.clone(), p.weight, p.color))
        .collect();
    let rest: f64 = parts.iter().skip(MAX_NAMED_PARTS).map(|p| p.weight).sum();
    if rest > 0.0 {
        named.push((tr!("Other"), rest, None));
    }
    let mark = if input.estimated { "~" } else { "" };
    let items: Vec<BreakdownItem> = named
        .into_iter()
        .enumerate()
        .map(|(index, (label, weight, color))| {
            let percent = if input.of_pool {
                weight
            } else {
                used * weight / total
            };
            BreakdownItem {
                id: label.clone(),
                label,
                color: color.unwrap_or_else(|| shade(base, index)),
                amount: percent,
                value_text: Some(format!("{mark}{}", format::percent_label(percent))),
            }
        })
        .collect();
    Some(build_split(&items, geometry::CARD_INNER_WIDTH))
}

/// Shades of `base` that stay apart on light and dark cards: the colour
/// itself, a lighter one, a darker one, then grey.
pub fn shade(base: Srgb, index: usize) -> Srgb {
    let mix = |to: f64, by: f64| {
        let channel = |v: f64| v + (to - v) * by;
        Srgb::rgb(channel(base.red), channel(base.green), channel(base.blue))
    };
    match index {
        0 => base,
        1 => mix(1.0, 0.45),
        2 => mix(0.0, 0.35),
        _ => Srgb::rgb(0.50, 0.50, 0.52),
    }
}

// ----------------------------- Top providers --------------------------------

/// What one provider reports spending this month.
#[derive(Debug, Clone, PartialEq)]
pub struct SpendInput {
    /// Provider.
    pub provider: ProviderId,
    /// US dollars.
    pub usd: f64,
    /// Priced from token counts rather than billed, so marked `~`.
    pub estimated: bool,
}

/// One ranked row of Top providers this month.
#[derive(Debug, Clone, PartialEq)]
pub struct SpendRowVm {
    /// Provider.
    pub provider: ProviderId,
    /// Display name.
    pub title: String,
    /// `$18.40`, or `~$96.40` for an estimate.
    pub value_text: String,
    /// Bar fill against the biggest spender, `0..=1`.
    pub fraction: f64,
    /// Bar colour.
    pub color: Srgb,
}

/// Providers that spent something, biggest first.
pub fn top_providers(spend: &[SpendInput]) -> Vec<SpendRowVm> {
    let mut spent: Vec<&SpendInput> = spend
        .iter()
        .filter(|s| s.usd.is_finite() && s.usd > 0.0)
        .collect();
    spent.sort_by(|a, b| b.usd.total_cmp(&a.usd));
    let most = spent.first().map_or(0.0, |s| s.usd);
    spent
        .into_iter()
        .map(|s| SpendRowVm {
            provider: s.provider,
            title: s.provider.display_name().to_owned(),
            value_text: format!(
                "{}{}",
                if s.estimated { "~" } else { "" },
                format::usd(s.usd)
            ),
            fraction: s.usd / most,
            color: s.provider.panel_accent(),
        })
        .collect()
}

// ------------------------------ Next resets ---------------------------------

/// Which of a provider's windows resets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ResetWindow {
    /// A five-hour rate window.
    FiveHour,
    /// A weekly allowance.
    Weekly,
    /// A monthly allowance or billing cycle.
    Monthly,
}

impl ResetWindow {
    /// Label beside the provider name.
    pub const fn label(self) -> &'static str {
        match self {
            Self::FiveHour => tr_noop!("5-Hour Window"),
            Self::Weekly => tr_noop!("Weekly"),
            Self::Monthly => tr_noop!("Monthly"),
        }
    }
}

/// The longest window listed as the five-hour one, in seconds, where a
/// provider gives a window's length.
pub const SHORT_WINDOW_SECONDS: i64 = 24 * 60 * 60;

/// A reported reset instant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResetInput {
    /// Provider.
    pub provider: ProviderId,
    /// Window.
    pub window: ResetWindow,
    /// When it resets.
    pub at: DateTime<Utc>,
}

/// One row of Next resets.
#[derive(Debug, Clone, PartialEq)]
pub struct ResetRowVm {
    /// Provider.
    pub provider: ProviderId,
    /// Display name.
    pub title: String,
    /// Window label, translated.
    pub window: String,
    /// `in 2h 56m`.
    pub in_text: String,
}

/// `in 45m`, `in 2h 56m` or `in 3d 14h`, rounded down to the minute.
pub fn time_until(at: DateTime<Utc>, now: DateTime<Utc>) -> String {
    let minutes = (at - now).num_minutes().max(0);
    let (days, hours) = (minutes / 1440, minutes / 60);
    if days > 0 {
        tr!("in {}d {}h", days, hours % 24)
    } else if hours > 0 {
        tr!("in {}h {}m", hours, minutes % 60)
    } else {
        tr!("in {}m", minutes)
    }
}

/// The soonest upcoming resets, at most [`MAX_RESETS`], one per provider and
/// window.
pub fn next_resets(resets: &[ResetInput], ctx: &PanelContext) -> Vec<ResetRowVm> {
    let mut upcoming: Vec<ResetInput> = resets.iter().copied().filter(|r| r.at > ctx.now).collect();
    upcoming.sort_by_key(|r| (r.at, r.provider, r.window));
    let mut seen: Vec<(ProviderId, ResetWindow)> = Vec::new();
    upcoming
        .into_iter()
        .filter(|r| {
            let key = (r.provider, r.window);
            let first = !seen.contains(&key);
            seen.push(key);
            first
        })
        .take(MAX_RESETS)
        .map(|r| ResetRowVm {
            provider: r.provider,
            title: r.provider.display_name().to_owned(),
            window: tokenmon_core::i18n::tr(r.window.label()).into_owned(),
            in_text: time_until(r.at, ctx.now),
        })
        .collect()
}
