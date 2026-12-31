//! The sealed file: a short clear header, then the history encrypted with
//! AES-256-GCM, the header authenticated with it.
//!
//! `TMSYNC` | version | key id (8) | nonce (12) | ciphertext and tag

use std::collections::BTreeSet;

use aws_lc_rs::aead::{AES_256_GCM, Aad, NONCE_LEN, Nonce, RandomizedNonceKey};
use chrono::{DateTime, NaiveDate, TimeDelta, Utc};
use serde::{Deserialize, Serialize};

use super::account::SignInMark;
use super::key::{AccountCode, SyncKey};
use crate::provider::ProviderId;

/// The format this build writes and reads.
pub const FORMAT_VERSION: u8 = 1;
/// The largest file [`open`] takes. Real ones are a few tens of KiB.
pub const MAX_FILE_BYTES: usize = 1024 * 1024;
/// The most days a file carries for one provider.
pub const MAX_DAYS: usize = 30;
/// How far ahead of the reader's clock a file may claim to be written.
pub const CLOCK_SKEW_SECS: i64 = 10 * 60;
/// The most parts a model split carries.
pub const MAX_MODEL_PARTS: usize = 8;
/// The longest label of a part of a model split, in bytes.
pub const MAX_LABEL_BYTES: usize = 32;
/// How far the weights of a split may be from adding up to 1.
const WEIGHT_TOLERANCE: f64 = 0.001;

const MAGIC: &[u8; 6] = b"TMSYNC";
const HEADER_BYTES: usize = MAGIC.len() + 1 + 8;

/// One reading of a provider's counters.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Reading {
    /// When it was taken.
    pub at: DateTime<Utc>,
    /// Percent used of the window the days are counted from.
    pub day_percent: f64,
    /// When that window resets, where the day counter follows it.
    pub resets_at: Option<DateTime<Utc>>,
    /// When that window started, where the provider says.
    pub window_starts_at: Option<DateTime<Utc>>,
    /// Percent used of the window the hours are counted from, where there is
    /// one. Claude counts hours from its five-hour window and days from its
    /// weekly one.
    pub hour_percent: Option<f64>,
}

/// One local day of one provider, in percentage points.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SyncDay {
    /// The day where the Mac was.
    pub date: NaiveDate,
    /// Points used in the day.
    pub used: f64,
    /// Points used in each of its hours.
    pub hours: [f64; 24],
}

/// One hour's figure, with the hour as the Mac's clock names it. The phone's
/// time zone may differ, so it cannot work the hour out.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct HourUsed {
    /// The Mac's local hour, 0 to 23.
    pub hour: u8,
    /// Its points.
    pub used: f64,
}

/// One model family's part of a week.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelPart {
    /// The family, as the Mac's card names it (`Opus`).
    pub label: String,
    /// Its share of the week's use, above 0 and at most 1.
    pub weight: f64,
}

/// How Claude's week divides between model families. It carries shares only,
/// never the tokens or dollars they were worked out from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelSplit {
    /// The shares are estimates, to be marked so.
    pub estimated: bool,
    /// The families, at most [`MAX_MODEL_PARTS`], adding up to 1.
    pub parts: Vec<ModelPart>,
}

impl ModelSplit {
    /// The split of these weights, given in any one unit: the biggest
    /// [`MAX_MODEL_PARTS`], scaled to add up to 1. Weights that are not above
    /// zero are left out, as are labels a file does not take. `None` when
    /// nothing is left. Each label is to be given once.
    ///
    /// # Examples
    ///
    /// ```
    /// use tokenmon_core::history_sync::ModelSplit;
    ///
    /// let weights = [("Sonnet", 1.0), ("Opus", 3.0)];
    /// let split = ModelSplit::from_weights(weights, true).expect("a split");
    /// assert_eq!(split.parts[0].label, "Opus");
    /// assert_eq!(split.parts[0].weight, 0.75);
    /// ```
    pub fn from_weights<L: Into<String>>(
        weights: impl IntoIterator<Item = (L, f64)>,
        estimated: bool,
    ) -> Option<Self> {
        let mut parts: Vec<ModelPart> = weights
            .into_iter()
            .map(|(label, weight)| ModelPart {
                label: label.into(),
                weight,
            })
            .filter(|p| p.weight.is_finite() && p.weight > 0.0 && is_label(&p.label))
            .collect();
        parts.sort_by(|a, b| b.weight.total_cmp(&a.weight));
        parts.truncate(MAX_MODEL_PARTS);
        let total: f64 = parts.iter().map(|p| p.weight).sum();
        for part in &mut parts {
            part.weight /= total;
        }
        let split = Self { estimated, parts };
        split.within_limits().then_some(split)
    }

