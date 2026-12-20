use serde::{Deserialize, Serialize};
use std::{cell::Cell, collections::HashMap, sync::LazyLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Language {
    Russian,
    English,
}
/// English is the app's source language and the default everywhere, tests included.
const DEFAULT: Language = Language::English;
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
static RU: LazyLock<HashMap<String, String>> =
    LazyLock::new(|| serde_json::from_str(include_str!("ru.json")).expect("Russian translations"));
pub fn tr(text: &str) -> &str {
    if english() {
        text
    } else {
        RU.get(text).map_or(text, String::as_str)
    }
}

// Background services keep source-language (English) diagnostics. Translate
// only these dedicated UI fields when drawing, never a chat message or user
// document.
pub fn diagnostic(text: &str) -> String {
    if english() {
        return text.into();
    }
    if let Some(value) = RU.get(text) {
        return value.clone();
    }
    for (source, target) in RU.iter().filter(|(s, _)| s.contains('{')) {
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
                let value = if source.contains("{e}") || source == "Could not read file: {}" {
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

/// `lformat!("English template {0:.1} {1}", a, b)`: the template is the key in
/// `ru.json` when the language is Russian. Placeholders are `{}` (next
/// argument), `{N}` (argument N) and either with a precision (`{0:.2}`).
#[macro_export]
macro_rules! lformat {
    ($en:literal $(, $args:expr)* $(,)?) => {
        $crate::i18n::lformat_runtime($en, &[$(&($args) as &dyn ::std::fmt::Display),*])
    };
}

/// Format an English template with arguments, in the current language: the
/// Russian template from `ru.json` when it is Russian and one exists. Also
/// for call sites that build their template at runtime.
pub fn lformat_runtime(template: &str, args: &[&dyn std::fmt::Display]) -> String {
    use std::fmt::Write;
    let template = tr(template);
    let mut out = String::with_capacity(template.len() + 16);
    let mut rest = template;
    let mut next = 0;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open].replace("}}", "}"));
        rest = &rest[open..];
        if rest.starts_with("{{") {
            out.push('{');
            rest = &rest[2..];
            continue;
        }
        let Some(close) = rest.find('}') else { break };
        let spec = &rest[1..close];
        rest = &rest[close + 1..];
        let (index, format) = spec.split_once(':').unwrap_or((spec, ""));
        let index = if index.is_empty() {
            next += 1;
            next - 1
        } else {
            index.parse().unwrap_or(usize::MAX)
        };
        let Some(arg) = args.get(index) else { continue };
        match format.strip_prefix('.').and_then(|p| p.parse::<usize>().ok()) {
            Some(precision) => {
                let _ = write!(out, "{:.*}", precision, arg);
            }
            None => {
                let _ = write!(out, "{}", arg);
            }
        }
    }
    out.push_str(&rest.replace("}}", "}"));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn switches_labels_and_nested_diagnostics_without_changing_unknown_text() {
        Language::Russian.activate();
        assert_eq!(tr("Settings"), "Настройки");
        assert_eq!(
            diagnostic("Could not switch model: The requested model is not ready"),
            "Не удалось переключить модель: Нужная модель не готова"
        );
        assert_eq!(tr("My chat 😊"), "My chat 😊");
        assert_eq!(diagnostic("Loading Привет…"), "Загрузка Привет…");
        Language::English.activate();
        assert_eq!(tr("Settings"), "Settings");
    }

    #[test]
    fn lformat_fills_placeholders_in_the_current_language() {
        Language::English.activate();
        assert_eq!(lformat_runtime("{0:.2} s of {1}, {}", &[&1.2345_f64, &"x"]), "1.23 s of x, 1.2345");
        assert_eq!(lformat_runtime("{{literal}} {0}", &[&7]), "{literal} 7");
        Language::Russian.activate();
        assert_eq!(lformat_runtime("{0:.1} s", &[&2.25_f64]), "2.2 с");
        Language::English.activate();
    }
}
