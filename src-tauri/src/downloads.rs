//! Space used by a mod list, and deleting umo's downloads.
//!
//! umo keeps them as `archive-cache/<mod>/<file>_<version>.archive` and doesn't
//! need them once a mod is installed. Its own `vacuum` isn't used: it also
//! removes mod folders it doesn't know.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::Value;

use crate::umo::Umo;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Which {
    Old,
    All,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Storage {
    pub mods_bytes: u64,
    pub downloads_bytes: u64,
    /// `None` if it can't be told which downloads are old.
    pub old_bytes: Option<u64>,
    /// Downloads that are also in the shared folder or another list, so
    /// deleting them here frees no space.
    pub shared_bytes: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Deleted {
    /// Space really freed.
    pub bytes: u64,
    /// Removed here, but still kept in the shared folder or another list.
    pub shared: u64,
    /// Files that couldn't be deleted.
    pub failed: usize,
}

/// What umo knows about this list's files.
#[derive(Debug, Clone, Default)]
pub struct Records {
    /// Wanted now: `(mod, file name without .archive)`.
    wanted: HashSet<(String, String)>,
    /// Mods that are, or were, on this list.
    mods: HashSet<String>,
}

impl Records {
    /// `None` if there are no details to compare with.
    fn parse(synced: &Value, installed: &Value) -> Option<Records> {
        let synced = synced.as_object().filter(|m| !m.is_empty())?;
        let mut out = Records::default();
        out.mods.extend(synced.keys().cloned());
        out.mods.extend(installed.as_object().into_iter().flat_map(|m| m.keys().cloned()));
        for (name, files) in synced {
            for (file, data) in files.as_object()? {
                // umo renames a file without a version itself.
                out.wanted.insert((name.clone(), file.clone()));
                let version = data.get("generic_data").and_then(|g| g.get("version"));
                if let Some(v) = version.and_then(Value::as_str).filter(|v| !v.is_empty()) {
                    out.wanted.insert((name.clone(), format!("{file}_{v}")));
                }
            }
        }
        Some(out)
    }

    /// Asks umo. Doesn't contact Nexus.
    pub fn ask(umo: &Umo, mod_list: &str) -> Option<Records> {
        Records::parse(&umo.wanted(mod_list)?, &umo.records("installed", mod_list)?)
    }

    /// The list wants this file now.
    pub fn wants(&self, name: &str, stem: &str) -> bool {
        self.wanted.contains(&(name.to_string(), stem.to_string()))
    }

    fn is_old(&self, name: &str, stem: &str) -> bool {
        // Mods umo doesn't know for this list may belong to something else.
        self.mods.contains(name) && !self.wanted.contains(&(name.to_string(), stem.to_string()))
    }
}

pub(crate) struct Archive {
    pub path: PathBuf,
    pub folder: String,
    pub stem: String,
    pub bytes: u64,
}

impl Archive {
    /// Not a half-finished `.part`.
    pub fn finished(&self) -> bool {
        self.path.extension().is_some_and(|e| e == "archive")
    }

    /// More than one name for the same file: it is shared.
    fn shared(&self) -> bool {
        crate::archives::facts(&self.path).is_some_and(|f| f.links > 1)
    }
}

fn real_dir(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok_and(|m| m.is_dir())
}

/// Only files named and placed the way umo does. Links aren't followed.
pub(crate) fn archives(cache: &Path) -> Vec<Archive> {
    let root = cache.join("archive-cache");
    let mut out = vec![];
    if !real_dir(&root) {
        return out;
    }
    for dir in fs::read_dir(&root).into_iter().flatten().flatten() {
        if !real_dir(&dir.path()) {
            continue;
        }
        for f in fs::read_dir(dir.path()).into_iter().flatten().flatten() {
            let Ok(meta) = fs::symlink_metadata(f.path()) else { continue };
            let name = f.file_name().to_string_lossy().into_owned();
            let stem = name.strip_suffix(".part").unwrap_or(&name).strip_suffix(".archive");
            if let (true, Some(stem)) = (meta.is_file(), stem) {
                out.push(Archive {
                    path: f.path(),
                    folder: dir.file_name().to_string_lossy().into_owned(),
                    stem: stem.to_string(),
                    bytes: meta.len(),
                });
            }
        }
    }
    out
}

pub fn folder_bytes(dir: &Path) -> u64 {
    let mut total = 0;
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let Ok(m) = fs::symlink_metadata(e.path()) else { continue };
        if m.is_dir() {
            total += folder_bytes(&e.path());
        } else if m.is_file() {
            total += m.len();
        }
    }
    total
}

/// Spare room kept free, so the drive isn't filled to the last byte.
const SPARE: u64 = 512 * 1024 * 1024;

/// Whether the rest of an install fits, from umo's size estimates. Returns
/// what to tell the user if it doesn't. `free` is per folder; `same` means
/// both folders are on one drive.
pub fn space_problem(want: (u64, u64), have: (u64, u64), free: (u64, u64), same: bool) -> Option<String> {
    let need = (want.0.saturating_sub(have.0), want.1.saturating_sub(have.1));
    let gb = |b: u64| format!("{:.1} GB", b as f64 / 1024f64.powi(3));
    let short = |need: u64, free: u64| need + SPARE > free;
    let tell = |need: u64, free: u64| {
        format!(
            "There isn't enough free space. The mods still need about {}, but only {} is free. Free some space, or delete old downloads with Storage… on My mod lists, then try again.",
            gb(need),
            gb(free)
        )
    };
    if same {
        let n = need.0 + need.1;
        return short(n, free.1).then(|| tell(n, free.1));
    }
    if short(need.0, free.0) {
        return Some(tell(need.0, free.0));
    }
    short(need.1, free.1).then(|| tell(need.1, free.1))
}

pub fn storage(mods: &Path, cache: &Path, records: Option<&Records>) -> Storage {
    let all = archives(cache);
    let sum = |f: &dyn Fn(&Archive) -> bool| all.iter().filter(|a| f(a)).map(|a| a.bytes).sum::<u64>();
    Storage {
        mods_bytes: folder_bytes(mods),
        downloads_bytes: sum(&|_| true),
        old_bytes: records.map(|r| sum(&|a| r.is_old(&a.folder, &a.stem))),
        shared_bytes: sum(&Archive::shared),
    }
}

/// Deletes for good. Empty mod folders go too.
pub fn delete(cache: &Path, which: Which, records: Option<&Records>) -> Result<Deleted, String> {
    let mut out = Deleted::default();
    for a in archives(cache) {
        let go = match which {
            Which::All => true,
            Which::Old => {
                let r = records.ok_or("The app can't tell which downloads are old.")?;
                r.is_old(&a.folder, &a.stem)
            }
        };
        if !go {
            continue;
        }
        let shared = a.shared();
        if fs::remove_file(&a.path).is_ok() {
            *(if shared { &mut out.shared } else { &mut out.bytes }) += a.bytes;
            if let Some(dir) = a.path.parent() {
                // Only works if nothing else is in it.
                let _ = fs::remove_dir(dir);
            }
        } else {
            out.failed += 1;
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn space_needed_counts_what_is_already_there() {
        const G: u64 = 1024 * 1024 * 1024;
        // 10 GB of downloads and 18 GB of mods, half already there.
        let (want, half) = ((10 * G, 18 * G), (5 * G, 9 * G));
        assert!(space_problem(want, half, (20 * G, 20 * G), true).is_none());
        let msg = space_problem(want, half, (13 * G, 13 * G), true).unwrap();
        assert!(msg.contains("14.0 GB") && msg.contains("13.0 GB"), "{msg}");
        // On two drives, each needs its own part.
        assert!(space_problem(want, half, (6 * G, 10 * G), false).is_none());
        assert!(space_problem(want, half, (4 * G, 30 * G), false).is_some());
        // More already there than the estimate: nothing more is needed.
        assert!(space_problem(want, (11 * G, 20 * G), (G, G), true).is_none());
    }
    use crate::instance::new_id;

    struct Temp(PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn put(p: PathBuf, bytes: usize) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, vec![b'x'; bytes]).unwrap();
    }

    fn records() -> Records {
        let synced = serde_json::json!({
            "Nice": {"Main": {"generic_data": {"version": "2.0"}}, "Extra": {"generic_data": {"version": null}}},
        });
        let installed = serde_json::json!({"Nice": {}, "Removed": {}});
        Records::parse(&synced, &installed).unwrap()
    }

    fn set_up() -> (Temp, PathBuf) {
        let t = Temp(std::env::temp_dir().join(format!("momw-dl-{}", new_id())));
        let cache = t.0.join("Cache");
        let ac = cache.join("archive-cache");
        for (f, n) in [
            ("Nice/Main_2.0.archive", 10),
            ("Nice/Main_1.0.archive", 20),
            ("Nice/Main_2.0.archive.part", 1),
            ("Nice/Extra.archive", 5),
            ("Removed/Gone_1.archive", 40),
            ("Other/Mine_1.archive", 80),
            ("Nice/my notes.txt", 7),
            ("Nice/deeper/x.archive", 7),
            ("loose.archive", 7),
        ] {
            put(ac.join(f), n);
        }
        put(cache.join("cache.db"), 3);
        put(t.0.join("mods/starter/a.esp"), 100);
        (t, cache)
    }

    #[test]
    fn finds_and_deletes_only_old_ones() {
        let (t, cache) = set_up();
        let r = records();
        let s = storage(&t.0.join("mods"), &cache, Some(&r));
        assert_eq!(
            s,
            Storage { mods_bytes: 100, downloads_bytes: 156, old_bytes: Some(60), shared_bytes: 0 }
        );
        assert_eq!(storage(&t.0.join("mods"), &cache, None).old_bytes, None);
        assert!(delete(&cache, Which::Old, None).is_err());
        assert_eq!(
            delete(&cache, Which::Old, Some(&r)).unwrap(),
            Deleted { bytes: 60, shared: 0, failed: 0 }
        );
        let ac = cache.join("archive-cache");
        assert!(!ac.join("Nice/Main_1.0.archive").exists() && !ac.join("Removed").exists());
        for kept in ["Nice/Main_2.0.archive", "Nice/Main_2.0.archive.part", "Nice/Extra.archive"] {
            assert!(ac.join(kept).exists(), "{kept}");
        }
        assert!(ac.join("Other/Mine_1.archive").exists());
    }

    #[test]
    fn deleting_all_keeps_everything_else() {
        let (t, cache) = set_up();
        assert_eq!(delete(&cache, Which::All, None).unwrap(), Deleted { bytes: 156, shared: 0, failed: 0 });
        let ac = cache.join("archive-cache");
        for kept in ["Nice/my notes.txt", "Nice/deeper/x.archive", "loose.archive"] {
            assert!(ac.join(kept).exists(), "{kept}");
        }
        assert!(cache.join("cache.db").exists() && t.0.join("mods/starter/a.esp").exists());
        assert!(!ac.join("Other").exists());
    }

    #[test]
    fn no_details_means_unknown() {
        assert!(Records::parse(&serde_json::json!({}), &serde_json::json!({"A": {}})).is_none());
    }

    /// Windows junctions need no special rights, so links can be tested.
    #[test]
    #[cfg(windows)]
    fn links_are_not_followed() {
        let (t, cache) = set_up();
        let outside = t.0.join("outside");
        put(outside.join("Keep_1.archive"), 9);
        let link = cache.join("archive-cache").join("Linked");
        let mut made = std::process::Command::new("cmd");
        made.args(["/c", "mklink", "/J"]).arg(&link).arg(&outside).stdout(std::process::Stdio::null());
        assert!(made.status().unwrap().success());
        assert_eq!(delete(&cache, Which::All, None).unwrap().bytes, 156);
        assert!(outside.join("Keep_1.archive").exists());
        fs::remove_dir(&link).unwrap();
    }

    /// Real umo records. MOMW_TEST_PACK, MOMW_TEST_INSTANCE (a COPY: old
    /// downloads, then all downloads, are deleted) and MOMW_TEST_LIST.
    #[test]
    #[ignore]
    fn real_cleanup() {
        use crate::domain::platform::ToolRole;
        use crate::umo::Umo;
        let var = |n: &str| std::env::var(n).unwrap();
        let (pack, root) = (PathBuf::from(var("MOMW_TEST_PACK")), PathBuf::from(var("MOMW_TEST_INSTANCE")));
        let platform = crate::pack::current_platform().unwrap();
        let tool = |role: ToolRole| {
            let spec = platform.tool_layout().into_iter().find(|s| s.role == role).unwrap();
            spec.rel_path.split('/').fold(pack.clone(), |acc, c| acc.join(c))
        };
        let umo = Umo::in_folder(platform.os, tool(ToolRole::Umo), tool(ToolRole::Tes3cmd), &root);
        let r = Records::ask(&umo, &var("MOMW_TEST_LIST")).unwrap();
        println!("{} mods, {} wanted", r.mods.len(), r.wanted.len());
        println!("{:?}", storage(&root.join("mods"), &umo.cache_dir(), Some(&r)));
        for a in archives(&umo.cache_dir()).iter().filter(|a| r.is_old(&a.folder, &a.stem)) {
            println!("old: {}/{}", a.folder, a.stem);
        }
        println!("{:?}", delete(&umo.cache_dir(), Which::Old, Some(&r)));
        println!("{:?}", delete(&umo.cache_dir(), Which::All, Some(&r)));
    }
}
