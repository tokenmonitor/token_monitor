//! The Dock icon while a window is open, as the Swift app's `AppDelegate`
//! does it: Settings and sign-in windows switch the app to a regular app
//! (Dock icon, Command-Tab), and once none is left on screen it returns to a
//! menu bar agent after a short grace period.

use std::cell::Cell;
use std::time::Duration;

use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};

/// How long a closed window may take to be replaced before the Dock icon goes.
const HIDE_GRACE: Duration = Duration::from_millis(250);

/// Window levels above this are the menu bar panel, not user windows.
const NORMAL_WINDOW_LEVEL: isize = 0;

thread_local! {
    /// Bumped by every reveal, so a hide scheduled before it is dropped.
    static GENERATION: Cell<u64> = const { Cell::new(0) };
}

/// Shows the Dock icon and brings the app forward for a user-opened window.
pub fn reveal(mtm: MainThreadMarker) {
    GENERATION.with(|g| g.set(g.get() + 1));
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
    #[allow(deprecated)]
    app.activateIgnoringOtherApps(true);
}

/// Hides the Dock icon once no user window is visible, after [`HIDE_GRACE`].
pub fn hide_if_no_windows() {
    let generation = GENERATION.with(Cell::get);
    slint::Timer::single_shot(HIDE_GRACE, move || {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        if GENERATION.with(Cell::get) != generation {
            return;
        }
        let app = NSApplication::sharedApplication(mtm);
        let visible = app
            .windows()
            .iter()
            .any(|w| w.isVisible() && w.canBecomeKeyWindow() && w.level() <= NORMAL_WINDOW_LEVEL);
        if !visible {
            app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
        }
    });
}
