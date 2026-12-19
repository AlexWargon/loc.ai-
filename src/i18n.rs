use serde::{Deserialize, Serialize};
use std::{cell::Cell, collections::HashMap, sync::LazyLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Language {
    Russian,
    English,
}
/// English is the app's default language. The tests are written against the
/// Russian source strings, so they keep starting in Russian.
const DEFAULT: Language = if cfg!(test) { Language::Russian } else { Language::English };
impl Default for Language {
    fn default() -> Self {
        DEFAULT
    }
}
impl Language {
    pub fn activate(self) {
        CURRENT.set(self);
    }
}
thread_local! { static CURRENT: Cell<Language> = const { Cell::new(DEFAULT) }; }
pub fn english() -> bool {
    CURRENT.get() == Language::English
}
static EN: LazyLock<HashMap<String, String>> =
    LazyLock::new(|| serde_json::from_str(include_str!("en.json")).expect("English translations"));
pub fn tr(text: &str) -> &str {
    if english() {
        EN.get(text).map_or(text, String::as_str)
    } else {
        text
    }
}

// Background services keep source-language diagnostics. Translate only these
// dedicated UI fields when drawing, never a chat message or user document.
pub fn diagnostic(text: &str) -> String {
    if !english() {
        return text.into();
    }
    if let Some(value) = EN.get(text) {
        return value.clone();
    }
    for (source, target) in EN.iter().filter(|(s, _)| s.contains('{')) {
        let Some(open) = source.find('{') else {
            continue;
        };
        let Some(close) = source[open..].find('}').map(|p| p + open) else {
            continue;
        };
        if source[close + 1..].contains('{') {
            continue;
        }
        if let Some(value) = text
            .strip_prefix(&source[..open])
            .and_then(|t| t.strip_suffix(&source[close + 1..]))
        {
            if let (Some(a), Some(b)) = (target.find('{'), target.find('}')) {
                let value = if source.contains("{e}") || source == "Не удалось прочитать файл: {}"
                {
                    diagnostic(value)
                } else {
                    value.to_string()
                };
                return format!("{}{}{}", &target[..a], value, &target[b + 1..]);
            }
        }
    }
    text.lines()
        .map(|line| {
            // Attachment errors can have an original filename prefix.
            if let Some((filename, detail)) = line.split_once(": ") {
                format!("{filename}: {}", tr(detail))
            } else {
                tr(line).to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[macro_export]
macro_rules! lformat {
    ($ru:literal, $en:literal $(, $args:expr)* $(,)?) => {
        if $crate::i18n::english() {format!($en $(,$args)*)} else {format!($ru $(,$args)*)}
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn switches_labels_and_nested_diagnostics_without_changing_unknown_text() {
        Language::English.activate();
        assert_eq!(tr("Настройки"), "Settings");
        assert_eq!(
            diagnostic("Не удалось переключить модель: Нужная модель не готова"),
            "Could not switch model: The requested model is not ready"
        );
        assert_eq!(tr("Мой чат 😊"), "Мой чат 😊");
        assert_eq!(diagnostic("Загрузка Привет…"), "Loading Привет…");
        Language::Russian.activate();
        assert_eq!(tr("Настройки"), "Настройки");
    }
}
