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

/// Where `cargo build --release` puts the new build: the shared cache
/// (desktop-src\.cargo\config.toml), or desktop-src\target from an older
/// setup. The newer of the two wins.
pub fn build_path(root: &Path) -> PathBuf {
    let cache = root.join("build-cache").join("target").join("release").join("loc-ai.exe");
    let local = root.join("desktop-src").join("target").join("release").join("loc-ai.exe");
    let time = |p: &Path| fs::metadata(p).and_then(|m| m.modified()).ok();
    if time(&local) > time(&cache) { local } else { cache }
}
/// Time of a build that is newer than the running exe, if there is one.
pub fn newer_build(build: &Path, exe: &Path) -> Option<SystemTime> {
    let new = fs::metadata(build).ok()?;
    let current = fs::metadata(exe).ok()?.modified().ok()?;
    let built = new.modified().ok()?;
    (new.len() > 1_000_000 && built > current + Duration::from_secs(2)).then_some(built)
}
/// Work-in-progress versions kept; committed ones are never removed.
pub const KEEP: usize = 30;
/// Commit this exe was built from ("1a2b3c4d"), or with "-dirty" when the
/// sources had uncommitted changes (see build.rs).
pub const COMMIT: &str = env!("LOCAI_COMMIT");
/// A clean commit stamp: the version can be rebuilt and is kept for good.
fn committed(stamp: &str) -> bool {
    stamp.len() == 8 && stamp.chars().all(|c| c.is_ascii_hexdigit())
}
/// Whether an archived file name carries a commit (and so is kept).
fn keeps(name: &str) -> bool {
    let stem = name.trim_start_matches("loc.ai-").trim_end_matches(".exe");
    let stem = stem.split('~').next().unwrap_or(stem);
    stem.rsplit('-').next().is_some_and(committed)
}
pub fn versions_dir(exe: &Path) -> PathBuf {
    exe.with_file_name("versions")
}
/// "loc.ai-2026-12-12_00-20.exe" from when that version was built; a
/// committed one also carries its commit: "loc.ai-2026-12-12_00-20-1a2b3c4d.exe".
fn archive_name(dir: &Path, built: SystemTime, commit: &str) -> PathBuf {
    let ms = built.duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
    let stamp = crate::clock::local(ms)
        .map(|t| format!("{:04}-{:02}-{:02}_{:02}-{:02}", t.year, t.month, t.day, t.hour, t.minute))
        .unwrap_or_else(|| ms.to_string());
    let tag = if committed(commit) { format!("{stamp}-{commit}") } else { stamp };
    let mut path = dir.join(format!("loc.ai-{tag}.exe"));
    let mut n = 2;
    while path.exists() {
        path = dir.join(format!("loc.ai-{tag}~{n}.exe"));
        n += 1;
    }
    path
}
/// Drops the oldest archived versions beyond `KEEP`.
fn prune(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    let mut old: Vec<(SystemTime, PathBuf)> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("loc.ai-") && n.ends_with(".exe") && !keeps(n)))
        .filter_map(|p| Some((fs::metadata(&p).ok()?.modified().ok()?, p)))
        .collect();
    old.sort();
    for (_, path) in old.iter().take(old.len().saturating_sub(KEEP)) {
        let _ = fs::remove_file(path);
    }
}
/// Moves the running exe into `versions\` (named by its build time) and
/// puts the build in its place. On failure the old exe is put back.
/// Returns where the old version went.
pub fn replace(exe: &Path, build: &Path, commit: &str) -> Result<PathBuf, String> {
    let dir = versions_dir(exe);
    fs::create_dir_all(&dir).map_err(|e| format!("Не удалось создать папку для старых версий: {e}"))?;
    let built = fs::metadata(exe).and_then(|m| m.modified()).unwrap_or_else(|_| SystemTime::now());
    let backup = archive_name(&dir, built, commit);
    fs::rename(exe, &backup).map_err(|e| format!("Не удалось освободить место для новой версии: {e}"))?;
    if let Err(e) = fs::copy(build, exe) {
        let _ = fs::remove_file(exe);
        let _ = fs::rename(&backup, exe);
        return Err(format!("Не удалось скопировать новую сборку: {e}"));
    }
    prune(&dir);
    Ok(backup)
}
/// Installs the build and starts it; the caller closes this window.
pub fn install_and_restart(exe: &Path, build: &Path) -> Result<(), String> {
    replace(exe, build, COMMIT)?;
    std::process::Command::new(exe)
        .arg(RESTARTED)
        .current_dir(exe.parent().unwrap_or(Path::new(".")))
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Новая версия установлена, но не запустилась: {e}"))
}
/// Installs the build and starts it in text mode or not, waiting for this
/// process to let go of the lock; the caller then quits.
pub fn install_and_relaunch(exe: &Path, build: &Path, text_mode: bool) -> Result<(), String> {
    replace(exe, build, COMMIT)?;
    relaunch_command(exe, text_mode)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Новая версия установлена, но не запустилась: {e}"))
}
/// Argument of a process started by an update: it waits for the old one
/// to let go of the data lock.
pub const RESTARTED: &str = "--updated";

