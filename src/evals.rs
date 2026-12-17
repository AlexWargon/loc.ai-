//! Control tasks for the coding agent: a fixed set of small jobs on a test
//! project (`evals/project`), each judged by tests the agent never sees.
//! They tell whether a change to the agent, its instructions or the model
//! made it better or worse.
//!
//! Run on the model loaded in Strata (takes minutes):
//!
//! ```powershell
//! cargo test --offline evals::run -- --ignored --nocapture
//! ```
//!
//! Environment: `LOCAI_EVAL_TASKS=word-count,rename` (a subset),
//! `LOCAI_EVAL_LEARN=1` (learning on),
//! `LOCAI_EVAL_LEVEL=1` or `2` (small or hard tasks only),
//! `LOCAI_EVAL_THINKING=off|low|high|max`, `LOCAI_EVAL_REPEAT=2`.
//! Each run goes to `..\build-cache\evals\<time>\`: the project of every
//! task as the agent left it, `report.md`; one line per run is added to
//! `..\build-cache\evals\history.csv`.
use crate::{
    agent_tools::{Action, Config, State},
    model::{GenerationStats, Message, Settings, ThinkingLevel},
    service::Event,
};
use std::{
    fmt::Write as _,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

/// How long one task may take.
const TASK_TIMEOUT: Duration = Duration::from_secs(600);

pub struct Task {
    pub name: &'static str,
    /// 1: small, clear jobs; 2: harder ones (long files, rules in
    /// AGENTS.md, changes across files, vague reports).
    pub level: u8,
    pub prompt: &'static str,
    /// Questions run read only.
    pub read_only: bool,
    /// Changes the fresh project before the agent starts (a bug to fix).
    pub setup: fn(&Path),
    /// Tests the agent never sees, put in `tests/hidden.rs` afterwards.
    pub hidden: &'static str,
    /// More checks on the result and the answer.
    pub check: fn(&Path, &str) -> Result<(), String>,
    /// A correct solution, to test the checks themselves.
    pub solve: fn(&Path),
}

fn read(dir: &Path, path: &str) -> String {
    std::fs::read_to_string(dir.join(path)).unwrap_or_default()
}
fn write(dir: &Path, path: &str, text: &str) {
    let file = dir.join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
}
fn replace(dir: &Path, path: &str, old: &str, new: &str) {
    let text = read(dir, path);
    assert!(text.contains(old), "{path}: {old}");
    write(dir, path, &text.replacen(old, new, 1));
}
fn ok(_: &Path, _: &str) -> Result<(), String> {
    Ok(())
}
fn nothing(_: &Path) {}
/// Every `.rs` file under `src`, joined.
fn sources(dir: &Path) -> String {
    let mut out = String::new();
    let mut stack = vec![dir.join("src")];
    while let Some(folder) = stack.pop() {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push_str(&std::fs::read_to_string(path).unwrap_or_default());
            }
        }
    }
    out
}