    fn within_limits(&self) -> bool {
        let mut labels = BTreeSet::new();
        let total: f64 = self.parts.iter().map(|p| p.weight).sum();
        (1..=MAX_MODEL_PARTS).contains(&self.parts.len())
            && (total - 1.0).abs() <= WEIGHT_TOLERANCE
            && self.parts.iter().all(|p| {
                is_label(&p.label)
                    && labels.insert(p.label.as_str())
                    && p.weight > 0.0
                    && p.weight <= 1.0
            })
    }
}

fn is_label(label: &str) -> bool {
    (1..=MAX_LABEL_BYTES).contains(&label.len()) && !label.chars().any(char::is_control)
}

/// What one row of the Mac's "Top providers this month" says.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Spend {
    /// The provider.
    pub provider: ProviderId,
    /// US dollars.
    pub usd: f64,
    /// Priced from token counts rather than billed.
    pub estimated: bool,
}

/// What the Mac knows of one provider.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderHistory {
    /// Whose counters these are.
    pub provider: ProviderId,
    /// The account they belong to, where the provider names it.
    pub account: Option<AccountCode>,
    /// The figures are the shared Grok pool's, read from Grok Bot: they are
    /// fractions, and count as Grok Bot's do. Grok's only.
    pub pooled: bool,
    /// The mark of the Mac's sign-in.
    pub sign_in: SignInMark,
    /// The last reading behind the days.
    pub last: Reading,
    /// What the Mac's count holds for the hour of that reading. Its history
    /// keeps each hour's highest figure, which after a rollover in the hour
    /// is more than the count goes on from.
    pub hour_used: Option<HourUsed>,
    /// The days, at most [`MAX_DAYS`].
    pub days: Vec<SyncDay>,
    /// The week's split between model families. Claude's only.
    pub models: Option<ModelSplit>,
}

/// The whole of a file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SyncHistory {
    /// When the Mac wrote it.
    pub written_at: DateTime<Utc>,
    /// One entry per provider.
    pub providers: Vec<ProviderHistory>,
    /// The month's spend, at most one row per provider. A spender need not
    /// have a history above.
    pub spend: Vec<Spend>,
}

/// Why a history could not be sealed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SealError {
    /// The history breaks a limit [`open`] would refuse it for.
    #[error("the history is outside the file's limits")]
    Invalid,
    /// The cipher failed.
    #[error("the history could not be encrypted")]
    Cipher,
}

/// Why a file was not taken. The last good history stays in every case.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum OpenError {
    /// Larger than [`MAX_FILE_BYTES`].
    #[error("the file is too large")]
    TooLarge,
    /// Cut short, altered, or not a history at all.
    #[error("the file is damaged")]
    Damaged,
    /// Written by a newer TokenMon: update this one.
    #[error("the file needs a newer TokenMon")]
    NewerVersion,
    /// Sealed with another key: pair again.
    #[error("the file was sealed with another key")]
    OtherKey,
    /// Claims to be written after now.
    #[error("the file is dated in the future")]
    FromTheFuture,
    /// Written before the history already held.
    #[error("the file is older than the one already read")]
    Older,
}

/// Seals `history` for the phone that holds `key`. Every call draws a new
/// nonce, so sealing one history twice gives different bytes.
///
/// # Errors
/// [`SealError::Invalid`] when the history is outside the file's limits.
///
/// # Examples
///
/// ```
/// use chrono::{TimeZone as _, Utc};
/// use tokenmon_core::history_sync::{SyncHistory, SyncKey, open, seal};
///
/// let key = SyncKey::generate().expect("random bytes");
/// let now = Utc.with_ymd_and_hms(2026, 7, 15, 12, 0, 0).unwrap();
/// let history = SyncHistory {
///     written_at: now,
///     providers: Vec::new(),
///     spend: Vec::new(),
/// };
/// let file = seal(&history, &key)?;
/// assert_eq!(open(&file, &key, now, None), Ok(history));
/// # Ok::<(), tokenmon_core::history_sync::SealError>(())
/// ```
pub fn seal(history: &SyncHistory, key: &SyncKey) -> Result<Vec<u8>, SealError> {
    if !within_limits(history) {
        return Err(SealError::Invalid);
    }
    let mut body = serde_json::to_vec(history).map_err(|_| SealError::Invalid)?;
    let header = header(FORMAT_VERSION, key);
    let cipher = cipher(key).ok_or(SealError::Cipher)?;
    let nonce = cipher
        .seal_in_place_append_tag(Aad::from(header), &mut body)
        .map_err(|_| SealError::Cipher)?;
    let mut file = header.to_vec();
    file.extend_from_slice(nonce.as_ref());
    file.append(&mut body);
    if file.len() > MAX_FILE_BYTES {
        return Err(SealError::Invalid);
    }
    Ok(file)
}

