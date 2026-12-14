//! The `best_provider` ranking.

mod common;

use common::{five_hour, fresh, now, report, weekly};
use tokenmon_core::ProviderId;
use tokenmon_mcp::ranking::rank;
use tokenmon_mcp::report::{DataState, ProviderReport, QuotaWindow, WindowKind};

/// A provider is scored by its window with the least headroom, not its
/// headline window.
#[test]
fn the_binding_window_is_the_one_with_least_headroom() {
    let r = report(vec![fresh(
        ProviderId::Claude,
        vec![five_hour(90.0, 1), weekly(20.0, 100)],
    )]);
    let ranked = rank(&r, 0.0);
    assert_eq!(ranked.len(), 1);
    assert_eq!(ranked[0].binding_window, WindowKind::FiveHour);
    assert_eq!(ranked[0].remaining_percent, 10.0);
    assert_eq!(ranked[0].resets_at, Some(common::in_hours(1)));
}

/// Pools are ranked by headroom, most first, with 1-based ranks.
#[test]
fn more_headroom_ranks_first() {
    let ranked = rank(&common::sample(), 0.0);
    let order: Vec<_> = ranked.iter().map(|r| (r.rank, r.provider)).collect();
    assert_eq!(order, [(1, ProviderId::ChatGpt), (2, ProviderId::Claude)]);
}

/// Equal headroom goes to the sooner reset; an unknown reset sorts last; full
/// ties keep provider order.
#[test]
fn ties_go_to_the_sooner_reset_then_provider_order() {
    let unknown = QuotaWindow::new(WindowKind::Weekly, 50.0);
    let r = report(vec![
        fresh(ProviderId::Grok, vec![unknown.clone()]),
        fresh(ProviderId::Cursor, vec![weekly(50.0, 10)]),
        fresh(ProviderId::Claude, vec![weekly(50.0, 2)]),
        fresh(ProviderId::ChatGpt, vec![unknown]),
    ]);
    let order: Vec<_> = rank(&r, 0.0).iter().map(|r| r.provider).collect();
    assert_eq!(
        order,
        [
            ProviderId::Claude,
            ProviderId::Cursor,
            ProviderId::Grok,
            ProviderId::ChatGpt
        ]
    );
}

/// Within one pool, equal headroom binds on the sooner reset, and a known
/// reset binds before an unknown one.
#[test]
fn the_binding_window_tie_breaks_on_reset() {
    let r = report(vec![fresh(
        ProviderId::Claude,
        vec![
            QuotaWindow::new(WindowKind::Monthly, 40.0),
            weekly(40.0, 30),
            five_hour(40.0, 3),
        ],
    )]);
    assert_eq!(rank(&r, 0.0)[0].binding_window, WindowKind::FiveHour);
    let r = report(vec![fresh(
        ProviderId::Claude,
        vec![
            QuotaWindow::new(WindowKind::Monthly, 40.0),
            weekly(40.0, 30),
        ],
    )]);
    assert_eq!(rank(&r, 0.0)[0].binding_window, WindowKind::Weekly);
}

/// Each pool of a multi-pool provider is its own candidate.
#[test]
fn each_pool_is_ranked_on_its_own() {
    let r = report(vec![fresh(
        ProviderId::Gemini,
        vec![
            five_hour(70.0, 2).in_pool("Gemini Models"),
            weekly(10.0, 50).in_pool("Gemini Models"),
            five_hour(5.0, 2).in_pool("Claude and GPT models"),
        ],
    )]);
    let ranked = rank(&r, 0.0);
    let pools: Vec<_> = ranked.iter().map(|r| r.pool.as_deref()).collect();
    assert_eq!(
        pools,
        [Some("Claude and GPT models"), Some("Gemini Models")]
    );
    assert_eq!(ranked[1].remaining_percent, 30.0);
}

/// A pool with any window at its limit is left out, even if another window
/// has room.
#[test]
fn a_pool_at_its_limit_is_left_out() {
    let r = report(vec![
        fresh(
            ProviderId::Claude,
            vec![five_hour(100.0, 1), weekly(10.0, 50)],
        ),
        fresh(
            ProviderId::ChatGpt,
            vec![weekly(20.0, 50).with_limit_reached(true)],
        ),
    ]);
    assert_eq!(rank(&r, 0.0), []);
}

/// Disabled providers and providers without data are left out; stale ones
/// stay and are flagged.
#[test]
fn only_usable_providers_are_ranked_and_stale_is_flagged() {
    let r = report(vec![
        ProviderReport {
            enabled: false,
            ..fresh(ProviderId::Grok, vec![weekly(0.0, 1)])
        },
        ProviderReport::empty(ProviderId::Cursor),
        ProviderReport {
            data_state: DataState::Stale,
            ..fresh(ProviderId::Claude, vec![weekly(10.0, 1)])
        },
        fresh(ProviderId::ChatGpt, vec![weekly(50.0, 1)]),
    ]);
    let ranked = rank(&r, 0.0);
    let got: Vec<_> = ranked.iter().map(|r| (r.provider, r.stale)).collect();
    assert_eq!(
        got,
        [(ProviderId::Claude, true), (ProviderId::ChatGpt, false)]
    );
}

/// The threshold keeps pools with at least that much headroom, inclusive.
#[test]
fn the_threshold_is_inclusive() {
    let r = common::sample();
    assert_eq!(rank(&r, 40.0).len(), 2);
    assert_eq!(rank(&r, 40.1).len(), 1);
    assert_eq!(rank(&r, 100.0).len(), 0);
    assert_eq!(r.generated_at, now());
}
