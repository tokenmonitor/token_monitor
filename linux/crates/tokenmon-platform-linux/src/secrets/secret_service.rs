//! The real [`KeyStore`]: the freedesktop Secret Service through `oo7`.

use std::collections::HashMap;
use std::future::Future;

use oo7::zbus::{self, fdo};
use oo7::{Keyring, Secret};
use zeroize::Zeroizing;

use super::key_store::{KeyStore, KeyStoreError};

const LABEL: &str = "TokenMon vault key";

fn attributes() -> HashMap<String, String> {
    HashMap::from([
        ("application".to_owned(), "tokenmon".to_owned()),
        ("purpose".to_owned(), "vault-key".to_owned()),
    ])
}

/// Maps an `oo7` error to the typed [`KeyStoreError`].
///
/// A missing bus name or an unreachable bus is [`KeyStoreError::ServiceMissing`];
/// a locked collection or a dismissed unlock prompt is
/// [`KeyStoreError::Locked`] or [`KeyStoreError::Denied`].
pub fn classify_oo7_error(error: &oo7::Error) -> KeyStoreError {
    match error {
        oo7::Error::DBus(oo7::dbus::Error::ZBus(e)) => classify_zbus(e),
        oo7::Error::DBus(oo7::dbus::Error::Service(oo7::dbus::ServiceError::ZBus(e))) => {
            classify_zbus(e)
        }
        oo7::Error::DBus(oo7::dbus::Error::Service(oo7::dbus::ServiceError::IsLocked(_))) => {
            KeyStoreError::Locked
        }
        oo7::Error::DBus(oo7::dbus::Error::Dismissed) => KeyStoreError::Denied,
        oo7::Error::DBus(oo7::dbus::Error::IO(_)) => KeyStoreError::ServiceMissing,
        other => KeyStoreError::Other(other.to_string()),
    }
}

fn classify_zbus(error: &zbus::Error) -> KeyStoreError {
    match error {
        zbus::Error::FDO(fdo_error) => match **fdo_error {
            fdo::Error::ServiceUnknown(_)
            | fdo::Error::NameHasNoOwner(_)
            | fdo::Error::NoServer(_)
            | fdo::Error::Disconnected(_)
            | fdo::Error::IOError(_) => KeyStoreError::ServiceMissing,
            fdo::Error::AccessDenied(_) | fdo::Error::AuthFailed(_) => KeyStoreError::Denied,
            _ => KeyStoreError::Other(error.to_string()),
        },
        zbus::Error::Address(_) | zbus::Error::InputOutput(_) => KeyStoreError::ServiceMissing,
        _ => KeyStoreError::Other(error.to_string()),
    }
}

/// Runs `fut` to completion on a throwaway thread with its own current-thread
/// runtime, so the caller may be on any thread, inside a tokio runtime or not.
fn run_blocking<T: Send>(
    make: impl FnOnce() -> Box<dyn Future<Output = Result<T, KeyStoreError>> + Send> + Send,
) -> Result<T, KeyStoreError> {
    std::thread::scope(|scope| {
        scope
            .spawn(move || {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|e| KeyStoreError::Other(e.to_string()))?;
                runtime.block_on(Box::into_pin(make()))
            })
            .join()
            .unwrap_or_else(|_| Err(KeyStoreError::Other("keyring worker panicked".into())))
    })
}

/// The vault key kept as one Secret Service item
/// (`application=tokenmon`, `purpose=vault-key`) in the default collection.
///
/// Inside a Flatpak, `oo7` uses the Secret portal instead; the behavior is
/// the same from here.
#[derive(Debug, Default, Clone, Copy)]
pub struct SecretServiceKeyStore;

impl SecretServiceKeyStore {
    /// A store using the session's Secret Service.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

impl KeyStore for SecretServiceKeyStore {
    fn load_key(&self) -> Result<Option<Zeroizing<Vec<u8>>>, KeyStoreError> {
        run_blocking(|| {
            Box::new(async {
                let keyring = Keyring::new().await.map_err(|e| classify_oo7_error(&e))?;
                keyring.unlock().await.map_err(|e| classify_oo7_error(&e))?;
                let items = keyring
                    .search_items(&attributes())
                    .await
                    .map_err(|e| classify_oo7_error(&e))?;
                match items.first() {
                    Some(item) => {
                        let secret = item.secret().await.map_err(|e| classify_oo7_error(&e))?;
                        Ok(Some(Zeroizing::new(secret.as_bytes().to_vec())))
                    }
                    None => Ok(None),
                }
            })
        })
    }

    fn store_key(&self, key: &[u8]) -> Result<(), KeyStoreError> {
        let key = Zeroizing::new(key.to_vec());
        run_blocking(move || {
            Box::new(async move {
                let keyring = Keyring::new().await.map_err(|e| classify_oo7_error(&e))?;
                keyring.unlock().await.map_err(|e| classify_oo7_error(&e))?;
                keyring
                    .create_item(LABEL, &attributes(), Secret::blob(&*key), true)
                    .await
                    .map_err(|e| classify_oo7_error(&e))
            })
        })
    }
}
