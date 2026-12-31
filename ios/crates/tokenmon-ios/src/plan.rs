//! The plans the iPhone app tracks and what it shows for each.

use serde::{Deserialize, Serialize};
use tokenmon_core::ProviderId;
use tokenmon_viewmodel::kit::breakdown::BreakdownCardVm;

use crate::overview::Rgba;

/// A plan the app can sign in to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum Plan {
    /// claude.ai.
    Claude,
    /// chatgpt.com (Codex limits).
    ChatGpt,
    /// grok.com (`SuperGrok` weekly pool).
    Grok,
}

impl Plan {
    /// Every plan, in the order the app lists them.
    pub const ALL: [Self; 3] = [Self::Claude, Self::ChatGpt, Self::Grok];

    /// The provider behind the plan.
    pub const fn provider(self) -> ProviderId {
        match self {
            Self::Claude => ProviderId::Claude,
            Self::ChatGpt => ProviderId::ChatGpt,
            Self::Grok => ProviderId::Grok,
        }
    }
}

/// One rate-limit window of a plan.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Limit {
    /// `5-Hour Window`, `Weekly` and the like.
    pub label: String,
    /// Share of the window used, in percent.
    pub used_percent: f64,
    /// When the window resets, as Unix seconds.
    pub resets_at: Option<i64>,
    /// The reset in the desktop's words.
    pub caption: Option<String>,
    /// The window that spans the week, which the widget shows.
    pub weekly: bool,
    /// A window of a day or less, which Next resets lists as the five-hour
    /// one.
    pub short: bool,
}

/// One product's entry under the breakdown bar.
#[derive(Debug, Clone, PartialEq, uniffi::Record, Serialize, Deserialize)]
pub struct Share {
    /// The product's name (`Chat`, `Build`).
    pub name: String,
    /// Its part of the pool, as text (`21%`).
    pub value: String,
    /// Its color.
    pub color: Rgba,
}

/// One stretch of the breakdown bar.
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record, Serialize, Deserialize)]
pub struct BarPart {
    /// Its share of the bar's width, from 0 to 1.
    pub fraction: f64,
    /// Its product's color; `None` for the unused rest.
    pub color: Option<Rgba>,
}

/// What used the pool: one bar split by product, then the legend.
#[derive(Debug, Clone, PartialEq, uniffi::Record, Serialize, Deserialize)]
pub struct Breakdown {
    /// The bar, left to right.
    pub bar: Vec<BarPart>,
    /// The products, most used first.
    pub legend: Vec<Share>,
}

impl From<BreakdownCardVm> for Breakdown {
    fn from(card: BreakdownCardVm) -> Self {
        let width: f64 = card.segments.iter().map(|s| s.width).sum();
        Self {
            bar: card
                .segments
                .iter()
                .map(|s| BarPart {
                    fraction: s.width / width,
                    color: (!s.remainder).then(|| s.color.into()),
                })
                .collect(),
            legend: card
                .chips
                .into_iter()
                .map(|c| Share {
                    name: c.name,
                    value: c.value_text,
                    color: c.color.into(),
                })
                .collect(),
        }
    }
}

/// The "Resets available" pill of an account with saved limit resets.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ResetsPill {
    /// `Resets available`.
    pub label: String,
    /// How many.
    pub count: String,
    /// When the next one expires, if the provider says.
    pub help: String,
    /// The pill's tint.
    pub accent: Rgba,
    /// The next one expires within days.
    pub expires_soon: bool,
}

/// What the app shows for one plan.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct PlanState {
    /// Which plan.
    pub plan: Plan,
    /// Its switch is on.
    pub on: bool,
    /// A session is stored.
    pub signed_in: bool,
    /// The account's e-mail, when the provider told it.
    pub email: Option<String>,
    /// The subscription's name, when the provider reports it.
    pub plan_name: Option<String>,
    /// The windows of the last successful refresh.
    pub limits: Vec<Limit>,
    /// The heading over the windows (`Usage Pool Weekly`), once fetched.
    pub pool_title: Option<String>,
    /// What used the pool, when the provider breaks it down.
    pub breakdown: Option<Breakdown>,
    /// The saved limit resets, when the account has any.
    pub resets: Option<ResetsPill>,
    /// When that refresh ran, as Unix seconds.
    pub updated_at: Option<i64>,
    /// Why the last refresh or sign-in failed.
    pub error: Option<String>,
}

impl PlanState {
    /// The one window that stands for the plan: the weekly one, else the first.
    pub fn headline(&self) -> Option<&Limit> {
        self.limits
            .iter()
            .find(|l| l.weekly)
            .or_else(|| self.limits.first())
    }
}
