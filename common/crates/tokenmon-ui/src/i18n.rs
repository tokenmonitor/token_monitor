//! Applying the chosen language to the Slint windows and the Rust catalog.

/// Selects `code` ("de", ...) for Slint's bundled `@tr` strings and the Rust
/// catalog. Slint requires a component to exist first, so call this once a
/// window has been created (and again after the setting changes). Returns
/// the code now in effect.
pub fn apply(setting: &str, system: &str) -> &'static str {
    let code = tokenmon_core::i18n::set_language(setting, system);
    // "en" selects the built-in text; an error only means this build has no
    // Slint catalog for the language, so Slint keeps its English text.
    let _ = slint::select_bundled_translation(code);
    code
}
