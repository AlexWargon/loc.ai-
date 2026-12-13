//! Stamps the build with the git commit it was made from, so an update can
//! tell a committed version (kept for good) from a work-in-progress one, and
//! puts the app icon (assets/app.ico) into the exe for Explorer and the
//! taskbar. No resource compiler is needed: the icon is written as a .res
//! file, which the MSVC linker takes as it is.
use std::process::Command;

fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}
fn main() {
    // Re-stamp when the commit, the index or any source changes.
    for path in [".git/HEAD", ".git/index", "src", "Cargo.toml", "assets/app.ico"] {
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
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        match icon_resource() {
            Ok(path) => println!("cargo:rustc-link-arg-bins={}", path.display()),
            Err(error) => println!("cargo:warning=app icon not embedded: {error}"),
        }
    }
}

/// Writes `app.res` in OUT_DIR: every image of assets/app.ico as an RT_ICON
/// and one RT_GROUP_ICON (id 1) that lists them, as Windows expects.
fn icon_resource() -> Result<std::path::PathBuf, String> {
    let ico = std::fs::read("assets/app.ico").map_err(|e| format!("assets/app.ico: {e}"))?;
    let u16_at = |i: usize| -> Result<u16, String> { ico.get(i..i + 2).map(|b| u16::from_le_bytes([b[0], b[1]])).ok_or("assets/app.ico is cut short".into()) };
    let u32_at = |i: usize| -> Result<u32, String> { ico.get(i..i + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).ok_or("assets/app.ico is cut short".into()) };
    if u16_at(0)? != 0 || u16_at(2)? != 1 {
        return Err("assets/app.ico is not an icon file".into());
    }
    let count = u16_at(4)?;
    let mut res = vec![];
    entry(&mut res, 0, 0, 0, &[]); // the empty entry every .res starts with
    let mut group = vec![0, 0, 1, 0];
    group.extend(count.to_le_bytes());
    for n in 0..count as usize {
        let at = 6 + 16 * n;
        let size = u32_at(at + 8)? as usize;
        let offset = u32_at(at + 12)? as usize;
        let image = ico.get(offset..offset + size).ok_or("assets/app.ico is cut short")?;
        let id = n as u16 + 1;
        entry(&mut res, 3, id, 0x1010, image);
        group.extend(&ico[at..at + 8]); // width, height, colours, reserved, planes, bit count
        group.extend((size as u32).to_le_bytes());
        group.extend(id.to_le_bytes());
    }
    entry(&mut res, 14, 1, 0x1030, &group);
    let path = std::path::PathBuf::from(std::env::var("OUT_DIR").map_err(|e| e.to_string())?).join("app.res");
    std::fs::write(&path, res).map_err(|e| e.to_string())?;
    Ok(path)
}

/// One .res entry with a numeric type and name, padded to four bytes.
fn entry(res: &mut Vec<u8>, kind: u16, name: u16, flags: u16, data: &[u8]) {
    res.extend((data.len() as u32).to_le_bytes());
    res.extend(32u32.to_le_bytes());
    for id in [kind, name] {
        res.extend(0xFFFFu16.to_le_bytes());
        res.extend(id.to_le_bytes());
    }
    res.extend(0u32.to_le_bytes()); // data version
    res.extend(flags.to_le_bytes());
    res.extend(0u16.to_le_bytes()); // language: neutral
    res.extend(0u32.to_le_bytes()); // version
    res.extend(0u32.to_le_bytes()); // characteristics
    res.extend(data);
    while res.len() % 4 != 0 {
        res.push(0);
    }
}
