//! "Show TokenMon in the taskbar" on Windows and Linux: closing the panel
//! minimizes it to the taskbar while the setting is on, and changing the
//! setting parks, unparks or restyles the panel window.

use tokenmon_app::panel_host::{HideStep, TaskbarStep, hide_step, taskbar_step};

/// Closing an open panel minimizes it with the setting on and hides it with
/// the setting off; a panel that is hidden or already minimized is left alone.
#[test]
fn test_hide_step_for_every_state() {
    assert_eq!(hide_step(true, true, false), HideStep::Minimize);
    assert_eq!(hide_step(false, true, false), HideStep::Hide);
    assert_eq!(hide_step(true, true, true), HideStep::Nothing);
    assert_eq!(hide_step(true, false, false), HideStep::Nothing);
    assert_eq!(hide_step(false, false, false), HideStep::Nothing);
    // Turned off while minimized (before the tick unparks it): hide it.
    assert_eq!(hide_step(false, true, true), HideStep::Hide);
}

/// At start the setting parks a closed panel in the taskbar, and leaves an
/// open one (shown on request) or a turned-off setting alone.
#[test]
fn test_taskbar_step_at_start() {
    assert_eq!(taskbar_step(true, None, false, false), TaskbarStep::Park);
    assert_eq!(taskbar_step(true, None, true, false), TaskbarStep::Nothing);
    assert_eq!(
        taskbar_step(false, None, false, false),
        TaskbarStep::Nothing
    );
    assert_eq!(taskbar_step(false, None, true, false), TaskbarStep::Nothing);
}

/// Changing the setting while TokenMon runs: on parks a closed panel or gives
/// an open one a taskbar button; off hides a parked panel or takes an open
/// one's button away. Applying the same value again does nothing.
#[test]
fn test_taskbar_step_when_the_setting_changes() {
    assert_eq!(
        taskbar_step(true, Some(false), false, false),
        TaskbarStep::Park
    );
    assert_eq!(
        taskbar_step(true, Some(false), true, false),
        TaskbarStep::Restyle(true)
    );
    assert_eq!(
        taskbar_step(false, Some(true), true, true),
        TaskbarStep::Unpark
    );
    assert_eq!(
        taskbar_step(false, Some(true), true, false),
        TaskbarStep::Restyle(false)
    );
    assert_eq!(
        taskbar_step(false, Some(true), false, false),
        TaskbarStep::Nothing
    );
    assert_eq!(
        taskbar_step(true, Some(true), false, false),
        TaskbarStep::Nothing
    );
    assert_eq!(
        taskbar_step(false, Some(false), true, false),
        TaskbarStep::Nothing
    );
}

mod park {
    use std::cell::{Cell, RefCell};
    use std::time::{Duration, Instant};

    use tokenmon_app::panel_host::{HideStep, PARK_SETTLE, ParkWindow, TaskbarPark, TaskbarStep};

    /// A window that records what was done to it.
    #[derive(Default)]
    struct FakeWindow {
        shown: Cell<bool>,
        minimized: Cell<bool>,
        calls: RefCell<Vec<&'static str>>,
    }

    impl ParkWindow for FakeWindow {
        fn shown(&self) -> bool {
            self.shown.get()
        }
        fn minimized(&self) -> bool {
            self.minimized.get()
        }
        fn set_minimized(&self, on: bool) {
            self.minimized.set(on);
            self.calls
                .borrow_mut()
                .push(if on { "minimize" } else { "restore" });
        }
        fn show(&self) {
            self.shown.set(true);
            self.calls.borrow_mut().push("show");
        }
        fn hide(&self) {
            self.shown.set(false);
            self.calls.borrow_mut().push("hide");
        }
    }

    /// Closing with the setting on minimizes the panel and parks it; closing
    /// with it off hides it.
    #[test]
    fn test_close_minimizes_or_hides() {
        let park = TaskbarPark::default();
        let w = FakeWindow::default();
        w.show();
        assert_eq!(park.close(true, &w), HideStep::Minimize);
        assert!(park.is_parked() && w.minimized());
        let off = TaskbarPark::default();
        let w2 = FakeWindow::default();
        w2.show();
        assert_eq!(off.close(false, &w2), HideStep::Hide);
        assert!(!off.is_parked() && !w2.shown());
    }

    /// Parking shows then minimizes; revealing restores it once.
    #[test]
    fn test_park_then_unpark() {
        let park = TaskbarPark::default();
        let w = FakeWindow::default();
        park.park(&w, Instant::now());
        assert_eq!(*w.calls.borrow(), ["show", "minimize"]);
        assert!(park.unpark(&w));
        assert!(!park.unpark(&w));
        assert!(!w.minimized() && !park.is_parked());
    }

    /// The focus change of parking itself is ignored; a later focus gain on
    /// a restored window unparks it; a focus gain while still minimized does not.
    #[test]
    fn test_take_restore_waits_for_a_real_restore() {
        let park = TaskbarPark::default();
        let w = FakeWindow::default();
        let t0 = Instant::now();
        park.park(&w, t0);
        let later = t0 + PARK_SETTLE + Duration::from_millis(1);
        assert!(!park.take_restore(&w, later), "still minimized");
        w.minimized.set(false);
        assert!(!park.take_restore(&w, t0), "the focus change of parking");
        assert!(park.take_restore(&w, later));
        assert!(!park.is_parked());
    }

    /// At start the setting parks a closed panel; turning it off hides a
    /// parked panel; the same value again does nothing.
    #[test]
    fn test_sync_parks_and_unparks() {
        let park = TaskbarPark::default();
        assert_eq!(park.sync(true, None), TaskbarStep::Park);
        let w = FakeWindow::default();
        park.park(&w, Instant::now());
        assert_eq!(park.sync(true, Some(&w)), TaskbarStep::Nothing);
        assert_eq!(park.sync(false, Some(&w)), TaskbarStep::Unpark);
        assert!(!park.is_parked() && !w.shown());
    }
}
