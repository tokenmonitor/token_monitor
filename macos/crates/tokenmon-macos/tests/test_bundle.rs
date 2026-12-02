//! The bundle identity: the Swift app's identifier, its own data folder.

use std::path::Path;

use tokenmon_macos::bundle::{
    BUNDLE_ID, DATA_DIR_NAME, DISPLAY_NAME, EXECUTABLE_NAME, ICON_NAME, LEGACY_DATA_DIR_NAME,
    data_base_dir, info_plist, move_legacy_data_dir,
};

/// The app takes the Swift app's identifier, so it replaces the Swift app in
/// place and keeps its Keychain item and login item.
#[test]
fn test_bundle_id_is_the_swift_apps() {
    assert_eq!(BUNDLE_ID, "com.modelmonitor.app");
    assert_eq!(DISPLAY_NAME, "TokenMon");
}

/// The data directory is the app's own folder under Application Support.
#[test]
fn test_data_dir_is_under_application_support_and_not_swifts() {
    let base = data_base_dir(Path::new("/Users/me"));
    assert_eq!(
        base,
        Path::new("/Users/me/Library/Application Support").join(DATA_DIR_NAME)
    );
    assert_ne!(DATA_DIR_NAME, "TokenMon");
}

/// The beta folder moves to the new name once, and never over existing data.
#[test]
fn test_the_beta_folder_moves_once() {
    let home = tempfile::TempDir::new().unwrap();
    let support = home.path().join("Library/Application Support");
    let old = support.join(LEGACY_DATA_DIR_NAME).join("TokenMon");
    std::fs::create_dir_all(&old).unwrap();
    std::fs::write(old.join("settings.json"), "{}").unwrap();
    assert!(move_legacy_data_dir(home.path()).unwrap());
    let moved = data_base_dir(home.path()).join("TokenMon/settings.json");
    assert_eq!(std::fs::read_to_string(moved).unwrap(), "{}");
    assert!(!support.join(LEGACY_DATA_DIR_NAME).exists());

    std::fs::create_dir_all(support.join(LEGACY_DATA_DIR_NAME)).unwrap();
    assert!(!move_legacy_data_dir(home.path()).unwrap());
    assert!(support.join(LEGACY_DATA_DIR_NAME).exists());
}

/// Nothing to move on a fresh install.
#[test]
fn test_a_fresh_install_moves_nothing() {
    let home = tempfile::TempDir::new().unwrap();
    assert!(!move_legacy_data_dir(home.path()).unwrap());
}

/// The plist carries the identity, the agent-app flag and the version.
#[test]
fn test_info_plist_carries_identity_agent_flag_and_version() {
    let plist = info_plist("9.8.7");
    for needle in [
        "<string>com.modelmonitor.app</string>",
        &format!("<key>CFBundleIconFile</key>\n\t<string>{ICON_NAME}</string>"),
        &format!("<string>{DISPLAY_NAME}</string>"),
        &format!("<string>{EXECUTABLE_NAME}</string>"),
        "<key>LSUIElement</key>\n\t<true/>",
        "<string>9.8.7</string>",
    ] {
        assert!(plist.contains(needle), "missing {needle}");
    }
}

/// Values are XML-escaped so a version string cannot break the plist.
#[test]
fn test_info_plist_escapes_markup_in_values() {
    let plist = info_plist("1<2&3");
    assert!(plist.contains("<string>1&lt;2&amp;3</string>"));
    assert!(!plist.contains("1<2"));
}
