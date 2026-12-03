//! Pure parsers that turn desktop settings into an [`AppTheme`].

use tokenmon_core::AppTheme;

/// `org.freedesktop.appearance` `color-scheme`: 0 no preference, 1 prefer
/// dark, 2 prefer light. Any other value is treated as no preference.
///
/// ```
/// use tokenmon_core::AppTheme;
/// use tokenmon_platform_linux::appearance::theme_from_color_scheme;
/// assert_eq!(theme_from_color_scheme(1), Some(AppTheme::Dark));
/// assert_eq!(theme_from_color_scheme(0), None);
/// ```
#[must_use]
pub const fn theme_from_color_scheme(value: u32) -> Option<AppTheme> {
    match value {
        1 => Some(AppTheme::Dark),
        2 => Some(AppTheme::Light),
        _ => None,
    }
}

/// A GTK theme name: dark when it ends in `-dark`, or in `:dark` (the
/// `GTK_THEME=Adwaita:dark` form), ignoring case. Everything else is light.
///
/// ```
/// use tokenmon_core::AppTheme;
/// use tokenmon_platform_linux::appearance::theme_from_gtk_theme_name;
/// assert_eq!(theme_from_gtk_theme_name("Adwaita-dark"), AppTheme::Dark);
/// assert_eq!(theme_from_gtk_theme_name("Adwaita:dark"), AppTheme::Dark);
/// assert_eq!(theme_from_gtk_theme_name("Yaru"), AppTheme::Light);
/// ```
#[must_use]
pub fn theme_from_gtk_theme_name(name: &str) -> AppTheme {
    let lower = name.trim().to_ascii_lowercase();
    if lower.ends_with("-dark") || lower.ends_with(":dark") {
        AppTheme::Dark
    } else {
        AppTheme::Light
    }
}

/// Strips the quotes `gsettings get` prints around strings (`'Adwaita-dark'`).
#[must_use]
pub fn unquote_gsettings(output: &str) -> &str {
    let t = output.trim();
    t.strip_prefix('\'')
        .and_then(|s| s.strip_suffix('\''))
        .unwrap_or(t)
}

/// The output of `gsettings get org.gnome.desktop.interface color-scheme`:
/// `'prefer-dark'`, `'prefer-light'` or `'default'` (no preference).
#[must_use]
pub fn theme_from_gsettings_color_scheme(output: &str) -> Option<AppTheme> {
    match unquote_gsettings(output) {
        "prefer-dark" => Some(AppTheme::Dark),
        "prefer-light" => Some(AppTheme::Light),
        _ => None,
    }
}

/// The `ColorScheme` of a KDE `kdeglobals` file (`[General]` group): dark when
/// the scheme's name contains "dark" (`BreezeDark`, `Breeze Dark`), light
/// otherwise; `None` when the key is absent.
///
/// ```
/// use tokenmon_core::AppTheme;
/// use tokenmon_platform_linux::appearance::theme_from_kdeglobals;
/// let text = "[General]\nColorScheme=BreezeDark\n";
/// assert_eq!(theme_from_kdeglobals(text), Some(AppTheme::Dark));
/// ```
#[must_use]
pub fn theme_from_kdeglobals(text: &str) -> Option<AppTheme> {
    let mut in_general = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            in_general = line == "[General]";
        } else if in_general
            && let Some((key, value)) = line.split_once('=')
            && key.trim() == "ColorScheme"
        {
            return Some(if value.to_ascii_lowercase().contains("dark") {
                AppTheme::Dark
            } else {
                AppTheme::Light
            });
        }
    }
    None
}
