//! Finding and checking a Morrowind install.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Morrowind {
    pub dir: PathBuf,
    pub data_files: PathBuf,
    pub ini: PathBuf,
    #[serde(default)]
    pub warnings: Vec<String>,
}

/// Find `name` in `dir`, ignoring upper and lower case.
pub fn find_entry(dir: &Path, name: &str) -> Option<PathBuf> {
    let exact = dir.join(name);
    if exact.exists() {
        return Some(exact);
    }
    let entries = fs::read_dir(dir).ok()?.flatten();
    entries.into_iter().find(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case(name)).map(|e| e.path())
}

/// Check a folder the user picked: the Morrowind folder or its Data Files.
pub fn inspect(picked: &Path) -> Result<Morrowind, String> {
    let is_data = picked.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("data files"));
    let dir = match (is_data, picked.parent()) {
        (true, Some(p)) => p.to_path_buf(),
        _ => picked.to_path_buf(),
    };
    let data_files = find_entry(&dir, "Data Files").filter(|p| p.is_dir()).ok_or(
        "This folder has no \"Data Files\" folder. Choose the folder that Morrowind is installed in.",
    )?;
    for name in ["Morrowind.esm", "Morrowind.bsa"] {
        if !find_entry(&data_files, name).is_some_and(|p| p.is_file()) {
            return Err(format!("{name} is missing from {}.", data_files.display()));
        }
    }
    let ini = find_entry(&dir, "Morrowind.ini").filter(|p| p.is_file()).ok_or(
        "Morrowind.ini is missing. Start Morrowind's own launcher once to create it, then try again.",
    )?;
    let mut warnings = vec![];
    for (name, title) in [("Tribunal.esm", "Tribunal"), ("Bloodmoon.esm", "Bloodmoon")] {
        if find_entry(&data_files, name).is_none() {
            warnings.push(format!("The {title} expansion wasn't found. Most mod lists need it."));
        }
    }
    Ok(Morrowind { dir, data_files, ini, warnings })
}

/// Folders listed in Steam's `libraryfolders.vdf`.
pub fn steam_libraries(vdf: &str) -> Vec<PathBuf> {
    vdf.lines()
        .filter_map(|l| {
            let mut parts = l.trim().split('"').filter(|s| !s.trim().is_empty());
            if parts.next()? != "path" {
                return None;
            }
            Some(PathBuf::from(parts.next()?.replace("\\\\", "\\")))
        })
        .collect()
}

/// Working Morrowind installs in the usual places.
pub fn find(home: &Path) -> Vec<Morrowind> {
    let mut dirs: Vec<PathBuf> = vec![];
    let mut steam: Vec<PathBuf> = vec![];
    #[cfg(windows)]
    {
        use super::registry::{read, subkeys};
        dirs.extend(read(r"SOFTWARE\Bethesda Softworks\Morrowind", "Installed Path"));
        for k in subkeys(r"SOFTWARE\GOG.com\Games") {
            dirs.extend(read(&k, "path"));
        }
        steam.extend(read(r"SOFTWARE\Valve\Steam", "SteamPath"));
        steam.extend(read(r"SOFTWARE\Valve\Steam", "InstallPath"));
        for p in [
            r"C:\GOG Games\Morrowind",
            r"C:\Program Files (x86)\GOG Galaxy\Games\Morrowind",
            r"C:\Program Files (x86)\Bethesda Softworks\Morrowind",
        ] {
            dirs.push(p.into());
        }
        steam.push(r"C:\Program Files (x86)\Steam".into());
    }
    for p in [".steam/steam", ".local/share/Steam", ".var/app/com.valvesoftware.Steam/.local/share/Steam"] {
        steam.push(home.join(p));
    }
    steam.push(home.join("Library/Application Support/Steam"));
    for p in [".wine/drive_c/GOG Games/Morrowind", "GOG Games/Morrowind", "Games/Morrowind"] {
        dirs.push(home.join(p));
    }
    for s in steam {
        let vdf = fs::read_to_string(s.join("steamapps/libraryfolders.vdf")).unwrap_or_default();
        for lib in steam_libraries(&vdf).into_iter().chain([s]) {
            dirs.push(lib.join("steamapps").join("common").join("Morrowind"));
        }
    }

    let mut seen = std::collections::HashSet::new();
    let mut out = vec![];
    for d in dirs {
        let Ok(real) = d.canonicalize() else { continue };
        if seen.insert(real) {
            out.extend(inspect(&d));
        }
    }
    out
}
