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
//! * [`machine_key`] and [`choosing`]: the fallback for desktops without a
//!   keyring. [`ChoosingKeyStore`] uses the Secret Service on the first
//!   protect when it is reachable and unlocked, else a key derived from the
//!   machine id ([`MachineKeyStore`]), and remembers the choice in
//!   `vault.keysource` so the key never flips. The machine key has the same
//!   practical strength as Windows DPAPI user scope (any process running as
//!   the user can decrypt) and is weaker than a locked keyring.
//!
//! Once the keyring is the remembered source and it is missing, locked or
//! refuses access, the encryptor fails with the typed error; nothing is ever
//! written in plaintext.

pub mod aead;
pub mod choosing;
pub mod key_store;
pub mod machine_key;
pub mod secret_service;

pub use aead::{AeadEncryptor, BlobError, KEY_LEN, NONCE_LEN, open_blob, seal_blob};
pub use choosing::{ChoosingKeyStore, KEY_SOURCE_FILE_NAME, KeySource};
pub use key_store::{FakeKeyStore, KeyStore, KeyStoreError};
pub use machine_key::MachineKeyStore;
pub use secret_service::{SecretServiceKeyStore, classify_oo7_error};

use std::sync::Arc;

/// The production encryptor: ChaCha20-Poly1305 keyed from the Secret Service
/// when there is one, else from the machine key (chosen once, remembered in
/// `vault.keysource` next to the vault).
///
/// Hand it to `Vault::new(dir, Arc::new(secret_service_encryptor()))` or
/// `VaultBacking::EncryptedFile`. Without a resolvable data directory (no
/// `HOME`) it uses the Secret Service alone, as before.
pub fn secret_service_encryptor() -> AeadEncryptor {
    let secret_service: Arc<dyn KeyStore> = Arc::new(SecretServiceKeyStore::new());
    match crate::paths::LinuxPaths::production() {
        Ok(paths) => AeadEncryptor::new(Arc::new(ChoosingKeyStore::new(
            &paths.data_dir(),
            secret_service,
            Arc::new(MachineKeyStore::new()),
        ))),
        Err(_) => AeadEncryptor::new(secret_service),
    }
}
