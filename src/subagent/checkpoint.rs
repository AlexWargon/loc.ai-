//! Step checkpoints. Built on the task snapshots of `crate::checkpoint`
//! rather than `git stash create`: a stash leaves untracked files out, and
//! a new file is exactly what a failed step tends to leave behind. The
//! snapshot is a commit of the working tree made through a throwaway index,
//! so the branch, the index and the files stay as they are; a step's
//! snapshot gets no ref, so it never pushes the user's task checkpoints out.
use std::path::Path;

/// A snapshot of the project before a step; None outside git (the step
/// then runs without a way back, which the log says).
pub fn take(project: &Path) -> Result<Option<String>, String> {
    crate::checkpoint::snapshot(project, "loc.ai: before a sub-agent step")
}

/// Puts the project back as it was before the step. The failed attempt
/// stays reachable as an unreferenced snapshot until git's gc.
pub fn rollback(project: &Path, commit: &str) -> Result<usize, String> {
    crate::checkpoint::rollback(project, commit).map(|(count, _)| count)
}
