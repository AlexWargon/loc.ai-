//! Lazy, project-scoped lexical index. No background jobs or files in the project.
use super::{MAX_SEARCH, clipped, scoped, text_file_up_to};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::SystemTime,
};

const MAX_FILES: usize = 12000;
const MAX_BYTES: usize = 96 * 1024 * 1024;
const MAX_HITS: usize = 3_000_000;

#[derive(Clone, Copy)]
struct Hit {
    start: u32,
    end: u32,
    line_start: u32,
    line: u32,
    declaration: bool,
}

impl Hit {
    fn word(self, text: &str) -> &str {
        &text[self.start as usize..self.end as usize]
    }
}

#[derive(Default)]
struct Assembly {
    name: String,
    refs: Vec<String>,
    guid: String,
}

struct Source {
    stamp: (SystemTime, u64),
    meta_stamp: Option<(SystemTime, u64)>,
    text: String,
    hits: Vec<Hit>,
    assembly: Option<Assembly>,
}

fn identifier(c: char) -> bool {
    c == '_' || c.is_alphanumeric()
}

// Only index tokens outside ordinary comments and quoted strings. Classification
// is intentionally lexical: overloads and same-named symbols remain candidates.
fn scan(text: &str, ext: &str, cancel: &AtomicBool) -> Result<Vec<Hit>, String> {
    let mut hits = Vec::new();
    let mut offset = 0;
    let mut block = false;
    let mut pending = false;
    for (n, raw) in text.split_inclusive('\n').enumerate() {
        if n % 256 == 0 && cancel.load(Ordering::Relaxed) {
            return Err("Cancelled".into());
        }
        let mut chars = raw.char_indices().peekable();
        let mut prev = "";
        let mut previous_end = 0;
        while let Some((i, c)) = chars.next() {
            if block {
                if c == '*' && chars.next_if(|(_, c)| *c == '/').is_some() {
                    block = false;
                }
                continue;
            }
            if c == '#' && ext == "py" {
                break;
            }
            if c == '/' && ext != "py" {
                if chars.next_if(|(_, c)| *c == '/').is_some() {
                    break;
                }
                if chars.next_if(|(_, c)| *c == '*').is_some() {
                    block = true;
                    continue;
                }
            }
            if c == '"' || c == char::from(96) || (c == '\'' && ext != "rs") {
                while let Some((_, ch)) = chars.next() {
                    if ch == '\\' {
                        chars.next();
                    } else if ch == c {
                        break;
                    }
                }
                continue;
            }
            if !identifier(c) || c.is_numeric() {
                continue;
            }
            while chars.next_if(|(_, c)| identifier(*c)).is_some() {}
            let end = chars.peek().map_or(raw.len(), |(i, _)| *i);
            let word = &raw[i..end];
            let tail = raw[end..].trim_start();
            let between = raw[previous_end..i].trim();
            let method = ext == "cs"
                && !prev.is_empty()
                && !matches!(
                    prev,
                    "new"
                        | "return"
                        | "throw"
                        | "await"
                        | "yield"
                        | "is"
                        | "as"
                        | "if"
                        | "else"
                        | "case"
                )
                && (between.is_empty() || matches!(between, ">" | "[]" | "?" | ">>" | ">?"))
                && (tail.starts_with('(')
                    || (tail.starts_with('<')
                        && tail
                            .get(..tail.len().min(256))
                            .is_some_and(|suffix| suffix.contains(">(")))
                    || tail.starts_with("{ get")
                    || tail.starts_with("=>"));
            let declaration = pending || method;
            pending = matches!(
                word,
                "class"
                    | "struct"
                    | "enum"
                    | "interface"
                    | "trait"
                    | "fn"
                    | "def"
                    | "function"
                    | "record"
                    | "mod"
                    | "namespace"
                    | "type"
            ) && !tail.starts_with([':', ';', '{', '>']);
            if word.len() <= 192 {
                hits.push(Hit {
                    start: (offset + i) as u32,
                    end: (offset + end) as u32,
                    line_start: offset as u32,
                    line: (n + 1) as u32,
                    declaration,
                });
            }
            prev = word;
            previous_end = end;
        }
        offset += raw.len();
    }
    hits.sort_unstable_by(|a, b| a.word(text).cmp(b.word(text)).then(a.line.cmp(&b.line)));
    Ok(hits)
}

