//! Deleting a mod list's files for good. Only what the app made is deleted:
//! the parts of a Portable folder, or a Standard list's mods, downloads and
//! state. Anything else stays, and so do the user's own Morrowind, OpenMW,
//! and (for Standard lists) OpenMW's shared settings and saves.

use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

use super::create::{real_path, PARTS};
use super::resume::remove_dir;
use super::{check, read_record, Instance, InstanceStore, Mode};

const LAUNCHERS: [&str; 3] = ["Play.cmd", "play.sh", "play.command"];

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeletePlan {
    /// Folders and files that will be deleted, with everything in them.
    pub paths: Vec<PathBuf>,
    pub bytes: u64,
    /// Removed too, if nothing else is left in it.
    pub folder: Option<PathBuf>,
    /// Saved games that will be deleted.
    pub saves: bool,
    /// Standard only: OpenMW's shared settings are for this list.
    pub active: bool,
}

/// What would be deleted. Changes nothing.
pub fn plan(store: &InstanceStore, inst: &Instance) -> Result<DeletePlan, String> {
    let p = inst.paths();
    let (paths, folder) = match (&inst.record.mode, &inst.root) {
        (Mode::Portable, Some(root)) => {
            if read_record(root).map(|r| r.id) != Ok(inst.record.id.clone()) {
                return Err(format!(
                    "{} holds a different mod list now, so nothing will be deleted.",
                    root.display()
                ));
            }
            let names = PARTS.iter().chain(LAUNCHERS.iter());
            let found: Vec<PathBuf> =
                names.map(|n| root.join(n)).filter(|p| fs::symlink_metadata(p).is_ok()).collect();
            (found, Some(root.clone()))
        }
        (Mode::Standard, None) => {
            let mine = store.data_dir.join("instances");
            if p.state.parent() != Some(mine.as_path()) {
                return Err(
                    "This mod list's own files aren't where the app keeps them, so nothing will be deleted."
                        .into(),
                );
            }
            let found: Vec<PathBuf> = [&p.mods, &p.downloads, &p.state]
                .into_iter()
                .filter(|d| fs::symlink_metadata(d).is_ok())
                .cloned()
                .collect();
            (found, p.mods.parent().map(Path::to_path_buf))
        }
        _ => return Err("This mod list can't be deleted.".into()),
    };
    for d in &paths {
        let m = fs::symlink_metadata(d).map_err(|e| e.to_string())?;
        if m.file_type().is_symlink() {
            return Err(format!("{} is a link, so nothing will be deleted.", d.display()));
        }
        if d.parent().is_none() || d.parent().and_then(Path::parent).is_none() {
            return Err(format!(
                "{} is too near the top of the drive, so nothing will be deleted.",
                d.display()
            ));
        }
    }
    // A Standard list uses the user's own games and OpenMW's own settings.
    // None of them may be inside what is deleted.
    if inst.record.mode == Mode::Standard {
        let keep = [&p.openmw, &p.data_files, &p.morrowind_ini, &p.config, &p.user_data];
        for d in &paths {
            let gone = real_path(d);
            if let Some(k) = keep.iter().find(|k| real_path(k).starts_with(&gone)) {
                return Err(format!("{} holds {}, so nothing will be deleted.", d.display(), k.display()));
            }
        }
    }
    let saves = inst.record.mode == Mode::Portable
        && fs::read_dir(p.user_data.join("saves")).is_ok_and(|mut d| d.next().is_some());
    let active = inst.record.mode == Mode::Standard && check::is_active(inst);
    let bytes = paths.iter().map(|d| size_of(d)).sum();
    Ok(DeletePlan { paths, bytes, folder, saves, active })
}

/// Delete the list's files and forget it.
pub fn delete(store: &InstanceStore, inst: &Instance) -> Result<(), String> {
    let plan = plan(store, inst)?;
    // The record goes last, so a delete that is stopped can be done again.
    let state = inst.paths().state;
    let (last, first): (Vec<&PathBuf>, Vec<&PathBuf>) = plan.paths.iter().partition(|d| **d == state);
    for d in first.into_iter().chain(last) {
        if d.is_dir() {
            remove_dir(d)?;
        } else {
            fs::remove_file(d).map_err(|e| format!("Couldn't delete {}: {e}", d.display()))?;
        }
    }
    if let Some(f) = &plan.folder {
        // Only works if it's empty, so the user's own files stay.
        let _ = fs::remove_dir(f);
    }
    store.forget(&inst.record.id)
}

