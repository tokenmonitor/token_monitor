# Translations

One gettext catalog per language: `common/i18n/<code>/LC_MESSAGES/tokenmon-ui.po`
(the file is named after the `tokenmon-ui` crate because Slint bundles it from
there). Slint's `@tr("...")` and Rust's `tokenmon_core::tr!("...")` read the
same files, so one English message id is translated once.

Covers the Rust clients (Windows and Rust macOS). The Swift app is not translated.

## Writing translatable text

- The message id is the English text. English is the source; a missing entry
  falls back to it.
- Rust: `tr!("Resets available")`, `tr!("Sign In to {}…", name)`.
  Slint: `@tr("Resets available")`, `@tr("Sign In to {}…", name)`.
  The first argument must be a string literal (the extractor reads it).
- Placeholders are `{}`, filled in order. A translation may move them but must
  keep their count and order of meaning.
- One whole sentence per message. Never build a sentence from translated
  fragments or append a translated word to another; word order differs per
  language. Put the variable parts in `{}` instead.
- Provider and product names (Grok, Claude, Cursor, OpenCode, ChatGPT,
  OpenRouter, TokenMon) are not translated; pass them as arguments.
- No plurals: phrase counts so one form works ("Days left: {}"), or use a
  separate message per case.
- Constants cannot call `tr!`; turn them into functions, or hold the literal with
  `tr_noop!("...")` and pass it to `i18n::tr()` where it is shown.
- Tests and tools run in English; only an app shell selects a language
  (`i18n::set_language`). Use `i18n::with_language("de", || ...)` in tests.
- Do not translate log lines, error `Debug` text, file paths, settings keys,
  URLs, or anything the user never reads.

Tooling: `python3 common/scripts/i18n/extract.py` rewrites `tokenmon-ui.pot`;
`python3 common/scripts/i18n/check.py` verifies every catalog against it.
