//! The load-balancing hint behind `best_provider`.
//!
//! Each usable provider pool is scored by its binding window: the window with
//! the least headroom, because that is the one that will stop work first.
//! Pools are ranked by that headroom, most first; ties go to the pool whose
//! binding window resets soonest (unused quota that is about to refill is the
//! cheapest to spend), then to TokenMon's provider order.

use std::cmp::Ordering;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use tokenmon_core::ProviderId;

use crate::report::{DataState, ProviderReport, QuotaReport, QuotaWindow, WindowKind};

/// One candidate in the ranking.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RankedPool {
    /// 1-based position in the ranking.
    pub rank: usize,
    /// Which provider.
    pub provider: ProviderId,
    /// The pool, for providers with more than one; `None` otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pool: Option<String>,
    /// Headroom of the binding window, `0..=100`.
    pub remaining_percent: f64,
    /// The window with the least headroom.
    pub binding_window: WindowKind,
    /// When the binding window resets, if known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resets_at: Option<DateTime<Utc>>,
    /// Whether the numbers come from an earlier refresh (the last one
    /// failed).
    pub stale: bool,
}

/// The binding window of `windows`: least headroom, then soonest reset.
fn binding<'a>(windows: impl Iterator<Item = &'a QuotaWindow>) -> Option<&'a QuotaWindow> {
    windows.min_by(|a, b| {
        a.remaining_percent
            .total_cmp(&b.remaining_percent)
            .then_with(|| reset_order(a.resets_at, b.resets_at))
    })
}

/// Sooner resets first; an unknown reset sorts last.
fn reset_order(a: Option<DateTime<Utc>>, b: Option<DateTime<Utc>>) -> Ordering {
    match (a, b) {
        (Some(a), Some(b)) => a.cmp(&b),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

/// The pool names of `report`, in first-seen order (`None` is the default
/// pool).
fn pools(report: &ProviderReport) -> Vec<Option<&str>> {
    report.windows.iter().fold(Vec::new(), |mut seen, w| {
        let pool = w.pool.as_deref();
        if !seen.contains(&pool) {
            seen.push(pool);
        }
        seen
    })
}

/// One unranked candidate per pool of a usable provider.
fn candidates(report: &ProviderReport) -> Vec<RankedPool> {
    if !report.is_usable() {
        return Vec::new();
    }
    pools(report)
        .into_iter()
        .filter_map(|pool| {
            let w = binding(report.windows.iter().filter(|w| w.pool.as_deref() == pool))?;
            let blocked = report
                .windows
                .iter()
                .any(|w| w.pool.as_deref() == pool && w.limit_reached);
            (!blocked).then(|| RankedPool {
                rank: 0,
                provider: report.provider,
                pool: pool.map(str::to_owned),
                remaining_percent: w.remaining_percent,
                binding_window: w.kind,
                resets_at: w.resets_at,
                stale: report.data_state == DataState::Stale,
            })
        })
        .collect()
}

/// Ranks every usable pool with at least `min_remaining_percent` headroom in
/// its binding window. Disabled providers, providers without data and pools
/// with a window at its limit are left out.
///
/// # Examples
///
/// ```
/// use chrono::Utc;
/// use tokenmon_core::ProviderId;
/// use tokenmon_mcp::ranking::rank;
/// use tokenmon_mcp::report::{DataState, ProviderReport, QuotaReport, QuotaWindow, WindowKind};
///
/// let with = |provider, used| ProviderReport {
///     data_state: DataState::Fresh,
///     windows: vec![QuotaWindow::new(WindowKind::Weekly, used)],
///     ..ProviderReport::empty(provider)
/// };
/// let report = QuotaReport {
///     generated_at: Utc::now(),
///     providers: vec![with(ProviderId::Claude, 80.0), with(ProviderId::ChatGpt, 10.0)],
/// };
/// let ranked = rank(&report, 0.0);
/// assert_eq!(ranked[0].provider, ProviderId::ChatGpt);
/// assert_eq!(ranked[0].rank, 1);
/// assert_eq!(rank(&report, 50.0).len(), 1);
/// ```
pub fn rank(report: &QuotaReport, min_remaining_percent: f64) -> Vec<RankedPool> {
    let mut all: Vec<RankedPool> = report
        .providers
        .iter()
        .flat_map(candidates)
        .filter(|c| c.remaining_percent >= min_remaining_percent)
        .collect();
    // A stable sort keeps the report's provider order for full ties.
    all.sort_by(|a, b| {
        b.remaining_percent
            .total_cmp(&a.remaining_percent)
            .then_with(|| reset_order(a.resets_at, b.resets_at))
    });
    all.into_iter()
        .enumerate()
        .map(|(i, c)| RankedPool { rank: i + 1, ..c })
        .collect()
}
