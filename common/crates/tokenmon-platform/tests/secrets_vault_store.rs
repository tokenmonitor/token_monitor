#![allow(clippy::unwrap_used)]
//! The vault over a [`VaultStore`]: the macOS Keychain item, or any store other
//! than the encrypted file. Hermetic: an in-memory store and temp dirs.

use std::sync::{Arc, Mutex};

use tempfile::TempDir;
use tokenmon_platform::secrets::{
    FakeEncryptor, PENDING_FILE_NAME, PrimedStore, VAULT_FILE_NAME, Vault, VaultBacking,
    VaultStore, VaultStoreError, decode_payload,
};
use zeroize::Zeroizing;

/// An in-memory store that can be told to fail.
#[derive(Default)]
struct MemoryStore {
    data: Mutex<Option<Vec<u8>>>,
    fail_load: Mutex<bool>,
    fail_save: Mutex<bool>,
}

impl MemoryStore {
    fn holding(bytes: &[u8]) -> Self {
        let store = Self::default();
        *store.data.lock().unwrap() = Some(bytes.to_vec());
        store
    }

    fn bytes(&self) -> Option<Vec<u8>> {
        self.data.lock().unwrap().clone()
    }
}

impl VaultStore for MemoryStore {
    fn load(&self) -> Result<Option<Zeroizing<Vec<u8>>>, VaultStoreError> {
        if *self.fail_load.lock().unwrap() {
            return Err(VaultStoreError("denied".into()));
        }
        Ok(self.data.lock().unwrap().clone().map(Zeroizing::new))
    }

    fn save(&self, plain: &[u8]) -> Result<(), VaultStoreError> {
        if *self.fail_save.lock().unwrap() {
            return Err(VaultStoreError("denied".into()));
        }
        *self.data.lock().unwrap() = Some(plain.to_vec());
        Ok(())
    }

    fn location(&self) -> String {
        "memory".to_owned()
    }
}

fn vault(dir: &TempDir, store: &Arc<MemoryStore>) -> Vault {
    Vault::with_store(dir.path(), store.clone())
}

/// An empty store is an empty, writable vault.
#[test]
fn an_empty_store_is_an_empty_vault() {
    let dir = TempDir::new().unwrap();
    let store = Arc::new(MemoryStore::default());
    let v = vault(&dir, &store);
    assert_eq!(v.value("claude_auth_session"), None);
    assert!(!v.is_unavailable());
}

/// A payload written by the Swift app (its `Payload` JSON) is read as is.
#[test]
fn a_swift_payload_is_read() {
    let dir = TempDir::new().unwrap();
    let store = Arc::new(MemoryStore::holding(
        br#"{"entries":{"claude_auth_session":"s1","grok_auth_session":"s2"}}"#,
    ));
    let v = vault(&dir, &store);
    assert_eq!(v.value("claude_auth_session").as_deref(), Some("s1"));
    assert_eq!(v.value("grok_auth_session").as_deref(), Some("s2"));
}

