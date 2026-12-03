//! The Linux secret store: an AEAD [`Encryptor`](tokenmon_platform::secrets::Encryptor)
//! whose random key lives in the freedesktop Secret Service.
//!
//! * [`key_store`]: the [`KeyStore`] seam (`load_key`/`store_key`), the typed
//!   [`KeyStoreError`] with its translated, package-naming user message, and
//!   an in-memory [`FakeKeyStore`].
//! * [`aead`]: [`AeadEncryptor`], ChaCha20-Poly1305 with a fresh random nonce
//!   per encryption and an authenticated header; the blob codec is public and
//!   tested without any key store.
//! * [`secret_service`]: [`SecretServiceKeyStore`], the real adapter over
//!   `oo7` (GNOME Keyring, KWallet, KeePassXC, or the Secret portal inside a
//!   Flatpak).
//!
//! Why `oo7`: it speaks the Secret Service through `zbus` (pure Rust, no
//! GTK, no libsecret/C dependency), has a tokio runtime feature, builds on
//! macOS (so the whole crate tests off-Linux) and handles the Flatpak secret
//! portal as well. The `secret-service` crate would also work but pulls its
//! own crypto stack and has no sandbox support.
//!
//! If the Secret Service is missing, locked or refuses access the encryptor
//! fails; nothing is ever written in plaintext.

pub mod aead;
pub mod key_store;
pub mod secret_service;

pub use aead::{AeadEncryptor, BlobError, KEY_LEN, NONCE_LEN, open_blob, seal_blob};
pub use key_store::{FakeKeyStore, KeyStore, KeyStoreError};
pub use secret_service::{SecretServiceKeyStore, classify_oo7_error};

use std::sync::Arc;

/// The production encryptor: ChaCha20-Poly1305 keyed from the Secret Service.
///
/// Hand it to `Vault::new(dir, Arc::new(secret_service_encryptor()))` or
/// `VaultBacking::EncryptedFile`.
pub fn secret_service_encryptor() -> AeadEncryptor {
    AeadEncryptor::new(Arc::new(SecretServiceKeyStore::new()))
}
