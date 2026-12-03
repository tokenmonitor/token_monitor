//! [`ThemeWatcher`]: reads the theme and reports changes.

use std::sync::{Arc, Mutex, PoisonError};

use tokenmon_core::{AppTheme, ThemeTracker};

use super::portal::SettingsPortal;
use super::resolve::{ThemeSources, resolve_theme};

/// Called with the new theme, only when it differs from the last one reported.
pub type ThemeCallback = Arc<dyn Fn(AppTheme) + Send + Sync>;

struct Shared {
    portal: Option<Arc<dyn SettingsPortal>>,
    sources: Arc<dyn ThemeSources>,
    /// The latest portal value seen, from a read or a `SettingChanged`.
    portal_value: Mutex<Option<u32>>,
    tracker: Mutex<ThemeTracker>,
}

impl Shared {
    fn resolve(&self) -> AppTheme {
        let value = *self
            .portal_value
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        resolve_theme(value, self.sources.as_ref())
    }

    fn report(&self, on_change: &ThemeCallback) {
        let changed = self
            .tracker
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .update(self.resolve());
        if let Some(theme) = changed {
            on_change(theme);
        }
    }
}

/// Follows the desktop theme.
///
/// [`start`](Self::start) reports the current theme once, then every portal
/// `SettingChanged`. Without a portal (or when it only answers later) call
/// [`refresh`](Self::refresh) from a timer: it re-reads every source.
pub struct ThemeWatcher {
    shared: Arc<Shared>,
}

impl ThemeWatcher {
    /// A watcher over an optional portal and the fallback sources.
    #[must_use]
    pub fn new(portal: Option<Arc<dyn SettingsPortal>>, sources: Arc<dyn ThemeSources>) -> Self {
        Self {
            shared: Arc::new(Shared {
                portal,
                sources,
                portal_value: Mutex::new(None),
                tracker: Mutex::new(ThemeTracker::new()),
            }),
        }
    }

    fn read_portal(&self) {
        if let Some(portal) = &self.shared.portal {
            let value = portal.color_scheme().ok();
            *self
                .shared
                .portal_value
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = value;
        }
    }

    /// The theme right now, re-reading every source.
    #[must_use]
    pub fn current(&self) -> AppTheme {
        self.read_portal();
        self.shared.resolve()
    }

    /// Re-reads every source and calls `on_change` if the theme changed since
    /// the last report.
    pub fn refresh(&self, on_change: &ThemeCallback) {
        self.read_portal();
        self.shared.report(on_change);
    }

    /// Reports the current theme, then subscribes to portal changes. A failed
    /// subscription only means changes need [`refresh`](Self::refresh).
    pub fn start(&self, on_change: &ThemeCallback) {
        self.refresh(on_change);
        let Some(portal) = &self.shared.portal else {
            return;
        };
        let shared = Arc::clone(&self.shared);
        let callback = Arc::clone(on_change);
        let watching = portal.watch(Arc::new(move |value| {
            *shared
                .portal_value
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = Some(value);
            shared.report(&callback);
        }));
        if let Err(e) = watching {
            tracing::debug!(error = %e, "no portal theme signal; the theme needs polling");
        }
    }
}