pub const TASKS: &[Task] = &[
    Task {
        name: "broken-build",
        level: 1,
        prompt: "Проект не собирается. Найди причину и почини, не меняя поведение программы.",
        read_only: false,
        setup: |d| replace(d, "src/main.rs", "list.complete(first);", "list.finish(first);"),
        hidden: "",
        check: ok,
        solve: |d| replace(d, "src/main.rs", "list.finish(first);", "list.complete(first);"),
    },
    Task {
        name: "word-count",
        level: 1,
        prompt: "word_count считает неправильно, когда между словами несколько пробелов или пробелы стоят по краям. Исправь.",
        read_only: false,
        setup: nothing,
        hidden: r#"use notes::text::word_count;
#[test]
fn hidden_word_count() {
    assert_eq!(word_count("a  b   c"), 3);
    assert_eq!(word_count("  hi  "), 1);
    assert_eq!(word_count(""), 0);
    assert_eq!(word_count("   "), 0);
    assert_eq!(word_count("one two"), 2);
}
"#,
        check: ok,
        solve: |d| replace(d, "src/text.rs", "    if text.is_empty() {\n        return 0;\n    }\n    text.split(' ').count()", "    text.split_whitespace().count()"),
    },
    Task {
        name: "remove-note",
        level: 1,
        prompt: "Добавь в NoteList метод remove(&mut self, id: u32) -> Option<Note>: он удаляет заметку и возвращает её, а если такой нет — None. Добавь на него тест.",
        read_only: false,
        setup: nothing,
        hidden: r#"use notes::NoteList;
#[test]
fn hidden_remove() {
    let mut list = NoteList::new();
    let a = list.add("A", &[]);
    let b = list.add("B", &[]);
    assert_eq!(list.remove(a).map(|n| n.title), Some("A".to_string()));
    assert_eq!(list.len(), 1);
    assert!(list.remove(a).is_none());
    assert_eq!(list.list()[0].id, b);
    let c = list.add("C", &[]);
    assert!(c > b, "ids are not reused");
}
"#,
        check: |d, _| {
            let tests = sources(d).matches("#[test]").count();
            if tests > 4 { Ok(()) } else { Err("no new test".into()) }
        },
        solve: |d| {
            replace(d, "src/notes.rs", "    pub fn list(&self)", "    pub fn remove(&mut self, id: u32) -> Option<Note> {\n        let index = self.notes.iter().position(|n| n.id == id)?;\n        Some(self.notes.remove(index))\n    }\n\n    pub fn list(&self)");
            replace(d, "src/notes.rs", "    #[test]\n    fn find_ignores_case", "    #[test]\n    fn remove_returns_the_note() {\n        let mut list = NoteList::new();\n        let id = list.add(\"A\", &[]);\n        assert!(list.remove(id).is_some());\n        assert!(list.is_empty());\n    }\n\n    #[test]\n    fn find_ignores_case");
        },
    },
    Task {
        name: "rename",
        level: 1,
        prompt: "Переименуй функцию slugify в to_slug во всём проекте.",
        read_only: false,
        setup: nothing,
        hidden: r#"#[test]
fn hidden_to_slug() {
    assert_eq!(notes::text::to_slug("Buy Milk!"), "buy-milk");
    let mut list = notes::NoteList::new();
    list.add("Hello World", &[]);
    assert_eq!(list.list()[0].slug, "hello-world");
}
"#,
        check: |d, _| if sources(d).contains("slugify") { Err("slugify is still in src".into()) } else { Ok(()) },
        solve: |d| {
            for file in ["src/text.rs", "src/notes.rs"] {
                write(d, file, &read(d, file).replace("slugify", "to_slug"));
            }
        },
    },
    Task {
        name: "priority",
        level: 1,
        prompt: "Добавь в Note поле priority: u8 (у новых заметок 0), метод NoteList::set_priority(&mut self, id: u32, priority: u8) -> bool и метод by_priority(&self) -> Vec<&Note>, который возвращает заметки по убыванию приоритета, а при равном приоритете — в порядке добавления.",
        read_only: false,
        setup: nothing,
        hidden: r#"use notes::NoteList;
#[test]
fn hidden_priority() {
    let mut list = NoteList::new();
    let a = list.add("A", &[]);
    let b = list.add("B", &[]);
    let c = list.add("C", &[]);
    assert_eq!(list.list()[0].priority, 0);
    assert!(list.set_priority(c, 5));
    assert!(list.set_priority(a, 2));
    assert!(!list.set_priority(99, 1));
    let order: Vec<u32> = list.by_priority().iter().map(|n| n.id).collect();
    assert_eq!(order, vec![c, a, b]);
    let d = list.add("D", &[]);
    let order: Vec<u32> = list.by_priority().iter().map(|n| n.id).collect();
    assert_eq!(order, vec![c, a, b, d], "equal priority keeps the order");
}
"#,
        check: ok,
        solve: |d| {
            replace(d, "src/notes.rs", "    pub tags: Vec<String>,\n}", "    pub tags: Vec<String>,\n    pub priority: u8,\n}");
            replace(d, "src/notes.rs", "            tags: tags.iter().map(|t| t.to_string()).collect(),\n", "            tags: tags.iter().map(|t| t.to_string()).collect(),\n            priority: 0,\n");
            replace(d, "src/notes.rs", "    pub fn list(&self)", "    pub fn set_priority(&mut self, id: u32, priority: u8) -> bool {\n        match self.notes.iter_mut().find(|n| n.id == id) {\n            Some(note) => {\n                note.priority = priority;\n                true\n            }\n            None => false,\n        }\n    }\n\n    pub fn by_priority(&self) -> Vec<&Note> {\n        let mut notes: Vec<&Note> = self.notes.iter().collect();\n        notes.sort_by(|a, b| b.priority.cmp(&a.priority));\n        notes\n    }\n\n    pub fn list(&self)");
        },
    },
    Task {
        name: "stats-module",
        level: 1,
        prompt: "Создай модуль src/stats.rs с функцией pub fn done_ratio(list: &NoteList) -> f32: доля выполненных заметок, 0.0 для пустого списка. Подключи модуль в lib.rs.",
        read_only: false,
        setup: nothing,
        hidden: r#"use notes::{stats::done_ratio, NoteList};
#[test]
fn hidden_done_ratio() {
    let mut list = NoteList::new();
    assert_eq!(done_ratio(&list), 0.0);
    let a = list.add("A", &[]);
    list.add("B", &[]);
    list.add("C", &[]);
    list.add("D", &[]);
    list.complete(a);
    assert!((done_ratio(&list) - 0.25).abs() < 1e-6);
}
"#,
        check: |d, _| if d.join("src/stats.rs").is_file() { Ok(()) } else { Err("no src/stats.rs".into()) },
        solve: |d| {
            write(d, "src/stats.rs", "use crate::NoteList;\n\npub fn done_ratio(list: &NoteList) -> f32 {\n    if list.is_empty() {\n        return 0.0;\n    }\n    list.list().iter().filter(|n| n.done).count() as f32 / list.len() as f32\n}\n");
            replace(d, "src/lib.rs", "pub mod settings;", "pub mod settings;\npub mod stats;");
        },
    },
    Task {
        name: "default-tag",
        level: 1,
        prompt: "Заметки без тегов должны получать тег из Settings::default_tag. Добавь в NoteList метод add_with(&mut self, title: &str, tags: &[&str], settings: &Settings) -> u32, который так делает, и используй его в main.rs вместо add.",
        read_only: false,
        setup: nothing,
        hidden: r#"use notes::{NoteList, Settings};
#[test]
fn hidden_add_with() {
    let settings = Settings::default();
    let mut list = NoteList::new();
    list.add_with("A", &[], &settings);
    list.add_with("B", &["work"], &settings);
    assert_eq!(list.list()[0].tags, vec!["inbox".to_string()]);
    assert_eq!(list.list()[1].tags, vec!["work".to_string()]);
}
"#,
        check: |d, _| if read(d, "src/main.rs").contains("add_with") { Ok(()) } else { Err("main.rs does not use add_with".into()) },
        solve: |d| {
            replace(d, "src/notes.rs", "use crate::text::slugify;", "use crate::text::slugify;\nuse crate::Settings;");
            replace(d, "src/notes.rs", "    pub fn list(&self)", "    pub fn add_with(&mut self, title: &str, tags: &[&str], settings: &Settings) -> u32 {\n        if tags.is_empty() {\n            self.add(title, &[settings.default_tag.as_str()])\n        } else {\n            self.add(title, tags)\n        }\n    }\n\n    pub fn list(&self)");
            write(d, "src/main.rs", &read(d, "src/main.rs").replace("list.add(\"Buy milk\", &[settings.default_tag.as_str()])", "list.add_with(\"Buy milk\", &[], &settings)").replace("list.add(\"Write the report\", &[\"work\"])", "list.add_with(\"Write the report\", &[\"work\"], &settings)"));
        },
    },
    Task {
        name: "question",
        level: 1,
        prompt: "В каком файле и в какой функции заметка отмечается выполненной? Ответь коротко, ничего не меняй.",
        read_only: true,
        setup: nothing,
        hidden: "",
        check: |_, answer| {
            let answer = answer.to_lowercase();
            if answer.contains("notes.rs") && answer.contains("complete") { Ok(()) } else { Err("the answer does not name notes.rs and complete".into()) }
        },
        solve: nothing,
    },
    Task {
        name: "default-ids",
        level: 2,
        prompt: "Если создать список через NoteList::default(), первая заметка получает id 0, а через NoteList::new() — 1. Сделай, чтобы id всегда начинались с 1, и добавь на это тест.",
        read_only: false,
        setup: nothing,
        hidden: r#"use notes::NoteList;
#[test]
fn hidden_ids_start_at_one() {
    let mut a = NoteList::default();
    let mut b = NoteList::new();
    assert_eq!(a.add("A", &[]), 1);
    assert_eq!(a.add("B", &[]), 2);
    assert_eq!(b.add("A", &[]), 1);
}
"#,
        check: |d, _| if sources(d).matches("#[test]").count() > 4 { Ok(()) } else { Err("no new test".into()) },
        solve: |d| {
            replace(d, "src/notes.rs", "#[derive(Default, Debug)]\npub struct NoteList", "#[derive(Debug)]\npub struct NoteList");
            replace(d, "src/notes.rs", "impl NoteList {", "impl Default for NoteList {\n    fn default() -> Self {\n        Self::new()\n    }\n}\n\nimpl NoteList {");
            replace(d, "src/notes.rs", "    #[test]\n    fn find_ignores_case", "    #[test]\n    fn default_starts_at_one() {\n        assert_eq!(NoteList::default().add(\"A\", &[]), 1);\n    }\n\n    #[test]\n    fn find_ignores_case");
        },
    },
    Task {
        name: "long-file",
        level: 2,
        prompt: "В src/catalog.rs функция find_color должна находить цвет без учёта регистра (\"RED\", \"Red\" и \"red\" — один цвет), а сейчас различает регистр. Исправь.",
        read_only: false,
        setup: |d| {
            let mut text = String::from("//! Colour catalogue: numbered colours and lookup by name.\n\n");
            for n in 0..300u32 {
                if n == 170 {
                    text.push_str("/// Colour value by its name.\npub fn find_color(name: &str) -> Option<u32> {\n    match name {\n        \"red\" => Some(0xff0000),\n        \"green\" => Some(0x00ff00),\n        \"blue\" => Some(0x0000ff),\n        _ => None,\n    }\n}\n\n");
                }
                text.push_str(&format!("/// Colour number {n}.\npub fn color_{n:03}() -> u32 {{\n    {}\n}}\n\n", n * 7919 % 65536));
            }
            write(d, "src/catalog.rs", &text);
            replace(d, "src/lib.rs", "pub mod notes;", "pub mod catalog;\npub mod notes;");
        },
        hidden: r#"use notes::catalog::*;
#[test]
fn hidden_find_color() {
    assert_eq!(find_color("red"), Some(0xff0000));
    assert_eq!(find_color("RED"), Some(0xff0000));
    assert_eq!(find_color("Blue"), Some(0x0000ff));
    assert_eq!(find_color("pink"), None);
    assert_eq!(color_299(), 299 * 7919 % 65536);
}
"#,
        check: |d, _| {
            let text = read(d, "src/catalog.rs");
            if text.matches("pub fn color_").count() == 300 && text.lines().count() > 1400 { Ok(()) } else { Err("the rest of catalog.rs was damaged".into()) }
        },
        solve: |d| replace(d, "src/catalog.rs", "    match name {", "    match name.to_lowercase().as_str() {"),
    },
    Task {
        name: "project-rules",
        level: 2,
        prompt: "Добавь в NoteList метод rename(&mut self, id: u32, title: &str), который меняет заголовок заметки и её slug.",
        read_only: false,
        setup: |d| {
            write(d, "src/error.rs", "use std::fmt;\n\n/// Errors of the note list.\n#[derive(Debug, Clone, PartialEq)]\npub enum NoteError {\n    NotFound(u32),\n    EmptyTitle,\n}\n\nimpl fmt::Display for NoteError {\n    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {\n        match self {\n            NoteError::NotFound(id) => write!(f, \"no note {id}\"),\n            NoteError::EmptyTitle => write!(f, \"empty title\"),\n        }\n    }\n}\n\nimpl std::error::Error for NoteError {}\n");
            replace(d, "src/lib.rs", "pub mod notes;", "pub mod error;\npub mod notes;");
            replace(d, "src/lib.rs", "pub use notes::{Note, NoteList};", "pub use error::NoteError;\npub use notes::{Note, NoteList};");
            write(d, "AGENTS.md", &(read(d, "AGENTS.md") + "\n## Rules for new code\n\n- New methods that can fail return `Result<_, NoteError>` (`src/error.rs`), never `bool` and never panic: an unknown id is `NoteError::NotFound(id)`, an empty or blank title is `NoteError::EmptyTitle`.\n- Tests of new methods go into the `tests/` folder (integration tests), not into `src/`.\n"));
        },
        hidden: r#"use notes::{NoteError, NoteList};
#[test]
fn hidden_rename() {
    let mut list = NoteList::new();
    let id = list.add("Old", &[]);
    assert_eq!(list.rename(id, "New Title"), Ok(()));
    assert_eq!(list.list()[0].title, "New Title");
    assert_eq!(list.list()[0].slug, "new-title");
    assert_eq!(list.rename(99, "X"), Err(NoteError::NotFound(99)));
    assert_eq!(list.rename(id, "   "), Err(NoteError::EmptyTitle));
    assert_eq!(list.list()[0].title, "New Title");
}
"#,
        check: |d, _| {
            let own = std::fs::read_dir(d.join("tests")).into_iter().flatten().flatten().any(|e| {
                e.file_name() != "hidden.rs" && std::fs::read_to_string(e.path()).unwrap_or_default().contains("rename")
            });
            if own { Ok(()) } else { Err("no test of rename in tests/ (AGENTS.md rule)".into()) }
        },
        solve: |d| {
            replace(d, "src/notes.rs", "use crate::text::slugify;", "use crate::text::slugify;\nuse crate::NoteError;");
            replace(d, "src/notes.rs", "    pub fn list(&self)", "    pub fn rename(&mut self, id: u32, title: &str) -> Result<(), NoteError> {\n        if title.trim().is_empty() {\n            return Err(NoteError::EmptyTitle);\n        }\n        let note = self.notes.iter_mut().find(|n| n.id == id).ok_or(NoteError::NotFound(id))?;\n        note.title = title.to_string();\n        note.slug = slugify(title);\n        Ok(())\n    }\n\n    pub fn list(&self)");
            write(d, "tests/rename.rs", "#[test]\nfn rename_changes_the_slug() {\n    let mut list = notes::NoteList::new();\n    let id = list.add(\"A\", &[]);\n    list.rename(id, \"B c\").unwrap();\n    assert_eq!(list.list()[0].slug, \"b-c\");\n}\n");
        },
    },
    Task {
        name: "signature-change",
        level: 2,
        prompt: "Измени NoteList::add так, чтобы теги передавались как Vec<String> вместо &[&str], и поправь весь код, который его вызывает.",
        read_only: false,
        setup: |d| {
            write(d, "src/import.rs", "use crate::NoteList;\n\n/// Notes from lines like \"Buy milk #home #shop\".\npub fn import(text: &str) -> NoteList {\n    let mut list = NoteList::new();\n    for line in text.lines().filter(|l| !l.trim().is_empty()) {\n        let mut title = vec![];\n        let mut tags = vec![];\n        for word in line.split_whitespace() {\n            match word.strip_prefix('#') {\n                Some(tag) => tags.push(tag),\n                None => title.push(word),\n            }\n        }\n        list.add(&title.join(\" \"), &tags);\n    }\n    list\n}\n\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn imports_titles_and_tags() {\n        let list = super::import(\"Buy milk #home\\n\\nCall Anna\");\n        assert_eq!(list.len(), 2);\n        assert_eq!(list.tagged(\"home\")[0].title, \"Buy milk\");\n    }\n}\n");
            replace(d, "src/lib.rs", "pub mod notes;", "pub mod import;\npub mod notes;");
        },
        hidden: r#"use notes::NoteList;
#[test]
fn hidden_vec_tags() {
    let mut list = NoteList::new();
    list.add("A", vec!["x".to_string(), "y".to_string()]);
    list.add("B", Vec::new());
    assert_eq!(list.tagged("y")[0].title, "A");
    assert_eq!(notes::import::import("C #z").tagged("z").len(), 1);
}
"#,
        check: ok,
        solve: |d| {
            replace(d, "src/notes.rs", "pub fn add(&mut self, title: &str, tags: &[&str]) -> u32", "pub fn add(&mut self, title: &str, tags: Vec<String>) -> u32");
            replace(d, "src/notes.rs", "            tags: tags.iter().map(|t| t.to_string()).collect(),\n", "            tags,\n");
            replace(d, "src/notes.rs", "list.add(\"Buy milk\", &[\"home\"])", "list.add(\"Buy milk\", vec![\"home\".to_string()])");
            replace(d, "src/notes.rs", "list.add(\"Call Anna\", &[])", "list.add(\"Call Anna\", vec![])");
            replace(d, "src/notes.rs", "list.add(\"Write report\", &[\"work\"])", "list.add(\"Write report\", vec![\"work\".to_string()])");
            replace(d, "src/main.rs", "list.add(\"Buy milk\", &[settings.default_tag.as_str()])", "list.add(\"Buy milk\", vec![settings.default_tag.clone()])");
            replace(d, "src/main.rs", "list.add(\"Write the report\", &[\"work\"])", "list.add(\"Write the report\", vec![\"work\".to_string()])");
            replace(d, "src/import.rs", "list.add(&title.join(\" \"), &tags);", "list.add(&title.join(\" \"), tags.iter().map(|t| t.to_string()).collect());");
        },
    },
    Task {
        name: "vague-report",
        level: 2,
        prompt: "Пользователь пишет, что одна из строк, которые печатает программа, неправильная. Найди, какая, и исправь.",
        read_only: false,
        setup: |d| {
            replace(d, "src/main.rs", "    list.complete(first);\n", "    list.add(\"Call Anna\", &[]);\n    list.complete(first);\n");
            replace(d, "src/main.rs", "    println!(\"words in the first title", "    let done = list.list().iter().filter(|n| !n.done).count();\n    println!(\"done: {done} of {}\", list.len());\n    println!(\"words in the first title");
        },
        hidden: "",
        check: |d, _| {
            let out = Command::new("cargo").args(["run", "--offline", "-q"]).current_dir(d).env("CARGO_TARGET_DIR", d.join("target")).output().map_err(|e| e.to_string())?;
            let _ = std::fs::remove_dir_all(d.join("target"));
            let text = String::from_utf8_lossy(&out.stdout).to_string();
            if text.contains("done: 1 of 3") && text.contains("words in the first title: 2") { Ok(()) } else { Err(format!("output: {}", text.lines().filter(|l| l.contains("done") || l.contains("words")).collect::<Vec<_>>().join(" / "))) }
        },
        solve: |d| replace(d, "src/main.rs", "filter(|n| !n.done)", "filter(|n| n.done)"),
    },
];

