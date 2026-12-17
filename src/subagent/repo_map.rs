//! The repo map: the project's files and their declarations (structs,
//! enums, traits, impls, functions) without bodies, so a worker can find
//! its way without reading whole files.
//!
//! The map is made once per task and carries no line numbers: it must stay
//! byte-for-byte the same in every request so it can live in the cached
//! prefix. Fresh line numbers come with the step's own files at the end of
//! the request (`file_brief`) and from `file_outline`.
//!
//! `LexicalMap` reuses the agent's language-agnostic outline. A tree-sitter
//! provider (exact signatures, nested items) can replace it by implementing
//! `RepoMapProvider`; the crate does not depend on tree-sitter yet.
use std::{
    fs,
    path::{Path, PathBuf},
};

pub trait RepoMapProvider {
    /// The map in at most `limit` characters; deterministic for the same files.
    fn map(&self, root: &Path, limit: usize) -> String;
}

/// Files listed at most.
const MAX_FILES: usize = 600;
/// Largest source file outlined.
const MAX_SOURCE: u64 = 512 * 1024;
/// Declarations kept per file.
const PER_FILE: usize = 60;

const SKIP: &[&str] = &[
    ".git", ".svn", ".vs", ".idea", ".agent", "node_modules", "target", "build-cache", "runtime", "obj", "bin", "dist",
    "build", "Build", "Builds", ".venv", "venv", ".next", "__pycache__", "Library", "Temp", "Logs",
];
/// Files a map does not list: nothing to read in them.
const BINARY: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "ico", "bmp", "exe", "dll", "pdb", "so", "gguf", "bin", "zip", "tar", "gz", "7z", "wav", "ogg", "mp3", "ttf", "otf"];
const SOURCE: &[&str] =&["rs", "cs", "py", "ts", "tsx", "js", "jsx", "go", "java", "kt", "c", "cpp", "h", "hpp"];

/// Project files, relative with forward slashes, sorted.
pub fn files(root: &Path) -> Vec<String> {
    let mut out = vec![];
    let mut stack = vec![(root.to_path_buf(), 0)];
    while let Some((dir, depth)) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else { continue };
        let mut entries: Vec<_> = entries.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let Ok(kind) = entry.file_type() else { continue };
            let name = entry.file_name().to_string_lossy().to_string();
            let binary = Path::new(&name)
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| BINARY.contains(&e.to_ascii_lowercase().as_str()));
            if kind.is_symlink() || name.starts_with(".lcl-chat-") || (kind.is_file() && binary) {
                continue;
            }
            if kind.is_dir() {
                if depth < 8 && !SKIP.contains(&name.as_str()) {
                    stack.push((entry.path(), depth + 1));
                }
            } else if kind.is_file() {
                if let Ok(relative) = entry.path().strip_prefix(root) {
                    out.push(relative.to_string_lossy().replace('\\', "/"));
                }
            }
            if out.len() >= MAX_FILES {
                break;
            }
        }
    }
    out.sort();
    out
}

#[derive(Clone, Copy, PartialEq, PartialOrd)]
enum Kind {
    Type,
    Public,
    Private,
}

/// A declaration line from the outline: its text and how much it matters.
fn classify(line: &str) -> Kind {
    let body = line.trim_start();
    let public = ["pub ", "pub(", "export ", "public "].iter().any(|p| body.starts_with(p));
    let mut rest = body;
    for prefix in ["pub(crate) ", "pub(super) ", "pub ", "export default ", "export ", "public ", "unsafe ", "async ", "abstract ", "sealed ", "partial ", "static "] {
        rest = rest.strip_prefix(prefix).unwrap_or(rest);
    }
    let types = ["struct ", "enum ", "trait ", "union ", "type ", "class ", "interface ", "record "];
    if types.iter().any(|k| rest.starts_with(k)) {
        Kind::Type
    } else if public {
        Kind::Public
    } else {
        Kind::Private
    }
}

/// Declarations of one source file: (indented text, kind), tests left out.
fn declarations(path: &str, text: &str) -> Vec<(String, Kind)> {
    let outline = crate::agent_tools::outline(path, text);
    let mut out = vec![];
    for line in outline.lines().skip(1) {
        let Some((_, declaration)) = line.split_once(": ") else { continue };
        let trimmed = declaration.trim();
        if trimmed.starts_with("mod tests") || trimmed.starts_with("pub mod tests") || trimmed.starts_with("pub(crate) mod tests") {
            break;
        }
        if trimmed.starts_with("mod ") || trimmed.starts_with("pub mod ") {
            continue;
        }
        let indent = declaration.len() - declaration.trim_start().len();
        let text = format!("{}{}", " ".repeat(indent.min(8)), crate::agent_tools::clipped(trimmed, 140).replace("\n[output truncated]", "…"));
        let kind = if trimmed.starts_with("impl") { Kind::Public } else { classify(trimmed) };
        out.push((text, kind));
        if out.len() >= PER_FILE {
            break;
        }
    }
    out
}

/// The map from the outline every agent tool already uses.
pub struct LexicalMap;