/// A write keeps the Swift app's format, so the Swift app can still read it.
#[test]
fn a_write_keeps_the_swift_format() {
    let dir = TempDir::new().unwrap();
    let store = Arc::new(MemoryStore::holding(br#"{"entries":{"a":"1"}}"#));
    let v = vault(&dir, &store);
    assert!(v.set("2", "b"));
    let bytes = store.bytes().unwrap();
    assert_eq!(bytes, br#"{"entries":{"a":"1","b":"2"}}"#);
    assert_eq!(decode_payload(&bytes).unwrap().entries.len(), 2);
    assert!(!dir.path().join(VAULT_FILE_NAME).exists());
}

/// An unreadable store locks the vault: reads are empty and writes refused,
/// so secrets that could not be read are never overwritten.
#[test]
fn an_unreadable_store_locks_the_vault() {
    let dir = TempDir::new().unwrap();
    let store = Arc::new(MemoryStore::holding(br#"{"entries":{"a":"1"}}"#));
    *store.fail_load.lock().unwrap() = true;
    let v = vault(&dir, &store);
    assert!(v.is_unavailable());
    assert_eq!(v.value("a"), None);
    assert!(!v.set("2", "b"));
    *store.fail_load.lock().unwrap() = false;
    assert_eq!(store.bytes().unwrap(), br#"{"entries":{"a":"1"}}"#);
}

/// A payload that does not decode locks the vault.
#[test]
fn a_garbled_store_locks_the_vault() {
    let dir = TempDir::new().unwrap();
    let store = Arc::new(MemoryStore::holding(b"not json"));
    assert!(vault(&dir, &store).is_unavailable());
}

/// A failed save leaves the cache unchanged and reports failure.
#[test]
fn a_failed_save_is_reported() {
    let dir = TempDir::new().unwrap();
    let store = Arc::new(MemoryStore::default());
    let v = vault(&dir, &store);
    *store.fail_save.lock().unwrap() = true;
    assert!(!v.set("1", "a"));
    assert_eq!(v.value("a"), None);
}

/// A removal the store refuses is recorded in the data directory and applied
/// on the next run that can write.
#[test]
fn a_refused_removal_is_applied_on_the_next_run() {
    let dir = TempDir::new().unwrap();
    let store = Arc::new(MemoryStore::holding(br#"{"entries":{"a":"1","b":"2"}}"#));
    let v = vault(&dir, &store);
    assert_eq!(v.value("a").as_deref(), Some("1"));
    *store.fail_save.lock().unwrap() = true;
    v.remove("a");
    assert!(dir.path().join(PENDING_FILE_NAME).exists());
    *store.fail_save.lock().unwrap() = false;
    let next = vault(&dir, &store);
    assert_eq!(next.value("a"), None);
    assert_eq!(next.value("b").as_deref(), Some("2"));
    assert!(!dir.path().join(PENDING_FILE_NAME).exists());
}

/// `Vault::open` keeps the encrypted file for the file backing and the store
/// for the store backing.
#[test]
fn open_follows_the_backing() {
    let dir = TempDir::new().unwrap();
    let file = Vault::open(
        dir.path(),
        VaultBacking::EncryptedFile(Arc::new(FakeEncryptor::default())),
    );
    assert!(file.set("1", "a"));
    assert!(dir.path().join(VAULT_FILE_NAME).exists());

    let other = TempDir::new().unwrap();
    let store = Arc::new(MemoryStore::default());
    let kept = Vault::open(other.path(), VaultBacking::Store(store.clone()));
    assert!(kept.set("1", "a"));
    assert!(!other.path().join(VAULT_FILE_NAME).exists());
    assert_eq!(store.bytes().unwrap(), br#"{"entries":{"a":"1"}}"#);
}

/// Debug output names the store, never a value.
#[test]
fn debug_names_the_store_only() {
    let dir = TempDir::new().unwrap();
    let store = Arc::new(MemoryStore::default());
    let v = vault(&dir, &store);
    assert!(v.set("TOP-SECRET-VALUE", "acct"));
    let shown = format!("{v:?}");
    assert!(shown.contains("memory"), "{shown}");
    assert!(!shown.contains("TOP-SECRET-VALUE"), "{shown}");
}

/// The store error's text is what callers log; it carries no payload.
#[test]
fn store_errors_display_their_reason() {
    assert_eq!(VaultStoreError("denied".into()).to_string(), "denied");
}

/// A store that counts its reads and can claim to confirm its saves.
#[derive(Default)]
struct CountingStore {
    data: Mutex<Option<Vec<u8>>>,
    loads: std::sync::atomic::AtomicUsize,
    fail_load: Mutex<bool>,
    confirms: bool,
}

impl CountingStore {
    fn loads(&self) -> usize {
        self.loads.load(std::sync::atomic::Ordering::SeqCst)
    }
}

impl VaultStore for CountingStore {
    fn load(&self) -> Result<Option<Zeroizing<Vec<u8>>>, VaultStoreError> {
        self.loads.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if *self.fail_load.lock().unwrap() {
            return Err(VaultStoreError("denied".into()));
        }
        Ok(self.data.lock().unwrap().clone().map(Zeroizing::new))
    }

    fn save(&self, plain: &[u8]) -> Result<(), VaultStoreError> {
        *self.data.lock().unwrap() = Some(plain.to_vec());
        Ok(())
    }

    fn location(&self) -> String {
        "counting".to_owned()
    }

    fn confirms_saves(&self) -> bool {
        self.confirms
    }
}

/// A store that confirms its saves is read once for the whole run: the
/// first load, then no read-back after each write.
#[test]
fn a_store_that_confirms_saves_is_not_read_back() {
    let dir = TempDir::new().unwrap();
    let store = Arc::new(CountingStore {
        confirms: true,
        ..CountingStore::default()
    });
    let vault = Vault::with_store(dir.path(), store.clone());
    assert!(vault.set("one", "a"));
    assert!(vault.set("two", "b"));
    vault.remove("a");
    assert_eq!(store.loads(), 1);
    assert_eq!(vault.value("b").as_deref(), Some("two"));
    assert_eq!(vault.value("a"), None);
}

/// Any other store is still read back after every write.
#[test]
fn a_store_that_does_not_confirm_saves_is_read_back() {
    let dir = TempDir::new().unwrap();
    let store = Arc::new(CountingStore::default());
    let vault = Vault::with_store(dir.path(), store.clone());
    assert!(vault.set("one", "a"));
    assert_eq!(store.loads(), 2);
}

/// A primed read serves the vault's first load without reaching the store
/// again; later loads, and loads after a save, read the store.
#[test]
fn a_primed_read_serves_the_first_load_once() {
    let store = PrimedStore::new(CountingStore::default());
    store.save(b"payload").unwrap();
    store.prime().unwrap();
    assert_eq!(
        store.load().unwrap().as_deref().map(Vec::as_slice),
        Some(&b"payload"[..])
    );
    assert_eq!(store.inner().loads(), 1);
    store.load().unwrap();
    assert_eq!(store.inner().loads(), 2);
    store.prime().unwrap();
    store.save(b"newer").unwrap();
    assert_eq!(
        store.load().unwrap().as_deref().map(Vec::as_slice),
        Some(&b"newer"[..])
    );
    assert_eq!(store.location(), "counting");
    assert!(!store.confirms_saves());
}

/// A failed priming read is not kept: the vault's first load asks again,
/// which gives the user a second chance at the password prompt.
#[test]
fn a_failed_priming_read_is_not_kept() {
    let inner = CountingStore::default();
    *inner.fail_load.lock().unwrap() = true;
    let store = PrimedStore::new(inner);
    assert!(store.prime().is_err());
    assert!(store.load().is_err());
}

/// The vault over a primed store reads the store once in all: the priming
/// read, which its first load reuses.
#[test]
fn the_vault_reuses_a_primed_read() {
    let dir = TempDir::new().unwrap();
    let store = Arc::new(PrimedStore::new(CountingStore {
        confirms: true,
        ..CountingStore::default()
    }));
    store.prime().unwrap();
    let vault = Vault::with_store(dir.path(), store.clone());
    assert!(vault.set("one", "a"));
    assert_eq!(vault.value("a").as_deref(), Some("one"));
    assert!(store.confirms_saves());
    assert_eq!(store.inner().loads(), 1);
}
