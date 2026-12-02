//! The Keychain item that holds the vault, shared with the Swift app.
//!
//! The Swift app keeps every provider secret in one generic-password item
//! (service [`VAULT_SERVICE`], account [`VAULT_ACCOUNT`]) whose data is the
//! vault JSON `{"entries": {"<prefix><key>": "<secret>"}}`. The Rust app reads
//! and writes that same item (`shell::keychain_mac`), so an upgrade from the
//! Swift app keeps every sign-in. No value ever reaches a log or an error.

/// Keychain service of the vault item.
pub const VAULT_SERVICE: &str = "com.modelmonitor.app.credentials";
/// Account of the vault item inside that service.
pub const VAULT_ACCOUNT: &str = "vault";
/// Label shown for the item in Keychain Access (the Swift app's label).
pub const VAULT_LABEL: &str = "TokenMon (vault)";

/// `errSecItemNotFound`.
pub const ITEM_NOT_FOUND: i32 = -25300;

/// A Keychain status as a message without secret material.
///
/// ```
/// use tokenmon_macos::keychain::describe_status;
/// assert_eq!(describe_status(-128), "access to the Keychain item was denied");
/// assert_eq!(describe_status(-25299), "the Keychain returned status -25299");
/// ```
pub fn describe_status(status: i32) -> String {
    match status {
        // errSecAuthFailed, errSecInteractionNotAllowed, errSecUserCanceled.
        -25293 | -25308 | -128 => "access to the Keychain item was denied".to_owned(),
        code => format!("the Keychain returned status {code}"),
    }
}
