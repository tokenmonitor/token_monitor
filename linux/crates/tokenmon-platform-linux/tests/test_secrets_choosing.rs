#![cfg_attr(not(unix), allow(missing_docs))]
#![cfg(unix)]
//! The machine-key fallback and the key-source chooser, with fakes only.

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::Arc;

use tokenmon_platform::secrets::{Encryptor, Vault};
use tokenmon_platform_linux::secrets::{
    AeadEncryptor, ChoosingKeyStore, FakeKeyStore, KEY_LEN, KEY_SOURCE_FILE_NAME, KeySource,
    KeyStore, KeyStoreError, MachineKeyStore,
};

struct Rig {
    dir: tempfile::TempDir,
    keyring: Arc<FakeKeyStore>,
    id_file: PathBuf,
}

impl Rig {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("tempdir");
        let id_file = dir.path().join("machine-id");
        std::fs::write(&id_file, "0123456789abcdef0123456789abcdef\n").expect("machine id");
        Self {
            dir,
            keyring: Arc::new(FakeKeyStore::new()),
            id_file,
        }
    }

    fn machine(&self, uid: u32) -> Arc<MachineKeyStore> {
        Arc::new(MachineKeyStore::with_sources(
            vec![
                PathBuf::from("/nonexistent/machine-id"),
                self.id_file.clone(),
            ],
            uid,
        ))
    }

    fn chooser(&self) -> Arc<ChoosingKeyStore> {
        Arc::new(ChoosingKeyStore::new(
            self.dir.path(),
            self.keyring.clone(),
            self.machine(1000),
        ))
    }

    /// A fresh encryptor over a fresh chooser: what a process restart looks like.
    fn encryptor(&self) -> AeadEncryptor {
        AeadEncryptor::new(self.chooser())
    }

    fn marker(&self) -> PathBuf {
        self.dir.path().join(KEY_SOURCE_FILE_NAME)
    }
}

/// The derived key is 32 bytes, stable for the same inputs, and differs per uid and per machine id.
#[test]
fn machine_key_is_deterministic_and_bound_to_uid_and_machine() {
    let rig = Rig::new();
    let a = rig.machine(1000).derive().expect("derive");
    assert_eq!(a.len(), KEY_LEN);
    assert_eq!(*a, *rig.machine(1000).derive().expect("derive again"));
    assert_ne!(*a, *rig.machine(1001).derive().expect("other uid"));
    std::fs::write(&rig.id_file, "ffffffffffffffffffffffffffffffff\n").expect("rewrite id");
    assert_ne!(*a, *rig.machine(1000).derive().expect("other machine"));
}

/// Without any readable machine id there is no machine key, and the error carries no key material.
#[test]
fn machine_key_needs_a_machine_id() {
    let store = MachineKeyStore::with_sources(vec![PathBuf::from("/nonexistent/id")], 1);
    assert!(matches!(store.load_key(), Err(KeyStoreError::Other(_))));
    let rig = Rig::new();
    std::fs::write(&rig.id_file, "  \n").expect("blank id");
    assert!(rig.machine(1).derive().is_err(), "a blank id is not an id");
}

/// A reachable keyring is chosen on first use, remembered, and holds the key.
#[test]
fn first_use_picks_the_keyring_when_reachable() {
    let rig = Rig::new();
    let enc = rig.encryptor();
    enc.protect(b"secret").expect("protect");
    assert_eq!(
        std::fs::read_to_string(rig.marker()).expect("marker"),
        "secret-service\n"
    );
    assert_eq!(
        rig.keyring.current_key().expect("key in keyring").len(),
        KEY_LEN
    );
}

/// With no keyring (or a locked or denying one) the machine key is chosen and remembered.
#[test]
fn first_use_falls_back_to_the_machine_key() {
    for failure in [
        KeyStoreError::ServiceMissing,
        KeyStoreError::Locked,
        KeyStoreError::Denied,
        KeyStoreError::Other("boom".into()),
    ] {
        let rig = Rig::new();
        rig.keyring.set_failure(Some(failure));
        let blob = rig.encryptor().protect(b"secret").expect("protect");
        assert_eq!(
            std::fs::read_to_string(rig.marker()).expect("marker"),
            "machine-key\n"
        );
        assert!(rig.keyring.current_key().is_none());
        // A restart (new encryptor, healed keyring) still opens it: no flip.
        rig.keyring.set_failure(None);
        let again = rig
            .encryptor()
            .unprotect(&blob)
            .expect("unprotect after restart");
        assert_eq!(again.as_slice(), b"secret");
    }
}

