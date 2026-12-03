//! The Linux app theme (light or dark).
//!
//! * [`parse`]: pure parsers for the portal `color-scheme`, GTK theme names,
//!   `gsettings` output and KDE's `kdeglobals`.
//! * [`resolve`]: [`resolve_theme`] picks the first available source;
//!   [`SystemSources`] reads the environment, `gsettings` and `kdeglobals`.
//! * [`portal`]: [`SettingsPortal`], the xdg-desktop-portal Settings
//!   interface (`org.freedesktop.appearance` `color-scheme`) with a
//!   `SettingChanged` watch, a fake and the zbus implementation.
//! * [`ThemeWatcher`]: combines them, reports a theme through
//!   `tokenmon_core::ThemeTracker` only when it changes.

pub mod parse;
pub mod portal;
pub mod resolve;
mod watcher;

pub use parse::{
    theme_from_color_scheme, theme_from_gsettings_color_scheme, theme_from_gtk_theme_name,
    theme_from_kdeglobals, unquote_gsettings,
};
pub use portal::{
    ColorSchemeCallback, FakePortal, SettingsPortal, ZbusSettingsPortal, color_scheme_from_value,
};
pub use resolve::{FakeSources, SystemSources, ThemeSources, resolve_theme};
pub use watcher::{ThemeCallback, ThemeWatcher};

use std::path::PathBuf;
use std::sync::Arc;

/// The production watcher: the portal when the session has one, plus the
/// environment, `gsettings` and `kdeglobals` (`$XDG_CONFIG_HOME/kdeglobals`,
/// given as `config_home`) as fallbacks.
pub fn system_theme_watcher(config_home: impl Into<PathBuf>) -> ThemeWatcher {
    let portal = ZbusSettingsPortal::connect()
        .ok()
        .map(|p| Arc::new(p) as Arc<dyn SettingsPortal>);
    ThemeWatcher::new(
        portal,
        Arc::new(SystemSources::new(config_home.into().join("kdeglobals"))),
    )
}
