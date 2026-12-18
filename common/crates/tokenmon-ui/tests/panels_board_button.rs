//! The leaderboard button beside the heart: shown while sharing is on, and
//! its cooldown counts down inside the panel between redraws.
#![allow(missing_docs, clippy::unwrap_used)]

use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use slint::ComponentHandle;
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter};
use tokenmon_ui::panels::bridge::apply_board;
use tokenmon_ui::panels::ui;

/// Milliseconds since the test platform started; the test moves it by hand.
static NOW_MS: AtomicU64 = AtomicU64::new(0);

struct TestPlatform;

impl Platform for TestPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer))
    }
    fn duration_since_start(&self) -> Duration {
        Duration::from_millis(NOW_MS.load(Ordering::SeqCst))
    }
}

fn advance(ms: u64) {
    NOW_MS.fetch_add(ms, Ordering::SeqCst);
    slint::platform::update_timers_and_animations();
}

/// `apply_board` shows or hides the button, and the window's timer counts the
/// wait down once a second and stops at zero (one test: Slint platform state
/// is per process).
#[test]
fn test_board_button_visibility_and_countdown() {
    slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
    let w = ui::PanelWindow::new().unwrap();
    let chrome = w.global::<ui::PanelChrome>();
    assert!(!chrome.get_board_visible());

    apply_board(&w, None);
    assert!(!chrome.get_board_visible());
    assert_eq!(chrome.get_board_wait(), 0);

    apply_board(&w, Some(0));
    assert!(chrome.get_board_visible());
    assert_eq!(chrome.get_board_wait(), 0);

    apply_board(&w, Some(3));
    advance(0);
    advance(1000);
    assert_eq!(chrome.get_board_wait(), 2);
    advance(1000);
    advance(1000);
    assert_eq!(chrome.get_board_wait(), 0);
    advance(5000);
    assert_eq!(chrome.get_board_wait(), 0);

    // A redraw resets the panel to the app's authoritative cooldown.
    apply_board(&w, Some(300));
    assert_eq!(chrome.get_board_wait(), 300);
    apply_board(&w, Some(u64::MAX));
    assert_eq!(chrome.get_board_wait(), i32::MAX);
    apply_board(&w, None);
    assert!(!chrome.get_board_visible());
    assert_eq!(chrome.get_board_wait(), 0);
}