/// Once the machine key is remembered, a keyring that becomes available never takes over.
#[test]
fn a_keyring_that_unlocks_later_never_flips_the_key() {
    let rig = Rig::new();
    rig.keyring.set_failure(Some(KeyStoreError::Locked));
    rig.encryptor().protect(b"one").expect("protect one");
    rig.keyring.set_failure(None);
    let enc = rig.encryptor();
    enc.protect(b"two").expect("protect two");
    assert_eq!(
        rig.keyring.store_calls(),
        1,
        "only the failed first attempt"
    );
    assert!(rig.keyring.current_key().is_none());
    assert_eq!(rig.chooser().remembered(), Some(KeySource::MachineKey));
}

/// Once the keyring is remembered, its later absence is the typed error, never a silent switch.
#[test]
fn remembered_keyring_that_goes_away_keeps_the_typed_error() {
    let rig = Rig::new();
    let blob = rig.encryptor().protect(b"secret").expect("protect");
    rig.keyring.set_failure(Some(KeyStoreError::ServiceMissing));
    let enc = rig.encryptor();
    assert!(enc.unprotect(&blob).is_err());
    assert_eq!(enc.last_error(), Some(KeyStoreError::ServiceMissing));
    assert!(enc.protect(b"x").is_err(), "no silent fallback");
    assert_eq!(rig.chooser().remembered(), Some(KeySource::SecretService));
    rig.keyring.set_failure(None);
    assert_eq!(
        rig.encryptor().unprotect(&blob).expect("healed").as_slice(),
        b"secret"
    );
}

/// The marker is owner-only (0600) and holds just the source token.
#[test]
fn marker_is_owner_only() {
    let rig = Rig::new();
    rig.encryptor().protect(b"x").expect("protect");
    let mode = std::fs::metadata(rig.marker())
        .expect("marker meta")
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);
    assert!(!rig.dir.path().join("vault.keysource.tmp").exists());
}

/// A garbage marker counts as "not chosen": the next protect chooses again and rewrites it.
#[test]
fn corrupt_marker_is_treated_as_missing() {
    let rig = Rig::new();
    std::fs::write(rig.marker(), "\u{0}\u{1}not a source").expect("write garbage");
    assert_eq!(rig.chooser().remembered(), None);
    rig.encryptor().protect(b"x").expect("protect");
    assert_eq!(rig.chooser().remembered(), Some(KeySource::SecretService));
}

/// A deleted marker with the key still in the keyring adopts the keyring (an upgrade from the keyring-only version).
#[test]
fn missing_marker_with_a_keyring_key_adopts_the_keyring() {
    let rig = Rig::new();
    let key = [5u8; KEY_LEN];
    rig.keyring.store_key(&key).expect("seed keyring");
    let loaded = rig.chooser().load_key().expect("load").expect("key");
    assert_eq!(loaded.as_slice(), &key);
    assert_eq!(rig.chooser().remembered(), Some(KeySource::SecretService));
}

/// An existing vault whose keyring is down reports the keyring error instead of "key missing".
#[test]
fn legacy_vault_with_a_dead_keyring_reports_the_keyring() {
    let rig = Rig::new();
    std::fs::write(rig.dir.path().join("vault.bin"), b"old").expect("fake vault");
    rig.keyring.set_failure(Some(KeyStoreError::Locked));
    assert_eq!(
        rig.chooser().load_key().expect_err("keyring error"),
        KeyStoreError::Locked
    );
    assert_eq!(
        rig.chooser().remembered(),
        None,
        "nothing is decided by a failed read"
    );
}

/// Loading on a fresh install with no keyring decides nothing and finds no key.
#[test]
fn fresh_load_without_keyring_is_empty_and_decides_nothing() {
    let rig = Rig::new();
    rig.keyring.set_failure(Some(KeyStoreError::ServiceMissing));
    assert!(rig.chooser().load_key().expect("load").is_none());
    assert!(!rig.marker().exists());
}

