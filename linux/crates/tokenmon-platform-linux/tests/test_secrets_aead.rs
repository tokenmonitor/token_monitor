#![cfg_attr(not(unix), allow(missing_docs))]
#![cfg(unix)]
//! The AEAD blob codec and the key-store-backed encryptor, with a fake key store.

use std::sync::Arc;

use tokenmon_platform::secrets::{Encryptor, Vault};
use tokenmon_platform_linux::secrets::{
    AeadEncryptor, BlobError, FakeKeyStore, KEY_LEN, KeyStoreError, NONCE_LEN, open_blob, seal_blob,
};
use zeroize::Zeroizing;

const KEY: [u8; KEY_LEN] = [7u8; KEY_LEN];

fn encryptor() -> (Arc<FakeKeyStore>, AeadEncryptor) {
    let keys = Arc::new(FakeKeyStore::new());
    (Arc::clone(&keys), AeadEncryptor::new(keys))
}

/// Sealing then opening with the same key returns the plaintext, and the blob
/// does not contain the plaintext.
#[test]
fn seal_open_round_trip() {
    let blob = seal_blob(&KEY, b"cookie=hunter2").expect("seal");
    assert!(!blob.windows(6).any(|w| w == b"hunter"));
    let plain = open_blob(&KEY, &blob).expect("open");
    assert_eq!(plain.as_slice(), b"cookie=hunter2");
}

/// Two encryptions of the same plaintext differ, because each uses a fresh nonce.
#[test]
fn every_seal_uses_a_fresh_nonce() {
    let a = seal_blob(&KEY, b"same").expect("seal a");
    let b = seal_blob(&KEY, b"same").expect("seal b");
    assert_ne!(a, b);
    assert_ne!(a[5..5 + NONCE_LEN], b[5..5 + NONCE_LEN]);
}

/// Flipping any single byte of a blob (header, nonce, ciphertext or tag) is detected.
#[test]
fn every_flipped_byte_fails_to_open() {
    let blob = seal_blob(&KEY, b"payload").expect("seal");
    for i in 0..blob.len() {
        let mut bad = blob.clone();
        bad[i] ^= 0x01;
        assert!(open_blob(&KEY, &bad).is_err(), "byte {i} went unnoticed");
    }
}

/// A changed header fails as "not a blob" and a changed body as an authentication failure.
#[test]
fn tamper_errors_are_typed() {
    let blob = seal_blob(&KEY, b"payload").expect("seal");
    let mut head = blob.clone();
    head[0] ^= 1;
    assert_eq!(open_blob(&KEY, &head).unwrap_err(), BlobError::NotABlob);
    let mut body = blob;
    let last = body.len() - 1;
    body[last] ^= 1;
    assert_eq!(
        open_blob(&KEY, &body).unwrap_err(),
        BlobError::Authentication
    );
}

/// Truncated and empty blobs are rejected rather than panicking.
#[test]
fn truncated_blobs_are_rejected() {
    let blob = seal_blob(&KEY, b"payload").expect("seal");
    for len in [0, 4, 5, 17, blob.len() - 1] {
        assert!(open_blob(&KEY, &blob[..len]).is_err(), "len {len}");
    }
}

/// Opening with a different key fails authentication.
#[test]
fn wrong_key_fails() {
    let blob = seal_blob(&KEY, b"payload").expect("seal");
    let other = [9u8; KEY_LEN];
    assert_eq!(
        open_blob(&other, &blob).unwrap_err(),
        BlobError::Authentication
    );
}

/// Keys that are not 32 bytes are refused up front.
#[test]
fn bad_key_length_is_refused() {
    assert_eq!(
        seal_blob(&[1u8; 16], b"x").unwrap_err(),
        BlobError::BadKeyLength
    );
    assert_eq!(
        open_blob(&[1u8; 33], b"x").unwrap_err(),
        BlobError::BadKeyLength
    );
}

/// The first `protect` creates and stores a 32-byte key once; later calls reuse it.
#[test]
fn key_is_created_once_and_reused() {
    let (keys, enc) = encryptor();
    enc.protect(b"one").expect("protect one");
    enc.protect(b"two").expect("protect two");
    assert_eq!(keys.store_calls(), 1);
    assert_eq!(keys.load_calls(), 1);
    assert_eq!(keys.current_key().expect("key stored").len(), KEY_LEN);
}

/// A new encryptor over the same key store decrypts what an earlier one sealed
/// (the key survives a restart).
#[test]
fn key_persists_across_encryptors() {
    let (keys, first) = encryptor();
    let blob = first.protect(b"secret").expect("protect");
    let second = AeadEncryptor::new(keys);
    assert_eq!(
        second.unprotect(&blob).expect("unprotect").as_slice(),
        b"secret"
    );
}

