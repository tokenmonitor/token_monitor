//! Grok panel (`GrokPanelView`, spec 02 section 1.7).

use chrono::{DateTime, Utc};
use tokenmon_core::usage::SavedResets;
use tokenmon_core::{ProviderId, Srgb, tr, tr_noop};
use tokenmon_provider_grok::shared_pool::PoolShare;

use super::common::{
    DailyBudgetInput, DailyBudgetVm, FooterVm, HeaderVm, MetricGridVm, PanelContext, PanelKind,
    PanelVm, ProviderStatus, SignInAction, TrackVm, build_daily_budget, geometry, waiting_message,
};
use super::format;
use super::shared_pool::PoolSplitVm;
use crate::kit::breakdown::{BreakdownCardVm, BreakdownItem, build_card};

/// A Grok product percentage (already filtered by the visibility settings).
#[derive(Debug, Clone, PartialEq)]
pub struct ProductInput {
    /// Short name (`Chat`, `Build`, ...).
    pub short_name: String,
    /// Percent of the pool.
    pub percent: f64,
    /// Product color.
    pub color: Srgb,
}

/// Grok snapshot as the panel needs it.
#[derive(Debug, Clone, PartialEq)]
pub struct GrokSnapshotInput {
    /// Weekly used percent.
    pub used_percent: f64,
    /// Reset instant.
    pub resets_at: Option<DateTime<Utc>>,
    /// `breakdownProducts(...)`: the Usage Breakdown card's products, most
    /// used first; empty hides the card.
    pub breakdown_products: Vec<ProductInput>,
    /// Daily chart for the selected week, if any.
    pub week: Option<DailyBudgetInput>,
    /// Saved SuperGrok limit resets (loaded by the poller, not the snapshot).
    pub saved_resets: Option<SavedResets>,
    /// The products' shares of a shared pool, when reported.
    pub pool_shares: Option<Vec<PoolShare>>,
}

/// Grok panel input.
#[derive(Debug, Clone, PartialEq)]
pub struct GrokInput {
    /// Auth and poller state.
    pub status: ProviderStatus,
    /// `auth.isSignedIn`.
    pub is_signed_in: bool,
    /// Latest snapshot.
    pub snapshot: Option<GrokSnapshotInput>,
}

/// Grok usage body.
#[derive(Debug, Clone, PartialEq)]
pub struct GrokUsage {
    /// The account's shared pool: sign-in, sign-out and the week arrows act on
    /// the pool.
    pub pooled: bool,
    /// `Usage Pool Weekly`.
    pub pool_title: String,
    /// `N% Used`.
    pub pool_used_text: String,
    /// The weekly used % as one filled bar in the Grok accent (label hidden),
    /// with the reset caption.
    pub track: TrackVm,
    /// Usage Breakdown card; `None` when there is nothing to split.
    pub breakdown: Option<BreakdownCardVm>,
    /// Daily chart.
    pub daily: Option<DailyBudgetVm>,
    /// The pool's split between the products.
    pub split: Option<PoolSplitVm>,
    /// Asks for the grok.com sign-in that a shared pool's product shares need.
    pub grok_sign_in: Option<GrokSignInVm>,
    /// Why a signed-in shared pool shows no split between the products.
    pub grok_note: Option<String>,
    /// The month's spend and tokens.
    pub metrics: Option<MetricGridVm>,
    /// Footer controls.
    pub footer: FooterVm,
}

/// The prompt for grok.com's own sign-in.
#[derive(Debug, Clone, PartialEq)]
pub struct GrokSignInVm {
    /// Why it is needed.
    pub message: String,
    /// The button.
    pub action: SignInAction,
}

/// Builds the Grok panel.
pub fn build(input: &GrokInput, ctx: &PanelContext) -> PanelVm<GrokUsage> {
    let header = HeaderVm::new(ProviderId::Grok, "SuperGrok");
    let s = &input.status;
    if s.needs_sign_in && s.has_auth_error {
        return PanelVm::frame(
            header,
            PanelKind::SessionExpired,
            Some(
                s.last_error
                    .clone()
                    .unwrap_or_else(|| tr!("Session expired. Sign in again to load usage.")),
            ),
            Some(SignInAction::again(ProviderId::Grok)),
        );
    }
    let Some(snap) = &input.snapshot else {
        if !input.is_signed_in {
            return PanelVm::frame(
                header,
                PanelKind::SignedOut,
                Some(tr!("Sign in to load your usage.")),
                Some(SignInAction {
                    label: tr!("Sign In…"),
                    provider: ProviderId::Grok,
                }),
            );
        }
        return PanelVm::frame(
            header,
            PanelKind::Waiting,
            Some(waiting_message(
                s,
                tr_noop!("Signed in — waiting for usage data."),
            )),
            s.needs_sign_in
                .then(|| SignInAction::again(ProviderId::Grok)),
        );
    };
    let items: Vec<BreakdownItem> = snap
        .breakdown_products
        .iter()
        .map(|p| BreakdownItem {
            id: p.short_name.clone(),
            label: p.short_name.clone(),
            color: p.color,
            amount: p.percent,
            value_text: None,
        })
        .collect();
    let track = TrackVm::new(
        "",
        snap.used_percent,
        ProviderId::Grok.panel_accent(),
        ctx.limit_reset_caption(snap.resets_at, snap.used_percent),
    )
    .without_label();
    PanelVm::with_usage(
        header,
        GrokUsage {
            pooled: false,
            split: None,
            grok_sign_in: None,
            grok_note: None,
            metrics: None,
            pool_title: tr!("Usage Pool Weekly"),
            pool_used_text: format::percent_used(snap.used_percent),
            track,
            breakdown: (!items.is_empty()).then(|| build_card(&items, geometry::CARD_INNER_WIDTH)),
            daily: snap.week.as_ref().and_then(|w| build_daily_budget(w, ctx)),
            footer: FooterVm::standard(s, ctx, ProviderId::Grok, ProviderId::Grok)
                .with_saved_resets(snap.saved_resets, ProviderId::Grok, ctx),
        },
    )
}
