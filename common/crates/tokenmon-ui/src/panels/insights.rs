//! How an All tab card's usage divides.

use tokenmon_core::{Srgb, tr};

use super::common::geometry;
use super::format;
use crate::kit::breakdown::{BreakdownCardVm, BreakdownItem, build_split};

/// Named parts a split bar shows before the rest become `Other`.
const MAX_NAMED_PARTS: usize = 3;

/// One part of a card's usage, such as a model.
#[derive(Debug, Clone, PartialEq)]
pub struct SplitPart {
    /// Legend name.
    pub label: String,
    /// The part's size relative to the other parts, in any unit.
    pub weight: f64,
    /// Its colour; `None` takes a shade of the card's colour.
    pub color: Option<Srgb>,
}

/// How a card's used percent divides.
#[derive(Debug, Clone, PartialEq)]
pub struct SplitInput {
    /// The parts; their weights share out the used percent.
    pub parts: Vec<SplitPart>,
    /// The parts are estimates, so each figure is marked `~`.
    pub estimated: bool,
}

/// The bar and legend of a split card, or `None` when nothing was used or
/// there are no parts. The parts fill the used portion of the track, most
/// used first, and everything past the third is `Other`.
pub fn split_bar(input: &SplitInput, used_percent: f64, base: Srgb) -> Option<BreakdownCardVm> {
    let used = format::clamp_percent(used_percent);
    let mut parts: Vec<&SplitPart> = input.parts.iter().filter(|p| p.weight > 0.0).collect();
    parts.sort_by(|a, b| b.weight.total_cmp(&a.weight));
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
            let percent = used * weight / total;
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
