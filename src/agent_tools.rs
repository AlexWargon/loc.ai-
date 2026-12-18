mod project_index;
mod capture;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs,
    io::{Read, Write},
    os::windows::process::CommandExt,
    path::{Component, Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

/// Largest file the agent may edit (the whole text is kept for review and undo).
const MAX_EDIT: usize = 512 * 1024;
/// Largest file `read_file` will page through by line ranges.
const MAX_READ: usize = 8 * 1024 * 1024;
/// Largest file `search_files` scans.
const MAX_SEARCH: usize = 2 * 1024 * 1024;
pub const MAX_RESULT: usize = 16_000;
/// Shared by both agent loops. Leave room for progress and retry hints.
pub const WIRE_RESULT: usize = 12_000;
pub fn clipped(text: &str, limit: usize) -> String {
    let mut chars = text.chars();
    let mut out: String = chars.by_ref().take(limit).collect();
    if chars.next().is_some() {
        out.push_str("\n[output truncated]");
    }
    out
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub enabled: bool,
    pub project: String,
    pub read_only: bool,
    /// Run edits and ordinary commands without asking. Risky commands
    /// (deleting, network, git history, system changes) still ask.
    pub auto_approve: bool,
    /// Experimental: work far past the usual limits, folding the context
    /// into a progress note whenever it fills up.
    pub long_run: bool,
    /// Plan first: the agent proposes a plan with read-only tools and acts
    /// only after the user approves it.
    pub plan_first: bool,
    /// Experimental: an orchestrator splits the task into steps and a fresh
    /// worker with a small context does each one (`crate::subagent`).
    pub subagents: bool,
    /// How much context each sub-agent gets (sub-agent mode only). Saved
    /// under a new key: what was saved as `subagent_context` was the old
    /// default Shared, not a choice, and is read as the new default.
    #[serde(rename = "context_strategy")]
    pub subagent_context: crate::subagent::ContextStrategy,
    /// The extra checks of the sub-agent mode: the project's tests before
    /// and after every step, a reviewer of the result, the task's rules in
    /// every step and notes between steps. Off: each worker gets the whole
    /// task and its step, nothing more.
    pub subagent_checks: bool,
    /// What this request is for; set per request, never saved.
    #[serde(skip)]
    pub phase: Phase,
    /// The app's data folder, where general lessons and skills live; None
    /// turns memory off (tests, learning switched off).
    #[serde(skip)]
    pub memory: Option<std::path::PathBuf>,
    /// Save what the run learned without asking.
    #[serde(skip)]
    pub learn_auto: bool,
}
impl Config {
    /// Where this request's memory lives, when memory is on.
    pub fn places(&self) -> Option<crate::memory::Places> {
        let data = self.memory.clone()?;
        Some(crate::memory::Places { project: std::path::PathBuf::from(&self.project), data })
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Phase {
    #[default]
    Normal,
    Plan,
    Execute,
}
/// The message the "Carry out the plan" button sends, in both languages.
pub const PLAN_APPROVAL: &str = "Выполни этот план.";
pub fn approves_plan(text: &str) -> bool {
    let text = text.trim();
    text == PLAN_APPROVAL || text == crate::i18n::tr(PLAN_APPROVAL)
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum State {
    Running,
    Waiting,
    Done,
    Denied,
    Failed,
    Cancelled,
    Undone,
}
impl State {
    pub fn label(self) -> &'static str {
        match self {
            Self::Running => "Выполняется",
            Self::Waiting => "Ожидает подтверждения",
            Self::Done => "Готово",
            Self::Denied => "Отклонено",
            Self::Failed => "Ошибка",
            Self::Cancelled => "Отменено",
            Self::Undone => "Правка отменена",
        }
    }
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Action {
    pub id: u64,
    pub tool: String,
    pub arguments: Value,
    pub project: String,
    pub state: State,
    pub result: String,
    pub before: Option<String>,
    pub after: Option<String>,
    /// Data-URL of the frame `run_and_capture` saw, shown in the chat card.
    #[serde(default)]
    pub image: Option<String>,
}
impl Action {
    pub fn label(&self) -> &str {
        if self.tool == "edit_file" && self.before.is_none() && self.after.is_some() {
            return "Создаёт файл";
        }
        match self.tool.as_str() {
            "list_files" => "Смотрит структуру",
            "read_file" => "Читает файл",
            "read_files" => "Читает файлы",
            "find_symbol" => "Ищет символ в проекте",
            "file_outline" => "Смотрит оглавление файла",
            "read_skill" => "Открывает навык",
            "check" => "Проверяет сборку",
            "search_files" => "Ищет в проекте",
            "explore_project" => "Субагент изучает проект",
            "edit_file" => "Редактирует файл",
            "run_and_capture" => "Снимает окно приложения",
            "run_command" => "Запускает команду",
            other => other,
        }
    }
    /// Whether the user is asked before this action runs.
    pub fn asks_user(&self, auto_approve: bool) -> bool {
        match self.tool.as_str() {
            "run_and_capture" => true,
            "edit_file" => !auto_approve,
            "run_command" => {
                !auto_approve || risky_command(self.arguments["command"].as_str().unwrap_or(""))
            }
            _ => false,
        }
    }
    pub fn needs_approval(&self) -> bool {
        matches!(self.tool.as_str(), "edit_file" | "run_command" | "run_and_capture")
    }
}
pub fn recover_interrupted(actions: &mut [Action]) -> bool {
    let mut changed = false;
    for action in actions {
        if matches!(action.state, State::Running | State::Waiting) {
            action.state = State::Cancelled;
            action.result =
                "Action was interrupted. Verify project files before retrying it.".into();
            changed = true;
        }
    }
    changed
}
#[derive(Clone, Debug)]
pub struct Call {
    pub id: String,
    pub name: String,
    pub arguments: String,
}

pub fn definitions(read_only: bool, skills: bool, vision: bool) -> Value {
    tool_set(read_only, skills, vision, true)
}

pub fn explorer_tools() -> Value {
    tool_set(true, false, false, false)
}

fn tool_set(read_only: bool, skills: bool, vision: bool, delegate: bool) -> Value {
    let function = |name: &str, description: &str, properties: Value, required: Value| json!({"type":"function","function":{"name":name,"description":description,"parameters":{"type":"object","properties":properties,"required":required,"additionalProperties":false}}});
    let mut tools = vec![
        function(
            "list_files",
            "List project files, skipping dependency/build directories. Paths are relative to the selected project.",
            json!({"path":{"type":"string","description":"Directory, use . for project root"}}),
            json!(["path"]),
        ),
        function(
            "read_file",
            "Read a UTF-8 text file with line numbers, up to 400 lines per call. Large files are fine: page through them with start_line/end_line; the reply states the total line count.",
            json!({"path":{"type":"string"},"start_line":{"type":"integer","minimum":1},"end_line":{"type":"integer","minimum":1}}),
            json!(["path"]),
        ),
        function(
            "read_files",
            "Read 2 to 4 independent source ranges in one turn. Prefer this over consecutive read_file calls. The output budget is shared equally.",
            json!({"files":{"type":"array","minItems":2,"maxItems":4,"items":{"type":"object","properties":{"path":{"type":"string"},"start_line":{"type":"integer","minimum":1},"end_line":{"type":"integer","minimum":1}},"required":["path"],"additionalProperties":false}}}),
            json!(["files"]),
        ),
        function(
            "file_outline",
            "List the declarations of a source file (functions, types, impls, classes, headings) with their line numbers. Use it on large files first, then read_file only the line ranges you need.",
            json!({"path":{"type":"string"}}),
            json!(["path"]),
        ),
        function(
            "find_symbol",
            "Find an exact class, method, type or function name across source files. Returns likely declarations and uses with line numbers. For Unity assembly dependencies give the full assembly name.",
            json!({"query":{"type":"string","description":"One identifier, without parentheses, or assembly name"},"path":{"type":"string","description":"Optional project subdirectory"}}),
            json!(["query"]),
        ),
        function(
            "search_files",
            "Find a literal substring in project text files. Returns relative filenames, line numbers and matching lines.",
            json!({"query":{"type":"string"},"path":{"type":"string","description":"Directory, defaults to ."}}),
            json!(["query"]),
        ),
    ];
    if delegate {
        tools.push(function(
            "explore_project",
            "Delegate a focused multi-file question to a read-only subagent with fresh context. Give a self-contained question and relevant paths. Returns a brief report. For single lookups use direct tools. At most two delegations per task.",
            json!({"query":{"type":"string","maxLength":1000}}),
            json!(["query"]),
        ));
    }
    if skills {
        tools.push(function(
            "read_skill",
            "Open a skill from the Skills list: a step-by-step procedure that worked in an earlier task. Read it before starting a task it matches.",
            json!({"name":{"type":"string","description":"The skill's name from the list"}}),
            json!(["name"]),
        ));
    }
    if !read_only {
        if vision {
            tools.push(function("run_and_capture",
                "Verify a visible game or GUI: launch a foreground PowerShell command in the project, capture one client frame of its largest window for Vision, then stop the test process tree. Requires approval. Do not use on an existing session. Inspect the returned image before claiming visual success.",
                json!({"command":{"type":"string"},"delay_seconds":{"type":"integer","minimum":1,"maximum":60}}),
                json!(["command"])));
        }
        tools.extend([
        function("edit_file","Change an EXISTING file: replace old_text, which must occur exactly once, with new_text. Read the lines first and copy old_text exactly. For a file that does not exist yet use create_file.",json!({"path":{"type":"string"},"old_text":{"type":"string"},"new_text":{"type":"string"}}),json!(["path","old_text","new_text"])),
        function("create_file","Create a NEW file with the given full content (folders are created as needed). Fails if the file already exists: change existing files with edit_file.",json!({"path":{"type":"string"},"content":{"type":"string"}}),json!(["path","content"])),
        function("check","Compile-check the Rust project (cargo check, all targets) and get only the errors as file:line:column: message, plus a warning count. Runs automatically after every edit of a .rs file; call it yourself before finishing or when unsure the code compiles. Fix the first error first.",json!({}),json!([])),
        function("run_command","Request a Windows PowerShell 5.1 command in the selected project. The user reviews the exact command before execution. Use for tests, builds or directory creation. Chain commands with ';' (not '&&'). The exit code is the last program's exit code; warnings a program writes to stderr do not count as failure. Commands have a timeout (up to 600 s) and an output limit.",json!({"command":{"type":"string"},"timeout_seconds":{"type":"integer","minimum":1,"maximum":600}}),json!(["command"])),
    ]);
    }
    Value::Array(tools)
}
pub fn project(path: &str) -> Result<PathBuf, String> {
    let root = fs::canonicalize(path).map_err(|e| format!("Cannot open project: {e}"))?;
    if !root.is_dir() {
        return Err("Select a project directory".into());
    }
    Ok(root)
}
/// Keep verbatim canonical paths for containment checks. Child programs
/// (notably Panda3D) may fail even on ordinary files with a verbatim cwd.
pub fn command_root(root: &Path) -> PathBuf {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    let wide: Vec<_> = root.as_os_str().encode_wide().collect();
    if wide.len() >= 248 { return root.to_owned(); }
    let prefix = match root.components().next() {
        Some(Component::Prefix(p)) => p.kind(),
        _ => return root.to_owned(),
    };
    let normal = match prefix {
        std::path::Prefix::VerbatimDisk(_) => wide[4..].to_vec(),
        std::path::Prefix::VerbatimUNC(..) => r"\\".encode_utf16().chain(wide[8..].iter().copied()).collect(),
        _ => return root.to_owned(),
    };
    let path = PathBuf::from(std::ffi::OsString::from_wide(&normal));
    if fs::canonicalize(&path).as_deref().ok() == Some(root) { path } else { root.to_owned() }
}
pub(crate) fn scoped(root: &Path, path: &str) -> Result<PathBuf, String> {
    let relative = Path::new(path);
    if path.contains(':')
        || relative.components().any(|c| {
            matches!(
                c,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
    {
        return Err("Only relative paths inside the selected project are allowed".into());
    }
    let target = root.join(relative);
    let mut existing = target.as_path();
    while !existing.exists() {
        existing = existing.parent().ok_or("Invalid project path")?;
    }
    let resolved = fs::canonicalize(existing).map_err(|e| e.to_string())?;
    if !resolved.starts_with(root) {
        return Err("Path resolves outside the selected project".into());
    }
    Ok(target)
}
fn text_file(path: &Path) -> Result<String, String> {
    text_file_up_to(path, MAX_EDIT)
}
fn text_file_up_to(path: &Path, limit: usize) -> Result<String, String> {
    if path.is_dir() {
        return Err("This path is a folder, not a file. Use list_files to see what it contains.".into());
    }
    let file = fs::File::open(path).map_err(|e| e.to_string())?;
    if !file.metadata().map_err(|e| e.to_string())?.is_file() {
        return Err("Expected a text file".into());
    }
    let mut bytes = Vec::new();
    file.take((limit + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > limit {
        return Err(format!(
            "File exceeds {} KiB; use search_files or a reviewed command",
            limit / 1024
        ));
    }
    let text = String::from_utf8(bytes).map_err(|_| "File is not UTF-8 text")?;
    if text.contains('\0') {
        return Err("Binary file is not supported".into());
    }
    Ok(text)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Edit {
    path: String,
    old_text: String,
    new_text: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CaptureRun {
    command: String,
    delay_seconds: Option<u64>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Run {
    command: String,
    timeout_seconds: Option<u64>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReadFile {
    path: String,
    start_line: Option<usize>,
    end_line: Option<usize>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReadBatch {
    files: Vec<ReadFile>,
}
fn read_batch(args: Value) -> Result<Vec<ReadFile>, String> {
    let batch: ReadBatch = serde_json::from_value(args).map_err(|e| e.to_string())?;
    if !(2..=4).contains(&batch.files.len()) {
        return Err("Use read_files for 2–4 ranges".into());
    }
    Ok(batch.files)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Search {
    query: String,
    path: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct List {
    path: String,
}
/// create_file is edit_file with an empty old_text: one kind of action to
/// show, approve and undo.
fn as_edit(call: &Call) -> Result<Option<Call>, String> {
    if call.name != "create_file" {
        return Ok(None);
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Create {
        path: String,
        content: String,
    }
    let create: Create = serde_json::from_str(&call.arguments).map_err(|e| format!("Invalid tool arguments: {e}"))?;
    Ok(Some(Call {
        id: call.id.clone(),
        name: "edit_file".into(),
        arguments: json!({"path": create.path, "old_text": "", "new_text": create.content}).to_string(),
    }))
}
pub fn prepare(config: &Config, call: &Call, id: u64) -> Result<Action, String> {
    let created = as_edit(call)?;
    let call = created.as_ref().unwrap_or(call);
    let root = project(&config.project)?;
    let args: Value = serde_json::from_str(&call.arguments)
        .map_err(|e| format!("Invalid tool arguments: {e}"))?;
    let mut action = Action {
        id,
        tool: call.name.clone(),
        arguments: args.clone(),
        project: root.to_string_lossy().into(),
        state: State::Running,
        result: String::new(),
        before: None,
        after: None,
        image: None,
    };
    if config.read_only && action.needs_approval() {
        return Err("Read-only mode: editing and commands are disabled".into());
    }
    match call.name.as_str() {
        "edit_file" => {
            let edit: Edit = serde_json::from_value(args).map_err(|e| e.to_string())?;
            let target = scoped(&root, &edit.path)?;
            action.before = if target.exists() {
                Some(text_file(&target)?)
            } else {
                None
            };
            action.after = Some(if let Some(before) = &action.before {
                if edit.old_text.is_empty() && !before.is_empty() {
                    return Err(format!("{} already exists. Change it with edit_file: read the lines you want to change and pass them as old_text.", edit.path));
                }
                let (old, new) = if before.contains("\r\n") {
                    (
                        edit.old_text.replace("\r\n", "\n").replace('\n', "\r\n"),
                        edit.new_text.replace("\r\n", "\n").replace('\n', "\r\n"),
                    )
                } else {
                    (edit.old_text, edit.new_text)
                };
                if before.find(&old).is_none() {
                    // Models often miscount the indentation after the
                    // "N: " of read_file: match whole lines ignoring it.
                    match reindented_replace(before, &old, &new) {
                        Some(Ok(after)) => after,
                        Some(Err(())) => return Err(format!("old_text occurs more than once in {} (ignoring indentation). Include a few neighbouring lines so it matches exactly once.", edit.path)),
                        None => return Err(format!("old_text was not found in {}. Read the exact lines with read_file and copy them; the text after \"N: \" is the line as it is.", edit.path)),
                    }
                } else {
                    if before.find(&old) != before.rfind(&old) {
                        return Err(format!("old_text occurs more than once in {}. Include a few neighbouring lines so it matches exactly once.", edit.path));
                    }
                    before.replacen(&old, &new, 1)
                }
            } else {
                if !edit.old_text.is_empty() {
                    return Err(format!("{} does not exist, so there is nothing to replace. To make it, call create_file with the full content.", edit.path));
                }
                edit.new_text
            });
            if action.after.as_ref().unwrap().len() > MAX_EDIT {
                return Err("Edited file would exceed 512 KiB".into());
            }
        }
        "run_and_capture" => {
            let run: CaptureRun = serde_json::from_value(args).map_err(|e| e.to_string())?;
            if run.command.trim().is_empty() || run.command.len() > 8000
                || !(1..=60).contains(&run.delay_seconds.unwrap_or(4)) {
                return Err("Provide a command and a capture delay of 1–60 seconds".into());
            }
        }
        "run_command" => {
            let run: Run = serde_json::from_value(args).map_err(|e| e.to_string())?;
            if run.command.trim().is_empty() || run.command.len() > 8000 {
                return Err("Command must contain 1–8000 bytes".into());
            }
        }
        "read_files" => {
            for file in read_batch(args)? {
                scoped(&root, &file.path)?;
            }
        }
        "read_file" => {
            let a: ReadFile = serde_json::from_value(args).map_err(|e| e.to_string())?;
            scoped(&root, &a.path)?;
        }
        "file_outline" => {
            let a: List = serde_json::from_value(args).map_err(|e| e.to_string())?;
            scoped(&root, &a.path)?;
        }
        "read_skill" => {
            let name = args["name"].as_str().unwrap_or("").trim().to_string();
            let places = crate::memory::Places { project: root.clone(), data: config.memory.clone().ok_or("Skills are off")? };
            let file = places.find_skill(&name).ok_or_else(|| format!("No skill named «{name}». Use a name from the Skills list."))?;
            action.arguments["file"] = json!(file.to_string_lossy());
        }
        "check" => {
            if !is_cargo_project(&root) {
                return Err("check works only in a Rust project (Cargo.toml in the project root). Use run_command for other builds.".into());
            }
        }
        "list_files" => {
            let a: List = serde_json::from_value(args).map_err(|e| e.to_string())?;
            scoped(&root, &a.path)?;
        }
        "explore_project" => {
            let query = args["query"].as_str().unwrap_or("").trim();
            if query.is_empty() || query.chars().count() > 1000 {
                return Err("Provide a focused question of 1 to 1000 characters".into());
            }
            action.arguments = json!({"query":query});
        }
        "find_symbol" | "search_files" => {
            let a: Search = serde_json::from_value(args).map_err(|e| e.to_string())?;
            if call.name == "find_symbol" && (a.query.len() > 192 || a.query.trim().is_empty()
                || !a.query.chars().all(|c| c.is_alphanumeric() || matches!(c, '_'|'.'|'-'))) {
                return Err("Pass one identifier or assembly name. For literal text use search_files.".into());
            }
            if a.query.is_empty() {
                return Err("Search query cannot be empty".into());
            }
            scoped(&root, a.path.as_deref().unwrap_or("."))?;
        }
        _ => return Err("Unknown tool name".into()),
    }
    Ok(action)
}
/// Declaration lines of a source file, language-agnostic: Rust, C/C++, C#,
/// Java, Kotlin, Go, Python, JS/TS, shell functions and Markdown headings.
/// Only shallow nesting is listed so local helpers don't drown the overview.
pub(crate) fn outline(path: &str, text: &str) -> String {
    const KEYWORDS: &[&str] = &[
        "fn ", "struct ", "enum ", "impl ", "impl<", "trait ", "mod ", "type ", "union ",
        "macro_rules!", "class ", "interface ", "namespace ", "def ", "function ", "func ",
        "record ", "object ", "module ",
    ];
    const MODIFIERS: &[&str] = &[
        "pub(crate) ", "pub(super) ", "pub ", "export default ", "export ", "async ", "unsafe ",
        "const ", "extern \"C\" ", "static ", "public ", "private ", "protected ", "internal ",
        "abstract ", "sealed ", "partial ", "override ", "virtual ", "final ", "default ",
    ];
    let markdown = path.ends_with(".md");
    let mut entries = Vec::new();
    let mut total = 0;
    for (n, line) in text.lines().enumerate() {
        total = n + 1;
        let body = line.trim_start();
        let indent = line.len() - body.len();
        let hit = if markdown {
            body.starts_with('#') && indent == 0
        } else if indent > 8 {
            false
        } else {
            let mut rest = body;
            while let Some(m) = MODIFIERS.iter().find(|m| rest.starts_with(**m)) {
                rest = &rest[m.len()..];
            }
            KEYWORDS.iter().any(|k| rest.starts_with(k))
        };
        if hit && entries.len() < 600 {
            entries.push(format!("{}: {}", n + 1, clipped(line.trim_end().trim_end_matches('{').trim_end(), 160)));
        }
    }
    format!(
        "{path} ({total} lines total, {} declarations{})\n{}",
        entries.len(),
        if entries.len() >= 600 { ", first 600" } else { "" },
        entries.join("\n")
    )
}
fn walk(root: &Path, start: &Path, cancel: &AtomicBool) -> Result<Vec<PathBuf>, String> {
    let mut stack = vec![(start.to_path_buf(), 0)];
    let mut files = vec![];
    let mut visited = 0;
    while let Some((dir, depth)) = stack.pop() {
        if cancel.load(Ordering::Relaxed) {
            return Err("Cancelled".into());
        }
        if depth > 8 {
            continue;
        }
        let mut entries = fs::read_dir(dir)
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            visited += 1;
            if visited > 3000 || files.len() >= 500 {
                return Ok(files);
            }
            let path = entry.path();
            let kind = entry.file_type().map_err(|e| e.to_string())?;
            if kind.is_symlink() {
                continue;
            }
            let Ok(real) = fs::canonicalize(&path) else {
                continue;
            };
            if !real.starts_with(root) {
                continue;
            }
            if kind.is_dir() {
                if ![
                    ".git",
                    "node_modules",
                    "target",
                    "build-cache",
                    "runtime",
                    ".venv",
                    "venv",
                    "dist",
                    ".next",
                    "__pycache__",
                ]
                .contains(&entry.file_name().to_string_lossy().as_ref())
                {
                    stack.push((path, depth + 1));
                }
            } else if kind.is_file() {
                files.push(path);
            }
        }
    }
    files.sort();
    Ok(files)
}
fn replace_file(
    root: &Path,
    path: &str,
    expected: Option<&str>,
    replacement: Option<&str>,
    id: u64,
) -> Result<(), String> {
    let target = scoped(root, path)?;
    let current = if target.exists() {
        Some(text_file(&target)?)
    } else {
        None
    };
    if current.as_deref() != expected {
        return Err(
            "File changed since the proposal. Read it again before editing or undoing.".into(),
        );
    }
    if let Some(replacement) = replacement {
        let parent = target.parent().ok_or("Invalid file path")?;
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        scoped(root, path)?;
        let tmp = parent.join(format!(
            ".lcl-chat-{}-{id}-{}.tmp",
            std::process::id(),
            crate::model::now()
        ));
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
            .map_err(|e| e.to_string())?;
        let result = (|| {
            file.write_all(replacement.as_bytes())?;
            file.sync_all()?;
            drop(file);
            fs::rename(&tmp, &target)
        })()
        .map_err(|e: std::io::Error| e.to_string());
        if result.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        result
    } else {
        fs::remove_file(target).map_err(|e| e.to_string())
    }
}
struct Job(windows_sys::Win32::Foundation::HANDLE);
impl Job {
    fn new() -> Result<Self, String> {
        use windows_sys::Win32::System::JobObjects::*;
        let handle = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if handle.is_null() {
            return Err(std::io::Error::last_os_error().to_string());
        }
        let job = Self(handle);
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if unsafe {
            SetInformationJobObject(
                job.0,
                JobObjectExtendedLimitInformation,
                &limits as *const _ as _,
                std::mem::size_of_val(&limits) as u32,
            )
        } == 0
        {
            return Err(std::io::Error::last_os_error().to_string());
        }
        Ok(job)
    }
    fn assign(&self, child: &std::process::Child) -> Result<(), String> {
        use std::os::windows::io::AsRawHandle;
        if unsafe {
            windows_sys::Win32::System::JobObjects::AssignProcessToJobObject(
                self.0,
                child.as_raw_handle(),
            )
        } == 0
        {
            Err(std::io::Error::last_os_error().to_string())
        } else {
            Ok(())
        }
    }
    fn terminate(&self) {
        unsafe {
            windows_sys::Win32::System::JobObjects::TerminateJobObject(self.0, 1);
        }
    }
}
impl Drop for Job {
    fn drop(&mut self) {
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(self.0);
        }
    }
}
fn drain(mut pipe: impl Read, shared: Arc<std::sync::Mutex<Vec<u8>>>) {
    let mut kept = Vec::new();
    let mut buffer = [0u8; 4096];
    while let Ok(n) = pipe.read(&mut buffer) {
        if n == 0 {
            break;
        }
        let take = n.min(64 * 1024 - kept.len());
        kept.extend_from_slice(&buffer[..take]);
        if take > 0 {
            *shared.lock().unwrap() = kept.clone();
        }
    }
}
fn command(root: &Path, run: Run, cancel: &Arc<AtomicBool>) -> Result<String, String> {
    supervised(root, run, cancel, None)
}

pub fn run_and_capture(action: &Action, cancel: &Arc<AtomicBool>, frame: &mut Option<String>) -> Result<String, String> {
    let root = project(&action.project)?;
    let capture: CaptureRun = serde_json::from_value(action.arguments.clone()).map_err(|e| e.to_string())?;
    let delay = capture.delay_seconds.unwrap_or(4).clamp(1, 60);
    let run = Run { command: capture.command, timeout_seconds: Some(delay + 10) };
    supervised(&root, run, cancel, Some((Duration::from_secs(delay), frame)))
}

fn supervised(root: &Path, run: Run, cancel: &Arc<AtomicBool>, mut capture: Option<(Duration, &mut Option<String>)>) -> Result<String, String> {
    let root = command_root(root);
    let job = Job::new()?;
    let mut child = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            &command_script(&run.command),
        ])
        .current_dir(&root)
        .envs(cargo_env(&root))
        .creation_flags(0x08000000)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    if let Err(error) = job.assign(&child) {
        let _ = child.kill();
        let _ = child.wait();
        return Err(format!("Cannot supervise command process: {error}"));
    }
    let stdout = child.stdout.take().unwrap();
    let stderr = child.stderr.take().unwrap();
    let out = Arc::new(std::sync::Mutex::new(Vec::new()));
    let err = Arc::new(std::sync::Mutex::new(Vec::new()));
    let (done_tx, done_rx) = std::sync::mpsc::channel();
    for (pipe, shared) in [
        (Box::new(stdout) as Box<dyn Read + Send>, out.clone()),
        (Box::new(stderr) as Box<dyn Read + Send>, err.clone()),
    ] {
        let done = done_tx.clone();
        std::thread::spawn(move || {
            drain(pipe, shared);
            let _ = done.send(());
        });
    }
    let started = Instant::now();
    let timeout = Duration::from_secs(run.timeout_seconds.unwrap_or(60).clamp(1, 600));
    let (status, success) = loop {
        if cancel.load(Ordering::Relaxed) || started.elapsed() > timeout {
            job.terminate();
            let _ = child.wait();
            break (
                if cancel.load(Ordering::Relaxed) {
                    "Cancelled".into()
                } else {
                    "Timed out".into()
                },
                false,
            );
        }
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            if capture.is_some() {
                let code = status.code().unwrap_or(-1);
                let mut msg = format!("App exited before screenshot (code {code}). No image.");
                if code == 0 {
                    msg.push_str(
                        "\nHint: the program exited cleanly without showing a window. \
                         run_and_capture launches a NEW process and can only capture a window \
                         that process opens itself; it cannot attach to an already-running app. \
                         If the command starts loc.ai, a second copy hits the single-instance lock \
                         and exits immediately. Capture a standalone test window instead.",
                    );
                }
                break (msg, false);
            }
            break (
                format!("Exit code: {}", status.code().unwrap_or(-1)),
                status.success(),
            );
        }
        if let Some((delay, slot)) = capture.as_mut() {
            if started.elapsed() >= *delay {
                match capture::window(&job, cancel) {
                    Ok(Some((url, note))) => {
                        **slot = Some(url);
                        job.terminate();
                        let _ = child.wait();
                        break (note, true);
                    }
                    Ok(None) => {}
                    Err(e) => {
                        job.terminate();
                        let _ = child.wait();
                        break (format!("Screenshot failed: {e}"), false);
                    }
                }
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    drop(job);
    // A background descendant may keep a pipe open after PowerShell exits.
    // Capture what is available instead of hanging on a reader thread join.
    for _ in 0..2 {
        let _ = done_rx.recv_timeout(Duration::from_millis(200));
    }
    let stdout = String::from_utf8_lossy(&out.lock().unwrap()).to_string();
    let stderr = String::from_utf8_lossy(&err.lock().unwrap()).to_string();
    let mut output = clipped(&format!("{status}\n{}\n{}", stdout, stderr), MAX_RESULT);
    if !success && (run.command.contains("&&") || run.command.contains("||")) {
        output.push_str("\nHint: Windows PowerShell 5.1 has no '&&' or '||'. Chain commands with ';', or use 'if ($?) { ... }'.");
    }
    if success { Ok(output) } else { Err(output) }
}
/// Wraps a command so that its result reflects the program, not PowerShell
/// 5.1's habit of turning any stderr line into an error: the exit code is
/// the last program's, or 1 when a PowerShell command itself reported an
/// error. Native stderr lines are passed through as plain text.
/// Commands that still need the user's yes with auto-approve on: deleting
/// files, network access, rewriting or publishing git history, changing the
/// system. A heuristic safety net, not a sandbox.
pub fn risky_command(command: &str) -> bool {
    let c = command.to_lowercase();
    let words: Vec<&str> = c
        .split(|ch: char| ch.is_whitespace() || matches!(ch, ';' | '|' | '(' | ')' | '{' | '}' | '&'))
        .filter(|w| !w.is_empty())
        .collect();
    let has = |w: &str| words.iter().any(|x| *x == w);
    const ALWAYS: &[&str] = &[
        "remove-item", "rm", "del", "erase", "rd", "rmdir", "ri",
        "invoke-webrequest", "iwr", "invoke-restmethod", "irm", "curl", "wget", "start-bitstransfer",
        "format-volume", "clear-disk", "stop-computer", "restart-computer", "shutdown",
        "set-executionpolicy", "reg", "takeown", "icacls", "runas", "start-process",
        "stop-process", "kill", "taskkill", "move-item", "mv", "move",
    ];
    if ALWAYS.iter().any(|w| has(w)) {
        return true;
    }
    let git = |sub: &str| c.contains(&format!("git {sub}"));
    git("push") || git("reset") || git("clean") || git("checkout") || git("rebase")
        || git("branch -d") || git("branch -D") || git("remote")
        || c.contains("cargo install") || c.contains("npm install -g")
        || c.contains("pip install") || c.contains("winget") || c.contains("choco ")
        || c.contains("system32") || c.contains("hklm:") || c.contains("hkcu:")
}
/// Replaces whole lines that equal `old` except for leading whitespace, and
/// shifts `new` by the same indentation difference. None: no such lines;
/// Err: more than one place.
fn reindented_replace(text: &str, old: &str, new: &str) -> Option<Result<String, ()>> {
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let old: Vec<&str> = old.split(eol).collect();
    let old: &[&str] = match old.iter().rposition(|l| !l.trim().is_empty()) {
        Some(last) => &old[..=last],
        None => return None,
    };
    let lines: Vec<&str> = text.split(eol).collect();
    let same = |a: &str, b: &str| a.trim() == b.trim();
    let mut found = (0..lines.len().saturating_sub(old.len() - 1)).filter(|&i| old.iter().enumerate().all(|(k, o)| same(lines[i + k], o)));
    let at = found.next()?;
    if found.next().is_some() {
        return Some(Err(()));
    }
    let first = old.iter().position(|l| !l.trim().is_empty())?;
    let indent = |l: &str| l[..l.len() - l.trim_start().len()].to_string();
    let (from, to) = (indent(old[first]), indent(lines[at + first]));
    let shifted: Vec<String> = new
        .split(eol)
        .map(|l| match l.strip_prefix(from.as_str()) {
            Some(rest) if !l.trim().is_empty() => format!("{to}{rest}"),
            _ => l.to_string(),
        })
        .collect();
    let mut out: Vec<String> = lines[..at].iter().map(|l| l.to_string()).collect();
    out.extend(shifted);
    out.extend(lines[at + old.len()..].iter().map(|l| l.to_string()));
    Some(Ok(out.join(eol)))
}
pub fn is_cargo_project(root: &Path) -> bool {
    root.join("Cargo.toml").is_file()
}
/// The shared build cache next to the project (as Strata2 keeps it): its
/// target folder and its own cargo home. Every command gets the same ones,
/// so `check` and the agent's own `cargo test` reuse each other's compiled
/// crates; with two cargo homes each switch rebuilt every dependency.
fn cargo_env(root: &Path) -> Vec<(&'static str, PathBuf)> {
    let Some(cache) = root.parent().map(|p| p.join("build-cache")) else { return vec![] };
    let mut env = vec![];
    if cache.join("target").is_dir() {
        env.push(("CARGO_TARGET_DIR", cache.join("target")));
        if cache.join("cargo").is_dir() {
            env.push(("CARGO_HOME", cache.join("cargo")));
        }
    }
    env
}
/// `cargo check` with short messages, offline with the shared cargo home.
fn check_command(root: &Path) -> String {
    let offline = if cargo_env(root).iter().any(|(k, _)| *k == "CARGO_HOME") { " --offline" } else { "" };
    format!("cargo check --all-targets --message-format=short --color never{offline}")
}
/// Errors as `file:line:col: error…` lines (at most 15), plus counts.
pub fn summarize_check(output: &str, success: bool) -> String {
    let mut errors = Vec::new();
    let mut warnings = 0;
    for line in output.lines().map(str::trim) {
        let is_error = line.contains(": error") || (line.starts_with("error") && !line.starts_with("error: could not compile") && !line.starts_with("error: aborting"));
        if is_error {
            errors.push(line);
        } else if line.contains(": warning:") {
            warnings += 1;
        }
    }
    if success && errors.is_empty() {
        return format!("OK: compiles, {warnings} warnings.");
    }
    if errors.is_empty() {
        // Not a compiler error (missing cargo, network, lock): show the tail.
        let tail: Vec<&str> = output.lines().rev().take(15).collect();
        return format!("cargo check failed:\n{}", tail.into_iter().rev().collect::<Vec<_>>().join("\n"));
    }
    let shown: Vec<&str> = errors.iter().take(15).copied().collect();
    format!(
        "{} errors, {warnings} warnings. Fix the first one first; read the lines around it before editing.\n{}{}",
        errors.len(),
        shown.join("\n"),
        if errors.len() > shown.len() { format!("\n… and {} more", errors.len() - shown.len()) } else { String::new() }
    )
}
fn command_script(command: &str) -> String {
    format!(
        "[Console]::OutputEncoding=[System.Text.Encoding]::UTF8\n\
         $ErrorActionPreference='Continue'\n\
         $global:LASTEXITCODE=0\n\
         $Error.Clear()\n\
         & {{\n{command}\n}} 2>&1 | ForEach-Object {{ if ($_ -is [System.Management.Automation.ErrorRecord]) {{ [Console]::Error.WriteLine($_.ToString()) }} else {{ $_ }} }}\n\
         $code=$global:LASTEXITCODE\n\
         if ($code) {{ exit $code }}\n\
         if (@($Error | Where-Object {{ $_.FullyQualifiedErrorId -notlike 'NativeCommandError*' }}).Count) {{ exit 1 }}\n\
         exit 0"
    )
}
fn read_range(root: &Path, a: ReadFile, limit: usize) -> Result<String, String> {
    let text = text_file_up_to(&scoped(root, &a.path)?, MAX_READ)?;
    let start = a.start_line.unwrap_or(1).max(1);
    let end = a
        .end_line
        .unwrap_or(start.saturating_add(399))
        .max(start)
        .min(start.saturating_add(399));
    Ok(clipped(
        &format!(
            "{} ({} lines total)\n{}",
            a.path,
            text.lines().count(),
            text.lines()
                .enumerate()
                .skip(start - 1)
                .take(end - start + 1)
                .map(|(i, l)| format!("{}: {l}", i + 1))
                .collect::<Vec<_>>()
                .join("\n")
        ),
        limit,
    ))
}

pub fn execute(action: &Action, cancel: &Arc<AtomicBool>) -> Result<String, String> {
    if cancel.load(Ordering::Relaxed) {
        return Err("Cancelled".into());
    }
    let root = project(&action.project)?;
    let value = action.arguments.clone();
    match action.tool.as_str() {
        "read_skill" => {
            let file = value["file"].as_str().ok_or("No skill file")?;
            let text = fs::read_to_string(file).map_err(|e| format!("Cannot read the skill: {e}"))?;
            Ok(clipped(&text, MAX_RESULT))
        }
        "edit_file" => {
            let a: Edit = serde_json::from_value(value).map_err(|e| e.to_string())?;
            replace_file(
                &root,
                &a.path,
                action.before.as_deref(),
                action.after.as_deref(),
                action.id,
            )?;
            Ok(format!("Applied edit: {}", a.path))
        }
        "run_command" => command(
            &root,
            serde_json::from_value(value).map_err(|e| e.to_string())?,
            cancel,
        ),
        "check" => {
            let run = Run { command: check_command(&root), timeout_seconds: Some(600) };
            let (output, success) = match command(&root, run, cancel) {
                Ok(output) => (output, true),
                Err(output) => (output, false),
            };
            let summary = summarize_check(&output, success);
            if summary.starts_with("OK") { Ok(summary) } else { Err(summary) }
        }
        "read_file" => {
            let a: ReadFile = serde_json::from_value(value).map_err(|e| e.to_string())?;
            read_range(&root, a, MAX_RESULT)
        }
        "read_files" => {
            let files = read_batch(value)?;
            let limit = (WIRE_RESULT - 512) / files.len() - 32;
            let mut parts = Vec::new();
            for file in files {
                if cancel.load(Ordering::Relaxed) {
                    return Err("Cancelled".into());
                }
                parts.push(read_range(&root, file, limit)?);
            }
            Ok(parts.join("\n\n"))
        }
        "file_outline" => {
            let a: List = serde_json::from_value(value).map_err(|e| e.to_string())?;
            let text = text_file_up_to(&scoped(&root, &a.path)?, MAX_READ)?;
            Ok(clipped(&outline(&a.path, &text), MAX_RESULT))
        }
        "list_files" => {
            let a: List = serde_json::from_value(value).map_err(|e| e.to_string())?;
            let files = walk(&root, &scoped(&root, &a.path)?, cancel)?;
            Ok(clipped(
                &format!(
                    "Up to 500 files, depth 8; dependency/build folders skipped:\n{}",
                    files
                        .iter()
                        .map(|p| p.strip_prefix(&root).unwrap().to_string_lossy())
                        .collect::<Vec<_>>()
                        .join("\n")
                ),
                MAX_RESULT,
            ))
        }
        "find_symbol" => {
            let a: Search = serde_json::from_value(value).map_err(|e| e.to_string())?;
            project_index::find(&root, a.path.as_deref().unwrap_or("."), &a.query, cancel)
        }
        "search_files" => {
            let a: Search = serde_json::from_value(value).map_err(|e| e.to_string())?;
            let query = a.query.to_lowercase();
            let mut hits = Vec::new();
            let start = scoped(&root, a.path.as_deref().unwrap_or("."))?;
            // A file path searches just that file.
            let files = if start.is_file() { vec![start] } else { walk(&root, &start, cancel)? };
            for path in files {
                if cancel.load(Ordering::Relaxed) {
                    return Err("Cancelled".into());
                }
                if let Ok(text) = text_file_up_to(&path, MAX_SEARCH) {
                    for (n, line) in text.lines().enumerate() {
                        if line.to_lowercase().contains(&query) {
                            hits.push(format!(
                                "{}:{}: {}",
                                path.strip_prefix(&root).unwrap().display(),
                                n + 1,
                                clipped(line, 300)
                            ));
                            if hits.len() >= 100 {
                                break;
                            }
                        }
                    }
                }
                if hits.len() >= 100 {
                    break;
                }
            }
            Ok(clipped(
                &format!(
                    "{} matches (up to 100; up to 500 text files scanned):\n{}",
                    hits.len(),
                    hits.join("\n")
                ),
                MAX_RESULT,
            ))
        }
        _ => Err("Unknown tool".into()),
    }
}
pub fn undo(action: &Action) -> Result<(), String> {
    if action.tool != "edit_file" || action.state != State::Done {
        return Err("This action cannot be undone".into());
    }
    let root = project(&action.project)?;
    let edit: Edit = serde_json::from_value(action.arguments.clone()).map_err(|e| e.to_string())?;
    replace_file(
        &root,
        &edit.path,
        action.after.as_deref(),
        action.before.as_deref(),
        action.id,
    )
}

#[cfg(test)]
pub mod tests {
    use super::*;
    pub struct Fixture {
        pub root: PathBuf,
        pub config: Config,
    }
    impl Fixture {
        pub fn new() -> Self {
            static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let root = std::env::temp_dir().join(format!(
                "lcl-agent-{}-{}-{}",
                std::process::id(),
                crate::model::now(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(root.join("project")).unwrap();
            let config = Config {
                enabled: true,
                project: root.join("project").to_string_lossy().into(),
                read_only: false,
                auto_approve: false,
                long_run: false,
                plan_first: false,
                subagents: false,
                subagent_context: Default::default(),
                subagent_checks: false,
                phase: Phase::Normal,
                memory: None,
                learn_auto: false,
            };
            Self { root, config }
        }
        pub fn file(&self, name: &str) -> PathBuf {
            Path::new(&self.config.project).join(name)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }
    pub fn call(name: &str, args: Value) -> Call {
        Call {
            id: "test-call".into(),
            name: name.into(),
            arguments: args.to_string(),
        }
    }
    #[test]
    fn edits_match_lines_whose_indentation_was_miscounted() {
        let json = "{\n  \"a\": \"A\",\n  \"b\": \"B\"\n}\n";
        // Three spaces instead of two, as a model counts after "302: ".
        let after = reindented_replace(json, "   \"a\": \"A\",", "   \"a\": \"A\",\n   \"c\": \"C\",").unwrap().unwrap();
        assert_eq!(after, "{\n  \"a\": \"A\",\n  \"c\": \"C\",\n  \"b\": \"B\"\n}\n");
        let crlf = "fn a() {\r\n    x();\r\n}\r\n";
        assert_eq!(reindented_replace(crlf, "  x();", "  y();\n  z();".replace('\n', "\r\n").as_str()).unwrap().unwrap(), "fn a() {\r\n    y();\r\n    z();\r\n}\r\n");
        assert_eq!(reindented_replace("a\n b\na\n b\n", "a\nb", "c"), Some(Err(())));
        assert_eq!(reindented_replace("a\n", "zzz", "c"), None);
        assert_eq!(reindented_replace("a\n", "   \n", "c"), None);
    }
    #[test]
    fn commands_and_checks_share_the_build_cache() {
        let base = std::env::temp_dir().join(format!("locai-cargo-env-{}", std::process::id()));
        let project = base.join("app");
        std::fs::create_dir_all(&project).unwrap();
        assert!(cargo_env(&project).is_empty());
        assert!(!check_command(&project).contains("--offline"));
        std::fs::create_dir_all(base.join("build-cache/target")).unwrap();
        std::fs::create_dir_all(base.join("build-cache/cargo")).unwrap();
        let env = cargo_env(&project);
        assert_eq!(env.iter().map(|(k, _)| *k).collect::<Vec<_>>(), ["CARGO_TARGET_DIR", "CARGO_HOME"]);
        assert!(check_command(&project).ends_with("--offline"));
        let _ = std::fs::remove_dir_all(base);
    }
    #[test]
    fn batch_reads_respect_ranges_scope_and_shared_budget() {
        let mut f = Fixture::new();
        f.config.read_only = true;
        fs::write(f.file("a.txt"), "x".repeat(MAX_RESULT)).unwrap();
        fs::write(f.file("b.txt"), "skip\nwanted").unwrap();
        fs::write(f.root.join("outside.txt"), "secret").unwrap();
        let batch = |files| prepare(&f.config, &call("read_files", json!({"files":files})), 1);
        let action = batch(json!([{"path":"a.txt"},{"path":"b.txt","start_line":2}])).unwrap();
        let flag = Arc::new(AtomicBool::new(false));
        let result = execute(&action, &flag).unwrap();
        assert!(result.contains("2: wanted") && !result.contains("skip"));
        assert!(result.chars().count() <= WIRE_RESULT - 512);
        assert!(batch(json!([{"path":"a.txt"},{"path":"../outside.txt"}])).is_err());
        assert!(batch(json!([{"path":"a.txt"}])).is_err());
        assert!(batch(json!(vec![json!({"path":"a.txt"}); 5])).is_err());
        flag.store(true, Ordering::Relaxed);
        assert!(execute(&action, &flag).is_err());
    }

    #[test]
    fn reads_searches_and_rejects_paths_outside_project() {
        let f = Fixture::new();
        fs::write(f.file("hello.txt"), "Привет\nhello\n").unwrap();
        fs::write(f.root.join("outside.txt"), "private").unwrap();
        let flag = Arc::new(AtomicBool::new(false));
        let action = prepare(
            &f.config,
            &call(
                "read_file",
                json!({"path":"hello.txt","start_line":2,"end_line":2}),
            ),
            1,
        )
        .unwrap();
        let output = execute(&action, &flag).unwrap();
        assert!(output.contains("2: hello"));
        assert!(!output.contains("1: Привет"));
        let action = prepare(
            &f.config,
            &call("search_files", json!({"query":"привет"})),
            2,
        )
        .unwrap();
        assert!(execute(&action, &flag).unwrap().contains("hello.txt:1:"));
        for path in ["../outside.txt", "C:/Windows/win.ini", "hello.txt:secret"] {
            assert!(prepare(&f.config, &call("read_file", json!({"path":path})), 3).is_err());
        }
        if std::os::windows::fs::symlink_file(f.root.join("outside.txt"), f.file("link.txt"))
            .is_ok()
        {
            assert!(prepare(&f.config, &call("read_file", json!({"path":"link.txt"})), 4).is_err());
        }
    }
    #[test]
    fn outline_lists_declarations_with_line_numbers() {
        let rust = "use x;\npub struct App {\n    a: u8,\n}\nimpl App {\n    pub(crate) async fn run(&self) {\n        let f = |x| x;\n        fn local() {}\n    }\n}\n#[test]\nfn check() {}\n";
        let out = outline("src/app.rs", rust);
        assert!(out.starts_with("src/app.rs (12 lines total, 5 declarations)"), "{out}");
        for line in ["2: pub struct App", "5: impl App", "6:     pub(crate) async fn run(&self)", "8:         fn local() {}", "12: fn check() {}"] {
            assert!(out.contains(line), "{line} in {out}");
        }
        assert!(!out.contains("let f"));
        let py = outline("a.py", "class A:\n    def go(self):\n        pass\nasync def main():\n    pass\n");
        assert!(py.contains("1: class A:") && py.contains("2:     def go(self):") && py.contains("4: async def main():"));
        let md = outline("README.md", "# Title\ntext\n## Build\n    # not a heading\n");
        assert!(md.contains("1: # Title") && md.contains("3: ## Build") && !md.contains("not a heading"));
    }
    #[test]
    fn large_source_files_can_be_paged_searched_and_edited() {
        let f = Fixture::new();
        let flag = Arc::new(AtomicBool::new(false));
        // ≈ 200 KiB, larger than the old 128 KiB limit.
        let text: String = (1..=4000)
            .map(|n| format!("fn line_{n}() {{ let value = {n}; /* padding padding */ }}\n"))
            .collect();
        assert!(text.len() > 128 * 1024);
        fs::write(f.file("big.rs"), &text).unwrap();
        let read = |start: usize, end: usize| {
            let action = prepare(
                &f.config,
                &call("read_file", json!({"path":"big.rs","start_line":start,"end_line":end})),
                1,
            )
            .unwrap();
            execute(&action, &flag).unwrap()
        };
        let page = read(3500, 3502);
        assert!(page.contains("(4000 lines total)"));
        assert!(page.contains("3501: fn line_3501()"));
        assert!(!page.contains("3499:"));
        let action = prepare(&f.config, &call("search_files", json!({"query":"line_3999("})), 2)
            .unwrap();
        assert!(execute(&action, &flag).unwrap().contains("big.rs:3999:"));
        let edit = prepare(
            &f.config,
            &call(
                "edit_file",
                json!({"path":"big.rs","old_text":"let value = 3999;","new_text":"let value = 0;"}),
            ),
            3,
        )
        .unwrap();
        execute(&edit, &flag).unwrap();
        assert!(fs::read_to_string(f.file("big.rs")).unwrap().contains("let value = 0;"));
    }
    #[test]
    fn reviews_exact_edit_preserves_crlf_and_undo_checks_for_external_changes() {
        let f = Fixture::new();
        let flag = Arc::new(AtomicBool::new(false));
        fs::write(f.file("code.txt"), "one\r\ntwo\r\n").unwrap();
        let mut action = prepare(
            &f.config,
            &call(
                "edit_file",
                json!({"path":"code.txt","old_text":"one\ntwo","new_text":"one\nthree"}),
            ),
            1,
        )
        .unwrap();
        assert_eq!(
            fs::read_to_string(f.file("code.txt")).unwrap(),
            "one\r\ntwo\r\n"
        );
        execute(&action, &flag).unwrap();
        action.state = State::Done;
        assert_eq!(
            fs::read_to_string(f.file("code.txt")).unwrap(),
            "one\r\nthree\r\n"
        );
        undo(&action).unwrap();
        assert_eq!(
            fs::read_to_string(f.file("code.txt")).unwrap(),
            "one\r\ntwo\r\n"
        );
        execute(&action, &flag).unwrap();
        fs::write(f.file("code.txt"), "external edit").unwrap();
        assert!(undo(&action).is_err());
        assert_eq!(
            fs::read_to_string(f.file("code.txt")).unwrap(),
            "external edit"
        );
        assert!(execute(&action, &flag).is_err());
    }
    #[test]
    fn create_file_makes_new_files_and_edit_errors_say_what_to_do() {
        let f = Fixture::new();
        let flag = Arc::new(AtomicBool::new(false));
        let mut action = prepare(&f.config, &call("create_file", json!({"path":"scripts/run.ps1","content":"cargo build\n"})), 1).unwrap();
        assert_eq!((action.tool.as_str(), action.label()), ("edit_file", "Создаёт файл"));
        execute(&action, &flag).unwrap();
        action.state = State::Done;
        assert_eq!(fs::read_to_string(f.file("scripts/run.ps1")).unwrap(), "cargo build\n");
        undo(&action).unwrap();
        assert!(!f.file("scripts/run.ps1").exists());
        let missing = prepare(&f.config, &call("edit_file", json!({"path":"nope.ps1","old_text":"x","new_text":"y"})), 2).err().unwrap();
        assert!(missing.contains("create_file"), "{missing}");
        fs::write(f.file("a.txt"), "one\n").unwrap();
        let exists = prepare(&f.config, &call("create_file", json!({"path":"a.txt","content":"two"})), 3).err().unwrap();
        assert!(exists.contains("edit_file"), "{exists}");
        let wrong = prepare(&f.config, &call("edit_file", json!({"path":"a.txt","old_text":"zero","new_text":"y"})), 4).err().unwrap();
        assert!(wrong.contains("not found in a.txt"), "{wrong}");
        assert!(definitions(true, false, false).to_string().find("create_file").is_none());
    }
    #[test]
    fn creates_and_undoes_new_file_and_enforces_read_only_and_unique_match() {
        let f = Fixture::new();
        let flag = Arc::new(AtomicBool::new(false));
        let mut action = prepare(
            &f.config,
            &call(
                "edit_file",
                json!({"path":"src/new.txt","old_text":"","new_text":"new"}),
            ),
            1,
        )
        .unwrap();
        execute(&action, &flag).unwrap();
        action.state = State::Done;
        assert!(f.file("src/new.txt").exists());
        undo(&action).unwrap();
        assert!(!f.file("src/new.txt").exists());
        fs::write(f.file("x.txt"), "aaa").unwrap();
        assert!(
            prepare(
                &f.config,
                &call(
                    "edit_file",
                    json!({"path":"x.txt","old_text":"aa","new_text":"x"})
                ),
                2
            )
            .is_err()
        );
        let mut config = f.config.clone();
        config.read_only = true;
        assert!(
            prepare(
                &config,
                &call("run_command", json!({"command":"Write-Output ok"})),
                3
            )
            .is_err()
        );
        assert_eq!(definitions(true, false, false).as_array().unwrap().len(), 7);
        assert_eq!(explorer_tools().as_array().unwrap().len(), 6);
    }
    #[test]
    fn command_results_follow_the_program_not_stderr_noise() {
        let f = Fixture::new();
        let flag = Arc::new(AtomicBool::new(false));
        let run = |command: &str, id| {
            let action = prepare(&f.config, &call("run_command", json!({"command":command,"timeout_seconds":30})), id).unwrap();
            execute(&action, &flag)
        };
        // A program that warns on stderr but succeeds (like cargo) is a success.
        let ok = run("cmd /c \"echo compiling 1>&2 & echo built\"", 1).unwrap();
        assert!(ok.contains("Exit code: 0") && ok.contains("built") && ok.contains("compiling"), "{ok}");
        // Its real exit code is kept.
        assert!(run("cmd /c \"echo broken 1>&2 & exit 3\"", 2).unwrap_err().contains("Exit code: 3"));
        // A PowerShell command error is still a failure.
        assert!(run("Get-Item 'no-such-file.txt'", 3).unwrap_err().contains("Exit code: 1"));
        // '&&' fails in Windows PowerShell 5.1 and the result says what to do.
        let chained = run("Write-Output a && Write-Output b", 4).unwrap_err();
        assert!(chained.contains("Chain commands with ';'"), "{chained}");
    }
    #[test]
    fn check_reports_only_compiler_errors_with_locations() {
        let failed = "    Checking loc-ai v0.1.0\nsrc\\ui.rs:2989:41: error[E0425]: cannot find value `scroll_response` in this scope\nsrc\\ui.rs:3001:36: error[E0425]: cannot find value `scroll_response` in this scope\nsrc\\code.rs:5:1: warning: unused import\nerror: could not compile `loc-ai` (bin \"loc-ai\") due to 2 previous errors";
        let s = summarize_check(failed, false);
        assert!(s.starts_with("2 errors, 1 warnings"), "{s}");
        assert!(s.contains("src\\ui.rs:2989:41: error[E0425]"));
        assert!(!s.contains("could not compile"));
        assert_eq!(summarize_check("    Finished `dev` profile\nsrc\\a.rs:1:1: warning: x", true), "OK: compiles, 1 warnings.");
        assert!(summarize_check("cargo : The term 'cargo' is not recognized", false).starts_with("cargo check failed"));
        let many: String = (0..20).map(|n| format!("src\\a.rs:{n}:1: error: bad\n")).collect();
        assert!(summarize_check(&many, false).contains("… and 5 more"));
        // The check is offered only for Rust projects.
        let f = Fixture::new();
        assert!(prepare(&f.config, &call("check", json!({})), 1).err().unwrap().contains("Rust project"));
        fs::write(f.file("Cargo.toml"), "[package]").unwrap();
        assert!(prepare(&f.config, &call("check", json!({})), 2).is_ok());
        assert!(check_command(std::path::Path::new("C:/x/desktop-src")).starts_with("cargo check --all-targets"));
    }
    #[test]
    fn auto_approve_skips_questions_except_for_risky_commands() {
        let act = |tool: &str, args: serde_json::Value| Action {
            id: 1, tool: tool.into(), arguments: args, project: String::new(),
            state: State::Running, result: String::new(), before: None, after: None,
            image: None,
        };
        let edit = act("edit_file", json!({"path":"a.rs"}));
        let build = act("run_command", json!({"command":"cargo build --release; cargo test"}));
        let read = act("read_file", json!({"path":"a.rs"}));
        assert!(edit.asks_user(false) && build.asks_user(false) && !read.asks_user(false));
        assert!(!edit.asks_user(true) && !build.asks_user(true));
        for risky in [
            "Remove-Item -Recurse target",
            "cargo build; rm build.log",
            "git push origin main",
            "git reset --hard HEAD~1",
            "Invoke-WebRequest https://example.com -OutFile x.zip",
            "Stop-Process -Name loc.ai",
            "Set-ItemProperty HKCU:\\Software\\X -Name a -Value 1",
        ] {
            assert!(act("run_command", json!({"command":risky})).asks_user(true), "{risky}");
        }
        for safe in ["cargo test --offline", "git status", "git diff --stat", "New-Item -ItemType Directory docs", "Get-ChildItem src"] {
            assert!(!risky_command(safe), "{safe}");
        }
    }
    #[test]
    fn folders_and_single_files_get_helpful_results() {
        let f = Fixture::new();
        let flag = Arc::new(AtomicBool::new(false));
        fs::create_dir_all(f.file("src")).unwrap();
        fs::write(f.file("src/a.rs"), "fn alpha() {}\nfn beta() {}\n").unwrap();
        fs::write(f.file("src/b.rs"), "fn alpha_two() {}\n").unwrap();
        let outline = prepare(&f.config, &call("file_outline", json!({"path":"src"})), 1).unwrap();
        assert!(execute(&outline, &flag).unwrap_err().contains("folder"));
        let search = prepare(&f.config, &call("search_files", json!({"query":"alpha","path":"src/a.rs"})), 2).unwrap();
        let found = execute(&search, &flag).unwrap();
        assert!(found.contains("1 matches") && found.contains("a.rs:1:"), "{found}");
        assert!(!found.contains("b.rs"));
    }
    #[test]
    fn child_cwd_is_normal_but_project_scope_stays_canonical() {
        let f = Fixture::new();
        let root = project(&f.config.project).unwrap();
        let path = command_root(&root);
        assert!(!path.to_string_lossy().starts_with(r"\\?\"));
        assert_eq!(fs::canonicalize(&path).unwrap(), root);
        assert!(scoped(&root, "../escape").is_err());
        let output = command(&root, Run {
            command: "[Environment]::CurrentDirectory; (Get-Location).Path".into(),
            timeout_seconds: Some(10),
        }, &Arc::new(AtomicBool::new(false))).unwrap();
        assert!(!output.contains(r"\\?\"), "{output}");
        assert!(output.contains(path.to_str().unwrap()), "{output}");
    }

    #[test]
    fn capture_requires_vision_write_mode_and_explicit_approval() {
        for (read_only, vision) in [(true, true), (false, false), (false, true)] {
            assert_eq!(definitions(read_only, false, vision).to_string().contains("run_and_capture"),
                vision && !read_only);
        }
        let mut f = Fixture::new();
        let capture = call("run_and_capture", json!({"command":"python main.py"}));
        let a = prepare(&f.config, &capture, 1).unwrap();
        assert!(a.asks_user(true) && a.asks_user(false));
        assert!(prepare(&f.config, &call("run_and_capture", json!({"command":"x","delay_seconds":100})), 2).is_err());
        f.config.read_only = true;
        assert!(prepare(&f.config, &capture, 3).is_err());
    }

    #[test]
    fn capture_explains_a_clean_exit_without_a_window() {
        let f = Fixture::new();
        // A command that exits 0 without opening any window (the single-instance
        // lock path): the error must say why and how to capture instead.
        let a = prepare(
            &f.config,
            &call("run_and_capture", json!({"command":"exit 0","delay_seconds":1})),
            1,
        )
        .unwrap();
        let mut frame = None;
        let err = run_and_capture(&a, &Arc::new(AtomicBool::new(false)), &mut frame).unwrap_err();
        assert!(err.contains("App exited before screenshot (code 0)"), "{err}");
        assert!(err.contains("already-running app"), "{err}");
        assert!(frame.is_none());
    }

    #[test]
    #[ignore = "opens a temporary two-colour test window on an interactive Windows desktop"]
    fn capture_test_window_uses_only_child_client_pixels() {
        use base64::Engine;
        let f = Fixture::new();
        let script = r#"Add-Type -AssemblyName System.Windows.Forms
            $form = New-Object Windows.Forms.Form
            $form.ClientSize = New-Object Drawing.Size(400,240)
            $form.Text = 'loc.ai Vision test'
            $form.BackColor = [Drawing.Color]::Red
            $panel = New-Object Windows.Forms.Panel
            $panel.Dock = 'Left'
            $panel.Width = 200
            $panel.BackColor = [Drawing.Color]::Blue
            $form.Controls.Add($panel)
            [void]$form.ShowDialog()"#;
        let a = prepare(&f.config, &call("run_and_capture", json!({"command":script,"delay_seconds":2})), 1).unwrap();
        let mut frame = None;
        let note = run_and_capture(&a, &Arc::new(AtomicBool::new(false)), &mut frame).unwrap();
        let url = frame.unwrap();
        let bytes = base64::engine::general_purpose::STANDARD.decode(url.split_once(',').unwrap().1).unwrap();
        let rgb = image::load_from_memory(&bytes).unwrap().to_rgb8();
        let (w,h) = rgb.dimensions();
        assert!(rgb.get_pixel(w/4,h/2)[2] > 220 && rgb.get_pixel(3*w/4,h/2)[0] > 220, "{note}");
        assert!(!note.contains("uniform"));
    }

    #[test]
    fn commands_capture_output_and_cancellation_terminates_process() {
        let f = Fixture::new();
        let flag = Arc::new(AtomicBool::new(false));
        let action = prepare(
            &f.config,
            &call(
                "run_command",
                json!({"command":"Write-Output 'agent-command-ok'","timeout_seconds":10}),
            ),
            1,
        )
        .unwrap();
        let output = execute(&action, &flag).unwrap();
        assert!(output.contains("Exit code: 0"));
        assert!(output.contains("agent-command-ok"));
        let failure = prepare(
            &f.config,
            &call(
                "run_command",
                json!({"command":"Write-Output 'agent-test-failed'; exit 7"}),
            ),
            3,
        )
        .unwrap();
        let error = execute(&failure, &flag).unwrap_err();
        assert!(error.contains("Exit code: 7"));
        assert!(error.contains("agent-test-failed"));
        let action = prepare(
            &f.config,
            &call(
                "run_command",
                json!({"command":"Start-Sleep -Seconds 10","timeout_seconds":10}),
            ),
            2,
        )
        .unwrap();
        let cancel = flag.clone();
        let thread = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(250));
            cancel.store(true, Ordering::Relaxed);
        });
        let start = Instant::now();
        let output = execute(&action, &flag).unwrap_err();
        thread.join().unwrap();
        assert!(output.contains("Cancelled"));
        assert!(start.elapsed() < Duration::from_secs(6));
    }
}
