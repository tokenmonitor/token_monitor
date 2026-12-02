//! The "Are you sure you want to ...?" alert shown before the menu's Quit.

use objc2::MainThreadMarker;
use objc2_app_kit::{NSAlert, NSAlertFirstButtonReturn, NSApplication};
use objc2_foundation::NSString;

/// Shows `question` with Yes and Cancel; true on Yes. Blocks until the user
/// answers.
pub fn confirm(mtm: MainThreadMarker, question: &str) -> bool {
    let app = NSApplication::sharedApplication(mtm);
    #[allow(deprecated)]
    app.activateIgnoringOtherApps(true);
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(question));
    alert.addButtonWithTitle(&NSString::from_str(&tokenmon_core::confirm::yes()));
    alert.addButtonWithTitle(&NSString::from_str(&tokenmon_core::confirm::cancel()));
    alert.runModal() == NSAlertFirstButtonReturn
}

/// Shows the Keychain explainer: heading, body, a "don't show again"
/// checkbox and one button. True when the box was ticked.
pub fn explain(mtm: MainThreadMarker, notice: &crate::keychain_notice::Notice) -> bool {
    let app = NSApplication::sharedApplication(mtm);
    #[allow(deprecated)]
    app.activateIgnoringOtherApps(true);
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(&notice.title));
    alert.setInformativeText(&NSString::from_str(&notice.body));
    alert.addButtonWithTitle(&NSString::from_str(&notice.button));
    alert.setShowsSuppressionButton(true);
    let ticked = alert.suppressionButton().map(|b| {
        b.setTitle(&NSString::from_str(&notice.checkbox));
        b
    });
    alert.runModal();
    ticked.is_some_and(|b| b.state() == objc2_app_kit::NSControlStateValueOn)
}
