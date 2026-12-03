//! Where the vault's encryption key is kept.

use std::sync::Mutex;
use std::sync::PoisonError;
use std::sync::atomic::{AtomicUsize, Ordering};

use chacha20poly1305::ChaCha20Poly1305;
use chacha20poly1305::aead::{KeyInit, OsRng};
use thiserror::Error;
use tokenmon_core::tr;
use zeroize::Zeroizing;

/// Why the key could not be read or stored.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum KeyStoreError {
    /// No Secret Service is running (no GNOME Keyring or KWallet on the bus).
    #[error("no Secret Service is available")]
    ServiceMissing,
    /// The keyring is locked and was not unlocked.
    #[error("the keyring is locked")]
    Locked,
    /// The keyring or the user refused access.
    #[error("access to the keyring was denied")]
    Denied,
    /// Any other failure; the text carries no secret.
    #[error("keyring error: {0}")]
    Other(String),
}

impl KeyStoreError {
    /// What the sign-in screen tells the user, in the current language. The
    /// missing-service case names the packages to install.
    #[must_use]
    pub fn user_message(&self) -> String {
        match self {
            Self::ServiceMissing => tr!(
                "TokenMon keeps your sign-in encrypted in the system keyring, but none is running. Install gnome-keyring (GNOME, Cinnamon, MATE, Xfce) or kwalletmanager (KDE), sign in to your desktop again, then try again."
            ),
            Self::Locked => tr!(
                "Your system keyring is locked. Unlock it (gnome-keyring or KWallet will ask for your password), then try again."
            ),
            Self::Denied => tr!(
                "The system keyring refused TokenMon access to its encryption key. Allow access when the keyring asks, then try again."
            ),
            Self::Other(detail) => tr!(
                "Couldn't reach the system keyring ({}). TokenMon never stores credentials unencrypted.",
                detail
            ),
        }
    }
}

/// Keeps the 32-byte vault key outside the vault file. Blocking; the real
/// implementation talks to the Secret Service on its own thread.
pub trait KeyStore: Send + Sync {
    /// The stored key; `Ok(None)` when none exists yet.
    ///
    /// # Errors
    /// [`KeyStoreError`] when the store cannot be read.
    fn load_key(&self) -> Result<Option<Zeroizing<Vec<u8>>>, KeyStoreError>;

    /// Stores `key`, replacing any earlier one.
    ///
    /// # Errors
    /// [`KeyStoreError`] when the store cannot be written.
    fn store_key(&self, key: &[u8]) -> Result<(), KeyStoreError>;

    /// Creates the vault key for the first `protect` and returns it.
    ///
    /// The default draws a random 32-byte key and stores it. A store whose key
    /// is derived rather than stored (the machine key) overrides this to
    /// return the derived key, so the caller always holds the key the store
    /// will hand back after a restart.
    ///
    /// # Errors
    /// [`KeyStoreError`] when the key cannot be stored.
    fn provision_key(&self) -> Result<Zeroizing<Vec<u8>>, KeyStoreError> {
        let fresh = Zeroizing::new(ChaCha20Poly1305::generate_key(&mut OsRng).to_vec());
        self.store_key(&fresh)?;
        Ok(fresh)
    }
}

/// In-memory [`KeyStore`] for tests, with injectable failures and call counts.
#[derive(Debug, Default)]
pub struct FakeKeyStore {
    key: Mutex<Option<Vec<u8>>>,
    failure: Mutex<Option<KeyStoreError>>,
    loads: AtomicUsize,
    stores: AtomicUsize,
}

impl FakeKeyStore {
    /// An empty store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// A store that already holds `key`.
    #[must_use]
    pub fn with_key(key: &[u8]) -> Self {
        let s = Self::new();
        *s.key.lock().unwrap_or_else(PoisonError::into_inner) = Some(key.to_vec());
        s
    }

    /// Makes every call fail with `error` (`None` heals it).
    pub fn set_failure(&self, error: Option<KeyStoreError>) {
        *self.failure.lock().unwrap_or_else(PoisonError::into_inner) = error;
    }

    /// The key currently held, for assertions.
    #[must_use]
    pub fn current_key(&self) -> Option<Vec<u8>> {
        self.key
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// How many times `load_key` was called.
    #[must_use]
    pub fn load_calls(&self) -> usize {
        self.loads.load(Ordering::SeqCst)
    }

    /// How many times `store_key` was called.
    #[must_use]
    pub fn store_calls(&self) -> usize {
        self.stores.load(Ordering::SeqCst)
    }

    fn check(&self) -> Result<(), KeyStoreError> {
        match self
            .failure
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
        {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }
}

impl KeyStore for FakeKeyStore {
    fn load_key(&self) -> Result<Option<Zeroizing<Vec<u8>>>, KeyStoreError> {
        self.loads.fetch_add(1, Ordering::SeqCst);
        self.check()?;
        Ok(self.current_key().map(Zeroizing::new))
    }

    fn store_key(&self, key: &[u8]) -> Result<(), KeyStoreError> {
        self.stores.fetch_add(1, Ordering::SeqCst);
        self.check()?;
        *self.key.lock().unwrap_or_else(PoisonError::into_inner) = Some(key.to_vec());
        Ok(())
    }
}
