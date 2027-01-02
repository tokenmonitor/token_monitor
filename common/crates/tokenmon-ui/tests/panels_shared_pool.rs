//! The builders of a shared pool's panels. Every figure is made up.

mod panels_common;

use panels_common::{at, ctx, daily, signed_out, status, week};
use tokenmon_core::{ProviderId, Srgb};
use tokenmon_provider_grok::shared_pool::{PoolProduct, PoolShare};
use tokenmon_ui::panels::common::PanelKind;
use tokenmon_ui::panels::grok::ProductInput;
use tokenmon_ui::panels::grokbot_cursor::CursorCostInput;
use tokenmon_ui::panels::insights::{SplitInput, SplitPart, split_bar};
use tokenmon_ui::panels::overview::{CardDetail, OverviewCardInput, build_card};
use tokenmon_ui::panels::shared_pool::{
    PoolBuildInput, PoolInput, PoolTabInput, build_pool_build, build_pool_tab,
};
use tokenmon_ui::panels::switcher::{build_switcher, name_pool_tabs};

fn pool() -> PoolInput {
    PoolInput {
        used_percent: 48.0,
        resets_at: Some(at(2026, 7, 16, 20, 25)),
        daily: Some(daily(week([2.0, 5.0, 14.0, 20.0, 0.0, 9.0, 3.0]))),
    }
}

fn cost(usd: f64) -> CursorCostInput {
    CursorCostInput {
        metered_cycle_usd: usd,
        cycle_tokens: 9_400_000,
        cycle_input_tokens: 310_000,
        cycle_output_tokens: 140_000,
    }
}

fn tab(provider: ProviderId, shares: Option<Vec<PoolShare>>) -> PoolTabInput {
    PoolTabInput {
        tab: provider,
        name: "Grok",
        status: status(),
        pool: Some(pool()),
        grok_signed_in: true,
        grok_error: None,
        grok_loaded: true,
        chat_products: vec![ProductInput {
            short_name: "Chat".into(),
            percent: 4.0,
            color: Srgb::POOL_GROK,
        }],
        saved_resets: None,
        shares,
        bot_items: Vec::new(),
        build_cost: Some(cost(7.2)),
        total_cost: Some(cost(18.4)),
    }
}

fn shares(parts: &[(PoolProduct, f64)]) -> Vec<PoolShare> {
    parts
        .iter()
        .map(|&(product, percent)| PoolShare { product, percent })
        .collect()
}

/// Signed in to grok.com but without a share to split: the combined tab says
/// why the split is missing instead of dropping it silently. grok.com's last
/// error wins, even over an older answer; an answer that names no product, or
/// only empty shares, says so; no answer yet says it is waiting. Not shown
/// with a split, while grok.com asks for its sign-in, or on Grok Chat, which
/// has no split.
#[test]
fn test_combined_tab_explains_a_missing_split() {
    let ctx = ctx();
    let note = |input: &PoolTabInput| {
        build_pool_tab(input, &ctx)
            .usage
            .expect("the pool still shows")
            .grok_note
    };
    let empty = shares(&[(PoolProduct::Chat, 0.0), (PoolProduct::Bot, 0.0)]);

    let mut input = tab(ProviderId::GrokAll, None);
    input.grok_loaded = false;
    let waiting = note(&input).expect("note before grok.com answers");
    assert!(waiting.contains("grok.com"), "{waiting}");

    input.grok_loaded = true;
    let idle = note(&input).expect("note for an answer naming no product");
    assert_ne!(idle, waiting);
    let mut shares_only = tab(ProviderId::GrokAll, Some(Vec::new()));
    shares_only.grok_loaded = false;
    assert_eq!(note(&shares_only), Some(idle.clone()));
    assert_eq!(
        note(&tab(ProviderId::GrokAll, Some(empty.clone()))),
        Some(idle)
    );

    input.grok_error = Some("HTTP 503".into());
    let failed = note(&input).expect("note with an error");
    assert!(failed.contains("HTTP 503"), "{failed}");
    let mut stale = tab(ProviderId::GrokAll, Some(empty));
    stale.grok_error = Some("HTTP 503".into());
    assert_eq!(note(&stale), Some(failed));

    assert_eq!(
        note(&tab(
            ProviderId::GrokAll,
            Some(shares(&[(PoolProduct::Chat, 7.0)]))
        )),
        None
    );
    input.grok_signed_in = false;
    assert_eq!(note(&input), None);
    assert_eq!(note(&tab(ProviderId::Grok, None)), None);
}

