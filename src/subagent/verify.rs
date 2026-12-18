//! Checking a step in Rust, not by the worker's word: the command its
//! criterion names and the project's tests, before and after the step.
//! Works for any language whose tests run from one command.
use std::collections::BTreeSet;
use std::path::Path;

/// First words of commands that run tests.
const RUNNERS: &[&str] = &["cargo", "npm", "pnpm", "yarn", "bun", "deno", "npx", "python", "py", "pytest", "go", "dotnet", "make", "ctest", "mvn", "gradle", "./gradlew", "gradlew"];

/// One run of the tests, as far as a step needs it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TestRun {
    pub passed: bool,
    /// Failing tests by name; `BROKEN` when the tests did not even run.
    pub failing: BTreeSet<String>,
    /// Passing tests by name, where the output lists them.
    pub passing: BTreeSet<String>,
    /// The end of the output, for the worker that has to fix it.
    pub tail: String,
}

/// The tests did not build or run at all.
pub const BROKEN: &str = "(the tests do not build or run)";

impl TestRun {
    pub fn broken(&self) -> bool {
        self.failing.contains(BROKEN)
    }
}

fn runner(command: &str) -> bool {
    command.split_whitespace().next().is_some_and(|w| RUNNERS.contains(&w))
}

/// The project's own test command: the shortest test command its guide
/// names (in backticks or a code block), else one its files point to.
pub fn test_command(root: &Path) -> Option<String> {
    for guide in ["AGENTS.md", "README.md", "readme.md", "README.txt"] {
        let Ok(text) = std::fs::read_to_string(root.join(guide)) else { continue };
        let mut found: Vec<String> = vec![];
        let mut fenced = false;
        for line in text.lines() {
            if line.trim_start().starts_with("```") {
                fenced = !fenced;
                continue;
            }
            if fenced {
                found.push(line.trim().to_string());
            } else {
                found.extend(line.split('`').skip(1).step_by(2).map(|s| s.trim().to_string()));
            }
        }
        if let Some(best) = found.into_iter().filter(|c| runner(c) && (c.contains(" test") || c.starts_with("pytest"))).min_by_key(|c| c.len()) {
            return Some(best);
        }
    }
    let has = |name: &str| root.join(name).exists();
    let any_file = |pred: &dyn Fn(&str) -> bool| std::fs::read_dir(root).into_iter().flatten().flatten().any(|e| pred(&e.file_name().to_string_lossy()));
    if has("Cargo.toml") {
        return Some("cargo test".into());
    }
    if let Ok(package) = std::fs::read_to_string(root.join("package.json")) {
        if serde_json::from_str::<serde_json::Value>(&package).is_ok_and(|p| p["scripts"]["test"].is_string()) {
            return Some("npm test".into());
        }
    }
    if has("pyproject.toml") || has("pytest.ini") || has("setup.py") || has("tests") && any_file(&|n| n.ends_with(".py")) {
        return Some("python -m pytest -q".into());
    }
    if has("go.mod") {
        return Some("go test ./...".into());
    }
    if any_file(&|n| n.ends_with(".sln") || n.ends_with(".csproj")) {
        return Some("dotnet test".into());
    }
    if std::fs::read_to_string(root.join("Makefile")).is_ok_and(|m| m.lines().any(|l| l.starts_with("test:"))) {
        return Some("make test".into());
    }
    None
}

/// The command a step's criterion names in backticks, if it is one.
pub fn step_command(done_when: &str) -> Option<String> {
    done_when.split('`').skip(1).step_by(2).map(str::trim).find(|c| runner(c)).map(str::to_string)
}

/// A test file by its path: these are what a tests step writes.
pub fn is_test_file(path: &str) -> bool {
    let path = path.replace('\\', "/").to_lowercase();
    let name = path.rsplit('/').next().unwrap_or(&path);
    path.starts_with("tests/") || path.contains("/tests/") || path.starts_with("test/") || path.contains("/test/") || name.starts_with("test_") || name.contains("_test.") || name.contains(".test.") || name.contains(".spec.")
}

