#![cfg_attr(not(unix), allow(missing_docs))]
#![cfg(unix)]
//! System language detection: environment precedence, locale.conf parsing and tag conversion.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use tokenmon_platform_linux::locale::{
    locale_from_conf, locale_from_env, parse_locale_conf, system_locale, to_bcp47,
};

fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
    let map: HashMap<String, String> = pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect();
    move |k| map.get(k).cloned()
}

/// `LC_ALL` beats `LC_MESSAGES`, which beats `LANGUAGE`, which beats `LANG`.
#[test]
fn environment_precedence() {
    let all = [
        ("LC_ALL", "fr_FR"),
        ("LC_MESSAGES", "de_DE"),
        ("LANGUAGE", "es"),
        ("LANG", "it_IT"),
    ];
    assert_eq!(locale_from_env(env(&all)), "fr_FR");
    assert_eq!(locale_from_env(env(&all[1..])), "de_DE");
    assert_eq!(locale_from_env(env(&all[2..])), "es");
    assert_eq!(locale_from_env(env(&all[3..])), "it_IT");
}

/// Empty, `C` and `POSIX` values are skipped, and a `LANGUAGE` colon list yields its first entry.
#[test]
fn c_locale_and_lists_are_handled() {
    let e = env(&[
        ("LC_ALL", "C"),
        ("LC_MESSAGES", "POSIX"),
        ("LANGUAGE", "pt_BR:en"),
        ("LANG", "en_US.UTF-8"),
    ]);
    assert_eq!(locale_from_env(e), "pt_BR");
    assert_eq!(locale_from_env(env(&[("LANG", "C")])), "");
    assert_eq!(locale_from_env(env(&[])), "");
}

/// `locale.conf` lines parse with comments, blanks and quotes handled.
#[test]
fn locale_conf_parsing() {
    let text = "# comment\n\nLANG=\"de_DE.UTF-8\"\nLC_TIME='en_GB.UTF-8'\nLANGUAGE=de:en\n";
    let pairs = parse_locale_conf(text);
    assert_eq!(pairs[0], ("LANG".to_owned(), "de_DE.UTF-8".to_owned()));
    assert_eq!(pairs[1], ("LC_TIME".to_owned(), "en_GB.UTF-8".to_owned()));
    assert_eq!(locale_from_conf(text), "de");
    assert_eq!(locale_from_conf("LANG=\"C\"\n"), "");
    assert_eq!(locale_from_conf("garbage without equals"), "");
}

fn files(entries: &[(&str, &str)]) -> impl Fn(&Path) -> Option<String> {
    let map: HashMap<PathBuf, String> = entries
        .iter()
        .map(|(p, t)| (PathBuf::from(p), (*t).to_owned()))
        .collect();
    move |p| map.get(p).cloned()
}

/// A locale from the environment is used as is and no file is read.
#[test]
fn environment_wins_over_files() {
    let read = files(&[("/etc/locale.conf", "LANG=de_DE.UTF-8\n")]);
    assert_eq!(
        system_locale("fr_FR.UTF-8", Path::new("/home/a/.config"), &read),
        "fr_FR.UTF-8"
    );
}

/// Without an environment answer, the user's locale.conf beats the system one.
#[test]
fn user_locale_conf_beats_system() {
    let read = files(&[
        ("/home/a/.config/locale.conf", "LANG=es_ES.UTF-8\n"),
        ("/etc/locale.conf", "LANG=de_DE.UTF-8\n"),
    ]);
    assert_eq!(
        system_locale("", Path::new("/home/a/.config"), &read),
        "es_ES.UTF-8"
    );
}

/// With only `/etc/locale.conf` present it is used, and a C locale there falls through to nothing.
#[test]
fn system_locale_conf_is_the_last_resort() {
    let read = files(&[("/etc/locale.conf", "LANG=ja_JP.UTF-8\n")]);
    assert_eq!(
        system_locale("", Path::new("/home/a/.config"), &read),
        "ja_JP.UTF-8"
    );
    let c_only = files(&[("/etc/locale.conf", "LANG=C\n")]);
    assert_eq!(system_locale("", Path::new("/home/a/.config"), &c_only), "");
    assert_eq!(system_locale("", Path::new("/x"), &files(&[])), "");
}

/// A user file that names no language falls through to the system file.
#[test]
fn empty_user_file_falls_through() {
    let read = files(&[
        ("/home/a/.config/locale.conf", "# nothing\n"),
        ("/etc/locale.conf", "LANG=ko_KR.UTF-8\n"),
    ]);
    assert_eq!(
        system_locale("", Path::new("/home/a/.config"), &read),
        "ko_KR.UTF-8"
    );
}

/// POSIX tags convert to BCP-47 and the core catalog resolver accepts both forms.
#[test]
fn tags_convert_to_bcp47_and_resolve() {
    assert_eq!(to_bcp47("de_DE.UTF-8@euro"), "de-DE");
    assert_eq!(to_bcp47("zh_CN"), "zh-CN");
    assert_eq!(to_bcp47("C"), "");
    assert_eq!(to_bcp47("POSIX"), "");
    assert_eq!(to_bcp47(""), "");
    for tag in ["pt_BR.UTF-8", &to_bcp47("pt_BR.UTF-8")] {
        assert_eq!(tokenmon_core::i18n::resolve("system", tag), "pt");
    }
}
