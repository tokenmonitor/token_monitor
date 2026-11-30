//! Launch at login through `SMAppService.mainApp`, as in the Swift app.
//!
//! The status mapping is pure and tested on every host; the AppKit call is in
//! `shell::login_item_mac`.

use tokenmon_platform::shell::LoginItemStatus;

/// `SMAppServiceStatus` raw values.
pub mod raw {
    /// `SMAppServiceStatusNotRegistered`.
    pub const NOT_REGISTERED: isize = 0;
    /// `SMAppServiceStatusEnabled`.
    pub const ENABLED: isize = 1;
    /// `SMAppServiceStatusRequiresApproval`.
    pub const REQUIRES_APPROVAL: isize = 2;
    /// `SMAppServiceStatusNotFound`.
    pub const NOT_FOUND: isize = 3;
}

/// The shared status for an `SMAppServiceStatus` value. "Not found" (no
/// registration known to the system) and unknown values read as not
/// registered, so the toggle offers to register.
///
/// ```
/// use tokenmon_macos::login_item::{raw, status_from_raw};
/// use tokenmon_platform::shell::LoginItemStatus;
/// assert_eq!(status_from_raw(raw::ENABLED), LoginItemStatus::Enabled);
/// assert_eq!(status_from_raw(raw::NOT_FOUND), LoginItemStatus::NotRegistered);
/// ```
pub fn status_from_raw(value: isize) -> LoginItemStatus {
    match value {
        raw::ENABLED => LoginItemStatus::Enabled,
        raw::REQUIRES_APPROVAL => LoginItemStatus::RequiresApproval,
        _ => LoginItemStatus::NotRegistered,
    }
}
