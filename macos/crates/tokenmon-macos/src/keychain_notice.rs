//! The explainer shown before macOS asks for the user's password.
//!
//! TokenMon keeps sign-ins in the login Keychain, and macOS asks for the
//! Mac's password the first time an app touches that item (and again after an
//! update to an ad-hoc signed build). The explainer says why, in plain words,
//! right before that happens. The user can tick "Don't show this again"; the
//! choice is a marker file in the data directory (it holds no secret), so it
//! can be read before the settings and the vault are opened.

use std::path::{Path, PathBuf};

use tokenmon_core::tr;

/// The marker file whose presence means "don't show the explainer".
pub const HIDE_MARKER: &str = "hide_keychain_notice";

fn marker(dir: &Path) -> PathBuf {
    dir.join(HIDE_MARKER)
}

/// Remembers the build that already read the vault without trouble.
pub const GRANTED_MARKER: &str = "keychain_access_build";

/// Whether the explainer should be shown (the user has not opted out).
pub fn should_show(dir: &Path) -> bool {
    !marker(dir).exists()
}

/// Identifies this build of the app: its version plus the executable's size and
/// modification time. macOS ties its "allow access" answer to the app's code
/// signature, which changes with every new build (always for ad-hoc signed
/// ones), so a different id means the password prompt may come back.
pub fn build_id(exe: &Path, version: &str) -> String {
    let (len, secs) = std::fs::metadata(exe)
        .map(|m| {
            let secs = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_secs());
            (m.len(), secs)
        })
        .unwrap_or_default();
    format!("{version}:{len}:{secs}")
}

/// Whether this build has already read the vault (so macOS will not ask).
pub fn access_known(dir: &Path, build: &str) -> bool {
    std::fs::read_to_string(dir.join(GRANTED_MARKER)).is_ok_and(|saved| saved.trim() == build)
}

/// Remembers that `build` read the vault. A write failure only means the
/// explainer may show once more.
pub fn remember_access(dir: &Path, build: &str) -> std::io::Result<()> {
    std::fs::write(dir.join(GRANTED_MARKER), build)
}

/// Remembers "don't show this again". Failure to write only means the
/// explainer comes back next time.
pub fn hide_from_now_on(dir: &Path) -> std::io::Result<()> {
    std::fs::write(marker(dir), b"")
}

/// Brings the explainer back (the marker is removed).
pub fn show_again(dir: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(marker(dir)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// The explainer's wording, translated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    /// Bold heading.
    pub title: String,
    /// The body: why, what stays private, and a tip.
    pub body: String,
    /// The opt-out checkbox.
    pub checkbox: String,
    /// The only button.
    pub button: String,
}

/// The explainer in the current language.
pub fn notice() -> Notice {
    Notice {
        title: tr!("Why is TokenMon about to ask for your password?"),
        body: format!(
            "{}\n\n{}\n\n{}",
            tr!(
                "Next, your Mac will ask for your password. This is normal and safe. TokenMon uses the Keychain, a locked box built into your Mac, to save your AI account logins, and your password proves it is really you."
            ),
            tr!(
                "Your logins stay on this Mac. TokenMon only sends them to the service they belong to."
            ),
            tr!("Tip: if you see the button \"Always Allow\", click it so your Mac stops asking."),
        ),
        checkbox: tr!("Don't show this again"),
        button: tr!("Continue"),
    }
}
