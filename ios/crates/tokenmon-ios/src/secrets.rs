//! The Keychain seam: Swift keeps one item holding the shared vault payload.

use std::sync::Arc;

use tokenmon_platform::secrets::{VaultStore, VaultStoreError};
use zeroize::Zeroizing;

/// Why the Keychain did not do what was asked. Holds no secret.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum StorageError {
    /// The Keychain answered with an error status.
    #[error("the Keychain returned status {status}")]
    Refused {
        /// The `OSStatus`.
        status: i32,
    },
    /// The Swift side failed in a way it did not report.
    #[error("the Keychain could not be used")]
    Unexpected,
}

impl From<uniffi::UnexpectedUniFFICallbackError> for StorageError {
    fn from(_: uniffi::UnexpectedUniFFICallbackError) -> Self {
        Self::Unexpected
    }
}

/// One secret item, kept by the app in the iPhone's Keychain: this device only,
/// readable after the first unlock, never synced.
#[uniffi::export(with_foreign)]
pub trait SecretStorage: Send + Sync {
    /// The stored bytes, or `None` when nothing has been stored.
    ///
    /// # Errors
    /// The item exists but cannot be read.
    fn load(&self) -> Result<Option<Vec<u8>>, StorageError>;

    /// Replaces the stored bytes.
    ///
    /// # Errors
    /// The item was not written.
    fn save(&self, data: Vec<u8>) -> Result<(), StorageError>;
}

/// [`SecretStorage`] as the vault's store.
pub(crate) struct KeychainVault(pub(crate) Arc<dyn SecretStorage>);

impl VaultStore for KeychainVault {
    fn load(&self) -> Result<Option<Zeroizing<Vec<u8>>>, VaultStoreError> {
        self.0
            .load()
            .map(|data| data.map(Zeroizing::new))
            .map_err(|e| VaultStoreError(e.to_string()))
    }

    fn save(&self, plain: &[u8]) -> Result<(), VaultStoreError> {
        self.0
            .save(plain.to_vec())
            .map_err(|e| VaultStoreError(e.to_string()))
    }

    fn location(&self) -> String {
        "the iPhone Keychain".to_owned()
    }

    // A Keychain add or update replaces the item whole.
    fn confirms_saves(&self) -> bool {
        true
    }
}
