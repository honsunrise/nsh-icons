//! Reactive 12-language internationalization backed by NSH's build-time
//! `website/locales/*.json` bundle and `nsh_core::i18n`.

use std::fmt::Display;

use nsh_core::{
    element::{locale, locale_settings},
    i18n::{set_locale, translate},
    platform::Locale,
    storage::Storage,
};

pub const LOCALE_STORAGE_KEY: &str = "nsh-icons.locale";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SupportedLocale {
    En,
    Zh,
    ZhHant,
    Ja,
    Ko,
    Fr,
    De,
    Es,
    Pt,
    Ru,
    Ar,
    Hi,
}

impl SupportedLocale {
    pub const ALL: [Self; 12] = [
        Self::En,
        Self::Zh,
        Self::ZhHant,
        Self::Ja,
        Self::Ko,
        Self::Fr,
        Self::De,
        Self::Es,
        Self::Pt,
        Self::Ru,
        Self::Ar,
        Self::Hi,
    ];

    pub const fn tag(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Zh => "zh",
            Self::ZhHant => "zh-Hant",
            Self::Ja => "ja",
            Self::Ko => "ko",
            Self::Fr => "fr",
            Self::De => "de",
            Self::Es => "es",
            Self::Pt => "pt",
            Self::Ru => "ru",
            Self::Ar => "ar",
            Self::Hi => "hi",
        }
    }

    pub const fn code(self) -> &'static str {
        match self {
            Self::En => "EN",
            Self::Zh => "简中",
            Self::ZhHant => "繁中",
            Self::Ja => "JA",
            Self::Ko => "KO",
            Self::Fr => "FR",
            Self::De => "DE",
            Self::Es => "ES",
            Self::Pt => "PT",
            Self::Ru => "RU",
            Self::Ar => "AR",
            Self::Hi => "HI",
        }
    }

    pub const fn native_name(self) -> &'static str {
        match self {
            Self::En => "English",
            Self::Zh => "简体中文",
            Self::ZhHant => "繁體中文",
            Self::Ja => "日本語",
            Self::Ko => "한국어",
            Self::Fr => "Français",
            Self::De => "Deutsch",
            Self::Es => "Español",
            Self::Pt => "Português",
            Self::Ru => "Русский",
            Self::Ar => "العربية",
            Self::Hi => "हिन्दी",
        }
    }

    pub fn from_tag(raw: &str) -> Option<Self> {
        let normalized = raw.trim().replace('_', "-").to_ascii_lowercase();
        if normalized.is_empty() {
            return None;
        }
        if normalized == "zh-hant"
            || normalized.starts_with("zh-hant-")
            || normalized == "zh-tw"
            || normalized.starts_with("zh-tw-")
            || normalized == "zh-hk"
            || normalized.starts_with("zh-hk-")
            || normalized == "zh-mo"
            || normalized.starts_with("zh-mo-")
        {
            return Some(Self::ZhHant);
        }
        let primary = normalized.split('-').next().unwrap_or("");
        match primary {
            "en" => Some(Self::En),
            "zh" => Some(Self::Zh),
            "ja" => Some(Self::Ja),
            "ko" => Some(Self::Ko),
            "fr" => Some(Self::Fr),
            "de" => Some(Self::De),
            "es" => Some(Self::Es),
            "pt" => Some(Self::Pt),
            "ru" => Some(Self::Ru),
            "ar" => Some(Self::Ar),
            "hi" => Some(Self::Hi),
            _ => None,
        }
    }

    #[cfg(test)]
    const fn embedded_json(self) -> &'static str {
        match self {
            Self::En => include_str!("../../locales/en.json"),
            Self::Zh => include_str!("../../locales/zh.json"),
            Self::ZhHant => include_str!("../../locales/zh-Hant.json"),
            Self::Ja => include_str!("../../locales/ja.json"),
            Self::Ko => include_str!("../../locales/ko.json"),
            Self::Fr => include_str!("../../locales/fr.json"),
            Self::De => include_str!("../../locales/de.json"),
            Self::Es => include_str!("../../locales/es.json"),
            Self::Pt => include_str!("../../locales/pt.json"),
            Self::Ru => include_str!("../../locales/ru.json"),
            Self::Ar => include_str!("../../locales/ar.json"),
            Self::Hi => include_str!("../../locales/hi.json"),
        }
    }
}

/// Resolves the active UI language among the 12 supported locales and subscribes
/// to NSH's reactive locale signals.
pub fn active_locale() -> SupportedLocale {
    for lang in locale_settings().languages.iter() {
        if let Some(matched) = SupportedLocale::from_tag(lang.as_str()) {
            return matched;
        }
    }
    let current = locale();
    SupportedLocale::from_tag(current.as_str()).unwrap_or(SupportedLocale::En)
}

fn apply_locale(target: SupportedLocale) {
    if let Some(parsed) = Locale::parse(target.tag()) {
        set_locale(Some(parsed));
    }
}

/// Restores a previously saved UI language from persistent storage on startup.
/// Leaves the platform/browser default locale untouched when no valid value is stored.
pub fn restore_saved_locale() {
    if let Some(raw) = Storage::get_item(LOCALE_STORAGE_KEY)
        && let Some(saved) = SupportedLocale::from_tag(&raw)
    {
        apply_locale(saved);
    }
}

/// Synchronizes the active UI language with an external storage update (e.g. another tab).
pub fn sync_locale_from_storage() {
    match Storage::get_item(LOCALE_STORAGE_KEY)
        .as_deref()
        .and_then(SupportedLocale::from_tag)
    {
        Some(saved) => apply_locale(saved),
        None => set_locale(None),
    }
}

