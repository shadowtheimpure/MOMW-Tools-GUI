//! Recognising OpenMW, and forks of it, from file names alone.
//!
//! Forks may rename the program (for example `openmw_vr.exe`, `tes3mp.exe`),
//! so a folder counts as an engine if it has a likely program plus OpenMW's
//! own data next to it. Nothing here runs or opens a file.

use super::archive_rules::{normalize_entry_path, symlink_target_is_safe, EntryKind, RawEntry};
use super::archive_rules::{MAX_ENTRIES, MAX_TOTAL_BYTES};
use super::platform::{Arch, Os, Platform};

pub const OPENMW_DOWNLOADS: &str = "https://openmw.org/downloads/";

/// Programs that ship with OpenMW but aren't the game.
const NOT_THE_GAME: [&str; 13] = [
    "openmw-launcher",
    "openmw-cs",
    "openmw-wizard",
    "openmw-iniimporter",
    "openmw-essimporter",
    "openmw-navmeshtool",
    "openmw-bulletobjecttool",
    "openmw-validator",
    "bsatool",
    "esmtool",
    "niftest",
    "tes3mp-server",
    "tes3mp-browser",
];

pub fn exe_name(base: &str, os: Os) -> String {
    if os == Os::Windows {
        format!("{base}.exe")
    } else {
        base.into()
    }
}

/// Programs in one folder that could be the game, best guess first.
pub fn game_programs(names: &[String], os: Os) -> Vec<String> {
    let mut likely = vec![];
    let mut other = vec![];
    for n in names {
        let lower = n.to_lowercase();
        let stem = match os {
            Os::Windows => match lower.strip_suffix(".exe") {
                Some(s) => s.to_string(),
                None => continue,
            },
            // Unix programs have no ending, or name the CPU.
            _ => {
                let s = lower.strip_suffix(".x86_64").or(lower.strip_suffix(".aarch64")).unwrap_or(&lower);
                if s.contains('.') {
                    continue;
                }
                s.to_string()
            }
        };
        let uninstaller = stem.starts_with("unins") || stem.starts_with("vc_redist");
        if NOT_THE_GAME.contains(&stem.as_str()) || uninstaller {
            continue;
        }
        if stem.contains("openmw") || stem.contains("tes3mp") {
            likely.push(n.clone());
        } else if os == Os::Windows {
            other.push(n.clone());
        }
    }
    let mut out = if likely.is_empty() { other } else { likely };
    let exact = exe_name("openmw", os);
    out.sort_by_key(|n| (n.to_lowercase() != exact, n.to_lowercase()));
    out
}

