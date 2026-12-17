//! Snapshots of the project in git, taken before each agent task, so the
//! whole task can be undone: edits, created files and what its commands
//! changed. A snapshot is a commit of the working tree (untracked files
//! included, ignored ones not) made through a separate index file and kept
//! under `refs/locai/checkpoints/`. The branch, the index and the working
//! tree are not touched; `git log` does not show these commits.
use std::path::{Path, PathBuf};
use std::process::Command;

const REFS: &str = "refs/locai/checkpoints/";
/// Snapshots kept per repository; older refs are deleted.
const KEEP: usize = 30;

fn git(dir: &Path, args: &[&str], index: Option<&Path>) -> Result<Vec<u8>, String> {
    let mut command = Command::new("git");
    command
        .args(args)
        .current_dir(dir)
        .env("GIT_AUTHOR_NAME", "loc.ai")
        .env("GIT_AUTHOR_EMAIL", "loc.ai@localhost")
        .env("GIT_COMMITTER_NAME", "loc.ai")
        .env("GIT_COMMITTER_EMAIL", "loc.ai@localhost");
    if let Some(index) = index {
        command.env("GIT_INDEX_FILE", index);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // no console window
    }
    let out = command.output().map_err(|e| format!("git: {e}"))?;
    if out.status.success() {
        Ok(out.stdout)
    } else {
        Err(format!("git {}: {}", args.join(" "), String::from_utf8_lossy(&out.stderr).trim()))
    }
}
fn text(bytes: Vec<u8>) -> String {
    String::from_utf8_lossy(&bytes).trim().to_string()
}

/// Whether the project is inside a git work tree.
pub fn available(project: &Path) -> bool {
    git(project, &["rev-parse", "--is-inside-work-tree"], None).is_ok_and(|out| text(out) == "true")
}

/// The project folder's files as a tree object, through a throwaway index.
fn tree(project: &Path) -> Result<String, String> {
    let index = std::env::temp_dir().join(format!(
        "locai-index-{}-{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0)
    ));
    let result = git(project, &["add", "-A", "--", "."], Some(&index)).and_then(|_| git(project, &["write-tree"], Some(&index)));
    let _ = std::fs::remove_file(&index);
    result.map(text)
}

/// Takes a snapshot of the project folder; None when it is not in git.
pub fn create(project: &Path) -> Result<Option<String>, String> {
    let Some(commit) = snapshot(project, "loc.ai: project before an agent task")? else {
        return Ok(None);
    };
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let name = format!("{REFS}{stamp:015}-{}", &commit[..commit.len().min(8)]);
    git(project, &["update-ref", &name, &commit], None)?;
    prune(project);
    Ok(Some(commit))
}

/// A snapshot commit that no ref points to: for short-lived points inside
/// one task (a sub-agent step), so they never push the task snapshots out
/// of the `KEEP` kept ones. git keeps it until `gc` prunes it (weeks).
pub fn snapshot(project: &Path, message: &str) -> Result<Option<String>, String> {
    if !available(project) {
        return Ok(None);
    }
    let tree = tree(project)?;
    let head = git(project, &["rev-parse", "--verify", "-q", "HEAD"], None).ok().map(text);
    let mut args = vec!["commit-tree", tree.as_str(), "-m", message];
    if let Some(head) = &head {
        args.extend(["-p", head.as_str()]);
    }
    Ok(Some(text(git(project, &args, None)?)))
}

fn prune(project: &Path) {
    let Ok(out) = git(project, &["for-each-ref", "--format=%(refname)", REFS], None) else { return };
    let mut refs: Vec<String> = text(out).lines().map(str::to_string).collect();
    refs.sort();
    let extra = refs.len().saturating_sub(KEEP);
    for name in &refs[..extra] {
        let _ = git(project, &["update-ref", "-d", name], None);
    }
}

/// Files of the project folder that differ from the snapshot, relative to
/// the folder: (status, path) with status A (new since), M or D.
pub fn changes(project: &Path, commit: &str) -> Result<Vec<(char, String)>, String> {
    let now = tree(project)?;
    let out = git(project, &["diff-tree", "-r", "-z", "--name-status", "--no-renames", "--relative", commit, &now], None)?;
    let mut parts = out.split(|b| *b == 0).map(|p| String::from_utf8_lossy(p).to_string());
    let mut list = vec![];
    while let (Some(status), Some(path)) = (parts.next(), parts.next()) {
        if let Some(c) = status.chars().next() {
            list.push((c, path));
        }
    }
    Ok(list)
}

/// Puts the project folder back as it was in the snapshot. The state before
/// that is saved as a snapshot first, so the return can be undone. Returns
/// how many files changed and that snapshot.
pub fn restore(project: &Path, commit: &str) -> Result<(usize, Option<String>), String> {
    let list = changes(project, commit)?;
    if list.is_empty() {
        return Ok((0, None));
    }
    let backup = create(project)?;
    put_back(project, commit, &list)?;
    Ok((list.len(), backup))
}

/// Like `restore`, but the state left behind is kept only as an unreferenced
/// snapshot (returned), not as a task checkpoint: for undoing one failed
/// sub-agent step.
pub fn rollback(project: &Path, commit: &str) -> Result<(usize, Option<String>), String> {
    let list = changes(project, commit)?;
    if list.is_empty() {
        return Ok((0, None));
    }
    let backup = snapshot(project, "loc.ai: failed sub-agent step")?;
    put_back(project, commit, &list)?;
    Ok((list.len(), backup))
}

