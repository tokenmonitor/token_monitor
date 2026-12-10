//! The `agy usage --json` output as a [`GeminiSnapshot`].
//!
//! ```text
//! {"status":"SUCCESS","command":{"name":"usage","data":{"groups":[
//!   {"name":"Gemini Models","description":"Models within this group: ...",
//!    "buckets":[{"id":"gemini-weekly","name":"Weekly Limit Remaining",
//!                "window":"weekly","remaining_fraction":0.9175,
//!                "reset_time":"2026-12-15T03:37:35Z"}, ...]}, ...]}}}
//! ```
//!
//! The output is an internal CLI contract, so the parser is tolerant: unknown
//! fields are ignored, a bucket without a usable window kind is kept as
//! [`WindowKind::Other`], a missing `remaining_fraction` means the window is
//! untouched (the related Google API omits it at 100%), and a reset time of the
//! Unix epoch (an unused group) means no reset time.

use chrono::{DateTime, Utc};
use serde_json::Value;

/// How long a quota window lasts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowKind {
    /// The rolling 5-hour window.
    FiveHour,
    /// The weekly window.
    Weekly,
    /// A window `agy` reports that TokenMon does not know.
    Other,
}

impl WindowKind {
    fn from_text(text: &str) -> Self {
        let t = text.trim().to_ascii_lowercase();
        if t.contains("5h") || t.contains("five") || t.contains("5-hour") || t.contains("5 hour") {
            Self::FiveHour
        } else if t.contains("week") {
            Self::Weekly
        } else {
            Self::Other
        }
    }
}

/// One quota window of a model group.
#[derive(Debug, Clone, PartialEq)]
pub struct QuotaBucket {
    /// `agy`'s id, for example `gemini-5h`.
    pub id: String,
    /// `agy`'s title, for example `Weekly Limit Remaining`.
    pub name: String,
    /// The window length.
    pub window: WindowKind,
    /// Fraction of the window still available, `0.0..=1.0`.
    pub remaining_fraction: f64,
    /// When the window refreshes; `None` for an unused window.
    pub resets_at: Option<DateTime<Utc>>,
}

impl QuotaBucket {
    /// Percent of the window already used, `0.0..=100.0`.
    pub fn used_percent(&self) -> f64 {
        ((1.0 - self.remaining_fraction) * 100.0).clamp(0.0, 100.0)
    }
}

/// Models that share one set of windows.
#[derive(Debug, Clone, PartialEq)]
pub struct QuotaGroup {
    /// `Gemini Models`, `Claude and GPT models`.
    pub name: String,
    /// `agy`'s description (the models in the group), when present.
    pub description: Option<String>,
    /// The group's windows, in `agy`'s order.
    pub buckets: Vec<QuotaBucket>,
}

impl QuotaGroup {
    /// The first window of `kind`.
    pub fn bucket(&self, kind: WindowKind) -> Option<&QuotaBucket> {
        self.buckets.iter().find(|b| b.window == kind)
    }

    /// True when no window of the group has been used (`Claude and GPT models`
    /// on an account that only uses Gemini).
    pub fn is_untouched(&self) -> bool {
        self.buckets.iter().all(|b| b.remaining_fraction >= 1.0)
    }
}

/// The account's quota groups at one instant.
#[derive(Debug, Clone, PartialEq)]
pub struct GeminiSnapshot {
    /// Groups in `agy`'s order; the first is the Gemini models.
    pub groups: Vec<QuotaGroup>,
    /// When `agy` was asked.
    pub fetched_at: DateTime<Utc>,
}

impl GeminiSnapshot {
    /// The group the menu bar, alerts and Overview follow: the one named
    /// Gemini, else the first.
    pub fn primary_group(&self) -> Option<&QuotaGroup> {
        self.groups
            .iter()
            .find(|g| g.name.to_ascii_lowercase().contains("gemini"))
            .or_else(|| self.groups.first())
    }

    /// Used percent of the primary group's 5-hour window (its tightest limit
    /// in practice), else its weekly one.
    pub fn headline_used_percent(&self) -> Option<f64> {
        let g = self.primary_group()?;
        g.bucket(WindowKind::FiveHour)
            .or_else(|| g.bucket(WindowKind::Weekly))
            .map(QuotaBucket::used_percent)
    }

