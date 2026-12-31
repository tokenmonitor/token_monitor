//! The All page: a card per plan, today's use by hour and the next resets, as
//! the desktop's view models decide them. Swift only draws what is here.

use chrono::DateTime;
use serde::{Deserialize, Serialize};
use tokenmon_core::{ProviderId, Srgb};
use tokenmon_viewmodel::panels::common::{PanelContext, geometry};
use tokenmon_viewmodel::panels::insights::{ResetInput, ResetWindow, SplitInput, next_resets};
use tokenmon_viewmodel::panels::overview::{
    CardDetail, HourActivityInput, HourColumnVm, HourSeries, OverviewCardInput, build_card,
    build_hourly_chart,
};

use crate::plan::{Breakdown, Plan, PlanState};

/// What a card or a reset belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum Source {
    /// A plan signed in to in a web window.
    Plan {
        /// The plan.
        plan: Plan,
    },
    /// The `OpenRouter` API key.
    OpenRouter,
}

impl Source {
    /// The provider behind it.
    pub(crate) const fn provider(self) -> ProviderId {
        match self {
            Self::Plan { plan } => plan.provider(),
            Self::OpenRouter => ProviderId::OpenRouter,
        }
    }

    /// The phone's source for `provider`, if it has one.
    pub(crate) fn of(provider: ProviderId) -> Option<Self> {
        if provider == ProviderId::OpenRouter {
            return Some(Self::OpenRouter);
        }
        let plan = Plan::ALL.into_iter().find(|p| p.provider() == provider)?;
        Some(Self::Plan { plan })
    }
}

/// One provider's card.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Card {
    /// The provider.
    pub source: Source,
    /// Its name.
    pub title: String,
    /// What the figure covers, e.g. `— Weekly`.
    pub meta: String,
    /// The share used, as text; `None` while there are no figures, and then
    /// no bar is drawn.
    pub used_text: Option<String>,
    /// Fill of the bar, from 0 to 1.
    pub fraction: f64,
    /// The used part split by product, drawn in place of the single bar.
    pub split: Option<Breakdown>,
    /// The reset line.
    pub caption: Option<String>,
    /// The sign-in button's label, when the card asks for a sign-in.
    pub sign_in: Option<String>,
    /// When the figures end, as Unix seconds.
    pub resets_at: Option<i64>,
}

/// A color of the hourly chart.
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record, Serialize, Deserialize)]
pub struct Rgba {
    /// Red, from 0 to 1.
    pub red: f64,
    /// Green.
    pub green: f64,
    /// Blue.
    pub blue: f64,
    /// Opacity.
    pub alpha: f64,
}

impl From<Srgb> for Rgba {
    fn from(c: Srgb) -> Self {
        Self {
            red: c.red,
            green: c.green,
            blue: c.blue,
            alpha: c.alpha,
        }
    }
}

/// One provider's part of an hour's bar.
#[derive(Debug, Clone, PartialEq, uniffi::Record, Serialize, Deserialize)]
pub struct Segment {
    /// Its height, as a share of the chart's.
    pub height: f64,
    /// Its color.
    pub color: Rgba,
}

/// One hour of the chart.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Hour {
    /// The hour, from 0 to 23.
    pub hour: u32,
    /// Bottom to top; none for an idle hour.
    pub segments: Vec<Segment>,
    /// The axis label, on the hours that have one.
    pub label: Option<String>,
    /// What the hour's bar stands for.
    pub help: String,
}

/// One provider in the chart's legend.
#[derive(Debug, Clone, PartialEq, uniffi::Record, Serialize, Deserialize)]
pub struct Legend {
    /// Its name.
    pub title: String,
    /// Its color.
    pub color: Rgba,
}

/// One of the next resets.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Reset {
    /// The provider.
    pub source: Source,
    /// Its name.
    pub title: String,
    /// The window that resets.
    pub window: String,
    /// `in 2h 56m`.
    pub in_text: String,
}

/// The All page.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Overview {
    /// A card per plan.
    pub cards: Vec<Card>,
    /// Today's hours; none when nothing was used.
    pub hours: Vec<Hour>,
    /// The providers the hours show.
    pub legend: Vec<Legend>,
    /// What the chart says when it has no hours.
    pub empty: Option<String>,
    /// The soonest resets.
    pub resets: Vec<Reset>,
}

/// A card as the desktop's view model words it.
fn card(source: Source, input: &OverviewCardInput, ctx: &PanelContext) -> Card {
    let vm = build_card(input, ctx);
    Card {
        source,
        title: vm.title,
        meta: tokenmon_core::i18n::tr(vm.meta).into_owned(),
        used_text: input.has_snapshot.then_some(vm.used_text),
        fraction: vm.fraction,
        split: vm.split.filter(|_| input.has_snapshot).map(Breakdown::from),
        caption: vm.caption,
        sign_in: vm.sign_in.map(|(label, _)| label),
        resets_at: input.reset_at.map(|at| at.timestamp()),
    }
}

