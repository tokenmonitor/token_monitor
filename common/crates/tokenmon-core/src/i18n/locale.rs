//! The languages TokenMon ships and how a system or saved locale maps to one.

/// A language the app can show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Locale {
    /// Catalog code (`"de"`), the folder name under `common/i18n`.
    pub code: &'static str,
    /// The language's name in English.
    pub english_name: &'static str,
    /// The flag emoji of the language's main country (the USA for English).
    pub flag: &'static str,
    /// The language's own name.
    pub native_name: &'static str,
    /// Written right to left.
    pub rtl: bool,
}

const fn l(
    code: &'static str,
    english_name: &'static str,
    flag: &'static str,
    native_name: &'static str,
) -> Locale {
    Locale {
        code,
        english_name,
        flag,
        native_name,
        rtl: false,
    }
}

const fn rtl(
    code: &'static str,
    english_name: &'static str,
    flag: &'static str,
    native_name: &'static str,
) -> Locale {
    Locale {
        code,
        english_name,
        flag,
        native_name,
        rtl: true,
    }
}

/// Every language, English first, then in the order the project lists them.
pub const LOCALES: [Locale; 50] = [
    l("en", "English", "🇺🇸", "English"),
    l("es", "Spanish", "🇪🇸", "Español"),
    l("de", "German", "🇩🇪", "Deutsch"),
    l("ja", "Japanese", "🇯🇵", "日本語"),
    l("fr", "French", "🇫🇷", "Français"),
    l("pt", "Portuguese", "🇵🇹", "Português"),
    l("ru", "Russian", "🇷🇺", "Русский"),
    l("it", "Italian", "🇮🇹", "Italiano"),
    l("nl", "Dutch", "🇳🇱", "Nederlands"),
    l("pl", "Polish", "🇵🇱", "Polski"),
    l("tr", "Turkish", "🇹🇷", "Türkçe"),
    l("id", "Indonesian", "🇮🇩", "Bahasa Indonesia"),
    l("zh", "Chinese", "🇨🇳", "中文"),
    rtl("fa", "Persian", "🇮🇷", "فارسی"),
    l("cs", "Czech", "🇨🇿", "Čeština"),
    l("ko", "Korean", "🇰🇷", "한국어"),
    l("vi", "Vietnamese", "🇻🇳", "Tiếng Việt"),
    rtl("ar", "Arabic", "🇸🇦", "العربية"),
    l("uk", "Ukrainian", "🇺🇦", "Українська"),
    l("hu", "Hungarian", "🇭🇺", "Magyar"),
    l("sv", "Swedish", "🇸🇪", "Svenska"),
    l("ro", "Romanian", "🇷🇴", "Română"),
    l("el", "Greek", "🇬🇷", "Ελληνικά"),
    l("da", "Danish", "🇩🇰", "Dansk"),
    l("fi", "Finnish", "🇫🇮", "Suomi"),
    rtl("he", "Hebrew", "🇮🇱", "עברית"),
    l("sk", "Slovak", "🇸🇰", "Slovenčina"),
    l("th", "Thai", "🇹🇭", "ไทย"),
    l("bg", "Bulgarian", "🇧🇬", "Български"),
    l("hr", "Croatian", "🇭🇷", "Hrvatski"),
    l("nb", "Norwegian Bokmål", "🇳🇴", "Norsk bokmål"),
    l("sr", "Serbian", "🇷🇸", "Српски"),
    l("lt", "Lithuanian", "🇱🇹", "Lietuvių"),
    l("sl", "Slovenian", "🇸🇮", "Slovenščina"),
    l("ca", "Catalan", "🇪🇸", "Català"),
    l("bn", "Bengali", "🇧🇩", "বাংলা"),
    l("et", "Estonian", "🇪🇪", "Eesti"),
    l("no", "Norwegian", "🇳🇴", "Norsk"),
    l("lv", "Latvian", "🇱🇻", "Latviešu"),
    l("hi", "Hindi", "🇮🇳", "हिन्दी"),
    l("az", "Azerbaijani", "🇦🇿", "Azərbaycanca"),
    l("bs", "Bosnian", "🇧🇦", "Bosanski"),
    l("ms", "Malay", "🇲🇾", "Bahasa Melayu"),
    l("ka", "Georgian", "🇬🇪", "ქართული"),
    l("uz", "Uzbek", "🇺🇿", "Oʻzbekcha"),
    l("is", "Icelandic", "🇮🇸", "Íslenska"),
    l("mk", "Macedonian", "🇲🇰", "Македонски"),
    l("sq", "Albanian", "🇦🇱", "Shqip"),
    l("kk", "Kazakh", "🇰🇿", "Қазақша"),
    l("hy", "Armenian", "🇦🇲", "Հայերեն"),
];

impl Locale {
    /// The country of [`Self::flag`] as a lowercase ISO 3166 code (`"us"`),
    /// the key of the bundled flag image.
    pub fn country(&self) -> String {
        self.flag
            .chars()
            .filter_map(|c| u32::from(c).checked_sub(0x1F1E6))
            .filter_map(|n| u8::try_from(n).ok())
            .map(|n| char::from(b'a' + n))
            .collect()
    }

    /// The picker text without the flag: `<English name> / <own name>` (the
    /// name once when both are the same).
    pub fn name_label(&self) -> String {
        if self.english_name == self.native_name {
            self.english_name.to_owned()
        } else {
            format!("{} / {}", self.english_name, self.native_name)
        }
    }

    /// The picker entry: `<flag> <English name> / <own name>` (the name once
    /// when both are the same, as for English).
    pub fn label(&self) -> String {
        if self.english_name == self.native_name {
            format!("{} {}", self.flag, self.english_name)
        } else {
            format!("{} {} / {}", self.flag, self.english_name, self.native_name)
        }
    }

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
