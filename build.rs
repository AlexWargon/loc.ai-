//! Stamps the build with the git commit it was made from, so an update can
//! tell a committed version (kept for good) from a work-in-progress one.
use std::process::Command;

fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}
fn main() {
    // Re-stamp when the commit, the index or any source changes.
    for path in [".git/HEAD", ".git/index", "src", "Cargo.toml"] {
        println!("cargo:rerun-if-changed={path}");
    }
    let commit = git(&["rev-parse", "--short=8", "HEAD"]);
    let dirty = git(&["status", "--porcelain", "--", "src", "Cargo.toml", "build.rs"]).is_none_or(|s| !s.is_empty());
    let stamp = match commit {
        Some(c) if !dirty => c,
        Some(c) => format!("{c}-dirty"),
        None => "unknown".into(),
    };
    println!("cargo:rustc-env=LOCAI_COMMIT={stamp}");
}
