//! The vault encryption of an isolated run (`--mock-openrouter` or
//! `--no-keychain`): a key that lives only in this process.
//!
//! A normal run keeps the vault in the Keychain item (`keychain`). An isolated
//! run must not touch that item, so its vault file is sealed with a random
//! per-process key: it is unreadable after the process exits, and credentials
//! are re-entered (environment variable or file) at every start.

use sha2::{Digest, Sha256};
use tokenmon_platform::secrets::{CryptError, Encryptor};
use zeroize::Zeroizing;

const MAGIC: &[u8] = b"TMEPH1:";

/// Seals blobs with a SHA-256 counter-mode keystream keyed per process.
///
/// This is not a cipher recommendation: it only keeps an isolated run's
/// secrets out of plaintext files while that process runs.
pub struct EphemeralEncryptor {
    key: [u8; 32],
}

impl EphemeralEncryptor {
    /// An encryptor with the given 32-byte key (use [`Self::random`] in the app).
    pub const fn with_key(key: [u8; 32]) -> Self {
        Self { key }
    }

    /// A fresh random key read from the OS entropy source.
    ///
    /// # Errors
    /// The entropy source could not be read.
    pub fn random() -> std::io::Result<Self> {
        use std::io::Read;
        let mut key = [0_u8; 32];
        std::fs::File::open("/dev/urandom")?.read_exact(&mut key)?;
        Ok(Self { key })
    }

    fn keystream_xor(&self, data: &[u8]) -> Vec<u8> {
        data.chunks(32)
            .enumerate()
            .flat_map(|(i, chunk)| {
                let block = Sha256::new()
                    .chain_update(self.key)
                    .chain_update((i as u64).to_le_bytes())
                    .finalize();
                chunk
                    .iter()
                    .zip(block)
                    .map(|(d, k)| d ^ k)
                    .collect::<Vec<u8>>()
            })
            .collect()
    }
}

impl Encryptor for EphemeralEncryptor {
    fn protect(&self, plain: &[u8]) -> Result<Vec<u8>, CryptError> {
        let mut out = MAGIC.to_vec();
        out.extend(self.keystream_xor(plain));
        Ok(out)
    }

    fn unprotect(&self, blob: &[u8]) -> Result<Zeroizing<Vec<u8>>, CryptError> {
        let body = blob
            .strip_prefix(MAGIC)
            .ok_or_else(|| CryptError("not a blob of this process".into()))?;
        Ok(Zeroizing::new(self.keystream_xor(body)))
    }
}