impl RepoMapProvider for LexicalMap {
    fn map(&self, root: &Path, limit: usize) -> String {
        let files = files(root);
        let outlined: Vec<(String, Vec<(String, Kind)>)> = files
            .iter()
            .map(|file| {
                let source = Path::new(file).extension().and_then(|e| e.to_str()).is_some_and(|e| SOURCE.contains(&e));
                let path = root.join(file);
                let small = fs::metadata(&path).is_ok_and(|m| m.len() <= MAX_SOURCE);
                let entries = if source && small { fs::read_to_string(&path).map(|t| declarations(file, &t)).unwrap_or_default() } else { vec![] };
                (file.clone(), entries)
            })
            .collect();
        // The richest map that fits: everything, then without private
        // functions, then types only, then file names.
        for keep in [Kind::Private, Kind::Public, Kind::Type] {
            let mut out = String::new();
            for (file, entries) in &outlined {
                out.push_str(file);
                out.push('\n');
                for (text, kind) in entries {
                    if *kind <= keep {
                        out.push_str("  ");
                        out.push_str(text);
                        out.push('\n');
                    }
                }
            }
            if out.chars().count() <= limit {
                return out;
            }
        }
        let names = files.join("\n");
        crate::agent_tools::clipped(&names, limit)
    }
}

/// A file the step names, as it is now: whole with line numbers when it is
/// short, its outline otherwise.
pub fn file_brief(root: &Path, path: &str, limit: usize) -> String {
    // The containment check compares canonical paths.
    let root = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let Ok(target) = crate::agent_tools::scoped(&root, path) else {
        return format!("{path}: not inside the project");
    };
    let target: PathBuf = target;
    if !target.is_file() {
        return format!("{path}: does not exist yet");
    }
    let Ok(text) = fs::read_to_string(&target) else {
        return format!("{path}: not a UTF-8 text file");
    };
    let lines = text.lines().count();
    if lines <= 150 && text.len() <= limit {
        let numbered: Vec<String> = text.lines().enumerate().map(|(i, l)| format!("{}: {l}", i + 1)).collect();
        return format!("{path} ({lines} lines, whole file)\n{}", numbered.join("\n"));
    }
    crate::agent_tools::clipped(&crate::agent_tools::outline(path, &text), limit)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> crate::agent_tools::tests::Fixture {
        let f = crate::agent_tools::tests::Fixture::new();
        fs::create_dir_all(f.file("src")).unwrap();
        fs::create_dir_all(f.file("target/debug")).unwrap();
        fs::write(f.file("target/debug/junk.rs"), "pub fn junk() {}").unwrap();
        fs::write(f.file("Cargo.toml"), "[package]\nname = \"x\"\n").unwrap();
        fs::write(f.file("icon.PNG"), [0u8, 1, 2]).unwrap();
        fs::write(
            f.file("src/lib.rs"),
            "pub struct Plan {\n    steps: Vec<u8>,\n}\nimpl Plan {\n    pub fn start(&mut self) -> bool {\n        true\n    }\n    fn helper(&self) {}\n}\nfn private() {}\n#[cfg(test)]\nmod tests {\n    fn a_test() {}\n}\n",
        )
        .unwrap();
        f
    }

    #[test]
    fn the_map_lists_signatures_without_bodies_tests_or_build_output() {
        let f = project();
        let root = Path::new(&f.config.project);
        let map = LexicalMap.map(root, 4000);
        assert!(map.contains("src/lib.rs\n  pub struct Plan\n  impl Plan\n      pub fn start(&mut self) -> bool\n"), "{map}");
        assert!(map.contains("fn helper") && map.contains("fn private"));
        assert!(!map.contains("a_test") && !map.contains("junk") && !map.contains("true") && !map.contains("icon"), "{map}");
        assert!(map.starts_with("Cargo.toml\n"));
        assert_eq!(map, LexicalMap.map(root, 4000), "the same files give the same map");
    }

    #[test]
    fn a_small_budget_keeps_types_before_helpers() {
        let f = project();
        let root = Path::new(&f.config.project);
        let full = LexicalMap.map(root, 4000);
        let small = LexicalMap.map(root, full.len() - 1);
        assert!(small.contains("pub struct Plan") && small.contains("pub fn start"));
        assert!(!small.contains("fn helper") && !small.contains("fn private"), "{small}");
        let names = LexicalMap.map(root, 30);
        assert!(names.starts_with("Cargo.toml\nsrc/lib.rs"), "{names}");
    }

    #[test]
    fn a_brief_is_the_whole_short_file_or_its_outline() {
        let f = project();
        let root = Path::new(&f.config.project);
        assert!(file_brief(root, "src/lib.rs", 4000).contains("5:     pub fn start"));
        assert!(file_brief(root, "src/lib.rs", 50).starts_with("src/lib.rs ("));
        assert!(file_brief(root, "src/new.rs", 4000).contains("does not exist yet"));
        assert!(file_brief(root, "../x.rs", 4000).contains("not inside"));
    }
}