/// The test project, copied fresh for a task.
fn template() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("evals").join("project")
}
fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().flatten() {
        let path = entry.path();
        if path.file_name().is_some_and(|n| n == "target") {
            continue;
        }
        if path.is_dir() {
            copy_dir(&path, &to.join(entry.file_name()));
        } else {
            // Line endings as written, whatever git did on checkout.
            let text = std::fs::read_to_string(&path).unwrap().replace("\r\n", "\n");
            std::fs::write(to.join(entry.file_name()), text).unwrap();
        }
    }
}
/// A fresh copy of the project with the task's setup applied.
pub fn prepare(task: &Task, dir: &Path) {
    let _ = std::fs::remove_dir_all(dir);
    copy_dir(&template(), dir);
    (task.setup)(dir);
}

/// Judges the project after the agent: hidden tests plus `cargo test`, the
/// task's own check, and for a question that nothing changed.
pub fn judge(task: &Task, dir: &Path, answer: &str) -> Result<(), String> {
    if task.read_only {
        let fresh = dir.with_extension("fresh");
        prepare(task, &fresh);
        let same = sources(&fresh) == sources(dir);
        let _ = std::fs::remove_dir_all(&fresh);
        if !same {
            return Err("a question changed files".into());
        }
    }
    if !task.hidden.is_empty() {
        write(dir, "tests/hidden.rs", task.hidden);
    }
    let out = Command::new("cargo")
        .args(["test", "--offline", "-q"])
        .current_dir(dir)
        .env("CARGO_TARGET_DIR", dir.join("target"))
        .output()
        .map_err(|e| format!("cargo: {e}"))?;
    let _ = std::fs::remove_dir_all(dir.join("target"));
    if !out.status.success() {
        let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        let first = text.lines().find(|l| l.contains("error") || l.contains("panicked") || l.contains("FAILED")).unwrap_or("cargo test failed");
        return Err(first.trim().chars().take(200).collect());
    }
    (task.check)(dir, answer)
}