/// Encryptors over different key stores cannot read each other's blobs.
#[test]
fn encryptor_with_another_key_cannot_decrypt() {
    let (_, a) = encryptor();
    let (_, b) = encryptor();
    let blob = a.protect(b"secret").expect("protect");
    assert!(b.unprotect(&blob).is_err());
}

/// `unprotect` never invents a key: with no stored key it fails and stores nothing.
#[test]
fn unprotect_without_a_key_fails_and_does_not_create_one() {
    let (keys, enc) = encryptor();
    let blob = seal_blob(&KEY, b"x").expect("seal");
    assert!(enc.unprotect(&blob).is_err());
    assert_eq!(keys.store_calls(), 0);
    assert!(keys.current_key().is_none());
}

/// A stored key of the wrong length is rejected.
#[test]
fn malformed_stored_key_is_rejected() {
    let enc = AeadEncryptor::new(Arc::new(FakeKeyStore::with_key(b"short")));
    assert!(enc.protect(b"x").is_err());
}

/// Every key-store failure fails `protect` (no plaintext fallback) and is
/// reported through `last_error`; a healed store clears it.
#[test]
fn key_store_failures_never_fall_back_to_plaintext() {
    for failure in [
        KeyStoreError::ServiceMissing,
        KeyStoreError::Locked,
        KeyStoreError::Denied,
        KeyStoreError::Other("boom".into()),
    ] {
        let (keys, enc) = encryptor();
        keys.set_failure(Some(failure.clone()));
        assert!(enc.protect(b"secret").is_err());
        assert_eq!(enc.last_error(), Some(failure));
        keys.set_failure(None);
        let blob = enc.protect(b"secret").expect("healed");
        assert!(!blob.windows(6).any(|w| w == b"secret"));
        assert_eq!(enc.last_error(), None);
    }
}

/// The decrypted plaintext comes back in a zeroizing buffer that can be wiped.
#[test]
fn plaintext_is_returned_zeroizing() {
    let (_, enc) = encryptor();
    let blob = enc.protect(b"secret").expect("protect");
    let mut plain: Zeroizing<Vec<u8>> = enc.unprotect(&blob).expect("unprotect");
    zeroize::Zeroize::zeroize(&mut *plain);
    assert!(plain.is_empty());
}

/// The vault round-trips secrets through the encryptor and the file on disk is not plaintext.
#[test]
fn vault_round_trip_with_fake_key_store() {
    let dir = tempfile::tempdir().expect("tempdir");
    let (keys, enc) = encryptor();
    let vault = Vault::new(dir.path(), Arc::new(enc));
    assert!(vault.set("session-cookie-value", "claude_auth_session"));
    let on_disk = std::fs::read(dir.path().join("vault.bin")).expect("vault file");
    assert!(!on_disk.windows(14).any(|w| w == b"session-cookie"));
    let reopened = Vault::new(dir.path(), Arc::new(AeadEncryptor::new(keys)));
    assert_eq!(
        reopened.value("claude_auth_session").as_deref(),
        Some("session-cookie-value")
    );
}

/// A vault whose key store is unavailable refuses to save: the sign-in fails instead
/// of storing anything.
#[test]
fn vault_refuses_writes_when_the_keyring_is_missing() {
    let dir = tempfile::tempdir().expect("tempdir");
    let (keys, enc) = encryptor();
    keys.set_failure(Some(KeyStoreError::ServiceMissing));
    let vault = Vault::new(dir.path(), Arc::new(enc));
    assert!(!vault.set("v", "claude_auth_session"));
    assert!(!dir.path().join("vault.bin").exists());
}

/// A tampered `vault.bin` locks the vault for the process instead of returning data.
#[test]
fn vault_with_a_tampered_file_is_unavailable() {
    let dir = tempfile::tempdir().expect("tempdir");
    let (keys, enc) = encryptor();
    assert!(Vault::new(dir.path(), Arc::new(enc)).set("v", "acct"));
    let path = dir.path().join("vault.bin");
    let mut bytes = std::fs::read(&path).expect("read");
    let mid = bytes.len() / 2;
    bytes[mid] ^= 0xff;
    std::fs::write(&path, bytes).expect("write");
    let vault = Vault::new(dir.path(), Arc::new(AeadEncryptor::new(keys)));
    assert!(vault.is_unavailable());
    assert_eq!(vault.value("acct"), None);
}
