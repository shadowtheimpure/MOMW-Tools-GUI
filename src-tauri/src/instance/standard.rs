//! Create a Standard instance: the user's own OpenMW and Morrowind, plus one
//! folder for mods and downloads.

use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

use super::create::{
    existing_parent, free_space, protected_folder, real_path, EngineSource, LONGEST_MOD_PATH,
};
use super::{new_id, Instance, InstancePaths, InstanceStore, RECORD_FILE};
use crate::domain::openmw_cfg::path_too_long;
use crate::locations::morrowind::Morrowind;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StandardPlan {
    pub mods: PathBuf,
    pub downloads: PathBuf,
    pub free_bytes: u64,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}

/// OpenMW's own folders on this computer.
pub struct OpenmwDirs {
    pub config: PathBuf,
    pub user_data: PathBuf,
}

/// Checks the folder. Changes nothing.
pub fn plan(
    store: &InstanceStore,
    base: &Path,
    engine: &EngineSource,
    m: &Morrowind,
    dirs: &OpenmwDirs,
) -> Result<StandardPlan, String> {
    let (mods, downloads) = (base.join("mods"), base.join("downloads"));
    let mut errors = vec![];
    let mut warnings = vec![];
    if !base.is_absolute() || base.parent().is_none() {
        errors.push("Choose a folder, not a whole drive.".to_string());
    } else if base.components().any(|c| matches!(c, std::path::Component::ParentDir)) {
        errors.push("Choose a folder path without \"..\".".into());
    } else if existing_parent(base).is_none() {
        errors.push("This drive or folder doesn't exist.".into());
    }
    errors.extend(protected_folder(base));
    let real = real_path(base);
    for s in [&m.dir, &engine.dir] {
        if real.starts_with(real_path(s)) {
            errors.push(format!("Choose a folder outside {}.", s.display()));
        }
    }
    if base.join(RECORD_FILE).exists() {
        errors.push("This folder is a portable mod list. Choose another.".into());
    }
    if !engine.dir.join(&engine.program).is_file() {
        errors.push("OpenMW can't be found any more. Choose it again on the Locations screen.".into());
    }
    let used = store.list().into_iter().filter_map(|l| l.instance).any(|i| i.paths().mods == mods);
    if used {
        errors.push("Another mod list already uses this folder. Choose another.".into());
    }
    for d in [&mods, &downloads] {
        if d.exists() && !d.is_dir() {
            errors.push(format!("{} is a file, so a folder can't be made there.", d.display()));
        } else if fs::read_dir(d).is_ok_and(|mut r| r.next().is_some()) {
            warnings.push(format!("{} already has files in it. They won't be removed.", d.display()));
        }
    }
    if cfg!(windows) && path_too_long(&mods.to_string_lossy(), LONGEST_MOD_PATH) {
        warnings.push(
            "Some mods may not work because this folder's path is long. A shorter one is safer.".into(),
        );
    }
    if dirs.config.join("openmw.cfg").is_file() {
        warnings.push("You already have OpenMW settings. The later Configure step will change them. Creating the mod list here doesn't.".into());
    }
    Ok(StandardPlan { mods, downloads, free_bytes: free_space(base)?, errors, warnings })
}

/// Makes the two folders and remembers the mod list.
pub fn create(
    store: &InstanceStore,
    base: &Path,
    name: &str,
    mod_list: &str,
    engine: &EngineSource,
    m: &Morrowind,
    dirs: OpenmwDirs,
) -> Result<Instance, String> {
    let p = plan(store, base, engine, m, &dirs)?;
    if !p.errors.is_empty() {
        return Err(p.errors.join("\n"));
    }
    for d in [&p.mods, &p.downloads] {
        fs::create_dir_all(d).map_err(|e| format!("Couldn't create {}: {e}", d.display()))?;
    }
    let paths = InstancePaths {
        openmw: engine.dir.clone(),
        data_files: m.data_files.clone(),
        morrowind_ini: m.ini.clone(),
        mods: p.mods,
        downloads: p.downloads,
        config: dirs.config,
        user_data: dirs.user_data,
        state: store.data_dir.join("instances").join(new_id()),
        tools: None,
    };
    store.add_standard_with(name, mod_list, Some(engine.program.clone()), paths)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_once_and_refuses_bad_folders() {
        let t = std::env::temp_dir().join(format!("momw-gui-std-{}", new_id()));
        let put = |rel: &str| {
            fs::create_dir_all(t.join(rel).parent().unwrap()).unwrap();
            fs::write(t.join(rel), "x").unwrap();
        };
        for f in [
            "eng/openmw.exe",
            "mw/Data Files/Morrowind.esm",
            "mw/Data Files/Morrowind.bsa",
            "mw/Morrowind.ini",
        ] {
            put(f);
        }
        let engine = EngineSource { dir: t.join("eng"), program: "openmw.exe".into(), managed: false };
        let m = crate::locations::morrowind::inspect(&t.join("mw")).unwrap();
        let store = InstanceStore::load(t.join("app")).unwrap();
        let make = |rel: &str| {
            let dirs = OpenmwDirs { config: t.join("cfg"), user_data: t.join("cfg") };
            create(&store, &t.join(rel), "My list", "total-overhaul", &engine, &m, dirs)
        };
        put("mine/mods/keep.txt");
        let i = make("mine").unwrap();
        assert!(t.join("mine/downloads").is_dir() && t.join("mine/mods/keep.txt").is_file());
        assert_eq!(i.record.program.as_deref(), Some("openmw.exe"));
        assert!(!t.join("cfg").exists(), "OpenMW's settings must not be touched");
        for bad in ["mine", "eng", "mw/Data Files/x"] {
            assert!(make(bad).is_err(), "{bad}");
        }
        put("port/state/instance.json");
        assert!(make("port").is_err());
        assert_eq!(store.list().len(), 1);
        fs::remove_dir_all(t).unwrap();
    }
}
