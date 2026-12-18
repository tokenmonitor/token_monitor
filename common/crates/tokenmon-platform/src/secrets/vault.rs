//! The vault shared by every provider (`KeychainVault`, spec 1.6.3): one
//! payload holding every secret, kept by a [`VaultStore`]. Windows keeps it in
//! a DPAPI-encrypted file ([`EncryptedFileStore`]); macOS keeps it in the
//! Keychain item the Swift app uses.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

use thiserror::Error;
use zeroize::Zeroizing;

use super::encryptor::Encryptor;
use super::files::atomic_write;
use super::payload::{
    MAX_PAYLOAD_BYTES, VaultPayload, decode_payload, decode_pending, encode_payload,
};

/// Vault file name inside the TokenMon directory.
pub const VAULT_FILE_NAME: &str = "vault.bin";
/// Pending-removals record (plain JSON array of account names, no secrets).
pub const PENDING_FILE_NAME: &str = "vault_pending_removals.json";

/// DPAPI adds a small header; anything bigger than this is not our file.
const MAX_BLOB_BYTES: u64 = (MAX_PAYLOAD_BYTES as u64) * 2;

/// A [`VaultStore`] could not read or write the payload. Carries no secret.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{0}")]
pub struct VaultStoreError(pub String);

/// Where the vault's plaintext payload (the JSON of [`encode_payload`]) is kept.
pub trait VaultStore: Send + Sync {
    /// The stored payload; `Ok(None)` when nothing has been stored yet.
    ///
    /// # Errors
    /// The store exists but could not be read or decrypted.
    fn load(&self) -> Result<Option<Zeroizing<Vec<u8>>>, VaultStoreError>;

    /// Replaces the stored payload with `plain`.
    ///
    /// # Errors
    /// The payload could not be encrypted or written.
    fn save(&self, plain: &[u8]) -> Result<(), VaultStoreError>;

    /// Where the payload is kept, for diagnostics (a path or an item name,
    /// never its contents).
    fn location(&self) -> String;

    /// Whether a successful [`save`](Self::save) already guarantees the stored
    /// payload, so the vault does not read it back. True for an OS store that
    /// replaces the payload atomically (the macOS Keychain, where every
    /// access can cost the user a password prompt); false for a file the
    /// vault encrypts itself.
    fn confirms_saves(&self) -> bool {
        false
    }
}

/// The payload in one file, sealed by an [`Encryptor`] (DPAPI on Windows).
pub struct EncryptedFileStore {
    path: PathBuf,
    encryptor: Arc<dyn Encryptor>,
}

impl EncryptedFileStore {
    /// A store at `<dir>/vault.bin`.
    pub fn new(dir: impl Into<PathBuf>, encryptor: Arc<dyn Encryptor>) -> Self {
        Self {
            path: dir.into().join(VAULT_FILE_NAME),
            encryptor,
        }
    }
}

impl VaultStore for EncryptedFileStore {
    fn load(&self) -> Result<Option<Zeroizing<Vec<u8>>>, VaultStoreError> {
        let blob = match read_bounded(&self.path) {
            Ok(b) => b,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(VaultStoreError(format!("unreadable: {e}"))),
        };
        self.encryptor
            .unprotect(&blob)
            .map(Some)
            .map_err(|e| VaultStoreError(format!("decryption failed: {e}")))
    }

    fn save(&self, plain: &[u8]) -> Result<(), VaultStoreError> {
        let blob = self
            .encryptor
            .protect(plain)
            .map_err(|e| VaultStoreError(format!("encryption failed: {e}")))?;
        atomic_write(&self.path, &blob).map_err(|e| VaultStoreError(format!("write failed: {e}")))
    }

    fn location(&self) -> String {
        self.path.display().to_string()
    }
}

/// How the app keeps its vault.
pub enum VaultBacking {
    /// `<dir>/vault.bin`, sealed by the encryptor.
    EncryptedFile(Arc<dyn Encryptor>),
    /// An OS secret store holding the payload itself.
    Store(Arc<dyn VaultStore>),
}

enum State {
    Unloaded,
    Loaded(VaultPayload),
    /// Unreadable or undecodable: every read is `None` and every write is
    /// refused for the rest of the process, so secrets we could not read are
    /// never overwritten.
    Unavailable,
}

struct Inner {
    state: State,
    pending: BTreeSet<String>,
}

/// Every provider's secrets in one payload, kept by a [`VaultStore`].
///
/// The payload is read once and cached. Accounts are `<prefix><key>` strings
/// such as `claude_auth_session`. All access is serialized by one lock.
pub struct Vault {
    store: Arc<dyn VaultStore>,
    pending_path: PathBuf,
    inner: Mutex<Inner>,
}

impl std::fmt::Debug for Vault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Vault")
            .field("store", &self.store.location())
            .finish_non_exhaustive()
    }
}

impl Vault {
    /// A vault at `<dir>/vault.bin`. Nothing is read until first use.
    pub fn new(dir: impl Into<PathBuf>, encryptor: Arc<dyn Encryptor>) -> Self {
        let dir = dir.into();
        Self::with_store(&dir, Arc::new(EncryptedFileStore::new(&dir, encryptor)))
    }

    /// A vault kept as `backing` says, with its pending-removals record in `dir`.
    pub fn open(dir: impl Into<PathBuf>, backing: VaultBacking) -> Self {
        match backing {
            VaultBacking::EncryptedFile(encryptor) => Self::new(dir, encryptor),
            VaultBacking::Store(store) => Self::with_store(&dir.into(), store),
        }
    }

