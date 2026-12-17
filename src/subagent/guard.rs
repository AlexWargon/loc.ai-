//! Guards against a worker going round in circles. They act in Rust: a
//! blocked call is never executed, and a stagnating worker is stopped.
use serde_json::Value;
use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
};

/// Same call this many times in a row: blocked.
pub const REPEATS: usize = 3;
/// …or this many times in a row when the last one failed.
pub const FAILED_REPEATS: usize = 2;
/// Same call this many times in one worker, in any order (A/B/A/B loops).
pub const TOTAL_REPEATS: usize = 4;
/// Compiler errors unchanged after this many edits in a row: stop.
pub const STAGNANT_EDITS: usize = 3;

fn is_path_key(key: &str) -> bool {
    key == "path" || key.ends_with("_path") || key == "file"
}

/// The same call however the model spells it: keys sorted (serde_json's
/// map is ordered), runs of whitespace collapsed, paths in one form.
pub fn normalize(value: &Value, key: &str) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.iter()
                .filter(|(_, v)| !v.is_null())
                .map(|(k, v)| (k.clone(), normalize(v, k)))
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(|v| normalize(v, key)).collect()),
        Value::String(text) if is_path_key(key) => {
            let path = text.trim().replace('\\', "/").to_lowercase();
            let path = path.trim_start_matches("./").trim_end_matches('/');
            Value::String(if path.is_empty() { ".".into() } else { path.into() })
        }
        Value::String(text) => Value::String(text.split_whitespace().collect::<Vec<_>>().join(" ")),
        other => other.clone(),
    }
}

/// Hash of a normalized call: the tool and its arguments.
pub fn call_key(tool: &str, args: &Value) -> u64 {
    let mut h = DefaultHasher::new();
    tool.hash(&mut h);
    normalize(args, "").to_string().hash(&mut h);
    h.finish()
}

#[derive(Debug, PartialEq)]
pub enum Verdict {
    Allow,
    /// Not executed; the text goes back to the model as the tool result.
    Block(String),
}

#[derive(Default)]
pub struct LoopGuard {
    last: Option<u64>,
    streak: usize,
    last_failed: bool,
    seen: HashMap<u64, usize>,
    /// Calls blocked so far in this worker.
    pub blocked: usize,
}

impl LoopGuard {
    /// Before a call runs: whether it may.
    pub fn check(&mut self, tool: &str, args: &Value) -> Verdict {
        let key = call_key(tool, args);
        let streak = if self.last == Some(key) { self.streak + 1 } else { 1 };
        let total = self.seen.get(&key).copied().unwrap_or(0) + 1;
        let why = if self.last == Some(key) && self.last_failed && streak >= FAILED_REPEATS {
            Some(format!("it failed last time and would fail the same way ({streak} times in a row)"))
        } else if streak >= REPEATS {
            Some(format!("it is the same call {streak} times in a row and its result will not change"))
        } else if total >= TOTAL_REPEATS {
            Some(format!("you have made this exact call {total} times in this step"))
        } else {
            None
        };
        match why {
            Some(why) => {
                self.blocked += 1;
                Verdict::Block(format!(
                    "Blocked by loc.ai: repeating {tool} with the same arguments is not allowed: {why}. Change your approach (other lines, another search, a different fix), or call finish_step with status \"blocked\" or \"failed\" and say what stops you."
                ))
            }
            None => Verdict::Allow,
        }
    }
    /// After a call ran. A successful change of the project makes earlier
    /// reads worth repeating, so the counts start again.
    pub fn record(&mut self, tool: &str, args: &Value, failed: bool, changed_project: bool) {
        let key = call_key(tool, args);
        if changed_project && !failed {
            self.seen.clear();
            self.last = None;
            self.streak = 0;
            self.last_failed = false;
            return;
        }
        self.streak = if self.last == Some(key) { self.streak + 1 } else { 1 };
        self.last = Some(key);
        self.last_failed = failed;
        *self.seen.entry(key).or_default() += 1;
    }
}

/// The compiler errors of a check result, in a form that ignores where the
/// lines moved: `file: error[E0308]: message`.
pub fn error_lines(check: &str) -> Vec<String> {
    let mut errors: Vec<String> = check
        .lines()
        .map(str::trim)
        .filter_map(|line| {
            let at = line.find(": error")?;
            let file = line[..at].trim_end_matches(|c: char| c.is_ascii_digit() || c == ':');
            Some(format!("{file}{}", &line[at..]))
        })
        .collect();
    errors.sort();
    errors.dedup();
    errors
}

