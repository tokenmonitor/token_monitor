//! The file the widget reads: usage figures only, never a cookie, token or
//! e-mail. The app is its only writer.

use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};
use tokenmon_core::storage::{PlatformPermissions, write_atomic};

use crate::chart::Tone;
use crate::plan::{Limit, PlanState};

/// The snapshot's file name inside the shared folder.
pub const FILE_NAME: &str = "snapshot.json";

/// Everything the widget can show.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    /// One entry per plan.
    pub plans: Vec<PlanFigures>,
}

/// The widget's figures for one plan.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlanFigures {
    /// The provider's id (`claude`, `chatgpt`).
    pub plan: String,
    /// A session is stored.
    pub signed_in: bool,
    /// Its switch is off, so the widget shows no figures.
    #[serde(default)]
    pub off: bool,
    /// The headline window's name.
    pub label: Option<String>,
    /// Its share used, in percent.
    pub used_percent: Option<f64>,
    /// When it resets, as Unix seconds.
    pub resets_at: Option<i64>,
    /// When the figures were fetched, as Unix seconds.
    pub updated_at: Option<i64>,
    /// The short window, when the plan has one, then the headline one.
    #[serde(default)]
    pub windows: Vec<WindowFigures>,
    /// Whether to keep going, for the widget with the mascot.
    #[serde(default)]
    pub advice: Option<Advice>,
}

/// One rate-limit window as a widget draws it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WindowFigures {
    /// The window's name.
    pub label: String,
    /// Share used, in percent.
    pub used_percent: f64,
    /// When it resets, as Unix seconds.
    pub resets_at: Option<i64>,
    /// A window of a day or less, which the widgets call the five-hour one,
    /// as Next resets does.
    #[serde(default)]
    pub short: bool,
}

impl From<&Limit> for WindowFigures {
    fn from(limit: &Limit) -> Self {
        Self {
            label: limit.label.clone(),
            used_percent: limit.used_percent,
            resets_at: limit.resets_at,
            short: limit.short,
        }
    }
}

/// Whether to keep using a plan now.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Advice {
    /// Keep going; otherwise take a break.
    pub go: bool,
    /// Share of the headline window left, while going on.
    #[serde(default)]
    pub left_percent: Option<f64>,
    /// The pace line that says to stop for today.
    #[serde(default)]
    pub note: Option<String>,
    /// When the used-up window resets, as Unix seconds.
    #[serde(default)]
    pub resets_at: Option<i64>,
    /// From this moment the advice is out of date, as Unix seconds.
    #[serde(default)]
    pub valid_until: Option<i64>,
}

/// The advice for `state`, or `None` without figures to go on.
///
/// A used-up window means a break until it resets. Otherwise the daily
/// budget decides: `today` is its pace line and color, and a risk there means
/// a break until `tomorrow`, the next local midnight.
#[must_use]
pub fn advice(state: &PlanState, today: Option<(Tone, &str)>, tomorrow: i64) -> Option<Advice> {
    let headline = state.headline().filter(|_| state.signed_in && state.on)?;
    let used_up = state
        .limits
        .iter()
        .filter(|l| l.used_percent >= 100.0)
        .max_by_key(|l| l.resets_at);
    Some(if let Some(full) = used_up {
        Advice {
            go: false,
            left_percent: None,
            note: None,
            resets_at: full.resets_at,
            valid_until: full.resets_at,
        }
    } else if let Some((Tone::Risk, line)) = today {
        Advice {
            go: false,
            left_percent: None,
            note: Some(line.to_owned()),
            resets_at: None,
            valid_until: Some(tomorrow),
        }
    } else {
        Advice {
            go: true,
            left_percent: Some((100.0 - headline.used_percent).max(0.0)),
            note: None,
            resets_at: None,
            valid_until: headline.resets_at,
        }
    })
}

impl From<&PlanState> for PlanFigures {
    fn from(state: &PlanState) -> Self {
        let headline = state.headline();
        let short = state
            .limits
            .iter()
            .find(|l| l.short)
            .filter(|short| headline.is_none_or(|h| !std::ptr::eq(h, *short)));
        Self {
            plan: state.plan.provider().as_str().to_owned(),
            signed_in: state.signed_in,
            off: !state.on,
            label: headline.map(|l| l.label.clone()),
            used_percent: headline.map(|l| l.used_percent),
            resets_at: headline.and_then(|l| l.resets_at),
            updated_at: state.updated_at,
            windows: short.into_iter().chain(headline).map(Into::into).collect(),
            advice: None,
        }
    }
}

/// The snapshot in `dir`, or `None` when there is none that can be read.
pub fn read(dir: &Path) -> Option<Snapshot> {
    serde_json::from_slice(&std::fs::read(dir.join(FILE_NAME)).ok()?).ok()
}

/// Replaces the snapshot in `dir` with the figures of `plans`. A signed-in plan
/// with nothing fetched yet keeps the figures already there, so opening the app
/// does not blank the widget. `advise` gives each plan's [`Advice`].
///
/// # Errors
/// The folder cannot be written.
pub fn write(
    dir: &Path,
    plans: &[PlanState],
    advise: impl Fn(&PlanState) -> Option<Advice>,
) -> io::Result<()> {
    let before = read(dir).map_or_else(Vec::new, |s| s.plans);
    let figures = |state: &PlanState| {
        let fresh = PlanFigures {
            advice: advise(state),
            ..PlanFigures::from(state)
        };
        if !fresh.signed_in || fresh.updated_at.is_some() {
            return fresh;
        }
        before
            .iter()
            .find(|old| old.plan == fresh.plan && old.signed_in)
            .map(|old| PlanFigures {
                off: fresh.off,
                ..old.clone()
            })
            .unwrap_or(fresh)
    };
    let snapshot = Snapshot {
        plans: plans.iter().map(figures).collect(),
    };
    let json = serde_json::to_vec(&snapshot).map_err(io::Error::other)?;
    write_atomic(&dir.join(FILE_NAME), &json, &PlatformPermissions)
}
