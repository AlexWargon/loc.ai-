//! Updating the installed loc.ai from a fresh build while it runs.
//!
//! Windows will not overwrite a running exe, but it will rename one: the
//! running file moves aside to a backup, the new build takes its place, and
//! the new process starts while this one closes. The model keeps running and
//! the new process picks it up.
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

/// Where `cargo build --release` puts the new build (see AGENTS.md).
pub fn build_path(root: &Path) -> PathBuf {
    root.join("build-cache").join("target").join("release").join("loc-ai.exe")
}
/// Time of a build that is newer than the running exe, if there is one.
pub fn newer_build(build: &Path, exe: &Path) -> Option<SystemTime> {
    let new = fs::metadata(build).ok()?;
    let current = fs::metadata(exe).ok()?.modified().ok()?;
    let built = new.modified().ok()?;
    (new.len() > 1_000_000 && built > current + Duration::from_secs(2)).then_some(built)
}
/// Moves the running exe aside and puts the build in its place. On failure
/// the old exe is put back.
pub fn replace(exe: &Path, build: &Path) -> Result<PathBuf, String> {
    let backup = exe.with_file_name("loc.ai.before-update.bak");
    let _ = fs::remove_file(&backup);
    fs::rename(exe, &backup).map_err(|e| format!("Не удалось освободить место для новой версии: {e}"))?;
    if let Err(e) = fs::copy(build, exe) {
        let _ = fs::remove_file(exe);
        let _ = fs::rename(&backup, exe);
        return Err(format!("Не удалось скопировать новую сборку: {e}"));
    }
    Ok(backup)
}
/// Installs the build and starts it; the caller closes this window.
pub fn install_and_restart(exe: &Path, build: &Path) -> Result<(), String> {
    replace(exe, build)?;
    std::process::Command::new(exe)
        .arg(RESTARTED)
        .current_dir(exe.parent().unwrap_or(Path::new(".")))
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Новая версия установлена, но не запустилась: {e}"))
}
/// Argument of a process started by an update: it waits for the old one
/// to let go of the data lock.
pub const RESTARTED: &str = "--updated";

#[cfg(test)]
mod tests {
    use super::*;
    fn dir() -> PathBuf {
        let d = std::env::temp_dir().join(format!("lcl-update-{}-{}", std::process::id(), crate::model::now()));
        fs::create_dir_all(&d).unwrap();
        d
    }
    #[test]
    fn only_a_later_real_build_is_offered_and_replace_keeps_a_backup() {
        let d = dir();
        let exe = d.join("loc.ai.exe");
        let build = d.join("loc-ai.exe");
        fs::write(&exe, vec![1u8; 2_000_000]).unwrap();
        fs::write(&build, vec![2u8; 2_000_000]).unwrap();
        let old = SystemTime::now() - Duration::from_secs(600);
        fs::File::options().write(true).open(&exe).unwrap().set_modified(old).unwrap();
        assert!(newer_build(&build, &exe).is_some());
        // Same time (as after an install, copy keeps it) or an older build: nothing.
        fs::File::options().write(true).open(&build).unwrap().set_modified(old).unwrap();
        assert!(newer_build(&build, &exe).is_none());
        fs::write(d.join("tiny.exe"), b"x").unwrap();
        assert!(newer_build(&d.join("tiny.exe"), &exe).is_none());
        let backup = replace(&exe, &build).unwrap();
        assert_eq!(fs::read(&exe).unwrap()[0], 2);
        assert_eq!(fs::read(&backup).unwrap()[0], 1);
        // A failed copy puts the old exe back.
        assert!(replace(&exe, &d.join("missing.exe")).is_err());
        assert_eq!(fs::read(&exe).unwrap()[0], 2);
        let _ = fs::remove_dir_all(d);
    }
}
