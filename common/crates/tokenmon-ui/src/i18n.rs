//! Applying the chosen language to the Slint windows and the Rust catalog.

/// Selects the language for the saved `setting` (empty follows the system
/// language recorded with `tokenmon_core::i18n::set_system_locale`): the Rust
/// catalog now, and Slint's bundled `@tr` strings too once a component exists.
/// Returns the code now in effect.
pub fn apply(setting: &str) -> &'static str {
    let code = tokenmon_core::i18n::apply_setting(setting);
    reapply();
    code
}

/// Re-selects the current language in Slint. Slint needs a component to exist
/// first (and picks the system language on its own when the first one is
/// created), so shells call this after creating each window.
pub fn reapply() {
    // "en" selects the built-in text. An error only means no component exists
    // yet or this build has no Slint catalog for the language.
    let _ = slint::select_bundled_translation(tokenmon_core::i18n::language());
}
