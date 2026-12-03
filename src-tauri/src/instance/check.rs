//! Fix and check a Portable instance's OpenMW settings. Run after every
//! configurator run: it writes full paths each time.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

use super::{write_atomic, Instance};
use crate::domain::openmw_cfg::{entries, make_relative, scan, AbsPath, LeakKind, PathStyle};

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckReport {
    pub folders_checked: usize,
    /// Paths that are full, lead outside the instance, or depend on the PC.
    pub leaks: Vec<String>,
    pub missing_folders: Vec<String>,
    /// Content files, groundcover and archives found in no data folder.
    pub missing_files: Vec<String>,
    /// Standard only: OpenMW's settings are for something else now, so nothing
    /// else was checked.
    pub inactive: bool,
    /// Plugins that need one that isn't loaded before them.
    pub needs: Vec<String>,
    /// Not a problem for playing.
    pub notes: Vec<String>,
}

impl CheckReport {
    pub fn ok(&self) -> bool {
        !self.inactive
            && self.leaks.is_empty()
            && self.missing_folders.is_empty()
            && self.missing_files.is_empty()
            && self.needs.is_empty()
    }
}

fn abs(p: &Path) -> Result<AbsPath, String> {
    AbsPath::parse(&p.to_string_lossy(), PathStyle::current())
        .ok_or_else(|| format!("{} isn't a full path.", p.display()))
}

/// `openmw.cfg` next to the engine, then the one in the config folder.
fn cfg_files(inst: &Instance) -> Result<(PathBuf, [PathBuf; 2]), String> {
    let root = inst.root.clone().ok_or("This check is only for portable instances.")?;
    let p = inst.paths();
    Ok((root, [p.openmw.join("openmw.cfg"), p.config.join("openmw.cfg")]))
}

fn read(file: &Path) -> Result<String, String> {
    fs::read_to_string(file).map_err(|e| format!("Couldn't read {}: {e}", file.display()))
}

/// Make full paths inside the instance relative. Returns how many changed.
pub fn fix_paths(inst: &Instance) -> Result<usize, String> {
    let (root, files) = cfg_files(inst)?;
    let root = abs(&root)?;
    let mut total = 0;
    for file in files {
        let dir = abs(file.parent().unwrap_or(&file))?;
        let (text, changed) = make_relative(&read(&file)?, &dir, &root);
        if changed > 0 {
            write_atomic(&file, text.as_bytes())?;
            total += changed;
        }
    }
    Ok(total)
}

/// Look for anything that would break after a move. Changes nothing.
pub fn check(inst: &Instance) -> Result<CheckReport, String> {
    let (root, files) = cfg_files(inst)?;
    let real_root = root.canonicalize().map_err(|e| format!("Couldn't open {}: {e}", root.display()))?;
    let root = abs(&root)?;
    let mut report = CheckReport::default();
    let mut wanted: Vec<(String, String)> = vec![];
    let mut available: HashSet<String> = HashSet::new();

    for (i, file) in files.into_iter().enumerate() {
        let dir_path = file.parent().unwrap_or(&file).to_path_buf();
        let found = scan(&read(&file)?, &abs(&dir_path)?, &root);
        for l in found.leaks {
            let why = match l.kind {
                LeakKind::Absolute => "a full path",
                LeakKind::Outside => "leads outside the instance",
                LeakKind::Token => "depends on this computer",
            };
            report.leaks.push(format!("{}:{}: {}={} ({why})", file.display(), l.line, l.key, l.value));
        }
        report.folders_checked += found.folders.len();
        if i == 0 {
            // Without these, OpenMW uses the folders in the user's profile.
            for (key, what) in [("user-data", "Saves"), ("config", "Settings")] {
                if !found.folders.iter().any(|(k, _)| k == key) {
                    report.leaks.push(format!(
                        "{}: no {key} line. {what} would be kept outside this folder.",
                        file.display()
                    ));
                }
            }
        }
        for (key, value) in found.folders {
            let folder = dir_path.join(&value);
            // OpenMW creates data-local itself when it's needed.
            if !folder.is_dir() && key == "data-local" {
                continue;
            }
            if !folder.is_dir() {
                report.missing_folders.push(format!("{key}={value}"));
                continue;
            }
            // Follow links, which plain text checks can't see.
            match folder.canonicalize() {
                Ok(real) if real.starts_with(&real_root) => {}
                Ok(real) => {
                    report.leaks.push(format!("{key}={value} (a link to {})", real.display()));
                    continue;
                }
                Err(e) => {
                    report.leaks.push(format!("{key}={value} (couldn't be checked: {e})"));
                    continue;
                }
            }
            match key.as_str() {
                "data" | "data-local" => add_names(&folder, &mut available),
                // The engine always loads this one.
                "resources" => add_names(&folder.join("vfs"), &mut available),
                _ => {}
            }
        }
        wanted.extend(found.files);
    }

    match &inst.record.paths.tools {
        Some(_) if !inst.paths().tools.is_some_and(|t| t.is_dir()) => {
            report.missing_folders.push("The modding tools".into())
        }
        Some(_) => {}
        None => report.notes.push(
            "The modding tools aren't in this folder yet. They are copied in before the next install.".into(),
        ),
    }
    for (key, name) in wanted {
        if !available.contains(&name.to_lowercase()) {
            report.missing_files.push(format!("{key}={name}"));
        }
    }
    report.needs = crate::skip::needs(inst, true);
    Ok(report)
}