/// Bytes in a file or folder. Links aren't followed.
fn size_of(path: &Path) -> u64 {
    let mut total = 0;
    let mut left = vec![path.to_path_buf()];
    while let Some(p) = left.pop() {
        let Ok(m) = fs::symlink_metadata(&p) else { continue };
        if m.is_dir() {
            left.extend(fs::read_dir(&p).into_iter().flatten().flatten().map(|e| e.path()));
        } else {
            total += m.len();
        }
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instance::{new_id, InstancePaths};

    struct Temp(PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn temp() -> Temp {
        let p = std::env::temp_dir().join(format!("momw-gui-delete-{}", new_id()));
        fs::create_dir_all(&p).unwrap();
        Temp(p)
    }
    fn put(p: PathBuf) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, "x").unwrap();
    }

    #[test]
    fn portable_deletes_only_its_own_parts() {
        let t = temp();
        let store = InstanceStore::load(t.0.join("app")).unwrap();
        let root = t.0.join("list");
        let inst = store.create_portable(&root, "List", "starter").unwrap();
        put(root.join("mods/a/b.esp"));
        put(root.join("userdata/saves/one.omwsave"));
        put(root.join("Play.cmd"));
        put(root.join("my notes.txt"));
        let p = plan(&store, &inst).unwrap();
        assert!(p.saves && p.bytes > 0 && !p.active);
        delete(&store, &inst).unwrap();
        assert!(root.join("my notes.txt").is_file(), "the user's own file stays");
        assert!(
            !root.join("mods").exists() && !root.join("state").exists() && !root.join("Play.cmd").exists()
        );
        assert!(store.list().is_empty());
        // With nothing of the user's left, the folder goes too.
        let root2 = t.0.join("list2");
        let inst2 = store.create_portable(&root2, "List 2", "starter").unwrap();
        delete(&store, &inst2).unwrap();
        assert!(!root2.exists());
    }

    #[test]
    fn standard_keeps_games_settings_and_saves() {
        let t = temp();
        let store = InstanceStore::load(t.0.join("app")).unwrap();
        let base = t.0.join("lists/mine");
        let paths = |mods: PathBuf| InstancePaths {
            openmw: t.0.join("OpenMW"),
            data_files: t.0.join("Morrowind/Data Files"),
            morrowind_ini: t.0.join("Morrowind/Morrowind.ini"),
            mods,
            downloads: base.join("downloads"),
            config: t.0.join("cfg"),
            user_data: t.0.join("cfg"),
            state: store.data_dir.join("instances").join(new_id()),
            tools: None,
        };
        for f in [
            "OpenMW/openmw.exe",
            "Morrowind/Data Files/Morrowind.esm",
            "cfg/openmw.cfg",
            "cfg/saves/s.omwsave",
        ] {
            put(t.0.join(f));
        }
        let inst = store.add_standard("Mine", "starter", paths(base.join("mods"))).unwrap();
        put(base.join("mods/a.esp"));
        put(base.join("downloads/a.zip"));
        put(inst.paths().state.join("configured.json"));
        let p = plan(&store, &inst).unwrap();
        assert_eq!(p.paths.len(), 3);
        assert!(!p.saves);
        delete(&store, &inst).unwrap();
        assert!(!base.exists() && !inst.paths().state.exists());
        for f in [
            "OpenMW/openmw.exe",
            "Morrowind/Data Files/Morrowind.esm",
            "cfg/openmw.cfg",
            "cfg/saves/s.omwsave",
        ] {
            assert!(t.0.join(f).is_file(), "{f} must stay");
        }

        // A mods folder that holds the game is refused, and nothing changes.
        let inst = store.add_standard("Odd", "starter", paths(t.0.join("Morrowind"))).unwrap();
        assert!(plan(&store, &inst).unwrap_err().contains("nothing will be deleted"));
        assert!(delete(&store, &inst).is_err());
        assert!(t.0.join("Morrowind/Data Files/Morrowind.esm").is_file());
        assert_eq!(store.list().len(), 1);
    }
}
