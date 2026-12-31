//! What a Mac and its phone agree on before any file passes: the key, as the
//! text of the pairing code, and the name of the file it seals.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;

use super::key::{KEY_BYTES, SyncKey};

const PREFIX: &str = "TMPAIR";
const VERSION: u32 = 1;
/// The length of a [`KEY_BYTES`] key in base64 without padding.
const KEY_CHARS: usize = (KEY_BYTES * 4).div_ceil(3);

/// Why a scanned code did not pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PairingError {
    /// Some other code.
    #[error("this is not a TokenMon pairing code")]
    NotACode,
    /// Shown by a newer TokenMon: update this one.
    #[error("the code needs a newer TokenMon")]
    NewerVersion,
}

/// The text the Mac shows as a QR code: `TMPAIR1:` and the key. It is the
/// secret itself, so it is never to be logged or copied.
///
/// # Examples
///
/// ```
/// use tokenmon_core::history_sync::{SyncKey, pairing_code, read_pairing_code};
///
/// let key = SyncKey::generate().expect("random bytes");
/// assert_eq!(read_pairing_code(&pairing_code(&key)), Ok(key));
/// ```
pub fn pairing_code(key: &SyncKey) -> String {
    format!("{PREFIX}{VERSION}:{}", URL_SAFE_NO_PAD.encode(key.bytes()))
}

/// The key in a scanned code.
///
/// # Errors
/// See [`PairingError`].
pub fn read_pairing_code(code: &str) -> Result<SyncKey, PairingError> {
    let (version, key) = code
        .strip_prefix(PREFIX)
        .and_then(|rest| rest.split_once(':'))
        .ok_or(PairingError::NotACode)?;
    let version: u32 = version.parse().map_err(|_| PairingError::NotACode)?;
    if version > VERSION {
        return Err(PairingError::NewerVersion);
    }
    if version != VERSION || key.len() != KEY_CHARS {
        return Err(PairingError::NotACode);
    }
    URL_SAFE_NO_PAD
        .decode(key)
        .ok()
        .and_then(|bytes| SyncKey::from_bytes(&bytes))
        .ok_or(PairingError::NotACode)
}

/// The name of the file sealed with `key`. It tells apart the files of two
/// Macs on one iCloud Drive.
pub fn file_name(key: &SyncKey) -> String {
    let id = format!("{:016x}", u64::from_be_bytes(key.id()));
    format!("history-{id}.tmsync")
}