/// The test run in a run_command result ("Exit code: N" and the output;
/// "Tool error: …" when it failed).
pub fn parse(result: &str) -> TestRun {
    let passed = !result.starts_with("Tool error") && !result.starts_with("User denied");
    let mut failing = BTreeSet::new();
    let mut passing = BTreeSet::new();
    for line in result.lines() {
        let line = line.trim();
        if let Some(name) = line.strip_prefix("test ").and_then(|l| l.strip_suffix(" ... ok")) {
            passing.insert(name.trim().to_string());
        } else if let Some(rest) = line.strip_prefix("--- PASS: ") {
            passing.insert(rest.split_whitespace().next().unwrap_or(rest).to_string());
        } else if let Some(rest) = line.strip_prefix("PASSED ") {
            passing.insert(rest.trim().to_string());
        } else if let Some(rest) = line.strip_prefix("✓ ") {
            passing.insert(rest.rsplit_once(" (").map_or(rest, |(n, _)| n).trim().to_string());
        }
        // cargo: "test path::name ... FAILED"
        if let Some(name) = line.strip_prefix("test ").and_then(|l| l.strip_suffix(" ... FAILED")) {
            failing.insert(name.trim().to_string());
        // pytest: "FAILED tests/test_x.py::name - AssertionError"
        } else if let Some(rest) = line.strip_prefix("FAILED ") {
            failing.insert(rest.split(" - ").next().unwrap_or(rest).trim().to_string());
        // go: "--- FAIL: TestName (0.00s)"
        } else if let Some(rest) = line.strip_prefix("--- FAIL: ") {
            failing.insert(rest.split_whitespace().next().unwrap_or(rest).to_string());
        // jest: "✕ name (3 ms)"
        } else if let Some(rest) = line.strip_prefix("✕ ") {
            failing.insert(rest.rsplit_once(" (").map_or(rest, |(n, _)| n).trim().to_string());
        }
    }
    if !passed && failing.is_empty() {
        failing.insert(BROKEN.into());
    }
    // What says why: the failures and panics, not the compiler's warnings
    // that come after them in the output.
    let lines: Vec<&str> = result.lines().collect();
    let telling = |l: &&&str| {
        let l = l.trim_start();
        l.starts_with("error") || l.contains("panicked at") || l.starts_with("left:") || l.starts_with("right:") || l.starts_with("assertion") || l.starts_with("FAILED") || l.starts_with("--- FAIL") || l.starts_with("✕") || l.starts_with("E ") || l.starts_with("-->") || l.starts_with("test result")
    };
    let mut tail: Vec<&str> = lines.iter().filter(telling).take(40).copied().collect();
    if tail.is_empty() {
        tail = lines[lines.len().saturating_sub(30)..].to_vec();
    }
    TestRun { passed, failing, passing, tail: crate::agent_tools::clipped(&tail.join("\n"), 2500) }
}

