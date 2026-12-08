//! Copies of a mod list's saved games, made before an update or Configure,
//! so they can be put back. Kept in the list's own state folder.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;

use super::create::free_space;
use super::Instance;

const DIR: &str = "save-copies";
/// Older copies are deleted, so they don't fill the drive.
const KEEP: usize = 3;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveCopy {
    pub id: String,
    /// Seconds since the Unix epoch.
    pub made_at: u64,
    pub files: usize,
    pub bytes: u64,
    /// What it was made before, such as "Configure".
    pub reason: String,
}

fn saves_dir(inst: &Instance) -> PathBuf {
    inst.paths().user_data.join("saves")
}

fn copies_dir(inst: &Instance) -> PathBuf {
    inst.paths().state.join(DIR)
}

/// Copy the saved games, if there are any. `reason` is shown with the copy.
pub fn copy(inst: &Instance, reason: &str) -> Result<Option<SaveCopy>, String> {
    let c = copy_without_tidying(inst, reason)?;
    tidy(inst);
    Ok(c)
}

fn copy_without_tidying(inst: &Instance, reason: &str) -> Result<Option<SaveCopy>, String> {
    let from = saves_dir(inst);
    let (files, bytes) = count(&from);
    if files == 0 {
        return Ok(None);
    }
    let root = copies_dir(inst);
    fs::create_dir_all(&root).map_err(|e| format!("Couldn't create {}: {e}", root.display()))?;
    // Room for the copy, with some to spare.
    if free_space(&root)? < bytes + bytes / 10 + 50 * 1024 * 1024 {
        return Err("There isn't enough free space to copy your saved games first, so nothing was changed. Free some space and try again.".into());
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let mut id = now.to_string();
    let mut n = 1;
    while root.join(&id).exists() {
        n += 1;
        id = format!("{now}-{n}");
    }
    let to = root.join(&id);
    let part = root.join(format!("{id}.part"));
    let done = copy_tree(&from, &part.join("saves")).and_then(|_| {
        fs::write(part.join("reason.txt"), reason).map_err(|e| e.to_string())?;
        fs::rename(&part, &to).map_err(|e| e.to_string())
    });
    if let Err(e) = done {
        let _ = fs::remove_dir_all(&part);
        return Err(format!("Couldn't copy your saved games, so nothing was changed: {e}"));
    }
    Ok(Some(SaveCopy { id, made_at: now, files, bytes, reason: reason.into() }))
}

/// Copies, newest first.
pub fn list(inst: &Instance) -> Vec<SaveCopy> {
    let root = copies_dir(inst);
    let mut out: Vec<SaveCopy> = fs::read_dir(&root)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let id = e.file_name().to_string_lossy().into_owned();
            if id.ends_with(".part") || !e.path().join("saves").is_dir() {
                return None;
            }
            let made_at = id.split('-').next()?.parse().ok()?;
            let (files, bytes) = count(&e.path().join("saves"));
            let reason = fs::read_to_string(e.path().join("reason.txt")).unwrap_or_default();
            Some(SaveCopy { id, made_at, files, bytes, reason })
        })
        .collect();
    // Copies made in the same second are numbered.
    let n = |id: &str| id.split_once('-').and_then(|(_, n)| n.parse::<u32>().ok()).unwrap_or(1);
    out.sort_by_key(|c| std::cmp::Reverse((c.made_at, n(&c.id))));
    out
}

/// Put a copy back. The saved games there now are copied first. Saves with
/// the same name are replaced; newer ones are kept.
pub fn restore(inst: &Instance, id: &str) -> Result<(), String> {
    let chosen = list(inst).into_iter().find(|c| c.id == id).ok_or("That copy isn't there any more.")?;
    let from = copies_dir(inst).join(&chosen.id).join("saves");
    copy_without_tidying(inst, "Putting back an earlier copy")?;
    copy_tree(&from, &saves_dir(inst)).map_err(|e| format!("Couldn't put the saved games back: {e}"))?;
    tidy(inst);
    Ok(())
}

/// Keep the newest few.
fn tidy(inst: &Instance) {
    for old in list(inst).into_iter().skip(KEEP) {
        let _ = fs::remove_dir_all(copies_dir(inst).join(old.id));
    }
    // Copies that were stopped halfway.
    for e in fs::read_dir(copies_dir(inst)).into_iter().flatten().flatten() {
        if e.file_name().to_string_lossy().ends_with(".part") {
            let _ = fs::remove_dir_all(e.path());
        }
    }
}

/// Files and bytes in a folder. Links aren't followed.
fn count(dir: &Path) -> (usize, u64) {
    let (mut files, mut bytes) = (0, 0);
    let mut left = vec![dir.to_path_buf()];
    while let Some(d) = left.pop() {
        for e in fs::read_dir(&d).into_iter().flatten().flatten() {
            let Ok(m) = fs::symlink_metadata(e.path()) else { continue };
            if m.is_dir() {
                left.push(e.path());
            } else if m.is_file() {
                files += 1;
                bytes += m.len();
            }
        }
    }
    (files, bytes)
}

/// Copy files and folders. Links are skipped, so nothing outside is read.
fn copy_tree(from: &Path, to: &Path) -> Result<(), String> {
    fs::create_dir_all(to).map_err(|e| format!("{}: {e}", to.display()))?;
    for e in fs::read_dir(from).map_err(|e| format!("{}: {e}", from.display()))?.flatten() {
        let Ok(m) = fs::symlink_metadata(e.path()) else { continue };
        let target = to.join(e.file_name());
        if m.is_dir() {
            copy_tree(&e.path(), &target)?;
        } else if m.is_file() {
            fs::copy(e.path(), &target).map_err(|x| format!("{}: {x}", e.path().display()))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instance::{new_id, InstanceStore};

    #[test]
    fn copies_keeps_three_and_puts_back() {
        let t = std::env::temp_dir().join(format!("momw-gui-saves-{}", new_id()));
        let store = InstanceStore::load(t.join("app")).unwrap();
        let inst = store.create_portable(&t.join("list"), "List", "starter").unwrap();
        let saves = saves_dir(&inst);
        assert!(copy(&inst, "Configure").unwrap().is_none(), "no saves, no copy");

        fs::create_dir_all(saves.join("sub")).unwrap();
        fs::write(saves.join("a.omwsave"), "old a").unwrap();
        fs::write(saves.join("sub/b.omwsave"), "b").unwrap();
        let first = copy(&inst, "Configure").unwrap().unwrap();
        assert_eq!((first.files, first.reason.as_str()), (2, "Configure"));

        // A save changes and a new one appears after the copy.
        fs::write(saves.join("a.omwsave"), "new a").unwrap();
        fs::write(saves.join("c.omwsave"), "c").unwrap();
        restore(&inst, &first.id).unwrap();
        assert_eq!(fs::read_to_string(saves.join("a.omwsave")).unwrap(), "old a");
        assert!(saves.join("c.omwsave").is_file(), "newer saves are kept");
        // The saves from before putting back were copied too.
        let all = list(&inst);
        assert_eq!(all.len(), 2);
        assert!(all.iter().any(|c| c.reason == "Putting back an earlier copy" && c.files == 3));

        for _ in 0..4 {
            copy(&inst, "Update").unwrap();
        }
        assert_eq!(list(&inst).len(), KEEP);
        let _ = fs::remove_dir_all(&t);
    }
}
