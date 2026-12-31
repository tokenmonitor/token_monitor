//! The Mac's side of the folder in iCloud Drive: when the file is written, and
//! the only file it ever deletes.

use std::fmt;
use std::fs;
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use chrono::{DateTime, Utc};

use super::file::{MAX_FILE_BYTES, SealError, SyncHistory, open, seal};
use super::key::SyncKey;
use super::pairing::file_name;
use crate::clock::Clock;
use crate::storage::{NoopPermissions, SKEW_SECS, write_atomic};

/// The folder of the files, inside iCloud Drive.
pub const FOLDER: &str = "TokenMon";
/// The least time between two paced writes.
pub const MIN_WRITE_GAP_SECS: i64 = 60;

/// How soon a changed history is to be written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Urgency {
    /// No sooner than [`MIN_WRITE_GAP_SECS`] after the last write. A provider
    /// that comes, goes, is signed in anew or changes its counter is written
    /// at once all the same.
    Paced,
    /// At once: sync was just turned on, or the app is quitting.
    Now,
}

/// What became of an offered history.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Offered {
    /// The file now holds it.
    Written,
    /// Its figures are the file's, which is left as it is.
    Unchanged,
    /// Changed, but the last write was too recent: offer it again.
    TooSoon,
}

/// Why the file was not written.
#[derive(Debug, thiserror::Error)]
pub enum WriteError {
    /// There is no iCloud Drive folder to write in.
    #[error("iCloud Drive is off")]
    NoDrive,
    /// The history could not be sealed.
    #[error(transparent)]
    Seal(#[from] SealError),
    /// The system refused the write.
    #[error("the file could not be written: {0}")]
    Io(#[from] io::Error),
}

/// Writes one Mac's history, sealed with its key, when its figures change.
pub struct HistoryWriter {
    drive: PathBuf,
    key: SyncKey,
    clock: Arc<dyn Clock>,
    /// The history the file holds, once it is written or read back.
    held: Option<SyncHistory>,
}

impl fmt::Debug for HistoryWriter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HistoryWriter")
            .field("drive", &self.drive)
            .finish_non_exhaustive()
    }
}

impl HistoryWriter {
    /// A writer into [`FOLDER`] of the iCloud Drive at `drive`. Nothing is
    /// read or written until a history is offered.
    pub fn new(drive: impl Into<PathBuf>, key: SyncKey, clock: Arc<dyn Clock>) -> Self {
        Self {
            drive: drive.into(),
            key,
            clock,
            held: None,
        }
    }

    /// The file's path.
    pub fn path(&self) -> PathBuf {
        self.drive.join(FOLDER).join(file_name(&self.key))
    }

    /// When the history in the file was written, once known.
    pub fn last_written(&self) -> Option<DateTime<Utc>> {
        self.held.as_ref().map(|history| history.written_at)
    }

    /// Writes `history` if its figures differ from the file's, with
    /// `written_at` set to now. Reading times alone are no difference, nor are
    /// reset times within a few minutes of each other.
    ///
    /// # Errors
    /// See [`WriteError`]; the file is then as it was.
    pub fn offer(
        &mut self,
        mut history: SyncHistory,
        urgency: Urgency,
    ) -> Result<Offered, WriteError> {
        if !self.drive.is_dir() {
            return Err(WriteError::NoDrive);
        }
        let path = self.path();
        let now = self.clock.now();
        if self.held.is_none() {
            self.clear_leftovers();
            self.held = read_back(&path, &self.key, now);
        }
        if let Some(held) = self.held.as_ref().filter(|_| path.is_file()) {
            if same_figures(history.clone(), held) {
                return Ok(Offered::Unchanged);
            }
            let age = (now - held.written_at).num_seconds();
            let paced = urgency == Urgency::Paced && same_counters(&history, held);
            if paced && (0..MIN_WRITE_GAP_SECS).contains(&age) {
                return Ok(Offered::TooSoon);
            }
        }
        history.written_at = now;
        let file = seal(&history, &self.key)?;
        // One level only: the drive itself is the system's to make.
        match fs::create_dir(self.drive.join(FOLDER)) {
            Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e.into()),
            _ => {}
        }
        write_atomic(&path, &file, &NoopPermissions)?;
        self.held = Some(history);
        Ok(Offered::Written)
    }

    /// Removes what a write that was cut off left of this writer's own file.
    fn clear_leftovers(&self) {
        let staged = format!(".{}.", file_name(&self.key));
        let Ok(entries) = fs::read_dir(self.drive.join(FOLDER)) else {
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let ours = name.to_str().is_some_and(|name| {
                name.strip_prefix(&staged)
                    .is_some_and(|rest| rest.split('.').nth(1) == Some("tmp"))
            });
            if ours && let Err(error) = fs::remove_file(entry.path()) {
                tracing::warn!(%error, "a leftover sync file could not be removed");
            }
        }
    }

    /// Deletes this writer's file and nothing else; the folder stays.
    ///
    /// # Errors
    /// The file is there and could not be removed.
    pub fn delete_file(&mut self) -> io::Result<()> {
        self.held = None;
        match fs::remove_file(self.path()) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
}

/// The history already in the file, so that a restart rewrites nothing.
fn read_back(path: &Path, key: &SyncKey, now: DateTime<Utc>) -> Option<SyncHistory> {
    let mut file = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(MAX_FILE_BYTES as u64 + 1)
        .read_to_end(&mut file)
        .ok()?;
    open(&file, key, now, None).ok()
}

/// Whether `new` counts the same providers, for the same sign-ins, from the
/// same counters as `held`.
fn same_counters(new: &SyncHistory, held: &SyncHistory) -> bool {
    let counters = |history: &SyncHistory| {
        history
            .providers
            .iter()
            .map(|p| (p.provider, p.sign_in, p.pooled))
            .collect::<Vec<_>>()
    };
    counters(new) == counters(held)
}

/// Whether `new` says what `held` says, apart from when it was read and written.
fn same_figures(mut new: SyncHistory, held: &SyncHistory) -> bool {
    let settle = |new: &mut Option<DateTime<Utc>>, held: Option<DateTime<Utc>>| {
        if new
            .zip(held)
            .is_some_and(|(a, b)| (a - b).num_seconds().abs() <= SKEW_SECS)
        {
            *new = held;
        }
    };
    new.written_at = held.written_at;
    for (new, held) in new.providers.iter_mut().zip(&held.providers) {
        new.last.at = held.last.at;
        settle(&mut new.last.resets_at, held.last.resets_at);
        settle(&mut new.last.window_starts_at, held.last.window_starts_at);
    }
    new == *held
}