/// Tests that passed before and fail now (or tests that ran before and do
/// not build now).
pub fn regressions(before: &TestRun, after: &TestRun) -> Vec<String> {
    if after.broken() && !before.broken() {
        return vec![BROKEN.into()];
    }
    if before.broken() {
        return vec![];
    }
    // A new test that fails is not broken by the step: it never passed.
    if !before.passing.is_empty() {
        return after.failing.intersection(&before.passing).cloned().collect();
    }
    after.failing.difference(&before.failing).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("locai-verify-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_test_command_comes_from_the_guide_or_the_project_files() {
        let dir = scratch("guide");
        std::fs::write(dir.join("Cargo.toml"), "[package]\nname = \"x\"\n").unwrap();
        assert_eq!(test_command(&dir).as_deref(), Some("cargo test"));
        std::fs::write(dir.join("AGENTS.md"), "Check with `cargo check`, test with `cargo test --offline -q`.\nThe `tests.rs` file.\n```powershell\ncargo test --offline evals::tests::run -- --ignored\n```\n").unwrap();
        assert_eq!(test_command(&dir).as_deref(), Some("cargo test --offline -q"), "the guide's shortest test command, not a file name");
        let _ = std::fs::remove_dir_all(&dir);
        let dir = scratch("node");
        std::fs::write(dir.join("package.json"), r#"{"scripts":{"test":"jest"}}"#).unwrap();
        assert_eq!(test_command(&dir).as_deref(), Some("npm test"));
        std::fs::write(dir.join("package.json"), r#"{"scripts":{"build":"tsc"}}"#).unwrap();
        assert_eq!(test_command(&dir), None, "no test script, no tests");
        std::fs::write(dir.join("go.mod"), "module x\n").unwrap();
        assert_eq!(test_command(&dir).as_deref(), Some("go test ./..."));
        let _ = std::fs::remove_dir_all(&dir);
        let dir = scratch("python");
        std::fs::write(dir.join("pyproject.toml"), "[project]\n").unwrap();
        assert_eq!(test_command(&dir).as_deref(), Some("python -m pytest -q"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn failing_tests_are_found_in_the_usual_formats() {
        let cargo = parse("Tool error: Exit code: 101\nrunning 3 tests\ntest a::ok ... ok\ntest rules::zombie_waits ... FAILED\ntest result: FAILED. 2 passed; 1 failed");
        assert!(!cargo.passed);
        assert_eq!(cargo.failing.iter().collect::<Vec<_>>(), ["rules::zombie_waits"]);
        let pytest = parse("Tool error: Exit code: 1\nFAILED tests/test_game.py::test_zombie - AssertionError: 1 != 3");
        assert!(pytest.failing.contains("tests/test_game.py::test_zombie"));
        let go = parse("Tool error: Exit code: 1\n--- FAIL: TestZombie (0.00s)");
        assert!(go.failing.contains("TestZombie"));
        let jest = parse("Tool error: Exit code: 1\n  ✕ zombie waits (3 ms)");
        assert!(jest.failing.contains("zombie waits"));
        let broken = parse("Tool error: Exit code: 101\nerror[E0425]: cannot find function `act`");
        assert!(broken.broken());
        assert!(parse("Exit code: 0\ntest result: ok. 3 passed").passed);
        let noisy = parse("Tool error: Exit code: 101\ntest a ... FAILED\n\n---- a stdout ----\nthread 'a' panicked at tests/t.rs:5:9:\nassertion `left == right` failed\n  left: 1\n right: 3\nwarning: unused variable\nwarning: unused import\n   Compiling x\n");
        assert!(noisy.tail.contains("panicked at tests/t.rs:5:9") && noisy.tail.contains("right: 3") && !noisy.tail.contains("unused"), "{}", noisy.tail);
    }

    #[test]
    fn only_what_the_step_broke_counts() {
        let before = parse("Tool error: Exit code: 101\ntest old ... FAILED\ntest a ... ok");
        let same = parse("Tool error: Exit code: 101\ntest old ... FAILED");
        assert!(regressions(&before, &same).is_empty(), "it was failing already");
        let worse = parse("Tool error: Exit code: 101\ntest old ... FAILED\ntest a ... FAILED");
        assert_eq!(regressions(&before, &worse), ["a"]);
        let added = parse("Tool error: Exit code: 101\ntest old ... FAILED\ntest a ... ok\ntest new_rule ... FAILED");
        assert!(regressions(&before, &added).is_empty(), "a new test that fails was never passing");
        let broken = parse("Tool error: Exit code: 101\nerror: could not compile");
        assert_eq!(regressions(&before, &broken), [BROKEN]);
        assert!(regressions(&broken, &broken).is_empty(), "broken before: nothing to compare");
    }

    #[test]
    fn a_criterion_names_its_command_and_test_files_are_known_by_path() {
        assert_eq!(step_command("`cargo test zombie` passes").as_deref(), Some("cargo test zombie"));
        assert_eq!(step_command("the `Game` type exists and `cargo check` passes").as_deref(), Some("cargo check"));
        assert_eq!(step_command("cargo check passes"), None, "no backticks: nothing to run");
        for path in ["tests/rules.rs", "src/tests/x.rs", "tests\\a.rs", "test_game.py", "game_test.go", "game.test.js", "a.spec.ts"] {
            assert!(is_test_file(path), "{path}");
        }
        for path in ["src/lib.rs", "src/latest.rs", "contest.py"] {
            assert!(!is_test_file(path), "{path}");
        }
    }
}