/// The product shares come from grok.com, which has its own sign-in: both Grok
/// tabs ask for it while it is missing, and only then.
#[test]
fn test_pool_tabs_ask_for_a_missing_grok_com_sign_in() {
    let ctx = ctx();
    for provider in [ProviderId::GrokAll, ProviderId::Grok] {
        let mut input = tab(provider, None);
        let prompt = |input: &PoolTabInput| {
            build_pool_tab(input, &ctx)
                .usage
                .expect("the pool still shows")
                .grok_sign_in
        };
        assert_eq!(prompt(&input), None);
        input.grok_signed_in = false;
        let shown = prompt(&input).expect("prompt");
        assert_eq!(shown.action.provider, ProviderId::Grok);
        assert!(shown.message.contains("grok.com"));
    }
}

/// The combined tab splits the pool by product in a fixed order, each with
/// what it is made of, and leaves an unused product out.
#[test]
fn test_combined_tab_splits_the_pool_in_product_order() {
    let input = tab(
        ProviderId::GrokAll,
        Some(shares(&[
            (PoolProduct::Build, 14.0),
            (PoolProduct::Bot, 27.0),
            (PoolProduct::Other, 0.0),
            (PoolProduct::Chat, 7.0),
        ])),
    );
    let usage = build_pool_tab(&input, &ctx()).usage;
    let split = usage.as_ref().and_then(|u| u.split.as_ref());
    let groups = split.map(|s| s.groups.as_slice()).unwrap_or_default();
    let named: Vec<(&str, &str)> = groups
        .iter()
        .map(|g| (g.title, g.value_text.as_str()))
        .collect();
    assert_eq!(
        named,
        [("Grok", "7%"), ("Grok Bot", "27%"), ("Grok Build", "14%")]
    );
    let lines: Vec<Vec<&str>> = groups
        .iter()
        .map(|g| g.items.iter().map(|i| i.text.as_str()).collect())
        .collect();
    assert_eq!(
        lines,
        [
            vec!["Chat 4%"],
            Vec::new(),
            vec!["9.4M tokens", "$7.20 this month"],
        ]
    );
    assert_eq!(usage.and_then(|u| u.breakdown), None);
}

/// Without reported shares the combined tab shows the pool total, the chart
/// and the month, and no split.
#[test]
fn test_combined_tab_without_shares_shows_no_split() {
    let usage = build_pool_tab(&tab(ProviderId::GrokAll, None), &ctx()).usage;
    let Some(usage) = usage else {
        panic!("usage");
    };
    assert_eq!(usage.pool_used_text, "48% Used");
    assert_eq!((usage.split, usage.breakdown), (None, None));
    assert!(usage.pooled && usage.daily.is_some() && usage.metrics.is_some());
}

/// Grok Chat shows the pool total and its own breakdown, without the month's
/// figures of every product.
#[test]
fn test_grok_chat_shows_its_own_breakdown() {
    let input = tab(ProviderId::Grok, Some(shares(&[(PoolProduct::Chat, 7.0)])));
    let Some(usage) = build_pool_tab(&input, &ctx()).usage else {
        panic!("usage");
    };
    assert_eq!(usage.pool_used_text, "48% Used");
    assert!(usage.breakdown.is_some());
    assert_eq!((usage.split, usage.metrics), (None, None));
}

/// Grok Build shows the pool's bar in its own colour and its own month.
#[test]
fn test_grok_build_shows_the_pool_and_its_own_month() {
    let input = PoolBuildInput {
        name: "Grok Build",
        status: status(),
        pool: Some(pool()),
        cost: Some(cost(7.2)),
    };
    let Some(usage) = build_pool_build(&input, &ctx()).usage else {
        panic!("usage");
    };
    let tracks: Vec<(&str, f64)> = usage
        .tracks
        .iter()
        .map(|t| (t.label.as_str(), t.fraction))
        .collect();
    assert_eq!(tracks, [("Total", 0.48)]);
    assert_eq!(
        usage.tracks.first().map(|t| t.color),
        Some(Srgb::POOL_BUILD.with_alpha(Srgb::PANEL_ACCENT_ALPHA))
    );
    assert!(usage.metrics.is_some());
}