#[derive(Default)]
struct Index {
    root: PathBuf,
    files: BTreeMap<PathBuf, Source>,
}

fn skip_dir(name: &str) -> bool {
    matches!(
        name,
        ".git"
            | ".svn"
            | ".vs"
            | ".idea"
            | "Library"
            | "Temp"
            | "Logs"
            | "UserSettings"
            | "node_modules"
            | "target"
            | "build-cache"
            | "obj"
            | "bin"
            | "dist"
            | ".venv"
            | "venv"
            | ".next"
            | "__pycache__"
            | "Builds"
            | "build"
            | "Build"
            | ".agent"
    )
}

impl Index {
    fn refresh(
        &mut self,
        root: &Path,
        start: &Path,
        cancel: &AtomicBool,
    ) -> Result<(usize, usize), String> {
        if self.root != start {
            self.files.clear();
            self.root = start.into();
        }
        let mut old = std::mem::take(&mut self.files);
        let mut stack = vec![start.to_path_buf()];
        let (mut bytes, mut count, mut visited, mut skipped, mut parsed) = (0, 0, 0, 0, 0);
        'walk: while let Some(dir) = stack.pop() {
            if cancel.load(Ordering::Relaxed) {
                return Err("Cancelled".into());
            }
            let Ok(entries) = fs::read_dir(&dir) else {
                skipped += 1;
                continue;
            };
            let mut dirs = Vec::new();
            for entry in entries {
                visited += 1;
                if visited > 150_000 || self.files.len() >= MAX_FILES {
                    skipped += 1;
                    break 'walk;
                }
                if cancel.load(Ordering::Relaxed) {
                    return Err("Cancelled".into());
                }
                let Ok(entry) = entry else {
                    skipped += 1;
                    continue;
                };
                let Ok(meta) = entry.metadata() else {
                    skipped += 1;
                    continue;
                };
                use std::os::windows::fs::MetadataExt;
                if meta.file_attributes() & 0x400 != 0 {
                    continue;
                } // junctions and symlinks
                let path = entry.path();
                if meta.is_dir() {
                    if !skip_dir(&entry.file_name().to_string_lossy()) {
                        dirs.push(path);
                    }
                    continue;
                }
                let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("");
                if !meta.is_file()
                    || !matches!(
                        ext,
                        "cs" | "rs"
                            | "asmdef"
                            | "py"
                            | "ts"
                            | "tsx"
                            | "js"
                            | "jsx"
                            | "java"
                            | "cpp"
                            | "h"
                            | "hpp"
                            | "go"
                    )
                {
                    continue;
                }
                if meta.len() > MAX_SEARCH as u64 || bytes + meta.len() > MAX_BYTES as u64 {
                    skipped += 1;
                    continue;
                }
                let Ok(time) = meta.modified() else {
                    skipped += 1;
                    continue;
                };
                let stamp = (time, meta.len());
                let meta_stamp = if ext == "asmdef" {
                    fs::symlink_metadata(path.with_extension("asmdef.meta"))
                        .ok()
                        .filter(|m| m.file_attributes() & 0x400 == 0 && m.is_file())
                        .and_then(|m| Some((m.modified().ok()?, m.len())))
                } else {
                    None
                };
                let source = if let Some(source) = old
                    .remove(&path)
                    .filter(|f| f.stamp == stamp && f.meta_stamp == meta_stamp)
                {
                    source
                } else {
                    let Ok(real) = path.canonicalize() else {
                        skipped += 1;
                        continue;
                    };
                    if !real.starts_with(root) {
                        skipped += 1;
                        continue;
                    }
                    let Ok(text) = text_file_up_to(&real, MAX_SEARCH) else {
                        skipped += 1;
                        continue;
                    };
                    parsed += 1;
                    let mut assembly = None;
                    let hits = if ext == "asmdef" {
                        let Ok(data) = serde_json::from_str::<serde_json::Value>(&text) else {
                            skipped += 1;
                            continue;
                        };
                        let guid = meta_stamp
                            .and_then(|_| path.with_extension("asmdef.meta").canonicalize().ok())
                            .filter(|p| p.starts_with(root))
                            .and_then(|p| text_file_up_to(&p, 65536).ok())
                            .and_then(|s| {
                                s.lines().find_map(|l| {
                                    l.strip_prefix("guid:").map(|s| s.trim().to_owned())
                                })
                            })
                            .unwrap_or_default();
                        assembly = Some(Assembly {
                            name: data["name"].as_str().unwrap_or("").into(),
                            guid,
                            refs: data["references"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .filter_map(|r| r.as_str().map(str::to_owned))
                                .collect(),
                        });
                        Vec::new()
                    } else {
                        scan(&text, ext, cancel)?
                    };
                    Source {
                        stamp,
                        meta_stamp,
                        text,
                        hits,
                        assembly,
                    }
                };
                count += source.hits.len();
                if count > MAX_HITS {
                    skipped += 1;
                    break 'walk;
                }
                bytes += meta.len();
                self.files.insert(path, source);
            }
            dirs.sort_unstable();
            stack.extend(dirs.into_iter().rev());
        }
        Ok((parsed, skipped))
    }

