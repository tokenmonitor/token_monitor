//! All tab cards: split bars and group rows.
#![allow(
    missing_docs,
    clippy::unwrap_used,
    clippy::float_cmp,
    clippy::assert_is_empty
)]

mod panels_common;

use chrono::Duration;
use panels_common::ctx;
use tokenmon_core::ProviderId;
use tokenmon_ui::panels::insights::*;
use tokenmon_ui::panels::overview::*;

fn part(label: &str, weight: f64) -> SplitPart {
    SplitPart {
        label: label.to_owned(),
        weight,
        color: None,
    }
}

fn split(parts: Vec<SplitPart>, estimated: bool) -> SplitInput {
    SplitInput { parts, estimated }
}

fn card(provider: ProviderId, detail: CardDetail) -> OverviewCardInput {
    OverviewCardInput {
        provider,
        has_snapshot: true,
        percent: Some(40.0),
        reset_at: None,
        signed_in: true,
        needs_sign_in: false,
        key_usage_usd: None,
        has_budget_source: false,
        remaining_usd: None,
        detail,
    }
}

/// The parts share out the used percent, biggest first, the fourth and later
/// ones become Other, and the unused part of the track stays empty.
#[test]
fn test_split_bar_divides_the_used_percent() {
    let input = split(
        vec![
            part("Haiku", 5.0),
            part("Opus", 50.0),
            part("Sonnet", 30.0),
            part("Fable", 10.0),
            part("Other one", 5.0),
        ],
        true,
    );
    let bar = split_bar(&input, 40.0, ProviderId::Claude.panel_accent()).unwrap();
    let legend: Vec<(&str, &str)> = bar
        .chips
        .iter()
        .map(|c| (c.name.as_str(), c.value_text.as_str()))
        .collect();
    assert_eq!(
        legend,
        [
            ("Opus", "~20%"),
            ("Sonnet", "~12%"),
            ("Fable", "~4%"),
            ("Other", "~4%"),
        ]
    );
    assert_eq!(bar.chips[0].color, ProviderId::Claude.panel_accent());
    assert!(bar.segments.last().unwrap().remainder);
    assert_eq!(bar.segments.len(), 5);
}

/// A reported split carries no `~`.
#[test]
fn test_split_bar_leaves_reported_figures_unmarked() {
    let input = split(vec![part("Opus", 1.0)], false);
    let bar = split_bar(&input, 10.0, ProviderId::Claude.panel_accent()).unwrap();
    assert_eq!(bar.chips[0].value_text, "10%");
}

/// Nothing used, or nothing to divide it by, draws no split.
#[test]
fn test_split_bar_needs_usage_and_parts() {
    let color = ProviderId::OpenCode.panel_accent();
    let one = split(vec![part("GLM", 1.0)], true);
    assert!(split_bar(&one, 0.0, color).is_none());
    assert!(split_bar(&split(Vec::new(), true), 40.0, color).is_none());
    assert!(split_bar(&split(vec![part("GLM", 0.0)], true), 40.0, color).is_none());
}

/// A split card keeps its headline percent; a card without one keeps the
/// single bar.
#[test]
fn test_split_card_keeps_the_headline() {
    let ctx = ctx();
    let split = CardDetail::Split(split(vec![part("Opus", 1.0)], true));
    let vm = build_card(&card(ProviderId::Claude, split), &ctx);
    assert_eq!(vm.used_text, "40% Used");
    assert!(vm.split.is_some() && vm.groups.is_empty());
    let single = build_card(&card(ProviderId::Claude, CardDetail::Single), &ctx);
    assert!(single.split.is_none() && single.groups.is_empty());
}

/// A card with model groups shows one bar each and no headline percent.
#[test]
fn test_group_card_has_no_header_percent() {
    let ctx = ctx();
    let group = |title: &str, used: f64| CardGroup {
        title: title.to_owned(),
        used_percent: used,
        resets_at: Some(ctx.now + Duration::days(2)),
    };
    let groups = CardDetail::Groups(vec![
        group("Gemini Models", 22.0),
        group("Claude and GPT models", 60.0),
    ]);
    let vm = build_card(&card(ProviderId::Gemini, groups), &ctx);
    assert_eq!(vm.used_text, "");
    assert_eq!(vm.caption, None);
    let rows: Vec<(&str, f64)> = vm
        .groups
        .iter()
        .map(|t| (t.label.as_str(), t.fraction))
        .collect();
    assert_eq!(
        rows,
        [("Gemini Models", 0.22), ("Claude and GPT models", 0.6)]
    );
    assert!(vm.groups.iter().all(|t| t.caption.is_some()));
}
