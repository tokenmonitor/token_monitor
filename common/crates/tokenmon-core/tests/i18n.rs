#![allow(missing_docs)]

use tokenmon_core::i18n::{Catalog, LOCALES, bundled, fill, resolve, tr, with_language};

/// Every language the project promises is listed once, English first.
#[test]
fn test_fifty_languages_listed_once() {
    assert_eq!(LOCALES.len(), 50);
    assert_eq!(LOCALES[0].code, "en");
    let mut codes: Vec<_> = LOCALES.iter().map(|l| l.code).collect();
    codes.sort_unstable();
    codes.dedup();
    assert_eq!(codes.len(), 50);
    for rtl in ["ar", "fa", "he"] {
        assert!(LOCALES.iter().any(|l| l.code == rtl && l.rtl), "{rtl}");
    }
    assert_eq!(LOCALES.iter().filter(|l| l.rtl).count(), 3);
}

/// System and saved locale tags map to a shipped language.
#[test]
fn test_resolve_tags() {
    assert_eq!(resolve("", "de_DE.UTF-8"), "de");
    assert_eq!(resolve("system", "pt-BR"), "pt");
    assert_eq!(resolve("ja", "de"), "ja");
    assert_eq!(resolve("", "zh-Hant-TW"), "zh");
    assert_eq!(resolve("", "nn-NO"), "nb");
    assert_eq!(resolve("", "no-NO"), "no");
    assert_eq!(resolve("", "iw"), "he");
    assert_eq!(resolve("", "xx"), "en");
    assert_eq!(resolve("", ""), "en");
}

/// The PO parser reads ids, strings, continuations and escapes, and skips
/// fuzzy or empty entries.
#[test]
fn test_catalog_parse() {
    let c = Catalog::parse(
        "msgid \"\"\nmsgstr \"Language: x\\n\"\n\n\
         msgid \"Hello {}\"\nmsgstr \"Hallo {}\"\n\n\
         #, fuzzy\nmsgid \"Fuzzy\"\nmsgstr \"Unsicher\"\n\n\
         msgid \"Empty\"\nmsgstr \"\"\n\n\
         msgid \"A \\\"q\\\"\"\nmsgstr \"\"\n\"B \\\\ \"\n\"c\\n\"\n",
    );
    assert_eq!(c.get("Hello {}"), Some("Hallo {}"));
    assert_eq!(c.get("Fuzzy"), None);
    assert_eq!(c.get("Empty"), None);
    assert_eq!(c.get("A \"q\""), Some("B \\ c\n"));
}

/// `{}` placeholders fill in order; surplus ones stay, extra args are dropped.
#[test]
fn test_fill() {
    assert_eq!(fill("{} of {}", &[&1, &"two"]), "1 of two");
    assert_eq!(fill("{} {}", &[&1]), "1 {}");
    assert_eq!(fill("x", &[&1]), "x");
}

/// English is the default and a missing entry falls back to it.
#[test]
fn test_fallback_to_english() {
    assert_eq!(tr("No such message anywhere"), "No such message anywhere");
    with_language("de", || {
        assert_eq!(tr("No such message anywhere"), "No such message anywhere");
    });
    assert_eq!(tokenmon_core::i18n::language(), "en");
}

/// Every bundled catalog belongs to a listed language.
#[test]
fn test_bundled_catalogs_are_listed_languages() {
    for code in bundled() {
        assert!(LOCALES.iter().any(|l| l.code == code), "{code}");
    }
}

/// All 49 non-English languages ship a catalog that the runtime parser reads.
#[test]
fn test_every_language_has_a_readable_catalog() {
    let shipped: Vec<_> = bundled().collect();
    for l in LOCALES.iter().filter(|l| l.code != "en") {
        assert!(shipped.contains(&l.code), "{} has no catalog", l.code);
        with_language(l.code, || {
            assert!(!tr("Cancel").is_empty(), "{}", l.code);
            assert_ne!(
                tokenmon_core::tr!("Are you sure you want to quit TokenMon?"),
                "",
                "{}",
                l.code
            );
        });
    }
    assert_eq!(shipped.len(), 49);
}

#[test]
fn test_picker_label_has_flag_english_and_native_name() {
    use tokenmon_core::i18n::{LOCALES, Locale};
    let label = |code: &str| Locale::by_code(code).expect("shipped").label();
    assert_eq!(label("en"), "🇺🇸 English");
    assert_eq!(label("es"), "🇪🇸 Spanish / Español");
    assert_eq!(label("ja"), "🇯🇵 Japanese / 日本語");
    for l in &LOCALES {
        assert_eq!(
            l.flag.chars().count(),
            2,
            "{} flag is two regional indicators",
            l.code
        );
        assert_ne!(l.english_name, "");
    }
}

#[test]
fn test_picker_flag_key_and_name_label() {
    use tokenmon_core::i18n::{LOCALES, Locale};
    let l = |c: &str| Locale::by_code(c).expect("shipped");
    assert_eq!(l("en").country(), "us");
    assert_eq!(l("ja").country(), "jp");
    assert_eq!(l("en").name_label(), "English");
    assert_eq!(l("de").name_label(), "German / Deutsch");
    for loc in &LOCALES {
        assert_eq!(loc.country().len(), 2, "{}", loc.code);
    }
}