    fn lookup(
        &self,
        root: &Path,
        query: &str,
        skipped: usize,
        cancel: &AtomicBool,
    ) -> Result<String, String> {
        let mut defs = Vec::new();
        let mut refs = Vec::new();
        let mut deps = Vec::new();
        let mut extra = 0;
        let assemblies: Vec<_> = self
            .files
            .iter()
            .filter_map(|(p, f)| Some((p, f.assembly.as_ref()?)))
            .collect();
        let by_guid: BTreeMap<_, _> = assemblies
            .iter()
            .filter(|(_, a)| !a.guid.is_empty())
            .map(|(_, a)| (a.guid.as_str(), a.name.as_str()))
            .collect();
        let label = |p: &Path| p.strip_prefix(root).unwrap_or(p).display().to_string();
        let mut owners = std::collections::BTreeSet::new();
        let by_dir: BTreeMap<_, _> = assemblies
            .iter()
            .filter_map(|(p, a)| Some((p.parent()?, a.name.as_str())))
            .collect();
        for (path, file) in &self.files {
            if cancel.load(Ordering::Relaxed) {
                return Err("Cancelled".into());
            }
            let start = file
                .hits
                .partition_point(|hit| hit.word(&file.text) < query);
            let mut previous = 0;
            for hit in &file.hits[start..] {
                if hit.word(&file.text) != query {
                    break;
                }
                if previous == hit.line {
                    continue;
                }
                previous = hit.line;
                if hit.declaration && path.extension().is_some_and(|s| s == "cs") {
                    if let Some(owner) = path.ancestors().find_map(|dir| by_dir.get(dir)) {
                        owners.insert(*owner);
                    }
                }
                let list = if hit.declaration {
                    &mut defs
                } else {
                    &mut refs
                };
                if list.len() >= 24 {
                    extra += 1;
                    continue;
                }
                let line = file.text[hit.line_start as usize..]
                    .lines()
                    .next()
                    .unwrap_or("")
                    .trim();
                list.push(format!(
                    "{}:{}: {}",
                    label(path),
                    hit.line,
                    clipped(line, 150)
                ));
            }
        }
        for (path, asm) in &assemblies {
            let names = asm
                .refs
                .iter()
                .map(|r| {
                    r.strip_prefix("GUID:")
                        .and_then(|g| by_guid.get(g).copied())
                        .unwrap_or(r.as_str())
                })
                .collect::<Vec<_>>();
            if asm.name == query
                || names.contains(&query)
                || owners.contains(asm.name.as_str())
                || names.iter().any(|name| owners.contains(*name))
            {
                if deps.len() < 12 {
                    deps.push(format!(
                        "{}: {} -> {}",
                        label(path),
                        asm.name,
                        clipped(&names.join(", "), 300)
                    ));
                } else {
                    extra += 1;
                }
            }
        }
        let mut result = format!(
            "Lexical matches for {query} in {} source files. Verify before editing.",
            self.files.len()
        );
        if !owners.is_empty() {
            result.push_str(&format!(
                " Nearest assembly definitions: {}.",
                clipped(&owners.into_iter().collect::<Vec<_>>().join(", "), 200)
            ));
        }
        if defs.is_empty() && refs.is_empty() && deps.is_empty() {
            result.push_str(" No matches. Try search_files for literal text.");
        }
        if skipped > 0 {
            result.push_str(" Partial index (limits or unreadable files).");
        }
        if extra > 0 {
            result.push_str(&format!(" {extra} more matches omitted."));
        }
        for (kind, lines) in [
            ("Assembly dependencies", deps),
            ("Likely declarations", defs),
            ("Other uses", refs),
        ] {
            if !lines.is_empty() {
                result.push_str(&format!("\n{kind}:\n{}", lines.join("\n")));
            }
        }
        Ok(clipped(&result, 8000))
    }
}

