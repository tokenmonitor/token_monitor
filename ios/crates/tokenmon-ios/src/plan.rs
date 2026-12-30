//! The plans the iPhone app tracks and what it shows for each.

use tokenmon_core::ProviderId;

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
    /// The window that spans the week, which the widget shows.
    pub weekly: bool,
    /// A window of a day or less, which Next resets lists as the five-hour
    /// one.
    pub short: bool,
}

/// One product's part of a shared pool.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Share {
    /// The product's name (`Chat`, `Build`).
    pub name: String,
    /// Its part of the pool, in percent.
    pub percent: f64,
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
    /// What used the pool, most first, when the provider breaks it down.
    pub breakdown: Vec<Share>,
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
