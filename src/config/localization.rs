use std::collections::HashMap;

#[derive(Debug, Clone)]
pub struct LocaleInfo {
    pub code: &'static str,
    pub native_name: &'static str,
}

pub const SUPPORTED_LOCALES: &[LocaleInfo] = &[
    LocaleInfo {
        code: "en-US",
        native_name: "English (US)",
    },
    LocaleInfo {
        code: "tr-TR",
        native_name: "Türkçe",
    },
    LocaleInfo {
        code: "de-DE",
        native_name: "Deutsch",
    },
    LocaleInfo {
        code: "es-ES",
        native_name: "Español",
    },
    LocaleInfo {
        code: "fr-FR",
        native_name: "Français",
    },
    LocaleInfo {
        code: "it-IT",
        native_name: "Italiano",
    },
    LocaleInfo {
        code: "ja-JP",
        native_name: "日本語",
    },
    LocaleInfo {
        code: "ko-KR",
        native_name: "한국어",
    },
    LocaleInfo {
        code: "nl-NL",
        native_name: "Nederlands",
    },
    LocaleInfo {
        code: "pl-PL",
        native_name: "Polski",
    },
    LocaleInfo {
        code: "pt-BR",
        native_name: "Português (Brasil)",
    },
    LocaleInfo {
        code: "ru-RU",
        native_name: "Русский",
    },
    LocaleInfo {
        code: "uk-UA",
        native_name: "Українська",
    },
    LocaleInfo {
        code: "zh-CN",
        native_name: "简体中文",
    },
];

#[derive(Clone)]
pub struct Localization {
    active_code: String,
    fallback: HashMap<String, String>,
    active: HashMap<String, String>,
}

impl Localization {
    pub fn new(requested: &str) -> Self {
        let fallback = parse_locale_json(include_str!("../../assets/locales/en-US.json"));
        let resolved = resolve_locale_code(requested);
        let active = load_locale_map(&resolved).unwrap_or_else(|| fallback.clone());
        Self {
            active_code: resolved,
            fallback,
            active,
        }
    }

    pub fn set_language(&mut self, requested: &str) {
        let resolved = resolve_locale_code(requested);
        if resolved == self.active_code {
            return;
        }
        self.active = load_locale_map(&resolved).unwrap_or_else(|| self.fallback.clone());
        self.active_code = resolved;
    }

    pub fn active_code(&self) -> &str {
        &self.active_code
    }

    pub fn get<'a>(&'a self, key: &'a str) -> &'a str {
        if let Some(val) = self.active.get(key) {
            return val.as_str();
        }
        if let Some(val) = self.fallback.get(key) {
            return val.as_str();
        }
        key
    }

    pub fn get_or<'a>(&'a self, key: &str, default_text: &'a str) -> &'a str {
        if let Some(val) = self.active.get(key) {
            return val.as_str();
        }
        if let Some(val) = self.fallback.get(key) {
            return val.as_str();
        }
        default_text
    }
}

fn resolve_locale_code(requested: &str) -> String {
    if !requested.is_empty() && !requested.eq_ignore_ascii_case("system") {
        if let Some(found) = SUPPORTED_LOCALES
            .iter()
            .find(|l| l.code.eq_ignore_ascii_case(requested))
        {
            return found.code.to_string();
        }
        let prefix = requested.split(['-', '_']).next().unwrap_or("");
        if let Some(found) = SUPPORTED_LOCALES.iter().find(|l| {
            l.code
                .split('-')
                .next()
                .unwrap_or("")
                .eq_ignore_ascii_case(prefix)
        }) {
            return found.code.to_string();
        }
    }

    let sys = detect_windows_ui_locale();
    let prefix = sys.split(['-', '_']).next().unwrap_or("en");
    if let Some(found) = SUPPORTED_LOCALES
        .iter()
        .find(|l| l.code.eq_ignore_ascii_case(&sys))
    {
        return found.code.to_string();
    }
    if let Some(found) = SUPPORTED_LOCALES.iter().find(|l| {
        l.code
            .split('-')
            .next()
            .unwrap_or("")
            .eq_ignore_ascii_case(prefix)
    }) {
        return found.code.to_string();
    }
    "en-US".to_string()
}

fn detect_windows_ui_locale() -> String {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::Globalization::GetUserDefaultLocaleName;
        let mut buf = [0u16; 85];
        let len = GetUserDefaultLocaleName(&mut buf);
        if len > 1 {
            let s = String::from_utf16_lossy(&buf[..(len as usize - 1)]);
            return s;
        }
    }
    "en-US".to_string()
}

fn load_locale_map(code: &str) -> Option<HashMap<String, String>> {
    let raw = match code {
        "en-US" => include_str!("../../assets/locales/en-US.json"),
        "tr-TR" => include_str!("../../assets/locales/tr-TR.json"),
        "de-DE" => include_str!("../../assets/locales/de-DE.json"),
        "es-ES" => include_str!("../../assets/locales/es-ES.json"),
        "fr-FR" => include_str!("../../assets/locales/fr-FR.json"),
        "it-IT" => include_str!("../../assets/locales/it-IT.json"),
        "ja-JP" => include_str!("../../assets/locales/ja-JP.json"),
        "ko-KR" => include_str!("../../assets/locales/ko-KR.json"),
        "nl-NL" => include_str!("../../assets/locales/nl-NL.json"),
        "pl-PL" => include_str!("../../assets/locales/pl-PL.json"),
        "pt-BR" => include_str!("../../assets/locales/pt-BR.json"),
        "ru-RU" => include_str!("../../assets/locales/ru-RU.json"),
        "uk-UA" => include_str!("../../assets/locales/uk-UA.json"),
        "zh-CN" => include_str!("../../assets/locales/zh-CN.json"),
        _ => return None,
    };
    Some(parse_locale_json(raw))
}

fn parse_locale_json(raw: &str) -> HashMap<String, String> {
    serde_json::from_str::<HashMap<String, String>>(raw).unwrap_or_default()
}