/// Reads a file sealed with `key`. `last_accepted` is the `written_at` of the
/// history already held, `None` right after pairing.
///
/// # Errors
/// See [`OpenError`].
pub fn open(
    file: &[u8],
    key: &SyncKey,
    now: DateTime<Utc>,
    last_accepted: Option<DateTime<Utc>>,
) -> Result<SyncHistory, OpenError> {
    if file.len() > MAX_FILE_BYTES {
        return Err(OpenError::TooLarge);
    }
    let (head, rest) = file
        .split_at_checked(HEADER_BYTES)
        .ok_or(OpenError::Damaged)?;
    let (magic, head) = head.split_at(MAGIC.len());
    if magic != MAGIC {
        return Err(OpenError::Damaged);
    }
    let version = head[0];
    if version > FORMAT_VERSION {
        return Err(OpenError::NewerVersion);
    }
    if version != FORMAT_VERSION {
        return Err(OpenError::Damaged);
    }
    if head[1..] != key.id() {
        return Err(OpenError::OtherKey);
    }
    let (nonce, sealed) = rest.split_at_checked(NONCE_LEN).ok_or(OpenError::Damaged)?;
    let nonce = Nonce::try_assume_unique_for_key(nonce).map_err(|_| OpenError::Damaged)?;
    let mut body = sealed.to_vec();
    let plain = cipher(key)
        .ok_or(OpenError::Damaged)?
        .open_in_place(nonce, Aad::from(header(version, key)), &mut body)
        .map_err(|_| OpenError::Damaged)?;
    let history = decode_history(plain).ok_or(OpenError::Damaged)?;
    if history.written_at - now > TimeDelta::seconds(CLOCK_SKEW_SECS) {
        return Err(OpenError::FromTheFuture);
    }
    if last_accepted.is_some_and(|last| history.written_at < last) {
        return Err(OpenError::Older);
    }
    Ok(history)
}

/// The history in the decrypted bytes of a file; `None` when it is not one or
/// breaks a limit. Never panics.
pub fn decode_history(json: &[u8]) -> Option<SyncHistory> {
    let history: SyncHistory = serde_json::from_slice(json).ok()?;
    within_limits(&history).then_some(history)
}

/// One entry per provider, at most [`MAX_DAYS`] different days in each, a
/// model split only on Claude's, one spend row per spender, and no figure
/// below zero or not a number.
fn within_limits(history: &SyncHistory) -> bool {
    let counts = |v: f64| v.is_finite() && v >= 0.0;
    let mut providers = BTreeSet::new();
    let providers_fit = history.providers.iter().all(|p| {
        let mut dates = BTreeSet::new();
        providers.insert(p.provider)
            && p.days.len() <= MAX_DAYS
            && counts(p.last.day_percent)
            && p.last.hour_percent.is_none_or(counts)
            && p.hour_used.is_none_or(|h| h.hour < 24 && counts(h.used))
            && p.days.iter().all(|d| {
                dates.insert(d.date) && counts(d.used) && d.hours.iter().all(|&h| counts(h))
            })
            && p.models
                .as_ref()
                .is_none_or(|m| p.provider == ProviderId::Claude && m.within_limits())
            && (!p.pooled || p.provider == ProviderId::Grok)
    });
    let mut spenders = BTreeSet::new();
    providers_fit
        && history
            .spend
            .iter()
            .all(|s| spenders.insert(s.provider) && counts(s.usd))
}

fn header(version: u8, key: &SyncKey) -> [u8; HEADER_BYTES] {
    let mut header = [0; HEADER_BYTES];
    header[..MAGIC.len()].copy_from_slice(MAGIC);
    header[MAGIC.len()] = version;
    header[MAGIC.len() + 1..].copy_from_slice(&key.id());
    header
}

fn cipher(key: &SyncKey) -> Option<RandomizedNonceKey> {
    RandomizedNonceKey::new(&AES_256_GCM, key.bytes()).ok()
}
