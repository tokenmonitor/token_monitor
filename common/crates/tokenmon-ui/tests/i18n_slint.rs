//! Slint's `@tr` strings follow the selected language, and every Rust-side
//! string follows it too.
#![allow(missing_docs, clippy::unwrap_used)]

use std::rc::Rc;
use std::sync::Arc;

use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter};
use tokenmon_ui::settings::bind::create_settings_window;
use tokenmon_ui::settings::fake::{FixedSaveDialog, InMemorySettings, RecordingHost};
use tokenmon_ui::settings::{SettingsSnapshot, SettingsViewModel};

struct TestPlatform;

impl Platform for TestPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer))
    }
}

/// One test: Slint platform state is per process.
#[test]
fn test_selecting_a_language_translates_slint_text() {
    slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
    let vm = Arc::new(SettingsViewModel::new(
        Arc::new(InMemorySettings::new(SettingsSnapshot::default())),
        Arc::new(RecordingHost::default()),
        Arc::new(FixedSaveDialog::default()),
    ));
    let w = create_settings_window(vm).unwrap();
    assert_eq!(w.get_language_label(), "Language");

    tokenmon_core::i18n::set_system_locale("en");
    assert_eq!(tokenmon_ui::i18n::apply("de"), "de");
    assert_eq!(w.get_language_label(), "Sprache");
    assert_eq!(tokenmon_core::tr!("Yes"), "Ja");

    // The system language is used when the setting is empty.
    tokenmon_core::i18n::set_system_locale("de_DE.UTF-8");
    assert_eq!(tokenmon_ui::i18n::apply(""), "de");
    // An unknown language falls back to English.
    assert_eq!(tokenmon_ui::i18n::apply("xx"), "en");
    assert_eq!(w.get_language_label(), "Language");
    assert_eq!(tokenmon_core::tr!("Yes"), "Yes");
}
