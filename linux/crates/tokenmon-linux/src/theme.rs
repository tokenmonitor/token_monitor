//! The desktop's dark/light setting, from what the process environment says.
//! (The live portal setting is read by the platform crate; this is the
//! always-available fallback.)

use tokenmon_core::AppTheme;

/// Dark when `GTK_THEME` names a dark variant (`Adwaita:dark`, `Yaru-dark`),
/// light when it names a light one, dark when it says nothing (most panels
/// and Linux desktops in use today default to dark).
///
/// ```
/// use tokenmon_core::AppTheme;
/// use tokenmon_linux::theme::theme_from_env;
/// let env = |k: &str| (k == "GTK_THEME").then(|| "Adwaita".to_owned());
/// assert_eq!(theme_from_env(&env), AppTheme::Light);
/// let dark = |k: &str| (k == "GTK_THEME").then(|| "Adwaita:dark".to_owned());
/// assert_eq!(theme_from_env(&dark), AppTheme::Dark);
/// assert_eq!(theme_from_env(&|_: &str| None), AppTheme::Dark);
/// ```
#[must_use]
pub fn theme_from_env(get: &dyn Fn(&str) -> Option<String>) -> AppTheme {
    match get("GTK_THEME") {
        Some(name) if !name.trim().is_empty() => {
            if name.to_ascii_lowercase().contains("dark") {
                AppTheme::Dark
            } else {
                AppTheme::Light
            }
        }
        _ => AppTheme::Dark,
    }
}
