#![allow(missing_docs)]

use tokenmon_core::i18n::{Catalog, LOCALES, Locale, bundled, fill, resolve, tr, with_language};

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

/// Picker labels carry the flag and both names (once for English), the flag
/// maps to a lowercase country key, and lookup by code works.
#[test]
fn test_picker_labels_and_country_keys() {
    let en = Locale::by_code("en").expect("English");
    assert_eq!(en.name_label(), "English");
    assert_eq!(en.label(), "🇺🇸 English");
    assert_eq!(en.country(), "us");
    let de = Locale::by_code("de").expect("German");
    assert_eq!(de.name_label(), "German / Deutsch");
    assert_eq!(de.label(), "🇩🇪 German / Deutsch");
    assert_eq!(de.country(), "de");
    assert!(Locale::by_code("xx").is_none());
    for l in LOCALES {
        assert_eq!(l.country().len(), 2, "{}", l.code);
    }
}

/// An empty catalog reports empty; a parsed one reports its entries.
#[test]
fn test_catalog_size_helpers() {
    let empty = Catalog::parse("");
    assert!(empty.is_empty());
    assert_eq!(empty.len(), 0);
    let one = Catalog::parse("msgid \"a\"\nmsgstr \"b\"\n");
    assert!(!one.is_empty());
    assert_eq!(one.len(), 1);
}

/// Ignore metadata, malformed lines and unfinished entries while retaining the
/// next translated message and its continued text.
#[test]
fn catalog_recovers_after_incomplete_and_context_entries() {
    let c = Catalog::parse(
        r#"
# translator comment
msgctxt "context"
"continued"
msgid "incomplete"

msgid "one"
msgid_plural "many"
"continued"
msgstr[0] "uno"
unknown directive

msgid "two"
" words"
msgstr "dos"
" palabras"
"#,
    );
    assert_eq!(c.get("incomplete"), None);
    assert_eq!(c.get("one"), Some("uno"));
    assert_eq!(c.get("two words"), Some("dos palabras"));
}
