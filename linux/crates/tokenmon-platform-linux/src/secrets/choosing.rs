//! Picks the key source once and sticks to it.
//!
//! On the first `protect` the Secret Service is used when it is reachable and
//! unlocked, else the [`MachineKeyStore`]. The choice is written to the
//! marker file `vault.keysource` (0600) next to the vault and honored
//! forever after, so a keyring that unlocks later never flips the key and
//! strands the vault. When the remembered source is the Secret Service and it
//! is unavailable, the typed keyring error is returned as before; when it is
//! the machine key, that keeps being used.
//!
//! The machine key is weaker than a locked keyring; see [`super::machine_key`].

use std::fs;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use tokenmon_platform::secrets::VAULT_FILE_NAME;
use zeroize::Zeroizing;

use super::key_store::{KeyStore, KeyStoreError};

/// File name of the marker, beside the vault.
pub const KEY_SOURCE_FILE_NAME: &str = "vault.keysource";

/// Where the vault key comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeySource {
    /// The freedesktop Secret Service keyring.
    SecretService,
    /// The key derived from the machine id and uid.
    MachineKey,
}

impl KeySource {
    const fn token(self) -> &'static str {
        match self {
            Self::SecretService => "secret-service",
            Self::MachineKey => "machine-key",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        match text.trim() {
            "secret-service" => Some(Self::SecretService),
            "machine-key" => Some(Self::MachineKey),
            _ => None,
        }
    }
}

/// A [`KeyStore`] that chooses between the Secret Service and the machine key.
pub struct ChoosingKeyStore {
    marker: PathBuf,
    secret_service: Arc<dyn KeyStore>,
    machine: Arc<dyn KeyStore>,
    guard: Mutex<()>,
}

impl ChoosingKeyStore {
    /// A chooser for the vault in `vault_dir`, with the marker beside it.
    #[must_use]
    pub fn new(
        vault_dir: &Path,
        secret_service: Arc<dyn KeyStore>,
        machine: Arc<dyn KeyStore>,
    ) -> Self {
        Self {
            marker: vault_dir.join(KEY_SOURCE_FILE_NAME),
            secret_service,
            machine,
            guard: Mutex::new(()),
        }
    }

    /// The remembered source; `None` when the marker is missing or unreadable
    /// garbage (both mean "not chosen yet").
    #[must_use]
    pub fn remembered(&self) -> Option<KeySource> {
        fs::read_to_string(&self.marker)
            .ok()
            .and_then(|t| KeySource::parse(&t))
    }

    fn vault_exists(&self) -> bool {
        self.marker
            .parent()
            .is_some_and(|d| d.join(VAULT_FILE_NAME).exists())
    }

    fn remember(&self, source: KeySource) -> Result<(), KeyStoreError> {
        let tmp = self.marker.with_extension("keysource.tmp");
        let write = || -> std::io::Result<()> {
            let _ = fs::remove_file(&tmp);
            let mut f = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&tmp)?;
            writeln!(f, "{}", source.token())?;
            f.sync_all()?;
            fs::rename(&tmp, &self.marker)
        };
        write().map_err(|e| {
            let _ = fs::remove_file(&tmp);
            KeyStoreError::Other(format!("could not record the key source ({})", e.kind()))
        })
    }

    fn store_for(&self, source: KeySource) -> &Arc<dyn KeyStore> {
        match source {
            KeySource::SecretService => &self.secret_service,
            KeySource::MachineKey => &self.machine,
        }
    }
}

impl KeyStore for ChoosingKeyStore {
    fn load_key(&self) -> Result<Option<Zeroizing<Vec<u8>>>, KeyStoreError> {
        let _g = self.guard.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(source) = self.remembered() {
            return self.store_for(source).load_key();
        }
        // Not chosen yet. A key already in the keyring means a vault from
        // before the fallback existed: adopt the keyring for good.
        match self.secret_service.load_key() {
            Ok(Some(key)) => {
                self.remember(KeySource::SecretService)?;
                Ok(Some(key))
            }
            // A vault exists and its keyring is down: say so instead of
            // pretending the key is merely absent.
            Err(e) if self.vault_exists() => Err(e),
            // Nothing stored yet (or no keyring on a fresh install).
            Ok(None) | Err(_) => Ok(None),
        }
    }

    fn store_key(&self, key: &[u8]) -> Result<(), KeyStoreError> {
        let _g = self.guard.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(source) = self.remembered() {
            return self.store_for(source).store_key(key);
        }
        match self.secret_service.store_key(key) {
            Ok(()) => self.remember(KeySource::SecretService),
            Err(e) => self.fall_back(e).map(|_| ()),
        }
    }

    fn provision_key(&self) -> Result<Zeroizing<Vec<u8>>, KeyStoreError> {
        let _g = self.guard.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(source) = self.remembered() {
            return self.store_for(source).provision_key();
        }
        match self.secret_service.provision_key() {
            Ok(key) => {
                self.remember(KeySource::SecretService)?;
                Ok(key)
            }
            Err(e) => self.fall_back(e),
        }
    }
}

impl ChoosingKeyStore {
    /// The keyring failed on first use: take the machine key and remember it.
    /// When even that is impossible, the keyring's error is the one to show.
    fn fall_back(&self, keyring_error: KeyStoreError) -> Result<Zeroizing<Vec<u8>>, KeyStoreError> {
        tracing::info!(error = %keyring_error, "keyring unavailable, using the machine key");
        let key = self.machine.provision_key().map_err(|_| keyring_error)?;
        self.remember(KeySource::MachineKey)?;
        Ok(key)
    }
}
