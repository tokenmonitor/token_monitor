//! The "Are you sure you want to ...?" alert shown before the menu's Quit.

use objc2::MainThreadMarker;
use objc2_app_kit::{NSAlert, NSAlertFirstButtonReturn, NSApplication};
use objc2_foundation::NSString;

/// Asks "Are you sure you want to `action`?" with Yes and Cancel; true on Yes.
/// Blocks until the user answers.
pub fn confirm(mtm: MainThreadMarker, action: &str) -> bool {
    let app = NSApplication::sharedApplication(mtm);
    #[allow(deprecated)]
    app.activateIgnoringOtherApps(true);
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(&tokenmon_core::confirm::question(
        action,
    )));
    alert.addButtonWithTitle(&NSString::from_str("Yes"));
    alert.addButtonWithTitle(&NSString::from_str("Cancel"));
    alert.runModal() == NSAlertFirstButtonReturn
}
