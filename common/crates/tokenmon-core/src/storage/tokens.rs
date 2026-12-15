//! Local, cumulative daily token observations, independent of quota resets.

use super::{OwnerOnlyPermissions, write_atomic};
use crate::ProviderId;
use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// A UTC day, stable across changes to the system time zone.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct TokenRow {
    /// Calendar date.
    pub day: NaiveDate,
    /// Reporting application or service.
    pub provider: ProviderId,
    /// Reported model identifier, empty for unattributed usage.
    pub model: String,
    /// Cumulative count including cache tokens where available.
    pub tokens: u64,
}

/// One scan. Repeated messages for the same model add within this scan only.
#[derive(Default, Clone, Debug, PartialEq, Eq)]
pub struct TokenBatch(BTreeMap<(NaiveDate, String), u64>);

impl TokenBatch {
    /// Ignore invalid counts and saturate on hostile input.
    pub fn add(&mut self, day: NaiveDate, model: &str, tokens: i64) {
        if tokens > 0 {
            let total = self.0.entry((day, model.to_owned())).or_default();
            *total = total.saturating_add(tokens.unsigned_abs());
        }
    }
}

#[derive(Default)]
struct State {
    days: BTreeMap<(NaiveDate, ProviderId, String), u64>,
    dirty: bool,
    failed: bool,
    unreadable: bool,
}

impl State {
    fn rows(&self) -> Vec<TokenRow> {
        self.days
            .iter()
            .map(|((day, provider, model), tokens)| TokenRow {
                day: *day,
                provider: *provider,
                model: model.clone(),
                tokens: *tokens,
            })
            .collect()
    }
}

/// Shared by the provider pollers, Settings and the debounced history flusher.
pub struct TokenHistory {
    path: PathBuf,
    permissions: Arc<dyn OwnerOnlyPermissions>,
    state: Mutex<State>,
    writer: Mutex<()>,
}

impl TokenHistory {
    /// Preserve an unreadable file for recovery. Live observations still work.
    pub fn open(path: PathBuf, permissions: Arc<dyn OwnerOnlyPermissions>) -> Self {
        let mut state = State::default();
        match std::fs::read(&path).and_then(|data| {
            serde_json::from_slice::<Vec<TokenRow>>(&data).map_err(io::Error::other)
        }) {
            Ok(rows) => {
                for row in rows {
                    state
                        .days
                        .insert((row.day, row.provider, row.model), row.tokens);
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(_) => state.unreadable = true,
        }
        Self {
            path,
            permissions,
            state: Mutex::new(state),
            writer: Mutex::new(()),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Rolling scans can lose the beginning of a day or omit a model entirely.
    /// Keep the highest observed cumulative count for each key.
    pub fn record(&self, provider: ProviderId, batch: TokenBatch) {
        let mut state = self.state();
        for ((day, model), count) in batch.0 {
            let prior = state.days.entry((day, provider, model)).or_default();
            if count > *prior {
                *prior = count;
                state.dirty = true;
            }
        }
    }

    /// Stable day/provider/model order, including pending writes.
    pub fn rows(&self) -> Vec<TokenRow> {
        self.state().rows()
    }

    /// Whether a write is pending and safe.
    pub fn is_dirty(&self) -> bool {
        let s = self.state();
        s.dirty && !s.unreadable
    }

    /// Expose load or save failures to Settings.
    pub fn failed(&self) -> bool {
        let s = self.state();
        s.failed || s.unreadable
    }

    /// Serialize writes without holding the pollers' lock during disk I/O.
    pub fn flush(&self) {
        let _writer = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
        let rows = {
            let mut state = self.state();
            if !state.dirty || state.unreadable {
                return;
            }
            state.dirty = false;
            state.rows()
        };
        let result = json(&rows)
            .and_then(|bytes| write_atomic(&self.path, &bytes, self.permissions.as_ref()));
        let mut state = self.state();
        state.failed = result.is_err();
        state.dirty |= state.failed;
    }
}

/// Portable array of daily usage records.
pub fn json(rows: &[TokenRow]) -> io::Result<Vec<u8>> {
    serde_json::to_vec(rows).map_err(io::Error::other)
}

/// Quote untrusted model names and neutralize spreadsheet formula prefixes.
pub fn csv(rows: &[TokenRow]) -> Vec<u8> {
    use std::fmt::Write;
    let mut out = String::from("day,provider,model,tokens\r\n");
    for row in rows {
        let name = row.model.replace('"', "\"\"");
        let guard = if name.trim_start().starts_with(['=', '+', '-', '@'])
            || name.starts_with(['\t', '\r', '\n'])
        {
            "'"
        } else {
            ""
        };
        let _ = write!(
            out,
            "{},{},\"{guard}{name}\",{}\r\n",
            row.day,
            row.provider.as_str(),
            row.tokens
        );
    }
    out.into_bytes()
}

/// Calendar aggregation, with Monday as the first day of a week.
#[derive(Clone, Copy, Debug)]
pub enum Period {
    /// Individual dates.
    Day,
    /// Monday through Sunday.
    Week,
    /// Calendar month.
    Month,
}

/// Totals for one provider or all providers.
#[derive(Default, Debug)]
pub struct Report {
    /// All recorded tokens in scope.
    pub total: u64,
    /// Recorded periods, keyed by start date.
    pub trend: BTreeMap<NaiveDate, u64>,
    /// Model totals, highest first and alphabetical on ties.
    pub models: Vec<(String, u64)>,
}

/// Group only observed dates. Missing data is not evidence of zero usage.
pub fn report(rows: &[TokenRow], provider: Option<ProviderId>, period: Period) -> Report {
    let mut result = Report::default();
    let mut models = BTreeMap::<String, u64>::new();
    for row in rows
        .iter()
        .filter(|r| provider.is_none_or(|p| p == r.provider))
    {
        let start = match period {
            Period::Day => row.day,
            Period::Week => row
                .day
                .checked_sub_days(chrono::Days::new(u64::from(
                    row.day.weekday().num_days_from_monday(),
                )))
                .unwrap_or(row.day),
            Period::Month => row.day.with_day(1).unwrap_or(row.day),
        };
        result.total = result.total.saturating_add(row.tokens);
        let sum = result.trend.entry(start).or_default();
        *sum = sum.saturating_add(row.tokens);
        if !row.model.is_empty() {
            let count = models.entry(row.model.clone()).or_default();
            *count = count.saturating_add(row.tokens);
        }
    }
    result.models = models.into_iter().collect();
    result
        .models
        .sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    result
}