pub(super) fn find(
    root: &Path,
    path: &str,
    query: &str,
    cancel: &AtomicBool,
) -> Result<String, String> {
    static CACHE: std::sync::LazyLock<Mutex<Index>> = std::sync::LazyLock::new(Default::default);
    let start = scoped(root, path)?
        .canonicalize()
        .map_err(|e| e.to_string())?;
    if !start.starts_with(root) || !start.is_dir() {
        return Err("Choose a directory inside the project".into());
    }
    let mut cache = CACHE.lock().map_err(|_| "Index unavailable")?;
    let (_, skipped) = cache.refresh(root, &start, cancel)?;
    cache.lookup(root, query, skipped, cancel)
}

#[cfg(test)]
mod tests {
    use super::super::tests::{Fixture, call};
    use super::super::{execute, prepare};
    use super::*;
    use serde_json::json;
    use std::sync::Arc;

    #[test]
    #[ignore = "local timing on the application source"]
    fn measure_index() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .canonicalize()
            .unwrap();
        let mut index = Index::default();
        let flag = AtomicBool::new(false);
        for pass in ["initial", "repeat"] {
            let start = std::time::Instant::now();
            let (parsed, skipped) = index.refresh(&root, &root, &flag).unwrap();
            let output = index
                .lookup(&root, "GenerationStats", skipped, &flag)
                .unwrap();
            println!(
                "{pass} indexed={} parsed={parsed} skipped={skipped} elapsed={:?}",
                index.files.len(),
                start.elapsed()
            );
            assert!(output.contains("struct GenerationStats"));
            if pass == "repeat" {
                assert_eq!(parsed, 0);
            }
        }
    }

    #[test]
    fn index_reuses_unchanged_files_and_refreshes_changes() {
        let f = Fixture::new();
        let root = f.file("").canonicalize().unwrap();
        let flag = AtomicBool::new(false);
        let mut index = Index::default();
        fs::write(
            f.file("Player.cs"),
            "public class Player {\n public void Tick(int n) {}\n}",
        )
        .unwrap();
        fs::write(
            f.file("Other.cs"),
            "// Tick\n/* Tick */\np.Tick(1);\nvar s = \"Tick\";\nTickLater();",
        )
        .unwrap();
        fs::create_dir(f.file("Library")).unwrap();
        fs::write(f.file("Library/Generated.cs"), "class Tick {}").unwrap();
        assert_eq!(index.refresh(&root, &root, &flag).unwrap(), (2, 0));
        let result = index.lookup(&root, "Tick", 0, &flag).unwrap();
        assert!(
            result.contains("Player.cs:2:") && result.contains("Other.cs:3:"),
            "{result}"
        );
        assert!(
            !result.contains("Generated")
                && !result.contains("TickLater")
                && !result.contains("Other.cs:4:")
        );
        assert_eq!(index.refresh(&root, &root, &flag).unwrap(), (0, 0));
        fs::write(f.file("Player.cs"), "class Replacement {}").unwrap();
        fs::remove_file(f.file("Other.cs")).unwrap();
        fs::write(f.file("new.rs"), "pub(crate) fn tick() {}").unwrap();
        assert_eq!(index.refresh(&root, &root, &flag).unwrap(), (2, 0));
        assert!(
            !index
                .lookup(&root, "Tick", 0, &flag)
                .unwrap()
                .contains(".cs:")
        );
        assert!(
            index
                .lookup(&root, "tick", 0, &flag)
                .unwrap()
                .contains("new.rs:1:")
        );
        let other = Fixture::new();
        let next = other.file("").canonicalize().unwrap();
        assert_eq!(index.refresh(&next, &next, &flag).unwrap(), (0, 0));
        assert!(index.files.is_empty());
    }

    #[test]
    fn unity_class_links_its_assembly_and_dependents() {
        let f = Fixture::new();
        let root = f.file("").canonicalize().unwrap();
        let mut index = Index::default();
        let flag = AtomicBool::new(false);
        fs::create_dir_all(f.file("Core/Systems")).unwrap();
        fs::write(f.file("Core/Systems/Ticker.cs"), "public class Ticker {}").unwrap();
        fs::write(
            f.file("Core/Game.asmdef"),
            r#"{"name":"Game.Core","references":["Logging"]}"#,
        )
        .unwrap();
        fs::write(
            f.file("Other.asmdef"),
            r#"{"name":"Tests","references":["GUID:abc"]}"#,
        )
        .unwrap();
        assert_eq!(index.refresh(&root, &root, &flag).unwrap(), (3, 0));
        assert_eq!(index.refresh(&root, &root, &flag).unwrap(), (0, 0));
        fs::write(f.file("Core/Game.asmdef.meta"), "guid: abc").unwrap();
        assert_eq!(index.refresh(&root, &root, &flag).unwrap(), (1, 0));
        let result = index.lookup(&root, "Ticker", 0, &flag).unwrap();
        assert!(
            result.contains("Game.Core -> Logging") && result.contains("Tests -> Game.Core"),
            "{result}"
        );
    }

    #[test]
    fn assembly_lookup_resolves_guid_and_rejects_escape() {
        let mut f = Fixture::new();
        f.config.read_only = true;
        let flag = Arc::new(AtomicBool::new(false));
        fs::write(
            f.file("core.asmdef"),
            r#"{"name":"Game.Core","references":["Logging"]}"#,
        )
        .unwrap();
        fs::write(f.file("core.asmdef.meta"), "guid: abc123\n").unwrap();
        fs::write(
            f.file("test.asmdef"),
            r#"{"name":"Tests","references":["GUID:abc123"]}"#,
        )
        .unwrap();
        let lookup = |args| prepare(&f.config, &call("find_symbol", args), 1);
        let a = lookup(json!({"query":"Game.Core"})).unwrap();
        let result = execute(&a, &flag).unwrap();
        assert!(
            result.contains("Game.Core -> Logging") && result.contains("Tests -> Game.Core"),
            "{result}"
        );
        assert!(lookup(json!({"query":"x","path":".."})).is_err());
        assert!(lookup(json!({"query":""})).is_err());
        flag.store(true, Ordering::Relaxed);
        assert!(execute(&a, &flag).is_err());
    }
}
