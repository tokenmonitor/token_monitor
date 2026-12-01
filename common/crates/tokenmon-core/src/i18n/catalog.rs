//! Bundled gettext catalogs, parsed once on first use.

use std::collections::HashMap;
use std::sync::OnceLock;

include!(concat!(env!("OUT_DIR"), "/catalogs.rs"));

/// One language's translations: English message id to translated text.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Catalog {
    entries: HashMap<String, String>,
}

/// Which quoted field a continuation line belongs to.
#[derive(Clone, Copy, PartialEq)]
enum Field {
    None,
    Id,
    Str,
    Ctx,
}

impl Catalog {
    /// Parses the text of a `.po` file. Entries with an empty translation or
    /// marked `fuzzy` are left out so they fall back to English.
    pub fn parse(source: &str) -> Self {
        let mut entries = HashMap::new();
        let (mut id, mut msg, mut fuzzy) = (None::<String>, None::<String>, false);
        let mut field = Field::None;
        let mut flush = |id: &mut Option<String>, msg: &mut Option<String>, fuzzy: &mut bool| {
            let Some(i) = id.take() else {
                return;
            };
            if let Some(m) = msg.take()
                && !i.is_empty()
                && !m.is_empty()
                && !*fuzzy
            {
                entries.insert(i, m);
            }
            *fuzzy = false;
        };
        for line in source.lines() {
            let line = line.trim();
            if line.is_empty() {
                flush(&mut id, &mut msg, &mut fuzzy);
                field = Field::None;
            } else if line.starts_with("#,") {
                fuzzy |= line.contains("fuzzy");
            } else if line.starts_with('#') {
            } else if let Some(rest) = line.strip_prefix("msgctxt") {
                let _ = rest;
                field = Field::Ctx;
            } else if let Some(rest) = line.strip_prefix("msgid_plural") {
                let _ = rest;
                field = Field::None;
            } else if let Some(rest) = line.strip_prefix("msgid") {
                flush(&mut id, &mut msg, &mut fuzzy);
                id = Some(unquote(rest));
                field = Field::Id;
            } else if let Some(rest) = line.strip_prefix("msgstr") {
                msg = Some(unquote(rest.trim_start_matches(|c: char| {
                    c == '[' || c == ']' || c.is_ascii_digit()
                })));
                field = Field::Str;
            } else if line.starts_with('"') {
                match field {
                    Field::Id => id.get_or_insert_with(String::new).push_str(&unquote(line)),
                    Field::Str => msg.get_or_insert_with(String::new).push_str(&unquote(line)),
                    Field::Ctx | Field::None => {}
                }
            }
        }
        flush(&mut id, &mut msg, &mut fuzzy);
        Self { entries }
    }

    /// The translation of `msgid`, if this catalog has one.
    pub fn get(&self, msgid: &str) -> Option<&str> {
        self.entries.get(msgid).map(String::as_str)
    }

    /// Number of translated entries.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the catalog has no translations.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// The text between the outer quotes of a PO string, with escapes resolved.
fn unquote(raw: &str) -> String {
    let raw = raw.trim();
    let inner = raw
        .strip_prefix('"')
        .and_then(|r| r.strip_suffix('"'))
        .unwrap_or(raw);
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('"') => out.push('"'),
            Some('\\') | None => out.push('\\'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
        }
    }
    out
}

fn catalogs() -> &'static HashMap<&'static str, Catalog> {
    static ALL: OnceLock<HashMap<&'static str, Catalog>> = OnceLock::new();
    ALL.get_or_init(|| {
        CATALOGS
            .iter()
            .map(|(code, src)| (*code, Catalog::parse(src)))
            .collect()
    })
}

/// The translation of `msgid` in `language`, or `None` for English, an
/// unknown language, or a missing entry.
pub(super) fn lookup(language: &str, msgid: &str) -> Option<&'static str> {
    if language == "en" {
        return None;
    }
    catalogs().get(language)?.get(msgid)
}

/// The language codes that have a catalog.
pub fn bundled() -> impl Iterator<Item = &'static str> {
    CATALOGS.iter().map(|(code, _)| *code)
}
