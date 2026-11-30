//! Platform services the shared Settings UI asks for that macOS implements
//! differently: the Windows desktop verb (no counterpart) and the https-only
//! URL opener.

use std::sync::Arc;

use tokenmon_core::update::UrlOpener;
use tokenmon_platform::shell::{ShellError, ShellVerbService};

/// Message for the Windows-only desktop verb.
pub const UNAVAILABLE: &str = "not available on macOS";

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