/// Does a folder with these files look like an engine?
pub fn looks_like_engine(programs: &[String], has_resources: bool, has_cfg: bool, os: Os) -> bool {
    let Some(first) = programs.first() else { return false };
    let lower = first.to_lowercase();
    if lower.contains("openmw") || lower.contains("tes3mp") {
        // A Linux package keeps its data elsewhere, so the name is enough.
        has_resources || has_cfg || (os == Os::Linux && lower == "openmw")
    } else {
        has_resources && has_cfg
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EngineArchive {
    /// Folder inside the archive to extract ("" or ending in `/`).
    pub root_prefix: String,
    pub total_bytes: u64,
    pub file_count: usize,
}

/// Find the engine in an archive, or explain why it can't be used.
pub fn inspect_engine_archive(entries: &[RawEntry], os: Os) -> Result<EngineArchive, String> {
    if entries.is_empty() {
        return Err("The archive is empty.".into());
    }
    let mut files: Vec<(String, u64)> = vec![];
    for e in entries {
        let path = normalize_entry_path(&e.path).map_err(|why| {
            format!("The archive has an unsafe file path ({why}), so it won't be extracted.")
        })?;
        let Some(path) = path else { continue };
        match &e.kind {
            EntryKind::Symlink { target } if !symlink_target_is_safe(&path, target) => {
                return Err(format!(
                    "The archive has a link that leads outside it ({path}), so it won't be extracted."
                ));
            }
            EntryKind::File | EntryKind::Symlink { .. } => files.push((path, e.size)),
            _ => {}
        }
    }
    let total = files.iter().fold(0u64, |a, f| a.saturating_add(f.1));
    if entries.len() > MAX_ENTRIES || total > MAX_TOTAL_BYTES {
        return Err("The archive is far larger than OpenMW should be, so it won't be extracted.".into());
    }

    match find_root(&files, os).as_slice() {
        [root] => {
            let inside = files.iter().filter(|f| f.0.starts_with(root.as_str()));
            let (count, bytes) = inside.fold((0, 0u64), |(c, b), f| (c + 1, b.saturating_add(f.1)));
            Ok(EngineArchive { root_prefix: root.clone(), total_bytes: bytes, file_count: count })
        }
        [] => {
            let other = [Os::Windows, Os::MacOs, Os::Linux]
                .into_iter()
                .find(|o| *o != os && !find_root(&files, *o).is_empty());
            Err(match other {
                Some(o) => format!("This is a {o} version of OpenMW. You need the {os} version."),
                None if files.iter().any(|f| f.0.ends_with("CMakeLists.txt")) => {
                    "This is OpenMW's source code, not a version you can play. Download a build for your system."
                        .into()
                }
                None if files.iter().any(|f| f.0.ends_with(".zip") || f.0.ends_with(".tar.gz")) => {
                    "OpenMW wasn't found, but there is another archive inside. Extract this file yourself, then select the one inside.".into()
                }
                None => "OpenMW wasn't found in this archive.".into(),
            })
        }
        _ => Err(
            "This archive holds more than one copy of OpenMW. Extract it yourself, then select one folder."
                .into(),
        ),
    }
}

/// Shallowest folders that look like an engine, as prefixes.
fn find_root(files: &[(String, u64)], os: Os) -> Vec<String> {
    use std::collections::BTreeMap;
    let mut dirs: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for (path, _) in files {
        let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
        if dir.matches('/').count() <= 4 {
            dirs.entry(dir).or_default().push(name.to_string());
        }
    }
    let mut found: Vec<(usize, String)> = vec![];
    for (dir, names) in &dirs {
        // On macOS the program is in X.app/Contents/MacOS.
        let (data_dir, root) = match dir.strip_suffix(".app/Contents/MacOS") {
            Some(app) => {
                let parent = app.rsplit_once('/').map(|(p, _)| format!("{p}/")).unwrap_or_default();
                (format!("{app}.app/Contents/Resources/"), parent)
            }
            None if os == Os::MacOs => continue,
            None if dir.is_empty() => (String::new(), String::new()),
            None => (format!("{dir}/"), format!("{dir}/")),
        };
        let resources = format!("{data_dir}resources/");
        let has_resources = files.iter().any(|f| f.0.starts_with(&resources));
        let cfg = format!("{data_dir}openmw.cfg");
        let has_cfg = files.iter().any(|f| f.0 == cfg);
        // An archive must bring its own data, unlike an installed package.
        if has_resources && looks_like_engine(&game_programs(names, os), has_resources, has_cfg, os) {
            found.push((root.matches('/').count(), root));
        }
    }
    let Some(min) = found.iter().map(|f| f.0).min() else { return vec![] };
    found.into_iter().filter(|f| f.0 == min).map(|f| f.1).collect()
}

/// Explain a file the app can't extract, from its name.
pub fn unsupported_file_help(file_name: &str) -> Option<&'static str> {
    let n = file_name.to_lowercase();
    Some(if n.ends_with(".exe") || n.ends_with(".msi") {
        "The app can't open this kind of installer. Run it yourself, then use \"Select folder\" to choose where it installed OpenMW."
    } else if n.ends_with(".dmg") {
        "A .dmg file can only be used for a Standard list on macOS. Open it, drag OpenMW to your Applications folder, then use \"Select folder\"."
    } else if n.ends_with(".7z") || n.ends_with(".rar") || n.ends_with(".xz") {
        "This app can't open this kind of archive. Extract it yourself, then use \"Select folder\"."
    } else if n.ends_with(".flatpakref") || n.ends_with(".appimage") {
        "Flatpak and AppImage versions aren't supported, because the mod list tools can't use them."
    } else {
        return None;
    })
}

/// Download directions for one platform. File names follow OpenMW 0.51.0.
pub fn download_steps(p: &Platform) -> Vec<String> {
    let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect();
    match p.os {
        Os::Windows => s(&[
            "On the download page, choose the latest release, then \"Download from GitHub\".",
            "Scroll to the list of files and download the one ending in \"Windows-x64.exe\".",
            "Come back here and use \"Select downloaded file\" to choose it. You don't need to run it: the app unpacks OpenMW from it.",
            "You can choose a .zip the same way, such as a development build or a fork.",
            "If you have already installed OpenMW, use \"Select folder\" instead.",
        ]),
        Os::MacOs => vec![
            "On the download page, choose the latest release, then \"Download from GitHub\".".into(),
            format!(
                "Scroll to the list of files and download the one ending in \"macOS-{}.dmg\".",
                if p.arch == Arch::Arm64 { "arm64" } else { "x86_64" }
            ),
            "Come back here and use \"Select downloaded file\" to choose it. You don't need to open it: the app copies OpenMW out of it.".into(),
            "You can choose a .zip the same way, such as a development build or a fork.".into(),
            "If you have already installed OpenMW, use \"Select folder\" instead.".into(),
        ],
        Os::Linux => s(&[
            "On the download page, choose the latest release, then \"Download from GitHub\".",
            "Scroll to the list of files and download the one ending in \"Linux-64Bit.tar.gz\" (not the one with \"debug\").",
            "Come back here and use \"Select downloaded file\" to choose it. You don't need to extract it.",
            "Don't use the Flatpak version. The mod list tools don't support it.",
        ]),
    }
}

/// Whether a file name looks like the official OpenMW download for this
/// system, as named on its GitHub releases (0.51.0).
pub fn is_openmw_download(name: &str, p: &Platform) -> bool {
    let mut n = name.to_lowercase();
    // A file downloaded twice is named like "OpenMW-0.51.0-win64 (1).exe".
    if let Some(open) = n.rfind(" (") {
        let rest = &n[open + 2..];
        if let Some(close) = rest.find(')') {
            if close > 0 && rest[..close].chars().all(|c| c.is_ascii_digit()) {
                n = format!("{}{}", &n[..open], &rest[close + 1..]);
            }
        }
    }
    if !n.starts_with("openmw") || n.contains("debug") {
        return false;
    }
    match p.os {
        Os::Windows => n.ends_with("windows-x64.exe") || n.ends_with("win64.exe"),
        Os::Linux => n.ends_with("linux-64bit.tar.gz"),
        Os::MacOs => n.ends_with(if p.arch == Arch::Arm64 { "macos-arm64.dmg" } else { "macos-x86_64.dmg" }),
    }
}

#[cfg(test)]
mod download_name_tests {
    use super::*;

    #[test]
    fn knows_the_official_downloads() {
        let win = Platform { os: Os::Windows, arch: Arch::Amd64 };
        let linux = Platform { os: Os::Linux, arch: Arch::Amd64 };
        let mac = Platform { os: Os::MacOs, arch: Arch::Arm64 };
        assert!(is_openmw_download("OpenMW-0.51.0-Windows-x64.exe", &win));
        assert!(!is_openmw_download("OpenMW-0.51.0-Windows-x64.exe", &linux));
        assert!(!is_openmw_download("openmw-0.51.0-Linux-64BitRelease.tar.gz", &linux));
        assert!(is_openmw_download("openmw-0.51.0-Linux-64Bit.tar.gz", &linux));
        assert!(!is_openmw_download("openmw-0.51.0-Linux-64Bit-debug.tar.gz", &linux));
        assert!(is_openmw_download("OpenMW-0.51.0-macOS-arm64.dmg", &mac));
        assert!(!is_openmw_download("OpenMW-0.51.0-macOS-x86_64.dmg", &mac));
        assert!(!is_openmw_download("momw-tools-pack-windows.zip", &win));
        assert!(is_openmw_download("OpenMW-0.51.0-Windows-x64 (1).exe", &win));
        assert!(!is_openmw_download("OpenMW-0.51.0-Windows-x64 (a).exe", &win));
    }
}
