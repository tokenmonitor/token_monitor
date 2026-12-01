//! The languages TokenMon ships and how a system or saved locale maps to one.

/// A language the app can show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Locale {
    /// Catalog code (`"de"`), the folder name under `common/i18n`.
    pub code: &'static str,
    /// The language's own name, shown in the language picker.
    pub native_name: &'static str,
    /// Written right to left.
    pub rtl: bool,
}

const fn l(code: &'static str, native_name: &'static str) -> Locale {
    Locale {
        code,
        native_name,
        rtl: false,
    }
}

const fn rtl(code: &'static str, native_name: &'static str) -> Locale {
    Locale {
        code,
        native_name,
        rtl: true,
    }
}

/// Every language, English first, then in the order the project lists them.
pub const LOCALES: [Locale; 50] = [
    l("en", "English"),
    l("es", "Español"),
    l("de", "Deutsch"),
    l("ja", "日本語"),
    l("fr", "Français"),
    l("pt", "Português"),
    l("ru", "Русский"),
    l("it", "Italiano"),
    l("nl", "Nederlands"),
    l("pl", "Polski"),
    l("tr", "Türkçe"),
    l("id", "Bahasa Indonesia"),
    l("zh", "中文"),
    rtl("fa", "فارسی"),
    l("cs", "Čeština"),
    l("ko", "한국어"),
    l("vi", "Tiếng Việt"),
    rtl("ar", "العربية"),
    l("uk", "Українська"),
    l("hu", "Magyar"),
    l("sv", "Svenska"),
    l("ro", "Română"),
    l("el", "Ελληνικά"),
    l("da", "Dansk"),
    l("fi", "Suomi"),
    rtl("he", "עברית"),
    l("sk", "Slovenčina"),
    l("th", "ไทย"),
    l("bg", "Български"),
    l("hr", "Hrvatski"),
    l("nb", "Norsk bokmål"),
    l("sr", "Српски"),
    l("lt", "Lietuvių"),
    l("sl", "Slovenščina"),
    l("ca", "Català"),
    l("bn", "বাংলা"),
    l("et", "Eesti"),
    l("no", "Norsk"),
    l("lv", "Latviešu"),
    l("hi", "हिन्दी"),
    l("az", "Azərbaycanca"),
    l("bs", "Bosanski"),
    l("ms", "Bahasa Melayu"),
    l("ka", "ქართული"),
    l("uz", "Oʻzbekcha"),
    l("is", "Íslenska"),
    l("mk", "Македонски"),
    l("sq", "Shqip"),
    l("kk", "Қазақша"),
    l("hy", "Հայերեն"),
];

impl Locale {
    /// The locale for a catalog code.
    pub fn by_code(code: &str) -> Option<&'static Locale> {
        LOCALES.iter().find(|l| l.code == code)
    }
}

/// The catalog code for a BCP-47 or POSIX locale tag (`pt-BR`, `zh_CN.UTF-8`,
/// `nn`), or `None` when the language is not shipped.
pub fn code_for_tag(tag: &str) -> Option<&'static str> {
    let tag = tag.split(['.', '@']).next().unwrap_or(tag);
    let lang = tag
        .split(['-', '_'])
        .next()
        .unwrap_or(tag)
        .to_ascii_lowercase();
    let lang = match lang.as_str() {
        // Older and regional codes that share a shipped catalog.
        "iw" => "he",
        "in" => "id",
        "nn" => "nb",
        "fil" => return None,
        other => other,
    };
    LOCALES.iter().find(|l| l.code == lang).map(|l| l.code)
}

/// The code to use for a saved `setting` (`""` or `"system"` follow `system`,
/// else a code or tag). Anything unrecognised is English.
pub fn resolve(setting: &str, system: &str) -> &'static str {
    let setting = setting.trim();
    let wanted = if setting.is_empty() || setting.eq_ignore_ascii_case("system") {
        system
    } else {
        setting
    };
    code_for_tag(wanted).unwrap_or("en")
}
