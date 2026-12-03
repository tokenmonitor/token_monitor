//! The system UI language as a locale tag.
//!
//! Order: the POSIX environment (`LC_ALL`, `LC_MESSAGES`, `LANGUAGE`, `LANG`;
//! the same rule as `tokenmon_app::language::locale_from_env`), then the
//! user's `locale.conf` (`$XDG_CONFIG_HOME/locale.conf`), then
//! `/etc/locale.conf` (systemd's system-wide setting, which graphical
//! sessions often do not export into the environment).
//!
//! This module does not depend on `tokenmon-app` (which would pull the whole
//! UI into an adapter crate). The shell can pass the result of
//! `locale_from_env` as `env_locale` to [`system_locale`], or call
//! [`system_locale_from_process`] which applies the same rule. The tag is
//! POSIX style (`de_DE.UTF-8`); `tokenmon_core::i18n` accepts it as is, and
//! [`to_bcp47`] converts it for anything that wants BCP-47.

use std::path::{Path, PathBuf};

/// The variables that name a locale, highest priority first.
pub const LOCALE_VARIABLES: [&str; 4] = ["LC_ALL", "LC_MESSAGES", "LANGUAGE", "LANG"];

/// The first of [`LOCALE_VARIABLES`] that is set to something other than
/// empty, `C` or `POSIX`; for a colon list (`LANGUAGE=de:en`) its first entry.
/// Empty when none is set.
///
/// ```
/// use tokenmon_platform_linux::locale::locale_from_env;
/// let env = |k: &str| match k {
///     "LC_ALL" => Some("C".to_owned()),
///     "LANGUAGE" => Some("pt_BR:en".to_owned()),
///     _ => None,
/// };
/// assert_eq!(locale_from_env(env), "pt_BR");
/// ```
pub fn locale_from_env(get: impl Fn(&str) -> Option<String>) -> String {
    LOCALE_VARIABLES
        .iter()
        .filter_map(|k| get(k))
        .find(|v| !v.is_empty() && v != "C" && v != "POSIX")
        .and_then(|v| v.split(':').next().map(str::to_owned))
        .unwrap_or_default()
}

/// The `KEY=VALUE` pairs of a `locale.conf` (shell-style: comments with `#`,
/// optional single or double quotes around the value).
#[must_use]
pub fn parse_locale_conf(text: &str) -> Vec<(String, String)> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter_map(|l| l.split_once('='))
        .map(|(k, v)| {
            let v = v.trim();
            let v = v
                .strip_prefix('"')
                .and_then(|s| s.strip_suffix('"'))
                .or_else(|| v.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')))
                .unwrap_or(v);
            (k.trim().to_owned(), v.to_owned())
        })
        .collect()
}

/// The locale a `locale.conf` text names, by the same rule as [`locale_from_env`].
///
/// ```
/// use tokenmon_platform_linux::locale::locale_from_conf;
/// assert_eq!(locale_from_conf("LANG=\"de_DE.UTF-8\"\n"), "de_DE.UTF-8");
/// ```
#[must_use]
pub fn locale_from_conf(text: &str) -> String {
    let pairs = parse_locale_conf(text);
    locale_from_env(|name| {
        pairs
            .iter()
            .rev()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.clone())
    })
}

/// The system UI language tag, empty when nothing names one.
///
/// `env_locale` is the environment's answer (see [`locale_from_env`]); when
/// empty, `read_file` is asked for the user's then the system `locale.conf`.
pub fn system_locale(
    env_locale: &str,
    config_home: &Path,
    read_file: &dyn Fn(&Path) -> Option<String>,
) -> String {
    if !env_locale.is_empty() {
        return env_locale.to_owned();
    }
    [
        config_home.join("locale.conf"),
        PathBuf::from("/etc/locale.conf"),
    ]
    .iter()
    .filter_map(|p| read_file(p))
    .map(|text| locale_from_conf(&text))
    .find(|tag| !tag.is_empty())
    .unwrap_or_default()
}

/// [`system_locale`] over the process environment and real files;
/// `config_home` is `$XDG_CONFIG_HOME` (see `LinuxPaths::autostart_dir`'s parent).
#[must_use]
pub fn system_locale_from_process(config_home: &Path) -> String {
    let env = locale_from_env(|k| std::env::var(k).ok());
    system_locale(&env, config_home, &|p| std::fs::read_to_string(p).ok())
}

/// A POSIX locale as BCP-47: encoding and modifier dropped, `_` to `-`
/// (`de_DE.UTF-8@euro` becomes `de-DE`). `C`, `POSIX` and empty give empty.
///
/// ```
/// use tokenmon_platform_linux::locale::to_bcp47;
/// assert_eq!(to_bcp47("pt_BR.UTF-8"), "pt-BR");
/// assert_eq!(to_bcp47("sr_RS@latin"), "sr-RS");
/// assert_eq!(to_bcp47("C"), "");
/// ```
#[must_use]
pub fn to_bcp47(tag: &str) -> String {
    let base = tag.split(['.', '@']).next().unwrap_or_default();
    if matches!(base, "" | "C" | "POSIX") {
        String::new()
    } else {
        base.replace('_', "-")
    }
}