/// Switches the active UI language to `target` and persists the preference.
pub fn select_locale(target: SupportedLocale) {
    apply_locale(target);
    let _ = Storage::set_item(LOCALE_STORAGE_KEY, target.tag());
}

/// Translates `key` in the active UI language and subscribes to locale changes.
/// Passing the normalized `SupportedLocale::tag()` maps regional variants such as
/// `zh-TW`/`zh-HK`/`zh-MO` directly onto the build-time `zh-Hant` dictionary.
pub fn tr(key: &str) -> String {
    translate(key, Some(active_locale().tag()), &[])
}

/// Translates `key` with named `%{arg}` interpolations in the active UI language.
pub fn tr_args(key: &str, args: &[(&str, &dyn Display)]) -> String {
    translate(key, Some(active_locale().tag()), args)
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeSet, HashMap};

    use nsh_core::i18n::Translations;

    use super::*;

    fn load_catalog() -> HashMap<String, HashMap<String, String>> {
        let mut catalog = HashMap::with_capacity(SupportedLocale::ALL.len());
        for lang in SupportedLocale::ALL {
            let map: HashMap<String, String> = serde_json::from_str(lang.embedded_json())
                .unwrap_or_else(|err| {
                    panic!("embedded {}.json must be valid JSON: {err}", lang.tag())
                });
            catalog.insert(lang.tag().to_owned(), map);
        }
        catalog
    }

    fn extract_placeholders(value: &str) -> BTreeSet<String> {
        let mut names = BTreeSet::new();
        let mut rest = value;
        while let Some(start) = rest.find("%{") {
            let after = &rest[start + 2..];
            if let Some(end) = after.find('}') {
                names.insert(after[..end].to_owned());
                rest = &after[end + 1..];
            } else {
                break;
            }
        }
        names
    }

    #[test]
    fn all_12_locale_dictionaries_have_exact_key_and_placeholder_parity() {
        let catalog = load_catalog();
        let en = catalog.get("en").expect("en catalog");
        let en_keys: BTreeSet<&String> = en.keys().collect();

        for lang in SupportedLocale::ALL {
            let tag = lang.tag();
            let dict = catalog
                .get(tag)
                .unwrap_or_else(|| panic!("missing catalog for {tag}"));
            let keys: BTreeSet<&String> = dict.keys().collect();
            assert_eq!(en_keys, keys, "en.json and {tag}.json keys must match");

            for (key, en_val) in en {
                let val = &dict[key];
                assert!(!val.trim().is_empty(), "empty {tag} value for {key}");
                let bytes = val.as_bytes();
                for i in 0..bytes.len() {
                    if bytes[i] == b'{' && (i == 0 || bytes[i - 1] != b'%') {
                        panic!(
                            "locale `{tag}` key `{key}` has bare `{{...}}` instead of `%{{...}}`: {val}"
                        );
                    }
                }
                assert_eq!(
                    extract_placeholders(en_val),
                    extract_placeholders(val),
                    "placeholder mismatch for key {key} in {tag}"
                );
            }
            assert_eq!(
                dict.get("lang.code").map(String::as_str),
                Some(lang.code()),
                "lang.code in {tag}.json must match SupportedLocale::code()"
            );
        }
    }

    #[test]
    fn translations_and_tag_matching_cover_all_12_locales_and_regional_variants() {
        let translations = Translations::from_map(load_catalog());
        let cases = [
            ("en", SupportedLocale::En, "Licenses", "Blue"),
            ("en-GB", SupportedLocale::En, "Licenses", "Blue"),
            ("zh", SupportedLocale::Zh, "许可协议", "蓝色"),
            ("zh-CN", SupportedLocale::Zh, "许可协议", "蓝色"),
            ("zh-Hans-SG", SupportedLocale::Zh, "许可协议", "蓝色"),
            ("zh-Hant", SupportedLocale::ZhHant, "授權條款", "藍色"),
            ("zh-TW", SupportedLocale::ZhHant, "授權條款", "藍色"),
            ("zh-HK", SupportedLocale::ZhHant, "授權條款", "藍色"),
            ("zh-Hant-TW", SupportedLocale::ZhHant, "授權條款", "藍色"),
            ("ja-JP", SupportedLocale::Ja, "ライセンス", "ブルー"),
            ("ko-KR", SupportedLocale::Ko, "라이선스", "블루"),
            ("fr-CA", SupportedLocale::Fr, "Licences", "Bleu"),
            ("de-AT", SupportedLocale::De, "Lizenzen", "Blau"),
            ("es-MX", SupportedLocale::Es, "Licencias", "Azul"),
            ("pt-BR", SupportedLocale::Pt, "Licenças", "Azul"),
            ("ru-RU", SupportedLocale::Ru, "Лицензии", "Синий"),
            ("ar-SA", SupportedLocale::Ar, "التراخيص", "أزرق"),
            ("hi-IN", SupportedLocale::Hi, "लाइसेंस", "नीला"),
        ];
        for (tag, expected_locale, expected_licenses, expected_blue) in cases {
            let resolved = SupportedLocale::from_tag(tag).expect("supported locale");
            assert_eq!(resolved, expected_locale, "from_tag({tag})");
            assert_eq!(
                translations.translate(resolved.tag(), "footer.licenses", &[]),
                expected_licenses,
                "translate({tag}, footer.licenses)"
            );
            assert_eq!(
                translations.translate(resolved.tag(), "inspector.color.blue", &[]),
                expected_blue,
                "translate({tag}, inspector.color.blue)"
            );
        }
    }
}