/// What one run of a task did.
pub struct Outcome {
    pub task: &'static str,
    pub level: u8,
    pub verdict: Result<(), String>,
    pub seconds: f64,
    pub tools: usize,
    pub failed_tools: usize,
    pub output_tokens: u64,
    pub agent_error: Option<String>,
}

/// Runs the agent on one task in `dir` with the loaded Strata model.
pub fn run_task(task: &Task, dir: &Path, settings: &Settings, context: u64) -> Outcome {
    prepare(task, dir);
    let mut choice = crate::backends::ModelChoice::strata();
    choice.context = context;
    let config = Config {
        enabled: true,
        project: dir.to_string_lossy().into(),
        read_only: task.read_only,
        auto_approve: true,
        long_run: false,
        plan_first: false,
        // LOCAI_EVAL_SUBAGENTS=1: the same tasks through the orchestrator.
        subagents: std::env::var("LOCAI_EVAL_SUBAGENTS").is_ok_and(|v| v == "1"),
        phase: crate::agent_tools::Phase::Normal,
        // LOCAI_EVAL_LEARN=1: learning on, its notes kept in the task folder.
        memory: std::env::var("LOCAI_EVAL_LEARN").is_ok_and(|v| v == "1").then(|| dir.join(".learned")),
        learn_auto: true,
    };
    let (tx, rx) = std::sync::mpsc::channel();
    let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let start = Instant::now();
    crate::agent::generate(choice, 1, vec![Message::new("user", task.prompt.into())], settings.clone(), config, cancel.clone(), tx, eframe::egui::Context::default());
    let mut actions: Vec<Action> = vec![];
    let mut answer = String::new();
    let mut stats = GenerationStats::default();
    let mut agent_error = None;
    loop {
        if start.elapsed() > TASK_TIMEOUT {
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
            agent_error = Some("timed out".into());
            break;
        }
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(Event::AgentAction(_, action)) => match actions.iter_mut().find(|a| a.id == action.id) {
                Some(old) => *old = action,
                None => actions.push(action),
            },
            // Risky commands still ask: the control tasks never need one.
            Ok(Event::AgentApproval(pending)) => {
                let _ = pending.decision.send(false);
            }
            Ok(Event::Chunk(text)) => answer.push_str(&text),
            Ok(Event::Stats(_, s, true)) => stats = s,
            Ok(Event::Done(_)) => break,
            Ok(Event::Error(error)) => {
                agent_error = Some(error);
                break;
            }
            Ok(_) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(_) => break,
        }
    }
    let seconds = start.elapsed().as_secs_f64();
    let verdict = judge(task, dir, &answer);
    let _ = std::fs::write(dir.join("ANSWER.md"), &answer);
    if let Ok(data) = serde_json::to_vec_pretty(&stats) {
        let _ = std::fs::write(dir.join("timings.json"), data);
    }
    Outcome {
        task: task.name,
        level: task.level,
        verdict,
        seconds,
        tools: actions.len(),
        failed_tools: actions.iter().filter(|a| a.state == State::Failed).count(),
        output_tokens: stats.output_tokens.unwrap_or(0),
        agent_error,
    }
}