/// The window and text mode hand over to each other: this exe again, in
/// text mode or not, waiting for this process to let go of the data lock.
fn relaunch_command(exe: &Path, text_mode: bool) -> std::process::Command {
    let mut command = std::process::Command::new(exe);
    command.arg(RESTARTED).env_remove("LOCAI_TUI").current_dir(exe.parent().unwrap_or(Path::new(".")));
    if text_mode {
        command.arg("--tui");
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Text mode in a console of its own, the window in none (it would
        // keep the closing text mode's console open in a debug build).
        const CREATE_NEW_CONSOLE: u32 = 0x10;
        const DETACHED_PROCESS: u32 = 0x8;
        command.creation_flags(if text_mode { CREATE_NEW_CONSOLE } else { DETACHED_PROCESS });
    }
    command
}
/// Starts the other interface; the caller then closes this one, keeping
/// the model loaded.
pub fn relaunch(text_mode: bool) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    relaunch_command(&exe, text_mode)
        .spawn()
        .map(|_| ())
        .map_err(|e| crate::lformat!("Не удалось запустить loc.ai заново: {}", "Could not start loc.ai again: {}", e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_and_text_mode_start_each_other_waiting_for_the_lock() {
        let exe = Path::new("C:/Strata2/desktop/loc.ai.exe");
        let args = |text_mode| relaunch_command(exe, text_mode).get_args().map(|a| a.to_string_lossy().into_owned()).collect::<Vec<_>>();
        assert_eq!(args(true), [RESTARTED, "--tui"]);
        assert_eq!(args(false), [RESTARTED]);
        let command = relaunch_command(exe, false);
        assert!(command.get_envs().any(|(k, v)| k == "LOCAI_TUI" && v.is_none()), "LOCAI_TUI=1 does not send the window back to text mode");
        assert_eq!(command.get_current_dir(), Some(Path::new("C:/Strata2/desktop")));
    }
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
        let backup = replace(&exe, &build, "1a2b3c4d-dirty").unwrap();
        assert_eq!(fs::read(&exe).unwrap()[0], 2);
        assert_eq!(fs::read(&backup).unwrap()[0], 1);
        assert_eq!(backup.parent().unwrap(), d.join("versions"));
        let name = backup.file_name().unwrap().to_str().unwrap().to_string();
        assert!(name.starts_with("loc.ai-") && name.ends_with(".exe") && name.len() == "loc.ai-2026-12-12_00-20.exe".len(), "{name}");
        // A failed copy puts the old exe back.
        assert!(replace(&exe, &d.join("missing.exe"), "x-dirty").is_err());
        assert_eq!(fs::read(&exe).unwrap()[0], 2);
        // Every update keeps one more version, up to KEEP; names never clash.
        for _ in 0..KEEP + 3 {
            replace(&exe, &build, "1a2b3c4d-dirty").unwrap();
        }
        assert_eq!(fs::read_dir(d.join("versions")).unwrap().count(), KEEP);
        // Committed versions carry the commit and outlive any number of others.
        let kept = replace(&exe, &build, "0badc0de").unwrap();
        assert!(kept.file_name().unwrap().to_str().unwrap().ends_with("-0badc0de.exe"), "{kept:?}");
        for _ in 0..KEEP + 3 {
            replace(&exe, &build, "unknown").unwrap();
        }
        assert!(kept.exists());
        assert_eq!(fs::read_dir(d.join("versions")).unwrap().count(), KEEP + 1);
        assert!(keeps("loc.ai-2026-12-12_00-20-0badc0de~2.exe") && !keeps("loc.ai-2026-12-12_00-20.exe") && !keeps("loc.ai-2026-12-12_00-20~3.exe"));
        let _ = fs::remove_dir_all(d);
    }
}
