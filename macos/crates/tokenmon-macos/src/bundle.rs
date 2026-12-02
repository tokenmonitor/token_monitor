//! Identity of the macOS app bundle and where it keeps its data.
//!
//! The bundle is `TokenMon.app` with the Swift app's bundle identifier, so it
//! replaces the Swift app in place: the Swift updater accepts it, and the
//! Keychain item and login item carry over. Its data folder is its own; the
//! Swift app's history and preferences are imported once.

use std::path::{Path, PathBuf};

/// Bundle identifier (the Swift app's).
pub const BUNDLE_ID: &str = "com.modelmonitor.app";

/// Name shown in Finder, the Dock-less app switcher and Activity Monitor.
pub const DISPLAY_NAME: &str = "TokenMon";

/// Icon file in `Contents/Resources` (without the `.icns` extension).
pub const ICON_NAME: &str = "AppIcon";

/// File name of the executable inside `Contents/MacOS`.
pub const EXECUTABLE_NAME: &str = "tokenmon-macos";

/// Folder under `~/Library/Application Support` that holds the app's data.
pub const DATA_DIR_NAME: &str = "com.modelmonitor.app";

/// The folder the beta builds used, moved to [`DATA_DIR_NAME`] once.
pub const LEGACY_DATA_DIR_NAME: &str = "TokenMon-RustBeta";

/// The base directory handed to `AppPaths::new` for `home`.
///
/// Note: `AppPaths::directory()` appends its own fixed `TokenMon` folder, so
/// the files end up in `<base>/TokenMon`.
///
/// ```
/// use std::path::Path;
/// let base = tokenmon_macos::bundle::data_base_dir(Path::new("/Users/me"));
/// assert!(base.ends_with("Library/Application Support/com.modelmonitor.app"));
/// ```
pub fn data_base_dir(home: &Path) -> PathBuf {
    application_support(home).join(DATA_DIR_NAME)
}

/// The base directory of a `--mock-openrouter` run, inside `temp`: a mock run
/// rewrites settings for its demo and never touches the real data folder.
///
/// ```
/// use std::path::Path;
/// let base = tokenmon_macos::bundle::mock_data_base_dir(Path::new("/tmp"));
/// assert_eq!(base, Path::new("/tmp/tokenmon-mock"));
/// ```
pub fn mock_data_base_dir(temp: &Path) -> PathBuf {
    temp.join("tokenmon-mock")
}

fn application_support(home: &Path) -> PathBuf {
    home.join("Library").join("Application Support")
}

/// Moves the beta builds' data folder to [`data_base_dir`] when only the old
/// one exists. Returns whether it moved anything.
///
/// # Errors
/// The rename failed; both folders are then as they were.
pub fn move_legacy_data_dir(home: &Path) -> std::io::Result<bool> {
    let old = application_support(home).join(LEGACY_DATA_DIR_NAME);
    let new = data_base_dir(home);
    if new.exists() || !old.is_dir() {
        return Ok(false);
    }
    std::fs::rename(&old, &new)?;
    Ok(true)
}

/// The `Info.plist`: an agent app (no Dock icon, no main menu) with the app's
/// identity and icon. `version` is the workspace version.
///
/// ```
/// let plist = tokenmon_macos::bundle::info_plist("1.2.3");
/// assert!(plist.contains("<key>LSUIElement</key>\n\t<true/>"));
/// assert!(plist.contains("<string>com.modelmonitor.app</string>"));
/// ```
pub fn info_plist(version: &str) -> String {
    let rows: [(&str, String); 12] = [
        ("CFBundleIdentifier", plist_string(BUNDLE_ID)),
        ("CFBundleName", plist_string(DISPLAY_NAME)),
        ("CFBundleDisplayName", plist_string(DISPLAY_NAME)),
        ("CFBundleExecutable", plist_string(EXECUTABLE_NAME)),
        ("CFBundleIconFile", plist_string(ICON_NAME)),
        ("CFBundlePackageType", plist_string("APPL")),
        ("CFBundleShortVersionString", plist_string(version)),
        ("CFBundleVersion", plist_string(version)),
        ("LSMinimumSystemVersion", plist_string("14.0")),
        ("NSHighResolutionCapable", "<true/>".to_owned()),
        ("LSUIElement", "<true/>".to_owned()),
        (
            "NSHumanReadableCopyright",
            plist_string("MIT, TokenMon contributors"),
        ),
    ];
    let body: String = rows
        .iter()
        .map(|(k, v)| format!("\t<key>{k}</key>\n\t{v}\n"))
        .collect();
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
         \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n<dict>\n{body}</dict>\n</plist>\n"
    )
}

fn plist_string(value: &str) -> String {
    let escaped = value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    format!("<string>{escaped}</string>")
}