fn put_back(project: &Path, commit: &str, list: &[(char, String)]) -> Result<(), String> {
    for (status, path) in list {
        let file: PathBuf = project.join(path);
        if *status == 'A' {
            std::fs::remove_file(&file).map_err(|e| format!("{path}: {e}"))?;
        } else {
            let content = git(project, &["cat-file", "blob", &format!("{commit}:./{path}")], None)?;
            if let Some(parent) = file.parent() {
                std::fs::create_dir_all(parent).map_err(|e| format!("{path}: {e}"))?;
            }
            std::fs::write(&file, content).map_err(|e| format!("{path}: {e}"))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("locai-checkpoint-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("proj/src")).unwrap();
        git(&dir, &["init", "-q"], None).unwrap();
        std::fs::write(dir.join(".gitignore"), "target/\n").unwrap();
        std::fs::write(dir.join("outside.txt"), "outside\n").unwrap();
        std::fs::write(dir.join("proj/src/a.rs"), "fn a() {}\n").unwrap();
        std::fs::write(dir.join("proj/old.txt"), "old\n").unwrap();
        git(&dir, &["add", "-A"], None).unwrap();
        git(&dir, &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "-m", "start"], None).unwrap();
        dir
    }
    fn read(path: PathBuf) -> Option<String> {
        std::fs::read_to_string(path).ok()
    }

    #[test]
    fn a_task_is_undone_whole_and_the_undo_can_be_undone() {
        let dir = repo("restore");
        let project = dir.join("proj");
        // Work not yet committed is part of the snapshot.
        std::fs::write(project.join("draft.md"), "черновик\n").unwrap();
        let before = create(&project).unwrap().unwrap();
        let status = text(git(&dir, &["status", "--porcelain"], None).unwrap());
        // The task: an edit, a new file in a new folder, a deletion, a build
        // output (ignored) and a change outside the project folder.
        std::fs::write(project.join("src/a.rs"), "fn a() { changed }\n").unwrap();
        std::fs::create_dir_all(project.join("src/новое")).unwrap();
        std::fs::write(project.join("src/новое/b.rs"), "fn b() {}\n").unwrap();
        std::fs::remove_file(project.join("old.txt")).unwrap();
        std::fs::create_dir_all(project.join("target")).unwrap();
        std::fs::write(project.join("target/out"), "build\n").unwrap();
        std::fs::write(dir.join("outside.txt"), "changed outside\n").unwrap();
        assert_eq!(changes(&project, &before).unwrap().len(), 3);
        let (count, backup) = restore(&project, &before).unwrap();
        assert_eq!(count, 3);
        assert_eq!(read(project.join("src/a.rs")).unwrap(), "fn a() {}\n");
        assert!(!project.join("src/новое/b.rs").exists());
        assert_eq!(read(project.join("old.txt")).unwrap(), "old\n");
        assert_eq!(read(project.join("draft.md")).unwrap(), "черновик\n");
        assert!(project.join("target/out").exists(), "ignored files stay");
        assert_eq!(read(dir.join("outside.txt")).unwrap(), "changed outside\n", "only the project folder");
        // The branch and the index are untouched; the snapshots are refs.
        assert_eq!(text(git(&dir, &["log", "--oneline"], None).unwrap()).lines().count(), 1);
        let inside = |s: String| s.lines().filter(|l| !l.contains("outside.txt")).collect::<Vec<_>>().join("\n");
        assert_eq!(inside(text(git(&dir, &["status", "--porcelain"], None).unwrap())), inside(status));
        // Undoing the return brings the task's work back.
        restore(&project, &backup.unwrap()).unwrap();
        assert_eq!(read(project.join("src/a.rs")).unwrap(), "fn a() { changed }\n");
        assert_eq!(read(project.join("src/новое/b.rs")).unwrap(), "fn b() {}\n");
        assert!(!project.join("old.txt").exists());
        assert_eq!(restore(&project, &before).unwrap().0, 3);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_step_snapshot_has_no_ref_and_rolls_back_without_one() {
        let dir = repo("step");
        let project = dir.join("proj");
        let refs = || text(git(&dir, &["for-each-ref", "--format=%(refname)", REFS], None).unwrap());
        let step = snapshot(&project, "step").unwrap().unwrap();
        std::fs::write(project.join("src/a.rs"), "fn a() { broken\n").unwrap();
        std::fs::write(project.join("new.rs"), "x").unwrap();
        let (count, backup) = rollback(&project, &step).unwrap();
        assert_eq!(count, 2);
        assert_eq!(read(project.join("src/a.rs")).unwrap(), "fn a() {}\n");
        assert!(!project.join("new.rs").exists());
        assert!(refs().is_empty(), "step snapshots never become task checkpoints");
        // The failed attempt is still reachable through the returned snapshot.
        rollback(&project, &backup.unwrap()).unwrap();
        assert!(project.join("new.rs").exists());
        assert_eq!(rollback(&project, &step).unwrap().0, 2);
        assert_eq!(rollback(&project, &step).unwrap(), (0, None));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn no_git_means_no_snapshot_and_old_snapshots_are_pruned() {
        let plain = std::env::temp_dir().join(format!("locai-nogit-{}", std::process::id()));
        std::fs::create_dir_all(&plain).unwrap();
        // The temp folder may itself sit inside a repository on some machines.
        if !available(&plain) {
            assert_eq!(create(&plain).unwrap(), None);
        }
        let _ = std::fs::remove_dir_all(plain);
        let dir = repo("prune");
        for n in 0..KEEP + 3 {
            std::fs::write(dir.join("proj/n.txt"), n.to_string()).unwrap();
            create(&dir.join("proj")).unwrap().unwrap();
        }
        let refs = text(git(&dir, &["for-each-ref", "--format=%(refname)", REFS], None).unwrap());
        assert_eq!(refs.lines().count(), KEEP);
        let _ = std::fs::remove_dir_all(dir);
    }
}
