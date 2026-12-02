//! The user's preferred language, from the system's language list.

use objc2_foundation::NSLocale;

/// The first preferred language (`de`, `pt-BR`, `zh-Hans-CN`), or empty.
pub fn system_locale() -> String {
    NSLocale::preferredLanguages()
        .firstObject()
        .map(|s| s.to_string())
        .unwrap_or_default()
}