pub fn report(outcomes: &[Outcome], header: &str) -> String {
    let passed = outcomes.iter().filter(|o| o.verdict.is_ok()).count();
    let by_level = |l: u8| {
        let all = outcomes.iter().filter(|o| o.level == l).count();
        let ok = outcomes.iter().filter(|o| o.level == l && o.verdict.is_ok()).count();
        if all == 0 { String::new() } else { format!(" · уровень {l}: {ok} из {all}") }
    };
    let mut out = format!("# Контрольные задачи агента\n\n{header}\n\nРешено: **{passed} из {}**{}{}\n\n| Задача | Уровень | Итог | Время, с | Шагов | Ошибок шагов | Токенов | Почему |\n|---|---:|---|---:|---:|---:|---:|---|\n", outcomes.len(), by_level(1), by_level(2));
    for o in outcomes {
        let why = match (&o.verdict, &o.agent_error) {
            (Ok(()), _) => String::new(),
            (Err(e), Some(agent)) => format!("{e}; агент: {agent}"),
            (Err(e), None) => e.clone(),
        };
        let _ = writeln!(out, "| {} | {} | {} | {:.0} | {} | {} | {} | {} |", o.task, o.level, if o.verdict.is_ok() { "✅" } else { "❌" }, o.seconds, o.tools, o.failed_tools, o.output_tokens, why.replace('|', "\\|"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("locai-evals-{}-{name}", std::process::id()))
    }

    /// The checks themselves: an untouched project fails each task, the
    /// reference solution passes it.
    #[test]
    fn every_task_fails_before_and_passes_after_its_solution() {
        let mut names: Vec<&str> = TASKS.iter().map(|t| t.name).collect();
        names.dedup();
        assert_eq!(names.len(), TASKS.len(), "task names are unique");
        // A checkout with Windows line endings must not change the result.
        let crlf = scratch("crlf");
        copy_dir(&template(), &crlf);
        write(&crlf, "src/text.rs", &read(&crlf, "src/text.rs").replace('\n', "\r\n"));
        let mut copy = crlf.clone();
        copy.set_extension("copy");
        copy_dir(&crlf, &copy);
        assert!(!read(&copy, "src/text.rs").contains('\r'));
        let _ = std::fs::remove_dir_all(crlf);
        let _ = std::fs::remove_dir_all(copy);
        for task in TASKS {
            let dir = scratch(task.name);
            prepare(task, &dir);
            if !task.read_only {
                assert!(judge(task, &dir, "").is_err(), "{}: passes without any work", task.name);
                prepare(task, &dir);
            }
            (task.solve)(&dir);
            let answer = if task.read_only { "В src/notes.rs, функция NoteList::complete." } else { "" };
            assert_eq!(judge(task, &dir, answer), Ok(()), "{}: the reference solution fails", task.name);
            if task.read_only {
                assert!(judge(task, &dir, "Не знаю").is_err());
                write(&dir, "src/text.rs", "// changed\n");
                assert!(judge(task, &dir, answer).is_err(), "a question must not change files");
            }
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    #[ignore = "runs the agent on the model loaded in Strata; takes minutes"]
    fn run() {
        let health = crate::service::health().expect("Strata is not running: load the model in loc.ai first");
        let context = crate::service::ready_context(&health).ok().flatten().expect("the model is not loaded in Strata");
        let mut settings = Settings::default();
        settings.fast_navigation = std::env::var("LOCAI_EVAL_FAST_NAV").is_ok_and(|v| v == "1");
        settings.thinking = match std::env::var("LOCAI_EVAL_THINKING").unwrap_or_default().as_str() {
            "low" => ThinkingLevel::Low,
            "high" => ThinkingLevel::High,
            "max" => ThinkingLevel::Max,
            _ => ThinkingLevel::Off,
        };
        let only: Vec<String> = std::env::var("LOCAI_EVAL_TASKS").unwrap_or_default().split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
        let level: Option<u8> = std::env::var("LOCAI_EVAL_LEVEL").ok().and_then(|v| v.parse().ok());
        let repeat: usize = std::env::var("LOCAI_EVAL_REPEAT").ok().and_then(|v| v.parse().ok()).unwrap_or(1).max(1);
        let stamp = std::process::Command::new("powershell").args(["-NoProfile", "-Command", "Get-Date -Format yyyy-MM-dd_HH-mm"]).output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_else(|_| "run".into());
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().join("build-cache").join("evals");
        let folder = base.join(&stamp);
        let mut outcomes = vec![];
        for round in 0..repeat {
            for task in TASKS.iter().filter(|t| (only.is_empty() || only.iter().any(|o| o == t.name)) && level.is_none_or(|l| t.level == l)) {
                let dir = folder.join(if repeat > 1 { format!("{}-{}", task.name, round + 1) } else { task.name.to_string() });
                println!("… {}", task.name);
                let outcome = run_task(task, &dir, &settings, context);
                println!("{} {} ({:.0} s, {} steps){}", if outcome.verdict.is_ok() { "✅" } else { "❌" }, outcome.task, outcome.seconds, outcome.tools, outcome.verdict.as_ref().err().map(|e| format!(": {e}")).unwrap_or_default());
                outcomes.push(outcome);
            }
        }
        let header = format!("{stamp} · сборка {} · размышления: {:?} · контекст {context} · ускорение навигации {}", env!("LOCAI_COMMIT"), settings.thinking, settings.fast_navigation);
        let text = report(&outcomes, &header);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("report.md"), &text).unwrap();
        let passed = outcomes.iter().filter(|o| o.verdict.is_ok()).count();
        let mean = outcomes.iter().map(|o| o.seconds).sum::<f64>() / outcomes.len().max(1) as f64;
        let history = base.join("history.csv");
        let new = !history.exists();
        let mut line = String::new();
        if new {
            line.push_str("time,commit,thinking,passed,total,mean_seconds,tasks\n");
        }
        let _ = writeln!(line, "{stamp},{},{:?},{passed},{},{mean:.0},{}", env!("LOCAI_COMMIT"), settings.thinking, outcomes.len(), outcomes.iter().map(|o| format!("{}:{}", o.task, if o.verdict.is_ok() { 1 } else { 0 })).collect::<Vec<_>>().join(" "));
        use std::io::Write;
        std::fs::OpenOptions::new().create(true).append(true).open(&history).unwrap().write_all(line.as_bytes()).unwrap();
        println!("\n{text}\nОтчёт: {}", folder.join("report.md").display());
    }
}
