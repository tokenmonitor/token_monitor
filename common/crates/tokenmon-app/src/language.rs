//! The app's language: chosen from the saved setting, else the system's.

use tokenmon_core::settings::AppSettings;

/// Records the system language and selects the language for the saved
/// setting. Call once at startup, before any text is built.
pub fn init(settings: &AppSettings, system_locale: &str) -> &'static str {
    tokenmon_core::i18n::set_system_locale(system_locale);
    tokenmon_ui::i18n::apply(&settings.snapshot().language)
}

/// A language tag from the usual POSIX environment variables
/// (`LC_ALL`, `LC_MESSAGES`, `LANGUAGE`, `LANG`), for builds that have no
/// better source. Empty when none is set.
pub fn locale_from_env(get: impl Fn(&str) -> Option<String>) -> String {
    ["LC_ALL", "LC_MESSAGES", "LANGUAGE", "LANG"]
        .iter()
        .filter_map(|k| get(k))
        .find(|v| !v.is_empty() && v != "C" && v != "POSIX")
        .and_then(|v| v.split(':').next().map(str::to_owned))
        .unwrap_or_default()
}
