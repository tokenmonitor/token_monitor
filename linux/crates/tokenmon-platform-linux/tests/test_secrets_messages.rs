#![cfg_attr(not(unix), allow(missing_docs))]
#![cfg(unix)]
//! User-facing keyring errors: typed, translated and naming the package to install.

use oo7::zbus::{self, fdo};
use tokenmon_platform_linux::secrets::{KeyStoreError, classify_oo7_error};

/// A missing Secret Service tells the user to install gnome-keyring or KWallet.
#[test]
fn missing_service_message_names_the_packages() {
    let m = KeyStoreError::ServiceMissing.user_message();
    assert!(m.contains("gnome-keyring"), "{m}");
    assert!(m.contains("kwalletmanager"), "{m}");
}

/// Locked, denied and other failures each have their own message, and the
/// generic one carries the detail.
#[test]
fn other_messages_differ_and_carry_detail() {
    let locked = KeyStoreError::Locked.user_message();
    let denied = KeyStoreError::Denied.user_message();
    let other = KeyStoreError::Other("bus exploded".into()).user_message();
    assert_ne!(locked, denied);
    assert!(other.contains("bus exploded"));
    assert!(other.contains("never stores credentials unencrypted"));
}

fn dbus(e: zbus::Error) -> oo7::Error {
    oo7::Error::DBus(oo7::dbus::Error::ZBus(e))
}

/// A service that is not on the bus classifies as missing.
#[test]
fn unknown_service_is_missing() {
    let e = dbus(zbus::Error::FDO(Box::new(fdo::Error::ServiceUnknown(
        "x".into(),
    ))));
    assert_eq!(classify_oo7_error(&e), KeyStoreError::ServiceMissing);
    let e = dbus(zbus::Error::FDO(Box::new(fdo::Error::NameHasNoOwner(
        "x".into(),
    ))));
    assert_eq!(classify_oo7_error(&e), KeyStoreError::ServiceMissing);
}

/// Access denied, a dismissed prompt and a locked collection map to their variants.
#[test]
fn denied_dismissed_and_locked_are_distinguished() {
    let e = dbus(zbus::Error::FDO(Box::new(fdo::Error::AccessDenied(
        "x".into(),
    ))));
    assert_eq!(classify_oo7_error(&e), KeyStoreError::Denied);
    let e = oo7::Error::DBus(oo7::dbus::Error::Dismissed);
    assert_eq!(classify_oo7_error(&e), KeyStoreError::Denied);
    let e = oo7::Error::DBus(oo7::dbus::Error::Service(
        oo7::dbus::ServiceError::IsLocked("c".into()),
    ));
    assert_eq!(classify_oo7_error(&e), KeyStoreError::Locked);
}

/// Anything else is reported as a generic error with its text.
#[test]
fn unknown_errors_are_generic() {
    let e = oo7::Error::DBus(oo7::dbus::Error::Deleted);
    assert!(matches!(classify_oo7_error(&e), KeyStoreError::Other(_)));
}
