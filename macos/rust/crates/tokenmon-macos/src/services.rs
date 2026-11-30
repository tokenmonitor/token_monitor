//! Platform services the shared Settings UI asks for that macOS implements
//! differently: the Windows desktop verb (no counterpart), the updater stand-in
//! and the https-only URL opener.

use std::sync::Arc;

use tokenmon_core::provider::BoxFuture;
use tokenmon_core::update::{
    InstallError, InstallOutcome, InstallRequest, UpdateInstaller, UrlOpener,
};
use tokenmon_platform::shell::{ShellError, ShellVerbService};

/// Message shown when a Settings toggle has no macOS implementation yet.
pub const UNAVAILABLE: &str = "not available in the Rust beta yet";

/// The Windows desktop context-menu verb has no macOS counterpart.
pub struct BetaDesktopVerb;

impl ShellVerbService for BetaDesktopVerb {
    fn install(&self) -> Result<(), ShellError> {
        Err(ShellError::Registry(UNAVAILABLE.into()))
    }
    fn uninstall(&self) -> Result<(), ShellError> {
        Ok(())
    }
    fn is_installed(&self) -> Result<bool, ShellError> {
        Ok(false)
    }
}

/// An installer that never replaces the app (updates arrive in M3).
pub struct BetaInstaller;

impl UpdateInstaller for BetaInstaller {
    fn can_replace_running_app(&self) -> bool {
        false
    }

    fn install(
        &self,
        _request: InstallRequest,
    ) -> BoxFuture<'_, Result<InstallOutcome, InstallError>> {
        Box::pin(async { Err(InstallError::NotWritable) })
    }
}

/// Opens URLs through a caller-supplied launcher; only `https://` URLs pass.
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
