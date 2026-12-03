//! Finding and checking OpenMW, or a fork of it, on disk.

use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::domain::engine_rules::{exe_name, game_programs, looks_like_engine};
use crate::domain::platform::Os;

use super::morrowind::find_entry;

/// What was found in a folder. Nothing is run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineInfo {
    /// Folder that holds the programs.
    pub dir: PathBuf,
    /// Suggested name to show the user.
    pub name: String,
    /// Possible game programs, best guess first.
    pub programs: Vec<String>,
    pub version: Option<String>,
    pub warnings: Vec<String>,
}

struct Facts {
    programs: Vec<String>,
    has_resources: bool,
    has_cfg: bool,
    data_dir: PathBuf,
}

fn facts(dir: &Path, os: Os) -> Option<Facts> {
    let names: Vec<String> = fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|e| e.path().is_file())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    let mut data_dir = dir.to_path_buf();
    if os == Os::MacOs && dir.ends_with("Contents/MacOS") {
        data_dir = dir.parent()?.join("Resources");
    }
    Some(Facts {
        programs: game_programs(&names, os),
        has_resources: data_dir.join("resources").is_dir(),
        has_cfg: data_dir.join("openmw.cfg").is_file(),
        data_dir,
    })
}

fn is_engine(dir: &Path, os: Os) -> bool {
    facts(dir, os).is_some_and(|f| looks_like_engine(&f.programs, f.has_resources, f.has_cfg, os))
}

/// Check a folder the user picked. Accepts the engine's folder, a macOS app,
/// or a folder that contains exactly one of those.
pub fn inspect(picked: &Path, os: Os) -> Result<EngineInfo, String> {
    if !picked.is_dir() {
        return Err(format!("{} isn't a folder that can be opened.", picked.display()));
    }
    if picked.to_string_lossy().contains("org.openmw.OpenMW") {
        return Err("The Flatpak version of OpenMW isn't supported, because the mod list tools can't use it. Download a regular version.".into());
    }
    let in_app = |p: &Path| p.join("Contents").join("MacOS");
    let dir = if is_engine(picked, os) {
        picked.to_path_buf()
    } else if os == Os::MacOs && is_engine(&in_app(picked), os) {
        in_app(picked)
    } else {
        let mut found: Vec<PathBuf> = fs::read_dir(picked)
            .map_err(|e| format!("Couldn't open {}: {e}", picked.display()))?
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .flat_map(|p| if os == Os::MacOs { vec![in_app(&p), p] } else { vec![p] })
            .filter(|p| is_engine(p, os))
            .collect();
        match found.len() {
            1 => found.remove(0),
            0 => return Err("OpenMW wasn't found in this folder. Choose the folder that holds the OpenMW program and its \"resources\" folder.".into()),
            _ => {
                let names: Vec<_> = found.iter().map(|p| p.display().to_string()).collect();
                return Err(format!("More than one copy of OpenMW was found. Choose one of these folders:\n{}", names.join("\n")));
            }
        }
    };
    let f = facts(&dir, os).ok_or("The folder couldn't be read.")?;
    let version = fs::read_to_string(f.data_dir.join("resources").join("version"))
        .ok()
        .and_then(|t| t.lines().next().map(|l| l.trim().chars().take(40).collect::<String>()))
        .filter(|v| !v.is_empty());

    let mut warnings = vec![];
    if find_entry(&dir, &exe_name("openmw-iniimporter", os)).is_none() {
        warnings
            .push("openmw-iniimporter wasn't found. MOMW Configurator needs it to set up a mod list.".into());
    }
    if find_entry(&dir, &exe_name("openmw-navmeshtool", os)).is_none() {
        warnings.push("openmw-navmeshtool wasn't found. The optional navmesh step won't work.".into());
    }
    if !f.has_resources || !f.has_cfg {
        warnings.push(
            "OpenMW's own data isn't in this folder, so it can't be copied into a portable instance.".into(),
        );
    }
    match version.as_deref().map(minor) {
        Some(Some(v)) if v < (0, 48) => {
            warnings.push("This is based on OpenMW older than 0.48, so portable instances won't work.".into())
        }
        Some(Some(_)) => {}
        _ => warnings.push("The OpenMW version couldn't be read. This is common for forks.".into()),
    }
    if cfg!(windows) && dir.to_string_lossy().to_lowercase().contains(r"\program files") {
        warnings.push(
            "This is in Program Files, where Windows limits changes. A folder such as C:\\Games is safer."
                .into(),
        );
    }
    Ok(EngineInfo { name: display_name(&dir), programs: f.programs, dir, version, warnings })
}

fn minor(v: &str) -> Option<(u32, u32)> {
    let mut it = v.trim_start_matches(['v', 'V']).split(|c: char| !c.is_ascii_digit());
    Some((it.next()?.parse().ok()?, it.next()?.parse().ok()?))
}

fn display_name(dir: &Path) -> String {
    let app = dir.ancestors().find(|p| p.extension().is_some_and(|e| e == "app"));
    let named = app.and_then(|p| p.file_stem()).or(dir.file_name());
    named.map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "OpenMW".into())
}

/// Folders of the engine tools named in the configurator's settings.
pub fn dirs_from_configurator(toml: &str) -> Vec<PathBuf> {
    toml.lines()
        .filter_map(|l| {
            let (key, value) = l.split_once('=')?;
            if !["IniImporterExe", "OpenmwExe", "NavmeshtoolExe"].contains(&key.trim()) {
                return None;
            }
            let v = value.trim();
            let path = match v.strip_prefix('\'') {
                Some(r) => r.trim_end_matches('\'').to_string(),
                None => v.trim_matches('"').replace("\\\\", "\\"),
            };
            Path::new(&path).parent().filter(|p| p.is_absolute()).map(Path::to_path_buf)
        })
        .collect()
}

/// Engines in the usual places, plus any the configurator already uses.
pub fn find(home: &Path, openmw_config_dir: &Path, os: Os) -> Vec<EngineInfo> {
    let toml = fs::read_to_string(openmw_config_dir.join("momw-configurator.toml")).unwrap_or_default();
    let mut dirs = dirs_from_configurator(&toml);
    #[cfg(windows)]
    {
        use super::registry::{read, subkeys};
        for k in subkeys(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall") {
            if k.to_lowercase().contains("openmw") {
                dirs.extend(read(&k, "InstallLocation"));
            }
        }
    }
    let parents: Vec<PathBuf> = match os {
        Os::Windows => {
            [r"C:\Program Files", r"C:\Program Files (x86)", r"C:\Games"].map(PathBuf::from).to_vec()
        }
        Os::MacOs => vec!["/Applications".into(), home.join("Applications")],
        Os::Linux => {
            dirs.extend(["/usr/bin", "/usr/games", "/usr/local/bin"].map(PathBuf::from));
            vec![home.join("Games"), home.join("games"), home.to_path_buf()]
        }
    };
    for p in parents {
        for e in fs::read_dir(p).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().to_lowercase();
            if name.contains("openmw") || name.contains("tes3mp") {
                dirs.push(e.path());
            }
        }
    }
    let mut seen = std::collections::HashSet::new();
    let mut out = vec![];
    for d in dirs {
        let Ok(info) = inspect(&d, os) else { continue };
        if info.dir.canonicalize().is_ok_and(|r| seen.insert(r)) {
            out.push(info);
        }
    }
    out
}
