//! The file the widget reads: usage figures only, never a cookie, token or
//! e-mail. The app is its only writer.

use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};
use tokenmon_core::storage::{PlatformPermissions, write_atomic};
use tokenmon_core::tr;

use crate::chart::{Column, Tone};
use crate::overview::{Legend, Segment};
use crate::plan::Breakdown;
use crate::plan::{Limit, PlanState};

/// The snapshot's file name inside the shared folder.
pub const FILE_NAME: &str = "snapshot.json";

/// Everything the widget can show.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    /// One entry per plan.
    pub plans: Vec<PlanFigures>,
    /// The cards of the All page for the providers that are on and signed in,
    /// in the app's order, for the widgets that list them.
    #[serde(default)]
    pub cards: Vec<CardFigures>,
    /// The All page's chart of today's hours.
    #[serde(default)]
    pub today: Option<TodayFigures>,
}

/// Today's use by hour, for the widget that draws it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TodayFigures {
    /// When the day ends, as Unix seconds. The hours mean nothing after it.
    pub until: i64,
    /// Midnight to midnight; empty when nothing was used.
    pub hours: Vec<HourFigures>,
    /// The providers the hours show.
    pub legend: Vec<Legend>,
    /// What the chart says when it has no hours.
    pub empty: Option<String>,
}

/// One hour of the chart.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HourFigures {
    /// Bottom to top; none for an idle hour.
    pub segments: Vec<Segment>,
    /// The axis label, on the hours that have one.
    pub label: Option<String>,
}

/// The daily budget's line about today.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Pace {
    /// The line.
    pub line: String,
    /// Its color.
    pub tone: Tone,
    /// When the day it speaks of ends, as Unix seconds.
    pub until: i64,
}

/// One provider's card as a widget lists it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CardFigures {
    /// The provider's id (`claude`, `openrouter`).
    pub provider: String,
    /// Its name.
    pub title: String,
    /// The share used, as text; `None` before any figures.
    pub used: Option<String>,
    /// Fill of the bar, from 0 to 1.
    pub fraction: f64,
    /// When the figures end, as Unix seconds.
    #[serde(default)]
    pub resets_at: Option<i64>,
    /// The window that resets, for a provider with no plan entry.
    #[serde(default)]
    pub window: Option<String>,
    /// Money left as text, for a provider that sells credit.
    #[serde(default)]
    pub left: Option<String>,
    /// When the figures were read, as Unix seconds.
    #[serde(default)]
    pub updated_at: Option<i64>,
}

/// One day of a plan's week.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DayFigures {
    /// Two letters of the weekday.
    pub weekday: String,
    /// The day's use as text; `None` when it was never read.
    pub used: Option<String>,
    /// Height of its fill, from 0 to 1.
    pub fill: f64,
    /// The day is still to come.
    pub future: bool,
}

impl From<&Column> for DayFigures {
    fn from(column: &Column) -> Self {
        Self {
            weekday: column.weekday.clone(),
            used: column.used.clone(),
            fill: column.fill,
            future: column.future,
        }
    }
}

/// What the app works out for a plan beyond its windows.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PlanExtras {
    /// Whether to keep going.
    pub advice: Option<Advice>,
    /// This week by day; empty without figures.
    pub days: Vec<DayFigures>,
    /// The daily budget's line.
    pub pace: Option<Pace>,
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
    /// The used-up window that stops the plan, when one is.
    #[serde(default)]
    pub used_up: Option<WindowFigures>,
    /// Whether to keep going, for the widget with the mascot.
    #[serde(default)]
    pub advice: Option<Advice>,
    /// This week by day, for the widget that draws it.
    #[serde(default)]
    pub days: Vec<DayFigures>,
    /// The daily budget's line.
    #[serde(default)]
    pub pace: Option<Pace>,
    /// What used the pool, when the provider breaks it down.
    #[serde(default)]
    pub breakdown: Option<Breakdown>,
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
    /// The window is five hours long, which the widgets call `5-hour`.
    #[serde(default)]
    pub five_hour: bool,
}

impl From<&Limit> for WindowFigures {
    fn from(limit: &Limit) -> Self {
        Self {
            label: limit.label.clone(),
            used_percent: limit.used_percent,
            resets_at: limit.resets_at,
            // Named as Claude names it or as ChatGPT's length spells it.
            five_hour: limit.label == tr!("5-Hour Window")
                || limit.label == tr!("{}-Hour Window", 5),
        }
    }
}

/// How much room a plan has now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    /// Keep going.
    Go,
    /// Little to spare today.
    Easy,
    /// Take a break.
    Stop,
}

