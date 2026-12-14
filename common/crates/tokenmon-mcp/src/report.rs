//! The report model the MCP tools return: per-provider quota windows and
//! daily history.
//!
//! These types are plain data built by the app from its pollers and stores.
//! They hold no secrets by construction: no field can carry a cookie, an API
//! key, a token or an account email. Everything serializes with `snake_case`
//! names, which is the wire form agents see.

use std::fmt;
use std::str::FromStr;

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokenmon_core::ProviderId;

/// Cadence of a quota window.
///
/// # Examples
///
/// ```
/// use tokenmon_mcp::report::WindowKind;
///
/// let k: WindowKind = "five_hour".parse().unwrap();
/// assert_eq!(k, WindowKind::FiveHour);
/// assert_eq!(k.to_string(), "five_hour");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WindowKind {
    /// A rolling five-hour window.
    FiveHour,
    /// A daily allowance.
    Daily,
    /// A weekly window.
    Weekly,
    /// A monthly or billing-cycle window.
    Monthly,
    /// A prepaid credit balance or a spending limit without a cadence.
    Credits,
}

impl WindowKind {
    /// Every kind, in the order windows are listed.
    pub const ALL: [Self; 5] = [
        Self::FiveHour,
        Self::Daily,
        Self::Weekly,
        Self::Monthly,
        Self::Credits,
    ];

    /// The wire name (`five_hour`, `daily`, ...).
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::FiveHour => "five_hour",
            Self::Daily => "daily",
            Self::Weekly => "weekly",
            Self::Monthly => "monthly",
            Self::Credits => "credits",
        }
    }
}

/// Returned when a string does not name a [`WindowKind`].
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("unknown window kind: {0:?}")]
pub struct ParseWindowKindError(pub String);

impl fmt::Display for WindowKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for WindowKind {
    type Err = ParseWindowKindError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|k| k.as_str() == s)
            .ok_or_else(|| ParseWindowKindError(s.to_owned()))
    }
}

/// Unit of a window's absolute amounts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AmountUnit {
    /// US dollars.
    Usd,
    /// Model tokens.
    Tokens,
    /// Requests or prompts.
    Requests,
}

/// Absolute used and limit amounts of a window, when the provider reports
/// them.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct WindowAmount {
    /// Amount used in the window.
    pub used: f64,
    /// The window's limit.
    pub limit: f64,
    /// Unit of `used` and `limit`.
    pub unit: AmountUnit,
}

/// One quota window of a provider (for example Claude's weekly limit).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuotaWindow {
    /// The window's cadence.
    pub kind: WindowKind,
    /// The quota pool the window belongs to, when a provider has more than
    /// one (Gemini's "Gemini Models" and "Claude and GPT models"); `None`
    /// for a provider's only pool.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pool: Option<String>,
    /// Percentage of the window used, `0..=100`.
    pub used_percent: f64,
    /// Percentage of the window left, `100 - used_percent`.
    pub remaining_percent: f64,
    /// When the window resets, if known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resets_at: Option<DateTime<Utc>>,
    /// Whether the provider is refusing work in this window.
    pub limit_reached: bool,
    /// Absolute amounts, when the provider reports them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub amount: Option<WindowAmount>,
}

impl QuotaWindow {
    /// A window from a used percentage. The percentage is clamped to
    /// `0..=100` (a non-finite value counts as fully used, so a bad number
    /// never advertises headroom), the remaining percentage is derived from
    /// it, and `limit_reached` is set when nothing is left.
    ///
    /// # Examples
    ///
    /// ```
    /// use tokenmon_mcp::report::{QuotaWindow, WindowKind};
    ///
    /// let w = QuotaWindow::new(WindowKind::Weekly, 130.0);
    /// assert_eq!(w.used_percent, 100.0);
    /// assert_eq!(w.remaining_percent, 0.0);
    /// assert!(w.limit_reached);
    /// ```
    pub fn new(kind: WindowKind, used_percent: f64) -> Self {
        let used = if used_percent.is_finite() {
            used_percent.clamp(0.0, 100.0)
        } else {
            100.0
        };
        Self {
            kind,
            pool: None,
            used_percent: used,
            remaining_percent: 100.0 - used,
            resets_at: None,
            limit_reached: used >= 100.0,
            amount: None,
        }
    }

    /// The same window in the named pool.
    #[must_use]
    pub fn in_pool(self, pool: impl Into<String>) -> Self {
        Self {
            pool: Some(pool.into()),
            ..self
        }
    }

    /// The same window with a reset time.
    #[must_use]
    pub fn resetting_at(self, resets_at: Option<DateTime<Utc>>) -> Self {
        Self { resets_at, ..self }
    }

    /// The same window marked as refusing work (a provider flag that can be
    /// set before the percentage reaches 100).
    #[must_use]
    pub fn with_limit_reached(self, limit_reached: bool) -> Self {
        Self {
            limit_reached: self.limit_reached || limit_reached,
            ..self
        }
    }

