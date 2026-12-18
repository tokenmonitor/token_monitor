//! A [`VaultStore`] whose first read can happen early and be reused.
//!
//! On macOS each Keychain access by a build the item does not trust yet asks
//! for the user's password. The app reads the vault once at startup, right
//! after explaining that prompt; [`PrimedStore`] keeps that read so the
//! vault's own first load does not reach the store again.

use std::sync::{Mutex, PoisonError};

use zeroize::Zeroizing;

use super::{VaultStore, VaultStoreError};

/// A successful early read of the payload: `None` when nothing is stored.
type Primed = Option<Zeroizing<Vec<u8>>>;

/// Wraps a store and serves one kept read to the next [`load`](VaultStore::load).
pub struct PrimedStore<S> {
    inner: S,
    primed: Mutex<Option<Primed>>,
}

impl<S: VaultStore> PrimedStore<S> {
    /// A wrapper around `inner` with nothing kept yet.
    pub fn new(inner: S) -> Self {
        Self {
            inner,
            primed: Mutex::new(None),
        }
    }

    /// Reads the store now and keeps the payload for the next load. A failed
    /// read is not kept, so the next load asks the store again.
    ///
    /// # Errors
    /// The store could not be read.
    pub fn prime(&self) -> Result<(), VaultStoreError> {
        let payload = self.inner.load()?;
        *self.kept() = Some(payload);
        Ok(())
    }

    /// The wrapped store.
    pub fn inner(&self) -> &S {
        &self.inner
    }

    fn kept(&self) -> std::sync::MutexGuard<'_, Option<Primed>> {
        self.primed.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl<S: VaultStore> VaultStore for PrimedStore<S> {
    fn load(&self) -> Result<Option<Zeroizing<Vec<u8>>>, VaultStoreError> {
        let kept = self.kept().take();
        match kept {
            Some(payload) => Ok(payload),
            None => self.inner.load(),
        }
    }

    fn save(&self, plain: &[u8]) -> Result<(), VaultStoreError> {
        // A kept read predates this write.
        *self.kept() = None;
        self.inner.save(plain)
    }

    fn location(&self) -> String {
        self.inner.location()
    }

    fn confirms_saves(&self) -> bool {
        self.inner.confirms_saves()
    }
}
