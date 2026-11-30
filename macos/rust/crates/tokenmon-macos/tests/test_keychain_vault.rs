#![allow(clippy::unwrap_used)]
//! The vault's Keychain item: the item the Swift app uses, its status
//! messages, and (only with `TOKENMON_LIVE_KEYCHAIN=1`) a round trip through
//! the real login Keychain under a throwaway service.

use tokenmon_macos::keychain::{
    ITEM_NOT_FOUND, VAULT_ACCOUNT, VAULT_LABEL, VAULT_SERVICE, describe_status,
};

/// The item is the Swift app's (`KeychainVault.service` / `vaultAccount`), so
/// an upgrade keeps every sign-in.
#[test]
fn the_item_is_the_swift_apps() {
    assert_eq!(VAULT_SERVICE, "com.modelmonitor.app.credentials");
    assert_eq!(VAULT_ACCOUNT, "vault");
    assert_eq!(VAULT_LABEL, "TokenMon (vault)");
    assert_eq!(ITEM_NOT_FOUND, -25300);
}

/// Denials read as denials; other statuses keep their code and nothing else.
#[test]
fn statuses_are_described_without_secrets() {
    for denied in [-25293, -25308, -128] {
        assert_eq!(
            describe_status(denied),
            "access to the Keychain item was denied"
        );
    }
    assert_eq!(
        describe_status(-34018),
        "the Keychain returned status -34018"
    );
}

/// Live: add, update and read back an item under a unique service, then
/// delete it. Skipped unless `TOKENMON_LIVE_KEYCHAIN=1`.
#[cfg(target_os = "macos")]
#[test]
fn live_round_trip_through_the_login_keychain() {
    use tokenmon_macos::shell::keychain_mac::KeychainVaultStore;
    use tokenmon_platform::secrets::VaultStore;
    if std::env::var("TOKENMON_LIVE_KEYCHAIN").as_deref() != Ok("1") {
        return;
    }
    let service = format!("com.modelmonitor.test.{}", std::process::id());
    let store = KeychainVaultStore::new(&service, "vault");
    assert!(store.load().unwrap().is_none());
    store.save(br#"{"entries":{"a":"1"}}"#).unwrap();
    store.save(br#"{"entries":{"a":"2"}}"#).unwrap();
    let read = store.load().unwrap().unwrap();
    assert_eq!(read.as_slice(), br#"{"entries":{"a":"2"}}"#);
    security_framework::passwords::delete_generic_password(&service, "vault").unwrap();
    assert!(store.load().unwrap().is_none());
}
