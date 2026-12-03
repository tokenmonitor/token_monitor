//! Resolving the theme across the portal and the older settings sources.

use std::path::PathBuf;
use std::process::{Command, Stdio};

use tokenmon_core::AppTheme;

use super::parse::{
    theme_from_color_scheme, theme_from_gsettings_color_scheme, theme_from_gtk_theme_name,
    theme_from_kdeglobals, unquote_gsettings,
};

/// The non-portal places a theme can come from. Real implementation:
/// [`SystemSources`]; tests use [`FakeSources`].
pub trait ThemeSources: Send + Sync {
    /// An environment variable.
    fn env(&self, name: &str) -> Option<String>;
    /// The output of `gsettings get <schema> <key>`; `None` when gsettings or the key is missing.
    fn gsettings(&self, schema: &str, key: &str) -> Option<String>;
    /// The contents of KDE's `kdeglobals`.
    fn kdeglobals(&self) -> Option<String>;
}

const INTERFACE_SCHEMA: &str = "org.gnome.desktop.interface";

/// The theme from the portal's `color-scheme` (when it answered and has a
/// preference), else the first of: `GTK_THEME`, the GNOME `color-scheme` and
/// `gtk-theme` settings, KDE's `kdeglobals`; light when nothing is known.
///
/// ```
/// use tokenmon_core::AppTheme;
/// use tokenmon_platform_linux::appearance::{resolve_theme, FakeSources};
/// let sources = FakeSources::default().with_env("GTK_THEME", "Adwaita:dark");
/// assert_eq!(resolve_theme(None, &sources), AppTheme::Dark);
/// assert_eq!(resolve_theme(Some(2), &sources), AppTheme::Light);
/// ```
#[must_use]
pub fn resolve_theme(portal_color_scheme: Option<u32>, sources: &dyn ThemeSources) -> AppTheme {
    portal_color_scheme
        .and_then(theme_from_color_scheme)
        .or_else(|| {
            sources
                .env("GTK_THEME")
                .filter(|v| !v.is_empty())
                .map(|v| theme_from_gtk_theme_name(&v))
        })
        .or_else(|| {
            sources
                .gsettings(INTERFACE_SCHEMA, "color-scheme")
                .and_then(|v| theme_from_gsettings_color_scheme(&v))
        })
        .or_else(|| {
            sources
                .gsettings(INTERFACE_SCHEMA, "gtk-theme")
                .map(|v| theme_from_gtk_theme_name(unquote_gsettings(&v)))
        })
        .or_else(|| sources.kdeglobals().and_then(|t| theme_from_kdeglobals(&t)))
        .unwrap_or_default()
}

/// In-memory [`ThemeSources`] for tests.
#[derive(Debug, Default, Clone)]
pub struct FakeSources {
    env: Vec<(String, String)>,
    gsettings: Vec<(String, String, String)>,
    kdeglobals: Option<String>,
}

impl FakeSources {
    /// Adds an environment variable.
    #[must_use]
    pub fn with_env(mut self, name: &str, value: &str) -> Self {
        self.env.push((name.into(), value.into()));
        self
    }

    /// Adds a gsettings answer, written as `gsettings get` prints it.
    #[must_use]
    pub fn with_gsettings(mut self, schema: &str, key: &str, output: &str) -> Self {
        self.gsettings
            .push((schema.into(), key.into(), output.into()));
        self
    }

    /// Sets the `kdeglobals` contents.
    #[must_use]
    pub fn with_kdeglobals(mut self, text: &str) -> Self {
        self.kdeglobals = Some(text.into());
        self
    }
}

impl ThemeSources for FakeSources {
    fn env(&self, name: &str) -> Option<String> {
        self.env
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.clone())
    }

    fn gsettings(&self, schema: &str, key: &str) -> Option<String> {
        self.gsettings
            .iter()
            .find(|(s, k, _)| s == schema && k == key)
            .map(|(_, _, v)| v.clone())
    }

    fn kdeglobals(&self) -> Option<String> {
        self.kdeglobals.clone()
    }
}

/// The real sources: process environment, the `gsettings` tool and the user's
/// `kdeglobals` file.
#[derive(Debug, Clone)]
pub struct SystemSources {
    kdeglobals_path: PathBuf,
}

impl SystemSources {
    /// Sources reading KDE settings from `kdeglobals_path`
    /// (normally `$XDG_CONFIG_HOME/kdeglobals`).
    #[must_use]
    pub fn new(kdeglobals_path: impl Into<PathBuf>) -> Self {
        Self {
            kdeglobals_path: kdeglobals_path.into(),
        }
    }
}

impl ThemeSources for SystemSources {
    fn env(&self, name: &str) -> Option<String> {
        std::env::var(name).ok()
    }

    fn gsettings(&self, schema: &str, key: &str) -> Option<String> {
        let out = Command::new("gsettings")
            .args(["get", schema, key])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok()?;
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
    }

    fn kdeglobals(&self) -> Option<String> {
        std::fs::read_to_string(&self.kdeglobals_path).ok()
    }
}