    /// A vault kept by `store`, with its pending-removals record in `dir`.
    /// Nothing is read until first use.
    pub fn with_store(dir: &std::path::Path, store: Arc<dyn VaultStore>) -> Self {
        Self {
            store,
            pending_path: dir.join(PENDING_FILE_NAME),
            inner: Mutex::new(Inner {
                state: State::Unloaded,
                pending: BTreeSet::new(),
            }),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        // A panic while holding the lock leaves no torn state we rely on.
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The secret stored under `account`; `None` when missing or the vault is
    /// unavailable.
    pub fn value(&self, account: &str) -> Option<String> {
        let mut inner = self.lock();
        self.load_if_needed(&mut inner);
        match &inner.state {
            State::Loaded(p) => p.entries.get(account).map(|v| String::clone(v)),
            _ => None,
        }
    }

    /// Stores `value` under `account`, verified by reading it back unless the
    /// store confirms its saves.
    /// False when unavailable or the write or verification failed (the cache
    /// is then unchanged).
    pub fn set(&self, value: &str, account: &str) -> bool {
        let mut inner = self.lock();
        self.load_if_needed(&mut inner);
        let State::Loaded(current) = &inner.state else {
            return false;
        };
        let mut next = current.clone();
        next.entries.insert(
            account.to_owned(),
            zeroize::Zeroizing::new(value.to_owned()),
        );
        if self.write(&next) {
            inner.state = State::Loaded(next);
            // A queued removal predates this write; replaying it after a
            // restart would delete the secret just saved (#39).
            if inner.pending.remove(account) {
                self.persist_pending(&inner.pending);
            }
            true
        } else {
            false
        }
    }

    /// Removes `account`. When the vault cannot be loaded, or the rewrite
    /// fails, the removal is recorded and applied on the next successful load.
    pub fn remove(&self, account: &str) {
        let mut inner = self.lock();
        self.load_if_needed(&mut inner);
        let State::Loaded(current) = &inner.state else {
            inner.pending.insert(account.to_owned());
            self.persist_pending(&inner.pending);
            return;
        };
        if !current.entries.contains_key(account) {
            return;
        }
        let mut next = current.clone();
        next.entries.remove(account);
        if self.write(&next) {
            inner.state = State::Loaded(next);
        } else {
            inner.pending.insert(account.to_owned());
            self.persist_pending(&inner.pending);
        }
    }

    /// Whether the vault is locked out for this process (test and UI hook).
    pub fn is_unavailable(&self) -> bool {
        let mut inner = self.lock();
        self.load_if_needed(&mut inner);
        matches!(inner.state, State::Unavailable)
    }

    fn load_if_needed(&self, inner: &mut Inner) {
        if !matches!(inner.state, State::Unloaded) {
            return;
        }
        inner.state = self.read_vault();
        if matches!(inner.state, State::Loaded(_)) {
            self.apply_pending(inner);
        }
    }

    fn read_vault(&self) -> State {
        match self.read_payload() {
            Ok(Some(p)) => State::Loaded(p),
            Ok(None) => State::Loaded(VaultPayload::default()),
            Err(()) => State::Unavailable,
        }
    }

    /// `Ok(None)` when nothing is stored yet.
    fn read_payload(&self) -> Result<Option<VaultPayload>, ()> {
        let plain = match self.store.load() {
            Ok(Some(plain)) => plain,
            Ok(None) => return Ok(None),
            Err(e) => {
                tracing::warn!(error = %e, "vault unreadable, locking it for this run");
                return Err(());
            }
        };
        decode_payload(&plain).map(Some).map_err(|e| {
            tracing::warn!(error = %e, "vault does not decode, locking it for this run");
        })
    }

    /// Save, then read back and compare unless the store
    /// [confirms its saves](VaultStore::confirms_saves).
    fn write(&self, payload: &VaultPayload) -> bool {
        let plain = encode_payload(payload);
        if let Err(e) = self.store.save(&plain) {
            tracing::warn!(error = %e, "vault write failed");
            return false;
        }
        if self.store.confirms_saves() {
            return true;
        }
        match self.read_payload() {
            Ok(Some(back)) if back == *payload => true,
            _ => {
                tracing::warn!("vault read-back mismatch");
                false
            }
        }
    }

    fn apply_pending(&self, inner: &mut Inner) {
        inner.pending.extend(self.load_pending_file());
        if inner.pending.is_empty() {
            return;
        }
        let State::Loaded(current) = &inner.state else {
            return;
        };
        let mut next = current.clone();
        let mut changed = false;
        for account in &inner.pending {
            changed |= next.entries.remove(account).is_some();
        }
        let done = if changed {
            if self.write(&next) {
                inner.state = State::Loaded(next);
                true
            } else {
                false
            }
        } else {
            true
        };
        if done {
            inner.pending.clear();
            self.persist_pending(&inner.pending);
        }
    }

    fn load_pending_file(&self) -> BTreeSet<String> {
        match read_bounded(&self.pending_path) {
            Ok(b) => decode_pending(&b).unwrap_or_else(|e| {
                tracing::warn!(error = %e, "pending-removals record ignored");
                BTreeSet::new()
            }),
            Err(_) => BTreeSet::new(),
        }
    }

    /// Best effort: the in-memory set still applies for this process.
    fn persist_pending(&self, pending: &BTreeSet<String>) {
        if pending.is_empty() {
            let _ = fs::remove_file(&self.pending_path);
            return;
        }
        let Ok(json) = serde_json::to_vec(pending) else {
            return;
        };
        if let Err(e) = atomic_write(&self.pending_path, &json) {
            tracing::warn!(error = %e, "could not persist pending removals");
        }
    }
}

/// Reads a file, refusing oversized ones before allocating.
fn read_bounded(path: &std::path::Path) -> io::Result<Vec<u8>> {
    if fs::metadata(path)?.len() > MAX_BLOB_BYTES {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "file too large"));
    }
    fs::read(path)
}
