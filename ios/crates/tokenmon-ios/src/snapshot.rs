//! The file the widget reads: usage figures only, never a cookie, token or
//! e-mail. The app is its only writer.

use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};
use tokenmon_core::storage::{PlatformPermissions, write_atomic};

use crate::plan::PlanState;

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
}

impl From<&PlanState> for PlanFigures {
    fn from(state: &PlanState) -> Self {
        let headline = state.headline();
        Self {
            plan: state.plan.provider().as_str().to_owned(),
            signed_in: state.signed_in,
            off: !state.on,
            label: headline.map(|l| l.label.clone()),
            used_percent: headline.map(|l| l.used_percent),
            resets_at: headline.and_then(|l| l.resets_at),
            updated_at: state.updated_at,
        }
    }
}

/// The snapshot in `dir`, or `None` when there is none that can be read.
pub fn read(dir: &Path) -> Option<Snapshot> {
    serde_json::from_slice(&std::fs::read(dir.join(FILE_NAME)).ok()?).ok()
}

/// Replaces the snapshot in `dir` with the figures of `plans`. A signed-in plan
/// with nothing fetched yet keeps the figures already there, so opening the app
/// does not blank the widget.
///
/// # Errors
/// The folder cannot be written.
pub fn write(dir: &Path, plans: &[PlanState]) -> io::Result<()> {
    let before = read(dir).map_or_else(Vec::new, |s| s.plans);
    let figures = |state: &PlanState| {
        let fresh = PlanFigures::from(state);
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
