//! The desktop right-click menu entry is on by default on Windows: the first
//! start adds it once, and after that it follows the user's choice.

use std::sync::Arc;

use tokenmon_app::settings_host::default_desktop_menu;
use tokenmon_core::settings::AppSettings;
use tokenmon_platform::shell::{DesktopVerb, MemoryRegistry, ShellVerbService};

const EXE: &str = r"C:\Program Files\TokenMon\TokenMon.exe";

fn fixture() -> (
    tempfile::TempDir,
    AppSettings,
    Arc<MemoryRegistry>,
    DesktopVerb,
) {
    let dir = tempfile::tempdir().expect("tempdir");
    let settings = AppSettings::open(dir.path().join("settings.json"));
    let registry = Arc::new(MemoryRegistry::new());
    let verb = DesktopVerb::new(registry.clone(), EXE);
    (dir, settings, registry, verb)
}

/// The first start adds the entry and remembers that it did.
#[test]
fn test_first_start_turns_the_desktop_menu_on() {
    let (_dir, settings, _registry, verb) = fixture();
    assert!(!verb.is_installed().expect("read"));
    default_desktop_menu(&settings, &verb);
    assert!(verb.is_installed().expect("read"));
    assert!(settings.snapshot().desktop_menu_defaulted);
}

/// Once defaulted, a user who turned the entry off keeps it off across starts.
#[test]
fn test_a_later_start_keeps_the_users_choice() {
    let (dir, settings, _registry, verb) = fixture();
    default_desktop_menu(&settings, &verb);
    verb.uninstall().expect("turn off");
    drop(settings);
    let settings = AppSettings::open(dir.path().join("settings.json"));
    default_desktop_menu(&settings, &verb);
    assert!(!verb.is_installed().expect("read"));
}

/// A registry that refuses the write leaves the default pending, so the next
/// start tries again.
#[test]
fn test_a_failed_install_is_retried_next_start() {
    let (_dir, settings, registry, verb) = fixture();
    registry.set_fail_writes(true);
    default_desktop_menu(&settings, &verb);
    assert!(!settings.snapshot().desktop_menu_defaulted);
    registry.set_fail_writes(false);
    default_desktop_menu(&settings, &verb);
    assert!(verb.is_installed().expect("read"));
    assert!(settings.snapshot().desktop_menu_defaulted);
}
