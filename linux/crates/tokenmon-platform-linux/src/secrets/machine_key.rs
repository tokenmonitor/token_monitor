//! The machine-key fallback: a vault key derived, never stored.
//!
//! Some desktops have no keyring at all (a bare window manager, a container,
//! a fresh minimal install). So that sign-in still works there, the key is
//! derived with HKDF-SHA256 from the machine id (`/etc/machine-id`, else
//! `/var/lib/dbus/machine-id`), the numeric uid and a fixed application salt.
//! No file holds the key.
//!
//! Security level, stated plainly: this has the same practical strength as
//! Windows DPAPI user scope. Any process running as the same user on the same
//! machine can derive the key and decrypt the vault. It protects the vault
//! file when it is copied to another machine or another account (backups,
//! a leaked home directory), not against code already running as the user. A
//! locked Secret Service keyring is stronger, which is why it is preferred
//! whenever it is reachable (see [`super::choosing`]). The vault is encrypted
//! at rest either way; it is never plaintext.

use std::path::PathBuf;

use hkdf::Hkdf;
use sha2::Sha256;
use zeroize::Zeroizing;

use super::aead::KEY_LEN;
use super::key_store::{KeyStore, KeyStoreError};

/// Fixed application salt for the HKDF extract step.
const APP_SALT: &[u8] = b"xyz.tokenmon.TokenMon/vault-machine-key/v1";
/// Where the machine id lives, in order of preference.
const MACHINE_ID_PATHS: [&str; 2] = ["/etc/machine-id", "/var/lib/dbus/machine-id"];

/// Derives the vault key from the machine id and the user id.
#[derive(Debug, Clone)]
pub struct MachineKeyStore {
    id_paths: Vec<PathBuf>,
    uid: u32,
}

impl MachineKeyStore {
    /// The production store: the standard machine-id files and the real uid.
    #[must_use]
    pub fn new() -> Self {
        Self::with_sources(
            MACHINE_ID_PATHS.iter().map(PathBuf::from).collect(),
            rustix::process::getuid().as_raw(),
        )
    }

    /// A store reading the machine id from the first readable, non-empty file
    /// in `id_paths`, for `uid`. Tests inject temp files here.
    #[must_use]
    pub const fn with_sources(id_paths: Vec<PathBuf>, uid: u32) -> Self {
        Self { id_paths, uid }
    }

    fn machine_id(&self) -> Result<Zeroizing<Vec<u8>>, KeyStoreError> {
        for path in &self.id_paths {
            if let Ok(raw) = std::fs::read(path) {
                let id = raw.trim_ascii();
                if !id.is_empty() {
                    return Ok(Zeroizing::new(id.to_vec()));
                }
            }
        }
        Err(KeyStoreError::Other("no machine id is readable".into()))
    }

    /// The derived 32-byte key.
    ///
    /// # Errors
    /// [`KeyStoreError::Other`] when no machine id can be read.
    pub fn derive(&self) -> Result<Zeroizing<Vec<u8>>, KeyStoreError> {
        let id = self.machine_id()?;
        let hk = Hkdf::<Sha256>::new(Some(APP_SALT), &id);
        let info = format!("tokenmon vault key uid={}", self.uid);
        let mut key = Zeroizing::new(vec![0u8; KEY_LEN]);
        hk.expand(info.as_bytes(), &mut key)
            .map_err(|_| KeyStoreError::Other("key derivation failed".into()))?;
        Ok(key)
    }
}

impl Default for MachineKeyStore {
    fn default() -> Self {
        Self::new()
    }
}

impl KeyStore for MachineKeyStore {
    fn load_key(&self) -> Result<Option<Zeroizing<Vec<u8>>>, KeyStoreError> {
        self.derive().map(Some)
    }

    /// Nothing to store: the key is derived. The given key is ignored.
    fn store_key(&self, _key: &[u8]) -> Result<(), KeyStoreError> {
        Ok(())
    }

    fn provision_key(&self) -> Result<Zeroizing<Vec<u8>>, KeyStoreError> {
        self.derive()
    }
}
