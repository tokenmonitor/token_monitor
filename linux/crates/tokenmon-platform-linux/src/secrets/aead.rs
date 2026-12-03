//! ChaCha20-Poly1305 blob codec and the [`Encryptor`] built on it.
//!
//! Blob layout: `"TMV1"` (magic) | `0x01` (algorithm) | 12-byte random nonce |
//! ciphertext with the 16-byte Poly1305 tag. The first five bytes are the
//! header and are authenticated as associated data, so a flipped header byte
//! fails like a flipped ciphertext byte.

use std::sync::{Arc, Mutex, PoisonError};

use chacha20poly1305::aead::{Aead, AeadCore, KeyInit, OsRng, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use thiserror::Error;
use tokenmon_platform::secrets::{CryptError, Encryptor};
use zeroize::Zeroizing;

use super::key_store::{KeyStore, KeyStoreError};

/// Key length in bytes (256 bits).
pub const KEY_LEN: usize = 32;
/// Nonce length in bytes.
pub const NONCE_LEN: usize = 12;
const MAGIC: &[u8; 4] = b"TMV1";
const ALGORITHM_CHACHA20_POLY1305: u8 = 1;
const HEADER_LEN: usize = 5;
const TAG_LEN: usize = 16;

/// Why a blob could not be sealed or opened. Carries no secret.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum BlobError {
    /// The key is not [`KEY_LEN`] bytes.
    #[error("the key must be 32 bytes")]
    BadKeyLength,
    /// Too short, wrong magic or unknown algorithm: not one of our blobs.
    #[error("not a TokenMon vault blob")]
    NotABlob,
    /// The tag did not verify: wrong key or modified data.
    #[error("authentication failed (wrong key or modified data)")]
    Authentication,
    /// The system random source failed or encryption was refused.
    #[error("encryption failed")]
    Encrypt,
}

fn header() -> [u8; HEADER_LEN] {
    let mut h = [0u8; HEADER_LEN];
    h[..4].copy_from_slice(MAGIC);
    h[4] = ALGORITHM_CHACHA20_POLY1305;
    h
}

fn cipher(key: &[u8]) -> Result<ChaCha20Poly1305, BlobError> {
    if key.len() != KEY_LEN {
        return Err(BlobError::BadKeyLength);
    }
    Ok(ChaCha20Poly1305::new(Key::from_slice(key)))
}

/// Encrypts `plain` under `key` with a fresh random nonce.
///
/// # Errors
/// [`BlobError::BadKeyLength`] for a key that is not 32 bytes;
/// [`BlobError::Encrypt`] when the AEAD refuses.
pub fn seal_blob(key: &[u8], plain: &[u8]) -> Result<Vec<u8>, BlobError> {
    let cipher = cipher(key)?;
    let nonce = ChaCha20Poly1305::generate_nonce(&mut OsRng);
    let head = header();
    let ct = cipher
        .encrypt(
            &nonce,
            Payload {
                msg: plain,
                aad: &head,
            },
        )
        .map_err(|_| BlobError::Encrypt)?;
    let mut out = Vec::with_capacity(HEADER_LEN + NONCE_LEN + ct.len());
    out.extend_from_slice(&head);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&ct);
    Ok(out)
}

/// Decrypts a blob made by [`seal_blob`]; the plaintext is wiped on drop.
///
/// # Errors
/// [`BlobError::NotABlob`] for foreign data, [`BlobError::Authentication`]
/// for a wrong key or any modified byte.
pub fn open_blob(key: &[u8], blob: &[u8]) -> Result<Zeroizing<Vec<u8>>, BlobError> {
    let cipher = cipher(key)?;
    if blob.len() < HEADER_LEN + NONCE_LEN + TAG_LEN || blob[..HEADER_LEN] != header() {
        return Err(BlobError::NotABlob);
    }
    let (head, rest) = blob.split_at(HEADER_LEN);
    let (nonce, ct) = rest.split_at(NONCE_LEN);
    cipher
        .decrypt(Nonce::from_slice(nonce), Payload { msg: ct, aad: head })
        .map(Zeroizing::new)
        .map_err(|_| BlobError::Authentication)
}

/// [`Encryptor`] keeping a random 256-bit key in a [`KeyStore`].
///
/// The key is created on the first `protect` (never on `unprotect`: a vault
/// whose key is gone must stay unreadable, not be silently re-keyed), cached
/// in memory in a [`Zeroizing`] buffer and wiped on drop.
pub struct AeadEncryptor {
    keys: Arc<dyn KeyStore>,
    cached: Mutex<Option<Zeroizing<Vec<u8>>>>,
    last_error: Mutex<Option<KeyStoreError>>,
}

impl AeadEncryptor {
    /// An encryptor whose key lives in `keys`.
    #[must_use]
    pub fn new(keys: Arc<dyn KeyStore>) -> Self {
        Self {
            keys,
            cached: Mutex::new(None),
            last_error: Mutex::new(None),
        }
    }

    /// The most recent key-store failure, for the sign-in message
    /// ([`KeyStoreError::user_message`]). Cleared by the next success.
    #[must_use]
    pub fn last_error(&self) -> Option<KeyStoreError> {
        self.last_error
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn record<T>(&self, r: Result<T, KeyStoreError>) -> Result<T, CryptError> {
        let mut slot = self
            .last_error
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        match r {
            Ok(v) => {
                *slot = None;
                Ok(v)
            }
            Err(e) => {
                let msg = e.to_string();
                *slot = Some(e);
                Err(CryptError(msg))
            }
        }
    }

    fn key(&self, create: bool) -> Result<Zeroizing<Vec<u8>>, CryptError> {
        let mut cached = self.cached.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(k) = cached.as_ref() {
            return Ok(k.clone());
        }
        let loaded = self.record(self.keys.load_key())?;
        let key = match loaded {
            Some(k) if k.len() == KEY_LEN => k,
            Some(_) => return Err(CryptError("stored key has the wrong length".into())),
            None if create => {
                let fresh = self.record(self.keys.provision_key())?;
                if fresh.len() != KEY_LEN {
                    return Err(CryptError("provisioned key has the wrong length".into()));
                }
                fresh
            }
            None => return Err(CryptError("the vault key is missing".into())),
        };
        *cached = Some(key.clone());
        Ok(key)
    }
}

impl Encryptor for AeadEncryptor {
    fn protect(&self, plain: &[u8]) -> Result<Vec<u8>, CryptError> {
        let key = self.key(true)?;
        seal_blob(&key, plain).map_err(|e| CryptError(e.to_string()))
    }

    fn unprotect(&self, blob: &[u8]) -> Result<Zeroizing<Vec<u8>>, CryptError> {
        let key = self.key(false)?;
        open_blob(&key, blob).map_err(|e| CryptError(e.to_string()))
    }
}
