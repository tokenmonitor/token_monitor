//! One-time, read-only import of the Swift app's usage history.
//!
//! The Daily Budget bars are percent-of-weekly-pool deltas that each poll
//! records into a per-provider store, and the Claude "Total tokens/spend"
//! ledger keeps days whose transcripts Claude Code has already deleted. Neither
//! can be recomputed, so a beta with a fresh data directory starts with empty
//! bars (0 %) and a smaller total. This module copies the Swift app's
//! history files (usage numbers only: no credentials, labels or caches) into the
//! beta's own directory once. The source directory is only ever read.

use std::fs;
use std::io;
use std::path::Path;

/// Largest history file copied (the biggest real one is a few hundred KiB).
pub const MAX_FILE_BYTES: u64 = 8 << 20;

/// File names that are copied unchanged.
const SAME_NAME: [&str; 3] = [
    "claude_code_daily_tokens.dat",
    "grok_history.dat",
    "activity_overview_hourly_history.dat",
];

/// The name the beta's stores use for a Swift history file, `None` when the
/// file is not history (credentials, labels, SQLite files and anything with a
/// path separator are refused).
///
/// The Swift text store prefixes its keys with `activity_`; the shared Rust
/// stores use the bare key.
///
/// ```
/// use tokenmon_macos::history_import::destination_name;
/// assert_eq!(destination_name("activity_claude_daily_usage.dat").as_deref(), Some("claude_daily_usage.dat"));
/// assert_eq!(destination_name("claude_auth_account.dat"), None);
/// ```
pub fn destination_name(source: &str) -> Option<String> {
    if source.contains(['/', '\\']) || source.contains("..") {
        return None;
    }
    if SAME_NAME.contains(&source) {
        return Some(source.to_owned());
    }
    let key = source.strip_prefix("activity_")?;
    let tracked = key.ends_with("_daily_usage.dat") || key.ends_with("_hourly_today.dat");
    (tracked && !key.starts_with("overview_")).then(|| key.to_owned())
}

/// What an import did.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ImportReport {
    /// Destination names written.
    pub copied: Vec<String>,
    /// History files that were too large or unreadable.
    pub failed: Vec<String>,
}

/// Copies every history file of `source_dir` into `dest_dir` (replacing the
/// beta's own, which are at most a few days old on first run).
///
/// # Errors
/// `source_dir` cannot be listed.
pub fn import_history(source_dir: &Path, dest_dir: &Path) -> io::Result<ImportReport> {
    let mut report = ImportReport::default();
    for entry in fs::read_dir(source_dir)? {
        let entry = entry?;
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        let Some(dest) = destination_name(&name) else {
            continue;
        };
        match copy_one(&entry.path(), &dest_dir.join(&dest)) {
            Ok(()) => report.copied.push(dest),
            Err(_) => report.failed.push(dest),
        }
    }
    report.copied.sort();
    report.failed.sort();
    Ok(report)
}

fn copy_one(from: &Path, to: &Path) -> io::Result<()> {
    let meta = fs::metadata(from)?;
    if !meta.is_file() || meta.len() > MAX_FILE_BYTES {
        return Err(io::Error::other("not a history file"));
    }
    let bytes = fs::read(from)?;
    let tmp = to.with_extension("dat.import");
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, to)
}
