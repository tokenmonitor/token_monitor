//! Quit and every sign-out in Settings ask "Are you sure you want to ...?"
//! first; only Yes runs the action and Cancel leaves everything alone.
#![allow(missing_docs, clippy::unwrap_used)]

use std::rc::Rc;
use std::sync::Arc;

use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter};
use tokenmon_core::ProviderId;
use tokenmon_ui::settings::bind::create_settings_window;
use tokenmon_ui::settings::fake::{FixedSaveDialog, HostCall, InMemorySettings, RecordingHost};
use tokenmon_ui::settings::{SettingsSnapshot, SettingsViewModel};

struct TestPlatform;

impl Platform for TestPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer))
    }
}

/// One test: Slint platform state is per process.
#[test]
fn test_quit_and_sign_out_wait_for_a_yes() {
    slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
    let host = Arc::new(RecordingHost::default());
    let vm = Arc::new(SettingsViewModel::new(
        Arc::new(InMemorySettings::new(SettingsSnapshot::default())),
        host.clone(),
        Arc::new(FixedSaveDialog::default()),
    ));
    let w = create_settings_window(vm).unwrap();

    // Asking opens the dialog with the question and runs nothing.
    w.invoke_ask(
        "quit".into(),
        "".into(),
        "Are you sure you want to quit TokenMon?".into(),
    );
    assert_eq!(w.get_confirm_kind(), "quit");
    assert_eq!(
        w.get_confirm_question(),
        "Are you sure you want to quit TokenMon?"
    );
    assert_eq!(host.calls(), vec![]);

    // Cancel closes it and still runs nothing.
    w.invoke_confirm_cancel();
    assert_eq!(w.get_confirm_kind(), "");
    assert_eq!(host.calls(), vec![]);

    // Yes runs exactly the asked action, once.
    w.invoke_ask(
        "sign-out".into(),
        "cursor".into(),
        "Are you sure you want to sign out of Cursor?".into(),
    );
    w.invoke_confirm_yes();
    assert_eq!(w.get_confirm_kind(), "");
    assert_eq!(host.calls(), vec![HostCall::SignOut(ProviderId::Cursor)]);

    w.invoke_ask(
        "openrouter".into(),
        "".into(),
        "Are you sure you want to sign out of OpenRouter?".into(),
    );
    w.invoke_confirm_yes();
    w.invoke_ask(
        "quit".into(),
        "".into(),
        "Are you sure you want to quit TokenMon?".into(),
    );
    w.invoke_confirm_yes();
    assert_eq!(
        host.calls(),
        vec![
            HostCall::SignOut(ProviderId::Cursor),
            HostCall::SignOutOpenRouter,
            HostCall::Quit
        ]
    );
}