    /// When the headline window refreshes.
    pub fn headline_resets_at(&self) -> Option<DateTime<Utc>> {
        let g = self.primary_group()?;
        g.bucket(WindowKind::FiveHour)
            .or_else(|| g.bucket(WindowKind::Weekly))
            .and_then(|b| b.resets_at)
    }

    /// Used percent of the primary group's weekly window (the Overview card),
    /// else the headline.
    pub fn overview_used_percent(&self) -> Option<f64> {
        self.primary_group()
            .and_then(|g| g.bucket(WindowKind::Weekly))
            .map(QuotaBucket::used_percent)
            .or_else(|| self.headline_used_percent())
    }

    /// When the Overview window refreshes.
    pub fn overview_resets_at(&self) -> Option<DateTime<Utc>> {
        self.primary_group()
            .and_then(|g| g.bucket(WindowKind::Weekly))
            .and_then(|b| b.resets_at)
            .or_else(|| self.headline_resets_at())
    }
}

/// Why `agy usage` output was not a snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseError {
    /// Not JSON.
    NotJson(String),
    /// `agy` reported a status other than `SUCCESS`.
    Status(String),
    /// No group with a readable window.
    NoGroups,
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotJson(why) => write!(f, "output is not JSON: {why}"),
            Self::Status(status) => write!(f, "agy reported {status}"),
            Self::NoGroups => f.write_str("no usage groups in the output"),
        }
    }
}

impl std::error::Error for ParseError {}

/// Parses the output of `agy usage --json`; `now` stamps the snapshot.
pub fn parse_usage(output: &str, now: DateTime<Utc>) -> Result<GeminiSnapshot, ParseError> {
    let root: Value =
        serde_json::from_str(output).map_err(|e| ParseError::NotJson(e.to_string()))?;
    if let Some(status) = root.get("status").and_then(Value::as_str)
        && !status.eq_ignore_ascii_case("SUCCESS")
    {
        return Err(ParseError::Status(status.to_owned()));
    }
    let groups = root
        .pointer("/command/data/groups")
        .or_else(|| root.pointer("/data/groups"))
        .or_else(|| root.get("groups"))
        .and_then(Value::as_array)
        .ok_or(ParseError::NoGroups)?;
    let groups: Vec<QuotaGroup> = groups.iter().filter_map(group).collect();
    if groups.is_empty() {
        return Err(ParseError::NoGroups);
    }
    Ok(GeminiSnapshot {
        groups,
        fetched_at: now,
    })
}

fn group(value: &Value) -> Option<QuotaGroup> {
    let name = value.get("name").and_then(Value::as_str)?.trim();
    let buckets: Vec<QuotaBucket> = value
        .get("buckets")
        .and_then(Value::as_array)?
        .iter()
        .filter_map(bucket)
        .collect();
    if name.is_empty() || buckets.is_empty() {
        return None;
    }
    Some(QuotaGroup {
        name: name.to_owned(),
        description: value
            .get("description")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|d| !d.is_empty())
            .map(str::to_owned),
        buckets,
    })
}

fn bucket(value: &Value) -> Option<QuotaBucket> {
    let id = value.get("id").and_then(Value::as_str).unwrap_or_default();
    let name = value
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let window = value
        .get("window")
        .and_then(Value::as_str)
        .map(WindowKind::from_text)
        .filter(|w| *w != WindowKind::Other)
        .unwrap_or_else(|| WindowKind::from_text(&format!("{id} {name}")));
    let remaining = match value.get("remaining_fraction") {
        None | Some(Value::Null) => 1.0,
        Some(v) => v.as_f64().filter(|f| f.is_finite())?,
    };
    let resets_at = value
        .get("reset_time")
        .and_then(Value::as_str)
        .and_then(|t| DateTime::parse_from_rfc3339(t).ok())
        .map(|t| t.with_timezone(&Utc))
        .filter(|t| t.timestamp() > 0);
    Some(QuotaBucket {
        id: id.to_owned(),
        name: name.to_owned(),
        window,
        remaining_fraction: remaining.clamp(0.0, 1.0),
        resets_at,
    })
}