/// Stops a worker whose edits no longer change the compiler's errors.
#[derive(Default)]
pub struct Stagnation {
    last: Option<u64>,
    same: usize,
}
impl Stagnation {
    /// Records the check after an edit. True when the same (non-empty)
    /// errors came back after `STAGNANT_EDITS` edits in a row.
    pub fn record(&mut self, check: &str) -> bool {
        let errors = error_lines(check);
        if errors.is_empty() {
            *self = Self::default();
            return false;
        }
        let mut h = DefaultHasher::new();
        errors.hash(&mut h);
        let key = h.finish();
        self.same = if self.last == Some(key) { self.same + 1 } else { 1 };
        self.last = Some(key);
        self.same >= STAGNANT_EDITS
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn spelling_does_not_hide_a_repeated_call() {
        let a = json!({"path":".\\src\\Main.rs","start_line":1});
        let b = json!({"start_line":1,"path":"src/main.rs","end_line":null});
        assert_eq!(call_key("read_file", &a), call_key("read_file", &b));
        assert_eq!(call_key("search_files", &json!({"query":"fn  run"})), call_key("search_files", &json!({"query":" fn run "})));
        assert_ne!(call_key("read_file", &a), call_key("file_outline", &a));
        assert_ne!(call_key("read_file", &a), call_key("read_file", &json!({"path":"src/main.rs","start_line":2})));
    }

    #[test]
    fn the_third_identical_call_in_a_row_is_blocked() {
        let mut guard = LoopGuard::default();
        let args = json!({"path":"src/a.rs"});
        for _ in 0..2 {
            assert_eq!(guard.check("read_file", &args), Verdict::Allow);
            guard.record("read_file", &args, false, false);
        }
        let Verdict::Block(text) = guard.check("read_file", &args) else { panic!("not blocked") };
        assert!(text.contains("3 times in a row") && text.contains("finish_step"));
        assert_eq!(guard.blocked, 1);
        // Something else in between: allowed again.
        guard.record("search_files", &json!({"query":"x"}), false, false);
        assert_eq!(guard.check("read_file", &args), Verdict::Allow);
    }

    #[test]
    fn a_failed_call_may_not_be_repeated_at_once() {
        let mut guard = LoopGuard::default();
        let edit = json!({"path":"a.rs","old_text":"x","new_text":"y"});
        assert_eq!(guard.check("edit_file", &edit), Verdict::Allow);
        guard.record("edit_file", &edit, true, false);
        assert!(matches!(guard.check("edit_file", &edit), Verdict::Block(t) if t.contains("failed last time")));
    }

    #[test]
    fn ping_pong_is_caught_and_a_real_change_resets_the_counts() {
        let mut guard = LoopGuard::default();
        let (a, b) = (json!({"path":"a.rs"}), json!({"path":"b.rs"}));
        for _ in 0..3 {
            for args in [&a, &b] {
                assert_eq!(guard.check("read_file", args), Verdict::Allow);
                guard.record("read_file", args, false, false);
            }
        }
        assert!(matches!(guard.check("read_file", &a), Verdict::Block(t) if t.contains("4 times in this step")));
        guard.record("edit_file", &json!({"path":"a.rs"}), false, true);
        assert_eq!(guard.check("read_file", &a), Verdict::Allow);
    }

    #[test]
    fn unchanged_compiler_errors_after_three_edits_mean_stagnation() {
        let mut s = Stagnation::default();
        let first = "1 errors, 0 warnings.\nsrc/a.rs:10:5: error[E0308]: mismatched types";
        // The same error after the edit moved the line: still the same.
        let moved = "1 errors, 0 warnings.\nsrc/a.rs:12:9: error[E0308]: mismatched types";
        assert!(!s.record(first));
        assert!(!s.record(moved));
        assert!(s.record(first));
        let mut s = Stagnation::default();
        assert!(!s.record(first));
        assert!(!s.record("src/a.rs:3:1: error[E0425]: cannot find value `x`"));
        assert!(!s.record("OK: compiles, 0 warnings."), "a passing check resets");
        assert!(!s.record(first));
        assert_eq!(error_lines(moved), vec!["src/a.rs: error[E0308]: mismatched types"]);
    }
}