/// Standard mod lists share OpenMW's settings. They are set up for this one if
/// they use its mods, whoever wrote them.
pub fn is_active(inst: &Instance) -> bool {
    if inst.root.is_some() {
        return true;
    }
    let p = inst.paths();
    let (Ok(mods), Ok(dir)) = (abs(&p.mods.join(&inst.record.mod_list)), abs(&p.config)) else {
        return false;
    };
    let real = p.mods.join(&inst.record.mod_list).canonicalize().ok();
    let Ok(text) = read(&p.config.join("openmw.cfg")) else { return false };
    entries(&text).into_iter().filter(|(k, _)| k == "data").any(|(_, v)| {
        let full = AbsPath::parse(&v, PathStyle::current()).unwrap_or_else(|| dir.join(&v));
        full.is_inside(&mods)
            || real.as_ref().is_some_and(|r| p.config.join(&v).canonicalize().is_ok_and(|d| d.starts_with(r)))
    })
}

/// The same for any mod list. A Standard one may use folders anywhere, so only
/// missing files and folders count.
pub fn check_any(inst: &Instance) -> Result<CheckReport, String> {
    if inst.root.is_some() {
        return check(inst);
    }
    if !is_active(inst) {
        return Ok(CheckReport { inactive: true, ..Default::default() });
    }
    let p = inst.paths();
    let mut report = CheckReport::default();
    let mut available = HashSet::new();
    let mut wanted = vec![];
    let mut found_resources = false;
    let engine_cfg = p.openmw.join("openmw.cfg");
    let own = p.config.join("openmw.cfg");
    // Some installs keep OpenMW's own file elsewhere.
    let mut files = vec![own];
    if engine_cfg.is_file() {
        files.insert(0, engine_cfg);
    }
    add_names(&p.user_data.join("data"), &mut available);
    for file in files {
        let dir = file.parent().unwrap_or(&file).to_path_buf();
        for (key, value) in entries(&read(&file)?) {
            match key.as_str() {
                // Depends on the system; only OpenMW knows.
                "data" | "data-local" | "resources" if value.starts_with('?') => {}
                "resources" => {
                    found_resources = true;
                    add_names(&dir.join(&value).join("vfs"), &mut available);
                }
                "data" | "data-local" => {
                    report.folders_checked += 1;
                    let folder = dir.join(&value);
                    if folder.is_dir() {
                        add_names(&folder, &mut available);
                    } else if key == "data" {
                        report.missing_folders.push(format!("data={value}"));
                    }
                }
                "content" | "groundcover" | "fallback-archive" => wanted.push((key, value)),
                _ => {}
            }
        }
    }
    for (key, name) in wanted {
        let builtin = !found_resources && name == "builtin.omwscripts";
        if !builtin && !available.contains(&name.to_lowercase()) {
            report.missing_files.push(format!("{key}={name}"));
        }
    }
    report.needs = crate::skip::needs(inst, true);
    Ok(report)
}

fn add_names(dir: &Path, names: &mut HashSet<String>) {
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        names.insert(e.file_name().to_string_lossy().to_lowercase());
    }
}
