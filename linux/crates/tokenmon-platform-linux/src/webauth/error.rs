//! Typed, translated failures of the helper process.

use tokenmon_platform::webauth::WebAuthError;

/// The sign-in window could not be started.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SignInHelperError {
    /// No sign-in helper executable was found.
    #[error("the tokenmon-signin helper was not found")]
    HelperMissing,
    /// Neither helper could load its WebKitGTK (4.1 or 4.0).
    #[error("WebKitGTK is not installed")]
    WebKitMissing,
    /// The helper found no X11 or Wayland display.
    #[error("no graphical display is available")]
    NoDisplay,
    /// The helper exited, crashed or reported an error while starting.
    #[error("the sign-in helper failed to start: {0}")]
    StartFailed(String),
    /// The helper did not become ready in time.
    #[error("the sign-in helper did not start in time")]
    StartTimeout,
}

impl SignInHelperError {
    /// The message to show the user, in the current language. Package names
    /// are the ones the distributions use for WebKitGTK 4.1 (libsoup 3) and
    /// for 4.0 (libsoup 2); the helper for either one is enough.
    pub fn user_message(&self) -> String {
        match self {
            Self::HelperMissing => tokenmon_core::tr!(
                "The TokenMon sign-in helper was not found. Reinstall TokenMon, and install WebKitGTK: webkit2gtk3 (RHEL, Rocky, Alma 8 and 9), libwebkit2gtk-4.0-37 (Ubuntu 20.04 and 22.04, Debian 11 and 12), libwebkit2gtk-4.1-0 (Ubuntu 24.04 and newer, Debian 13) or webkit2gtk4.1 (Fedora, RHEL 10)."
            ),
            Self::WebKitMissing => tokenmon_core::tr!(
                "Web sign-in needs WebKitGTK. Install webkit2gtk3 (RHEL, Rocky, Alma 8 and 9), libwebkit2gtk-4.0-37 (Ubuntu 20.04 and 22.04, Debian 11 and 12), libwebkit2gtk-4.1-0 (Ubuntu 24.04 and newer, Debian 13) or webkit2gtk4.1 (Fedora, RHEL 10), then try again."
            ),
            Self::NoDisplay => tokenmon_core::tr!(
                "Web sign-in needs a graphical session (X11 or Wayland), but none was found."
            ),
            Self::StartFailed(_) | Self::StartTimeout => {
                tokenmon_core::tr!(
                    "The sign-in window could not start. Try again, or restart TokenMon."
                )
            }
        }
    }
}

impl From<SignInHelperError> for WebAuthError {
    fn from(e: SignInHelperError) -> Self {
        Self::BrowserUnavailable(e.user_message())
    }
}

/// Decides why a helper died before it reported ready, from its exit code and
/// the tail of its stderr. The dynamic linker prints
/// `error while loading shared libraries: libwebkit2gtk-4.1.so.0` and exits
/// with 127 when WebKitGTK is not installed; GTK prints `cannot open display`
/// without a session.
pub fn classify_startup_failure(exit_code: Option<i32>, stderr: &str) -> SignInHelperError {
    let lower = stderr.to_lowercase();
    if lower.contains("libwebkit2gtk")
        || lower.contains("libjavascriptcoregtk")
        || lower.contains("error while loading shared libraries")
        || exit_code == Some(127)
    {
        SignInHelperError::WebKitMissing
    } else if lower.contains("cannot open display")
        || lower.contains("failed to open display")
        || lower.contains("failed to initialize gtk")
    {
        SignInHelperError::NoDisplay
    } else {
        SignInHelperError::StartFailed(match exit_code {
            Some(code) => format!("exit code {code}"),
            None => "terminated by a signal".to_owned(),
        })
    }
}