/// How long a reading stands for the plan's room.
const ADVICE_SECONDS: i64 = 24 * 60 * 60;

/// Whether to keep using a plan now.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Advice {
    /// What the mascot says.
    pub verdict: Verdict,
    /// Share of the headline window left, while going on.
    #[serde(default)]
    pub left_percent: Option<f64>,
    /// The pace line that says to go easy or to stop.
    #[serde(default)]
    pub note: Option<String>,
    /// When the used-up window resets, as Unix seconds.
    #[serde(default)]
    pub resets_at: Option<i64>,
    /// From this moment the advice is out of date, as Unix seconds.
    #[serde(default)]
    pub valid_until: Option<i64>,
}

/// The window that stops a plan: of those used up, the one that resets last.
fn used_up(limits: &[Limit]) -> Option<&Limit> {
    limits
        .iter()
        .filter(|l| l.used_percent >= 100.0)
        .max_by_key(|l| l.resets_at)
}

/// The advice for `state`, or `None` without figures to go on.
///
/// A used-up window means a break until it resets. Otherwise the daily
/// budget decides: `today` is its pace line and color. A risk there means a
/// break until `tomorrow`, the next local midnight, and a warning means going
/// easy until then at the latest. Going on, either way, holds for a day after
/// the figures were read, or until the headline window resets if that is
/// sooner.
#[must_use]
pub fn advice(state: &PlanState, today: Option<(Tone, &str)>, tomorrow: i64) -> Option<Advice> {
    let headline = state.headline().filter(|_| state.signed_in && state.on)?;
    let fresh_until = state
        .updated_at
        .map(|at| at + ADVICE_SECONDS)
        .into_iter()
        .chain(headline.resets_at)
        .min();
    let nothing = Advice {
        verdict: Verdict::Go,
        left_percent: None,
        note: None,
        resets_at: None,
        valid_until: fresh_until,
    };
    Some(match (used_up(&state.limits), today) {
        (Some(full), _) => Advice {
            verdict: Verdict::Stop,
            resets_at: full.resets_at,
            valid_until: full.resets_at,
            ..nothing
        },
        (None, Some((Tone::Risk, line))) => Advice {
            verdict: Verdict::Stop,
            note: Some(line.to_owned()),
            valid_until: Some(tomorrow),
            ..nothing
        },
        (None, Some((Tone::Warning, line))) => Advice {
            verdict: Verdict::Easy,
            note: Some(line.to_owned()),
            // The line speaks of today, so it ends with today.
            valid_until: fresh_until.map(|at| at.min(tomorrow)),
            ..nothing
        },
        (None, _) => Advice {
            left_percent: Some((100.0 - headline.used_percent).max(0.0)),
            ..nothing
        },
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
            used_up: used_up(&state.limits).map(Into::into),
            advice: None,
            days: Vec::new(),
            pace: None,
            breakdown: state.breakdown.clone(),
        }
    }
}

/// The snapshot in `dir`, or `None` when there is none that can be read.
pub fn read(dir: &Path) -> Option<Snapshot> {
    serde_json::from_slice(&std::fs::read(dir.join(FILE_NAME)).ok()?).ok()
}

/// Replaces the snapshot in `dir` with the figures of `plans` and `cards`.
/// Whatever is signed in with nothing fetched yet keeps the figures already
/// there, so opening the app does not blank the widgets. `extras` gives what
/// the app works out for each plan.
///
/// # Errors
/// The folder cannot be written.
pub fn write(
    dir: &Path,
    plans: &[PlanState],
    cards: Vec<CardFigures>,
    today: TodayFigures,
    extras: impl Fn(&PlanState) -> PlanExtras,
) -> io::Result<()> {
    let (before, old_cards) = read(dir).map_or_else(Default::default, |s| (s.plans, s.cards));
    let figures = |state: &PlanState| {
        let PlanExtras { advice, days, pace } = extras(state);
        let fresh = PlanFigures {
            advice,
            days,
            pace,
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
        today: Some(today),
        plans: plans.iter().map(figures).collect(),
        cards: cards
            .into_iter()
            .map(|card| match card.used {
                Some(_) => card,
                None => old_cards
                    .iter()
                    .find(|old| old.provider == card.provider)
                    .cloned()
                    .unwrap_or(card),
            })
            .collect(),
    };
    let json = serde_json::to_vec(&snapshot).map_err(io::Error::other)?;
    write_atomic(&dir.join(FILE_NAME), &json, &PlatformPermissions)
}
