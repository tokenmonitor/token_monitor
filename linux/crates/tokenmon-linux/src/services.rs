//! Small services the shell hands to the shared app: opening release pages and
//! the desktop-menu verb Linux does not have.

use std::sync::Arc;

use tokenmon_core::update::UrlOpener;
use tokenmon_platform::shell::{ShellError, ShellVerbService};

/// The Windows "Show TokenMon" desktop right-click verb has no Linux
/// counterpart (the launcher's desktop entry has a "Show" action instead).
pub struct NoDesktopVerb;

impl ShellVerbService for NoDesktopVerb {
    fn install(&self) -> Result<(), ShellError> {
        Err(ShellError::Registry(
            "the desktop right-click menu is not available on Linux".into(),
        ))
    }

    fn uninstall(&self) -> Result<(), ShellError> {
        Ok(())
    }

    fn is_installed(&self) -> Result<bool, ShellError> {
        Ok(false)
    }
}

/// Opens URLs through a caller-supplied launcher; only `https://` URLs pass,
/// and the launcher receives the URL as one argument (never through a shell).
pub struct HttpsOpener {
    launch: Arc<dyn Fn(&str) + Send + Sync>,
}

impl HttpsOpener {
    /// An opener that hands accepted URLs to `launch`.
    pub fn new(launch: Arc<dyn Fn(&str) + Send + Sync>) -> Self {
        Self { launch }
    }
}

impl UrlOpener for HttpsOpener {
    fn open(&self, url: &str) {
        if url.starts_with("https://") {
            (self.launch)(url);
        }
    }
}

/// Opens `url` with `xdg-open`, detached. Failures are logged and swallowed.
pub fn xdg_open(url: &str) {
    use std::os::unix::process::CommandExt;
    let spawned = std::process::Command::new("xdg-open")
        .arg(url)
        .process_group(0)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "xdg-open failed");
    }
}

/// The Settings > Accounts privacy note for Linux (the shared one describes
/// the Windows data-protection store).
pub const PRIVACY_NOTE: &str = tokenmon_core::tr_noop!(
    "TokenMon has no servers and never reads or stores your passwords. When you sign in, the provider's own page handles your login; TokenMon keeps only the session it needs, always encrypted on this computer (with a key kept in your system keyring when there is one). It is sent only to the provider it belongs to, and signing out deletes it."
);

/// The "vault unavailable" wording that names the keyring.
pub const VAULT_UNAVAILABLE: &str = tokenmon_core::tr_noop!(
    "Couldn't save your sign-in securely. TokenMon never stores credentials unencrypted. Make sure a keyring (gnome-keyring or KWallet) is running and unlocked, then try again."
);
