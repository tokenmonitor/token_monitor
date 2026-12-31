//! The secret one Mac and its phone share, and the codes made with it.

use std::fmt;

use aws_lc_rs::{hmac, rand};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::provider::ProviderId;

/// Length of a [`SyncKey`].
pub const KEY_BYTES: usize = 32;

/// The system gave no random bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("no random bytes from the system")]
pub struct KeyError;

/// Which account a history belongs to, without naming it. Only devices with
/// the same [`SyncKey`] give one account the same code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountCode([u8; 16]);

/// The shared secret of one Mac and its phone.
///
/// # Examples
///
/// ```
/// use tokenmon_core::ProviderId;
/// use tokenmon_core::history_sync::SyncKey;
///
/// let key = SyncKey::generate()?;
/// let phone = SyncKey::from_bytes(key.bytes()).expect("32 bytes");
/// assert_eq!(
///     key.account_code(ProviderId::Grok, "Someone@Example.com "),
///     phone.account_code(ProviderId::Grok, "someone@example.com"),
/// );
/// # Ok::<(), tokenmon_core::history_sync::KeyError>(())
/// ```
#[derive(Clone, PartialEq, Eq)]
pub struct SyncKey([u8; KEY_BYTES]);

impl fmt::Debug for SyncKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SyncKey(..)")
    }
}

impl SyncKey {
    /// A new random key.
    ///
    /// # Errors
    /// The system gave no random bytes.
    pub fn generate() -> Result<Self, KeyError> {
        let mut bytes = [0; KEY_BYTES];
        rand::fill(&mut bytes).map_err(|_| KeyError)?;
        Ok(Self(bytes))
    }

    /// The key held in `bytes`; `None` unless there are [`KEY_BYTES`] of them.
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        bytes.try_into().ok().map(Self)
    }

    /// The secret itself, for the Keychain and the pairing code.
    pub fn bytes(&self) -> &[u8; KEY_BYTES] {
        &self.0
    }

    /// A public name for the key, written in each file so the phone can tell a
    /// file sealed with another key from a damaged one.
    pub fn id(&self) -> [u8; 8] {
        let digest = Sha256::digest(self.0);
        let mut id = [0; 8];
        id.copy_from_slice(&digest[..8]);
        id
    }

    /// The code of the account `identity` at `provider`; `None` without one.
    /// An identity is what the provider names the account by: for Grok the
    /// e-mail address, in any letter case.
    pub fn account_code(&self, provider: ProviderId, identity: &str) -> Option<AccountCode> {
        let identity = identity.trim();
        if identity.is_empty() {
            return None;
        }
        let identity = match provider {
            ProviderId::Grok => identity.to_lowercase(),
            _ => identity.to_owned(),
        };
        let key = hmac::Key::new(hmac::HMAC_SHA256, &self.0);
        let message = format!("{}\n{identity}", provider.as_str());
        let tag = hmac::sign(&key, message.as_bytes());
        let mut code = [0; 16];
        code.copy_from_slice(&tag.as_ref()[..16]);
        Some(AccountCode(code))
    }
}
