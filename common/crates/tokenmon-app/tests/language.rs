//! The app's language comes from the saved setting, else the system's.
#![allow(missing_docs)]

use std::sync::Arc;

use tokenmon_app::language::{init, locale_from_env};
use tokenmon_core::settings::{AppSettings, SettingsFile};

fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
    move |k| {
        pairs
            .iter()
            .find(|(name, _)| *name == k)
            .map(|(_, v)| (*v).to_owned())
    }
}

/// POSIX variables are read in their documented order, skipping empty, `C`
/// and `POSIX` values, and a `LANGUAGE` list takes its first entry.
#[test]
fn test_locale_from_env_order_and_skips() {
    assert_eq!(locale_from_env(env(&[])), "");
    assert_eq!(
        locale_from_env(env(&[("LANG", "de_DE.UTF-8")])),
        "de_DE.UTF-8"
    );
    assert_eq!(
        locale_from_env(env(&[("LC_ALL", "fr_FR"), ("LANG", "de_DE")])),
        "fr_FR"
    );
    assert_eq!(
        locale_from_env(env(&[("LC_ALL", "C"), ("LANG", "it_IT")])),
        "it_IT"
    );
    assert_eq!(
        locale_from_env(env(&[("LC_ALL", ""), ("LANG", "POSIX")])),
        ""
    );
    assert_eq!(
        locale_from_env(env(&[("LANGUAGE", "pt_BR:en"), ("LANG", "de")])),
        "pt_BR"
    );
}

/// With no saved language the system's is used; a saved one wins. One test:
/// the language is process-wide state.
#[test]
fn test_init_follows_the_setting_then_the_system() {
    let settings = AppSettings::new(Arc::new(SettingsFile::in_memory()));
    assert_eq!(init(&settings, "es_ES.UTF-8"), "es");
    assert_eq!(
        init(&settings, "xx"),
        "en",
        "an unknown system language is English"
    );
    settings.set_language("ja");
    assert_eq!(init(&settings, "es"), "ja");
    settings.set_language("");
    assert_eq!(init(&settings, "de"), "de");
    init(&settings, "en");
}