fn plan_card(
    state: &PlanState,
    needs_sign_in: bool,
    grok_split: Option<&SplitInput>,
    ctx: &PanelContext,
) -> Card {
    let headline = state.headline();
    let resets_at = headline.and_then(|l| l.resets_at);
    let input = OverviewCardInput {
        provider: state.plan.provider(),
        has_snapshot: state.updated_at.is_some(),
        percent: headline.map(|l| l.used_percent),
        reset_at: resets_at.and_then(|at| DateTime::from_timestamp(at, 0)),
        signed_in: state.signed_in,
        needs_sign_in: needs_sign_in || !state.signed_in,
        key_usage_usd: None,
        has_budget_source: false,
        remaining_usd: None,
        detail: grok_split
            .filter(|_| state.plan == Plan::Grok)
            .map_or(CardDetail::Single, |s| CardDetail::Split(s.clone())),
        shared_pool: false,
    };
    card(Source::Plan { plan: state.plan }, &input, ctx)
}

fn resets(states: &[PlanState], others: &[ResetInput], ctx: &PanelContext) -> Vec<Reset> {
    let inputs: Vec<ResetInput> = states
        .iter()
        .filter(|s| s.signed_in)
        .flat_map(|s| {
            s.limits.iter().filter_map(|limit| {
                Some(ResetInput {
                    provider: s.plan.provider(),
                    window: if limit.short {
                        ResetWindow::FiveHour
                    } else {
                        ResetWindow::Weekly
                    },
                    at: DateTime::from_timestamp(limit.resets_at?, 0)?,
                })
            })
        })
        .chain(others.iter().copied())
        .collect();
    next_resets(&inputs, ctx)
        .into_iter()
        .filter_map(|row| {
            Some(Reset {
                source: Source::of(row.provider)?,
                title: row.title,
                window: row.window,
                in_text: row.in_text,
            })
        })
        .collect()
}

/// Today's 24 hours from each series' weights.
fn hour_inputs(series: &[(HourSeries, [f64; 24])]) -> Vec<Vec<HourActivityInput>> {
    (0..24)
        .map(|hour| {
            series
                .iter()
                .filter(|(_, weights)| weights[hour].is_finite() && weights[hour] > 0.0)
                .map(|(series, weights)| HourActivityInput {
                    series: *series,
                    quota_percent: weights[hour],
                    tokens: None,
                })
                .collect()
        })
        .collect()
}

/// The page for `states`, each with whether its session asks for a sign-in,
/// the split of Grok's pool, the card and reset of a saved `OpenRouter` key and today's hourly weights
/// of the series that record them.
pub(crate) fn overview(
    states: &[(PlanState, bool)],
    grok_split: Option<&SplitInput>,
    router: Option<&OverviewCardInput>,
    router_reset: Option<ResetInput>,
    series: &[(HourSeries, [f64; 24])],
    ctx: &PanelContext,
) -> Overview {
    let cards = states
        .iter()
        .map(|(state, needs)| plan_card(state, *needs, grok_split, ctx))
        .chain(router.map(|input| card(Source::OpenRouter, input, ctx)))
        .collect();
    let plans: Vec<PlanState> = states.iter().map(|(state, _)| state.clone()).collect();
    let chart = build_hourly_chart(&hour_inputs(series), true);
    let labelled = |c: &HourColumnVm| c.axis_label.is_some();
    let ends = [
        chart.columns.iter().position(labelled),
        chart.columns.iter().rposition(labelled),
    ];
    Overview {
        cards,
        hours: chart
            .columns
            .into_iter()
            .enumerate()
            .map(|(index, c)| Hour {
                hour: c.hour,
                segments: c
                    .segments
                    .into_iter()
                    .map(|s| Segment {
                        height: s.height / geometry::STEM_HEIGHT,
                        color: s.color.into(),
                    })
                    .collect(),
                // The ends of the axis say which half of the day they are in.
                label: c.axis_label.map(|label| {
                    if !ends.contains(&Some(index)) {
                        return label;
                    }
                    let half = if c.hour < 12 { "am" } else { "pm" };
                    format!("{label}{half}")
                }),
                help: c.tooltip,
            })
            .collect(),
        legend: chart
            .legend
            .into_iter()
            .map(|l| Legend {
                title: l.title.to_owned(),
                color: l.color.into(),
            })
            .collect(),
        empty: chart
            .empty_message
            .map(|m| tokenmon_core::i18n::tr(m).into_owned()),
        resets: resets(&plans, router_reset.as_slice(), ctx),
    }
}
