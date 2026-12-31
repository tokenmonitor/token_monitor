//! The Mac's end of iPhone sync: its key and the marks of its sign-ins, kept
//! in the vault and nowhere else. Sync is on while there is a key.

use std::sync::Arc;

use tokenmon_core::history_sync::{SignInMark, SyncKey, pairing_code, read_pairing_code};
use tokenmon_core::{AuthEvent, AuthEventListener, ProviderId};
use tokenmon_platform::secrets::Vault;

/// The key, as the text of its pairing code.
const KEY_ACCOUNT: &str = "phone_sync_key";
/// The providers whose history carries a sign-in mark.
const MARKED: [ProviderId; 2] = [ProviderId::Claude, ProviderId::Grok];

fn mark_account(provider: ProviderId) -> String {
    format!("phone_sync_mark_{}", provider.as_str())
}

/// Why sync could not be turned on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum TurnOnError {
    /// The system gave no random bytes.
    #[error("no random bytes from the system")]
    NoKey,
    /// The vault would not keep the key.
    #[error("the key could not be saved")]
    NotSaved,
}

/// The vault would not remove the key: sync is still on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the key could not be removed")]
pub struct TurnOffError;

/// The Mac's secrets for iPhone sync.
#[derive(Debug)]
pub struct PhoneSync {
    vault: Arc<Vault>,
}

impl PhoneSync {
    /// The secrets in `vault`. Nothing is read until asked for.
    pub fn new(vault: Arc<Vault>) -> Self {
        Self { vault }
    }

    /// The key, while sync is on.
    pub fn key(&self) -> Option<SyncKey> {
        read_pairing_code(&self.vault.value(KEY_ACCOUNT)?).ok()
    }

    /// Turns sync on. A key already there is kept, so paired phones stay
    /// paired.
    ///
    /// # Errors
    /// See [`TurnOnError`]; sync is then off.
    pub fn turn_on(&self) -> Result<SyncKey, TurnOnError> {
        if let Some(key) = self.key() {
            return Ok(key);
        }
        let key = SyncKey::generate().map_err(|_| TurnOnError::NoKey)?;
        if self.vault.set(&pairing_code(&key), KEY_ACCOUNT) {
            Ok(key)
        } else {
            Err(TurnOnError::NotSaved)
        }
    }

    /// Turns sync off and forgets the key and the marks, so that no paired
    /// phone can read what a later key seals.
    ///
    /// # Errors
    /// The vault kept the key, so sync is still on. The vault tries again when
    /// it is next opened.
    pub fn turn_off(&self) -> Result<(), TurnOffError> {
        self.vault.remove(KEY_ACCOUNT);
        for provider in MARKED {
            self.vault.remove(&mark_account(provider));
        }
        match self.key() {
            None => Ok(()),
            Some(_) => Err(TurnOffError),
        }
    }

    /// The mark of the current sign-in to `provider`, made on first need;
    /// `None` when it cannot be kept.
    pub fn mark(&self, provider: ProviderId) -> Option<SignInMark> {
        let account = mark_account(provider);
        let kept = self.vault.value(&account);
        if let Some(mark) = kept.and_then(|text| serde_json::from_str(&text).ok()) {
            return Some(mark);
        }
        let mark = SignInMark::generate().ok()?;
        let text = serde_json::to_string(&mark).ok()?;
        self.vault.set(&text, &account).then_some(mark)
    }

    /// Ends the mark of `provider`'s sign-in: signed out, or signed in anew.
    /// Grok's mark also ends with Cursor's sign-in, whose readings are the
    /// shared pool's.
    pub fn sign_in_changed(&self, provider: ProviderId) {
        let provider = provider.sign_in_provider();
        self.vault.remove(&mark_account(provider));
        if provider == ProviderId::Cursor {
            self.vault.remove(&mark_account(ProviderId::Grok));
        }
    }
}

/// Ends a sign-in's mark when its session says the account has gone.
#[derive(Debug)]
pub struct EndMark {
    /// Where the mark is kept.
    pub sync: Arc<PhoneSync>,
    /// Whose sign-in is watched.
    pub provider: ProviderId,
}

impl AuthEventListener for EndMark {
    fn on_auth_event(&self, event: AuthEvent) {
        match event {
            AuthEvent::AccountReset | AuthEvent::SignedOut => {
                self.sync.sign_in_changed(self.provider);
            }
        }
    }
}
