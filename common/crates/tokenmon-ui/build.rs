//! Compiles the Slint sources. Each workstream writes its own generated file
//! (`kit.rs` for ws-ui-kit, `settings.rs` for ws-ui-settings) so they never
//! clash on the single `include_modules!` slot.

use std::path::PathBuf;

fn compile(entry: &str, output: &str) {
    // `@tr("...")` strings are bundled from the shared gettext catalogs
    // (`common/i18n/<lang>/LC_MESSAGES/tokenmon-ui.po`, named after this crate),
    // without a per-component context so Rust and Slint share message ids.
    let config = slint_build::CompilerConfiguration::new()
        .with_style("fluent".to_owned())
        .with_bundled_translations("../../i18n")
        .with_default_translation_context(slint_build::DefaultTranslationContext::None);
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR set by cargo")).join(output);
    slint_build::compile_with_output_path(entry, out, config)
        .unwrap_or_else(|e| panic!("{entry} compiles: {e}"));
}

fn main() {
    compile("ui/settings/settings.slint", "settings.rs");
    println!("cargo:rerun-if-changed=ui/settings");
    println!("cargo:rerun-if-changed=../../i18n");
    // UI kit: components, gallery and snapshot hosts. Panels and settings
    // import components from `ui/components/kit.slint`.
    compile("ui/components/entry.slint", "kit.rs");
    println!("cargo:rerun-if-changed=ui/components");
    println!("cargo:rerun-if-changed=ui/assets");
    // The small message dialog the Linux shell runs in its own process.
    compile("ui/dialog/dialog.slint", "dialog.rs");
    println!("cargo:rerun-if-changed=ui/dialog");
    // Panels (ws-ui-panels).
    compile("ui/panels/panels.slint", "panels.rs");
    println!("cargo:rerun-if-changed=ui/panels");
}