/// A vault written under the machine key is ciphertext on disk and is rejected under another uid or machine.
#[test]
fn machine_key_vault_is_encrypted_and_bound() {
    let rig = Rig::new();
    rig.keyring.set_failure(Some(KeyStoreError::ServiceMissing));
    let vault = Vault::new(rig.dir.path(), Arc::new(rig.encryptor()));
    assert!(vault.set("session-cookie-value", "claude_auth_session"));
    let on_disk = std::fs::read(rig.dir.path().join("vault.bin")).expect("vault file");
    assert!(!on_disk.windows(14).any(|w| w == b"session-cookie"));
    let reopened = Vault::new(rig.dir.path(), Arc::new(rig.encryptor()));
    assert_eq!(
        reopened.value("claude_auth_session").as_deref(),
        Some("session-cookie-value")
    );
    // Same marker, different uid: the key differs and the blob does not open.
    let other_uid = AeadEncryptor::new(Arc::new(ChoosingKeyStore::new(
        rig.dir.path(),
        rig.keyring.clone(),
        rig.machine(4242),
    )));
    assert!(other_uid.unprotect(&on_disk).is_err());
}

/// A flipped byte in a machine-key blob is detected.
#[test]
fn tampered_machine_key_blob_is_rejected() {
    let rig = Rig::new();
    rig.keyring.set_failure(Some(KeyStoreError::ServiceMissing));
    let mut blob = rig.encryptor().protect(b"secret").expect("protect");
    let last = blob.len() - 1;
    blob[last] ^= 1;
    assert!(rig.encryptor().unprotect(&blob).is_err());
}

/// If neither the keyring nor the machine id works, `protect` fails with the keyring's error and writes no marker.
#[test]
fn no_keyring_and_no_machine_id_fails_cleanly() {
    let rig = Rig::new();
    rig.keyring.set_failure(Some(KeyStoreError::ServiceMissing));
    std::fs::remove_file(&rig.id_file).expect("remove id");
    let enc = rig.encryptor();
    assert!(enc.protect(b"x").is_err());
    assert_eq!(enc.last_error(), Some(KeyStoreError::ServiceMissing));
    assert!(!rig.marker().exists());
}

/// `store_key` on first use writes to the keyring and remembers it; with no
/// keyring it falls back to the machine key; once a source is remembered,
/// later stores and provisions go straight to it.
#[test]
fn store_key_chooses_then_follows_the_remembered_source() {
    let key = [7_u8; KEY_LEN];

    let rig = Rig::new();
    let chooser = rig.chooser();
    chooser.store_key(&key).expect("store in the keyring");
    assert_eq!(
        std::fs::read_to_string(rig.marker()).expect("marker"),
        "secret-service\n"
    );
    assert_eq!(rig.keyring.current_key().as_deref(), Some(&key[..]));
    // Remembered: the next store and a provision use the keyring directly.
    chooser.store_key(&[8_u8; KEY_LEN]).expect("store again");
    assert_eq!(
        rig.keyring.current_key().as_deref(),
        Some(&[8_u8; KEY_LEN][..])
    );
    assert_eq!(chooser.provision_key().expect("provision").len(), KEY_LEN);

    let rig = Rig::new();
    rig.keyring.set_failure(Some(KeyStoreError::ServiceMissing));
    rig.chooser().store_key(&key).expect("fall back");
    assert_eq!(
        std::fs::read_to_string(rig.marker()).expect("marker"),
        "machine-key\n"
    );
    assert!(rig.keyring.current_key().is_none());
}

/// When the key-source marker cannot be written (read-only data folder), the
/// choice fails with a typed error and leaves no temporary file behind.
#[test]
fn an_unwritable_marker_fails_the_choice_cleanly() {
    let rig = Rig::new();
    let dir = rig.dir.path();
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o500)).expect("chmod");
    let result = rig.chooser().store_key(&[1_u8; KEY_LEN]);
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)).expect("chmod back");
    if rustix::process::geteuid().is_root() {
        return; // root ignores the mode; nothing to assert
    }
    match result {
        Err(KeyStoreError::Other(message)) => {
            assert!(
                message.contains("could not record the key source"),
                "{message}"
            );
        }
        other => panic!("expected a marker error, got {other:?}"),
    }
    assert!(!rig.marker().exists());
    let leftovers: Vec<_> = std::fs::read_dir(dir)
        .expect("read dir")
        .filter_map(Result::ok)
        .filter(|e| {
            e.file_name()
                .to_string_lossy()
                .contains(KEY_SOURCE_FILE_NAME)
        })
        .collect();
    assert_eq!(leftovers.len(), 0, "{leftovers:?}");
}
