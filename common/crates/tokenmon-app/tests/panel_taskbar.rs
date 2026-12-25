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