    /// The same window with absolute amounts.
    #[must_use]
    pub fn with_amount(self, amount: WindowAmount) -> Self {
        Self {
            amount: Some(amount),
            ..self
        }
    }
}

/// Whether the provider's numbers can be trusted right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DataState {
    /// The last refresh succeeded.
    Fresh,
    /// The last refresh failed; the windows are from an earlier refresh.
    Stale,
    /// No usage has been loaded yet (never refreshed, signed out, or the
    /// provider is off).
    None,
}

/// Why the last refresh failed, without any response text (which could carry
/// secrets).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProblemKind {
    /// No stored credentials.
    NotSignedIn,
    /// The provider rejected the stored credentials.
    Unauthorized,
    /// Transport failure.
    Network,
    /// The provider answered with something unusable.
    BadResponse,
    /// The provider is rate limiting TokenMon.
    RateLimited,
    /// Anything else.
    Other,
}

/// One provider's state and quota windows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderReport {
    /// Which provider.
    pub provider: ProviderId,
    /// Human-readable provider name.
    pub name: String,
    /// Whether the provider is turned on in TokenMon's settings.
    pub enabled: bool,
    /// Whether TokenMon has a session or key for the provider, when it can
    /// tell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signed_in: Option<bool>,
    /// Freshness of `windows`.
    pub data_state: DataState,
    /// Why the last refresh failed, when it did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<ProblemKind>,
    /// When the last refresh finished.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_refreshed_at: Option<DateTime<Utc>>,
    /// Plan or tier name, when the provider reports one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<String>,
    /// Every quota window the provider reports.
    pub windows: Vec<QuotaWindow>,
}

impl ProviderReport {
    /// An enabled provider with no data and no windows; fill the rest with
    /// struct update syntax.
    pub fn empty(provider: ProviderId) -> Self {
        Self {
            provider,
            name: provider.display_name().to_owned(),
            enabled: true,
            signed_in: None,
            data_state: DataState::None,
            problem: None,
            last_refreshed_at: None,
            plan: None,
            windows: Vec::new(),
        }
    }

    /// Whether an agent may send work here: enabled, with loaded data.
    pub fn is_usable(&self) -> bool {
        self.enabled && self.data_state != DataState::None && !self.windows.is_empty()
    }
}

/// A provider's state without its windows (what `list_providers` returns).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ProviderSummary<'a> {
    /// Which provider.
    pub provider: ProviderId,
    /// Human-readable provider name.
    pub name: &'a str,
    /// Whether the provider is turned on in TokenMon's settings.
    pub enabled: bool,
    /// Whether TokenMon has a session or key for the provider.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signed_in: Option<bool>,
    /// Freshness of the provider's windows.
    pub data_state: DataState,
    /// Why the last refresh failed, when it did.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<ProblemKind>,
    /// When the last refresh finished.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_refreshed_at: Option<DateTime<Utc>>,
    /// Plan or tier name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plan: Option<&'a str>,
}

impl<'a> From<&'a ProviderReport> for ProviderSummary<'a> {
    fn from(p: &'a ProviderReport) -> Self {
        Self {
            provider: p.provider,
            name: &p.name,
            enabled: p.enabled,
            signed_in: p.signed_in,
            data_state: p.data_state,
            problem: p.problem,
            last_refreshed_at: p.last_refreshed_at,
            plan: p.plan.as_deref(),
        }
    }
}

/// Every provider's report at one instant.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuotaReport {
    /// When the report was built.
    pub generated_at: DateTime<Utc>,
    /// One entry per provider, in TokenMon's provider order.
    pub providers: Vec<ProviderReport>,
}

impl QuotaReport {
    /// The report of `provider`, when present.
    pub fn provider(&self, provider: ProviderId) -> Option<&ProviderReport> {
        self.providers.iter().find(|p| p.provider == provider)
    }
}

/// Usage of one model over the history's days.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelUsage {
    /// Model name as the provider reports it.
    pub model: String,
    /// Tokens used, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tokens: Option<u64>,
    /// Cost in US dollars, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<f64>,
    /// Requests, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requests: Option<u64>,
}

/// Usage on one local calendar day.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HistoryDay {
    /// The local date.
    pub date: NaiveDate,
    /// Percentage points of the provider's main window spent that day.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub used_percent: Option<f64>,
    /// Tokens used that day, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tokens: Option<u64>,
    /// Cost that day in US dollars, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<f64>,
}

/// A provider's recorded history.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderHistory {
    /// Which provider.
    pub provider: ProviderId,
    /// Days oldest first, at most the number asked for.
    pub days: Vec<HistoryDay>,
    /// Per-model usage over the same period, when the provider records it.
    pub models: Vec<ModelUsage>,
}