/// Before a pool reading the panels ask for the pool's session.
#[test]
fn test_missing_pool_asks_for_the_cursor_session() {
    let input = PoolTabInput {
        status: signed_out(),
        pool: None,
        ..tab(ProviderId::GrokAll, None)
    };
    let panel = build_pool_tab(&input, &ctx());
    assert_eq!(panel.kind, PanelKind::SignedOut);
    assert_eq!(panel.sign_in.map(|a| a.provider), Some(ProviderId::Cursor));
}

/// The pool's tabs and cards carry their product names, colour and period;
/// the sign-out is the pool's session.
#[test]
fn test_shared_pool_names_the_tabs_and_cards() {
    let visible = [ProviderId::Grok, ProviderId::Grokbot, ProviderId::Cursor];
    let labels = |shared| {
        name_pool_tabs(build_switcher(&visible, ProviderId::Grok), shared)
            .into_iter()
            .flat_map(|row| row.cells)
            .filter_map(|cell| cell.tab.map(|t| t.label))
            .collect::<Vec<_>>()
    };
    assert_eq!(labels(true), ["All", "Grok Chat", "Grok Bot", "Grok Build"]);
    assert_eq!(labels(false), ["All", "Grok", "Grokbot", "Grok Build"]);

    let card = build_card(
        &OverviewCardInput {
            provider: ProviderId::Cursor,
            has_snapshot: true,
            percent: Some(48.0),
            reset_at: None,
            signed_in: true,
            needs_sign_in: false,
            key_usage_usd: None,
            has_budget_source: false,
            remaining_usd: None,
            detail: CardDetail::Single,
            shared_pool: true,
        },
        &ctx(),
    );
    assert_eq!((card.title.as_str(), card.meta), ("Grok Build", "— Weekly"));
    assert_eq!(card.sign_out, Some(ProviderId::Cursor));
    assert_eq!(
        card.color,
        Srgb::POOL_BUILD.with_alpha(Srgb::PANEL_ACCENT_ALPHA)
    );
}

/// Parts that all name their colour keep their order on the All tab's bar;
/// shaded parts are listed biggest first.
#[test]
fn test_split_bar_keeps_the_order_of_coloured_parts() {
    let order = |color: Option<Srgb>| {
        let input = SplitInput {
            parts: [("Small", 1.0), ("Big", 3.0)]
                .map(|(label, weight)| SplitPart {
                    label: label.into(),
                    weight,
                    color,
                })
                .to_vec(),
            estimated: false,
            of_pool: false,
        };
        split_bar(&input, 40.0, Srgb::POOL_GROK)
            .map(|card| card.chips.into_iter().map(|c| c.name).collect::<Vec<_>>())
    };
    assert_eq!(
        order(Some(Srgb::POOL_BOT)),
        Some(vec!["Small".to_owned(), "Big".to_owned()])
    );
    assert_eq!(
        order(None),
        Some(vec!["Big".to_owned(), "Small".to_owned()])
    );
}

/// The pool's card gives each product the figure reported for it, short of the
/// headline or not.
#[test]
fn test_pool_split_shows_the_reported_figures() {
    let input = SplitInput {
        parts: [("Grok", 7.0), ("Grok Bot", 20.0)]
            .map(|(label, weight)| SplitPart {
                label: label.into(),
                weight,
                color: Some(Srgb::POOL_BOT),
            })
            .to_vec(),
        estimated: false,
        of_pool: true,
    };
    let figures = split_bar(&input, 48.0, Srgb::POOL_GROK).map(|card| {
        card.chips
            .into_iter()
            .map(|c| c.value_text)
            .collect::<Vec<_>>()
    });
    assert_eq!(figures, Some(vec!["7%".to_owned(), "20%".to_owned()]));
}
