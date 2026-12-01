//! Translation of everything the user reads.
//!
//! One gettext catalog per language lives in `common/i18n/<code>/LC_MESSAGES/
//! tokenmon.po`. Slint's `@tr("...")` reads the same files (bundled at build
//! time), and Rust text goes through [`tr!`] so both sides share one catalog
//! and one set of English message ids.
//!
//! English is the source language: a message id is the English text, and a
//! missing translation falls back to it. The process-wide language starts as
//! English so tests and tools are unaffected by the machine they run on; only
//! an app shell calls [`set_language`].

mod catalog;
pub(crate) mod locale;

use std::borrow::Cow;
use std::cell::RefCell;
use std::sync::RwLock;

pub use catalog::Catalog;
pub use locale::{LOCALES, Locale, resolve};

static CURRENT: RwLock<&'static str> = RwLock::new("en");
static SYSTEM: RwLock<String> = RwLock::new(String::new());

thread_local! {
    /// A per-thread override (tests, previews); wins over the process language.
    static OVERRIDE: RefCell<Option<&'static str>> = const { RefCell::new(None) };
}

/// The language code in effect on this thread (`"en"`, `"de"`, ...).
pub fn language() -> &'static str {
    OVERRIDE.with(|o| *o.borrow()).unwrap_or_else(|| {
        *CURRENT
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    })
}

/// Records the operating system's language (a BCP-47 or POSIX tag such as
/// `de-DE`), which [`apply_setting`] follows when the setting is empty. Set once
/// at startup by the app shell.
pub fn set_system_locale(tag: &str) {
    SYSTEM
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone_from(&tag.to_owned());
}

/// The system language recorded by [`set_system_locale`] (empty if unset).
pub fn system_locale() -> String {
    SYSTEM
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
}

/// Selects the process language from the saved setting (`""` follows the
/// system language). Returns the code now in effect.
pub fn apply_setting(setting: &str) -> &'static str {
    set_language(setting, &system_locale())
}

/// Selects the process language from a user setting (`""` or `"system"` follow
/// `system`, a BCP-47 or POSIX locale such as `pt-BR` or `de_DE.UTF-8`).
/// Returns the code now in effect.
pub fn set_language(setting: &str, system: &str) -> &'static str {
    let code = resolve(setting, system);
    *CURRENT
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = code;
    code
}

/// Runs `f` with `code` as this thread's language, then restores it.
pub fn with_language<T>(code: &str, f: impl FnOnce() -> T) -> T {
    let code = resolve(code, "en");
    let previous = OVERRIDE.with(|o| o.replace(Some(code)));
    let out = f();
    OVERRIDE.with(|o| *o.borrow_mut() = previous);
    out
}

/// Translates `msgid` into the current language; English text when the
/// language has no entry for it.
pub fn tr(msgid: &str) -> Cow<'_, str> {
    match catalog::lookup(language(), msgid) {
        Some(text) => Cow::Borrowed(text),
        None => Cow::Borrowed(msgid),
    }
}

/// Translates `msgid`, then fills its `{}` placeholders in order with `args`.
pub fn tr_args(msgid: &str, args: &[&dyn std::fmt::Display]) -> String {
    fill(&tr(msgid), args)
}

/// Fills `{}` placeholders in order. A translation may place them anywhere
/// but must keep their count; extra placeholders stay as written.
pub fn fill(template: &str, args: &[&dyn std::fmt::Display]) -> String {
    let mut out = String::with_capacity(template.len() + 8 * args.len());
    let mut next = args.iter();
    let mut rest = template;
    while let Some(at) = rest.find("{}") {
        out.push_str(&rest[..at]);
        match next.next() {
            Some(arg) => out.push_str(&arg.to_string()),
            None => out.push_str("{}"),
        }
        rest = &rest[at + 2..];
    }
    out.push_str(rest);
    out
}

/// Translates a literal or a literal with `{}` placeholders.
///
/// `tr!("Resets available")`, `tr!("Sign In to {}…", name)`. The first
/// argument must be a string literal so the catalog extractor can find it.
#[macro_export]
macro_rules! tr {
    ($msgid:literal) => {
        $crate::i18n::tr($msgid).into_owned()
    };
    ($msgid:literal, $($arg:expr),+ $(,)?) => {
        $crate::i18n::tr_args($msgid, &[$(&$arg as &dyn ::std::fmt::Display),+])
    };
}

/// Marks a literal for translation without translating it now (constants
/// and tables); pass the result to [`tr`] when it is shown.
#[macro_export]
macro_rules! tr_noop {
    ($msgid:literal) => {
        $msgid
    };
}

/// The codes that have a bundled catalog.
pub use catalog::bundled;
