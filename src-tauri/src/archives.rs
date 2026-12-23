//! One folder of downloads shared by several mod lists.
//!
//! umo keeps each list's downloads in its own cache, named
//! `archive-cache/<mod>/<file>_<version>.archive`. The shared folder uses the
//! same layout. Before Install the files a list wants are put into its cache
//! as hard links, and umo takes them after checking their size and checksum,
//! without downloading or asking Nexus for a link. After Install the list's new
//! downloads are linked into the shared folder.
//!
//! Only finished downloads are linked, and umo never writes into one: a new
//! download is made under another name and renamed, so a link can't be changed
//! through another list. Each list keeps its own `cache.db`. A hard link is a
//! whole file, so a Portable folder stays complete. Across drives a link isn't
//! possible: the file is copied into the list instead, and nothing from that
//! list is added to the shared folder.

use std::collections::HashMap;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use serde::Serialize;

use crate::downloads::{archives, Archive, Deleted};
use crate::instance::new_id;

const DIR: &str = "archive-cache";
const NOTE: &str = "README.txt";

/// What the system says about a file.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Facts {
    volume: u64,
    index: u64,
    /// Names the file has.
    pub links: u64,
}

impl Facts {
    fn same_file(&self, o: &Facts) -> bool {
        (self.volume, self.index) == (o.volume, o.index)
    }
}

#[cfg(unix)]
pub(crate) fn facts(p: &Path) -> Option<Facts> {
    use std::os::unix::fs::MetadataExt;
    let m = fs::symlink_metadata(p).ok()?;
    m.is_file().then(|| Facts { volume: m.dev(), index: m.ino(), links: m.nlink() })
}

#[cfg(windows)]
pub(crate) fn facts(p: &Path) -> Option<Facts> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION};
    if !fs::symlink_metadata(p).ok()?.is_file() {
        return None;
    }
    let f = fs::File::open(p).ok()?;
    // SAFETY: the handle stays open for the call, and `info` is plain data
    // that the call fills in.
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    let ok = unsafe { GetFileInformationByHandle(f.as_raw_handle() as _, &mut info) };
    (ok != 0).then(|| Facts {
        volume: u64::from(info.dwVolumeSerialNumber),
        index: (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow),
        links: u64::from(info.nNumberOfLinks),
    })
}

/// Where an archive of a list's cache goes in `root` (a cache or the shared folder).
pub(crate) fn place(root: &Path, a: &Archive) -> PathBuf {
    root.join(DIR).join(&a.folder).join(a.path.file_name().unwrap_or_default())
}

fn temp_next_to(p: &Path) -> PathBuf {
    p.with_file_name(format!(".momw-{}.tmp", new_id()))
}

/// Makes `to` another name for `from`, replacing what is there.
fn link_over(from: &Path, to: &Path) -> io::Result<()> {
    if let Some(dir) = to.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = temp_next_to(to);
    fs::hard_link(from, &tmp)?;
    fs::rename(&tmp, to).inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })
}

/// Copies under a temporary name first, so a half copy is never taken for a
/// download.
fn copy_to(from: &Path, to: &Path) -> io::Result<()> {
    if let Some(dir) = to.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = temp_next_to(to);
    let done = fs::copy(from, &tmp).and_then(|_| fs::rename(&tmp, to));
    if done.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    done
}

fn same_content(a: &Path, b: &Path) -> bool {
    let (Ok(mut x), Ok(mut y)) = (fs::File::open(a), fs::File::open(b)) else { return false };
    let (mut bx, mut by) = (vec![0u8; 1 << 20], vec![0u8; 1 << 20]);
    loop {
        let n = match x.read(&mut bx) {
            Ok(n) => n,
            Err(_) => return false,
        };
        if n == 0 {
            return y.read(&mut by[..1]).is_ok_and(|m| m == 0);
        }
        if y.read_exact(&mut by[..n]).is_err() || bx[..n] != by[..n] {
            return false;
        }
    }
}

/// Makes the shared folder and says what it is for.
pub fn prepare(store: &Path) -> Result<(), String> {
    fs::create_dir_all(store.join(DIR)).map_err(|e| format!("Couldn't create {}: {e}", store.display()))?;
    let note = "Downloads shared by the mod lists of MOMW Tools GUI. The lists hold links to these files, \
                so they take no extra space. Use Settings in the app to remove downloads no list uses.\n";
    if !store.join(NOTE).exists() {
        let _ = fs::write(store.join(NOTE), note);
    }
    Ok(())
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Taken {
    /// Linked into the list.
    pub linked: usize,
    /// Copied, because the list is on another drive.
    pub copied: usize,
    pub bytes: u64,
}

/// Puts the shared copies of the files a list wants into its cache. Files the
/// list already has are left alone.
pub fn take(store: &Path, cache: &Path, wants: &dyn Fn(&str, &str) -> bool, stop: &AtomicBool) -> Taken {
    let mut out = Taken::default();
    for a in archives(store).iter().filter(|a| a.finished() && wants(&a.folder, &a.stem)) {
        if stop.load(Ordering::SeqCst) {
            break;
        }
        let to = place(cache, a);
        if fs::symlink_metadata(&to).is_ok() {
            continue;
        }
        if let Some(dir) = to.parent() {
            if fs::create_dir_all(dir).is_err() {
                continue;
            }
        }
        if fs::hard_link(&a.path, &to).is_ok() {
            out.linked += 1;
        } else if copy_to(&a.path, &to).is_ok() {
            out.copied += 1;
        } else {
            continue;
        }
        out.bytes += a.bytes;
    }
    out
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Given {
    /// New in the shared folder.
    pub added: usize,
    /// Copies the list had of files already shared, now linked instead.
    pub merged: usize,
    /// Space freed by those.
    pub freed: u64,
    /// On another drive, so not shared.
    pub elsewhere: usize,
}

/// Links a list's finished downloads into the shared folder. With `compare`,
/// a separate copy of a file that is already shared is checked byte by byte
/// and, if equal, replaced by a link: this frees space, but takes a while.
/// Without it only the size is compared. If the two differ, the list's copy
/// is kept in both places: umo checked it more recently.
pub fn give(store: &Path, cache: &Path, compare: bool, stop: &AtomicBool) -> Given {
    let mut out = Given::default();
    for a in archives(cache).iter().filter(|a| a.finished()) {
        if stop.load(Ordering::SeqCst) {
            break;
        }
        let to = place(store, a);
        let Some(mine) = facts(&a.path) else { continue };
        let Some(there) = facts(&to) else {
            if fs::symlink_metadata(&to).is_ok() {
                continue;
            }
            let made = to.parent().is_some_and(|d| fs::create_dir_all(d).is_ok());
            if made && fs::hard_link(&a.path, &to).is_ok() {
                out.added += 1;
            } else {
                out.elsewhere += 1;
            }
            continue;
        };
        if mine.same_file(&there) {
            continue;
        }
        if mine.volume != there.volume {
            out.elsewhere += 1;
            continue;
        }
        let size = |p: &Path| fs::metadata(p).map(|m| m.len()).ok();
        let same_size = size(&to) == Some(a.bytes);
        if same_size && !compare {
            continue;
        }
        if same_size && same_content(&a.path, &to) {
            if link_over(&to, &a.path).is_ok() {
                out.merged += 1;
                // Only freed if nothing else used the list's copy.
                if mine.links == 1 {
                    out.freed += a.bytes;
                }
            }
        } else if link_over(&a.path, &to).is_ok() {
            out.added += 1;
        }
    }
    out
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StoreInfo {
    pub files: usize,
    pub bytes: u64,
    /// Files no mod list links to.
    pub unused_files: usize,
    pub unused_bytes: u64,
}

fn unused(a: &Archive) -> bool {
    facts(&a.path).is_some_and(|f| f.links <= 1)
}

pub fn info(store: &Path) -> StoreInfo {
    let mut out = StoreInfo::default();
    for a in archives(store).iter().filter(|a| a.finished()) {
        out.files += 1;
        out.bytes += a.bytes;
        if unused(a) {
            out.unused_files += 1;
            out.unused_bytes += a.bytes;
        }
    }
    out
}

/// Deletes the shared files no list links to.
pub fn remove_unused(store: &Path) -> Deleted {
    let mut out = Deleted::default();
    for a in archives(store).iter().filter(|a| a.finished() && unused(a)) {
        if fs::remove_file(&a.path).is_ok() {
            out.bytes += a.bytes;
            if let Some(dir) = a.path.parent() {
                let _ = fs::remove_dir(dir);
            }
        } else {
            out.failed += 1;
        }
    }
    out
}

/// Space taken by separate copies of the same download in these folders
/// (caches, or the shared folder), going by name and size.
pub fn duplicates(folders: &[PathBuf]) -> u64 {
    // Mod, file and size: the separate files (volume, index) with that name.
    type Copies = HashMap<(u64, u64), u64>;
    let mut groups: HashMap<(String, String, u64), Copies> = HashMap::new();
    for f in folders {
        for a in archives(f).iter().filter(|a| a.finished()) {
            if let Some(x) = facts(&a.path) {
                let key = (a.folder.clone(), a.stem.clone(), a.bytes);
                groups.entry(key).or_default().insert((x.volume, x.index), a.bytes);
            }
        }
    }
    groups.into_values().map(|g| g.values().sum::<u64>() - g.values().max().copied().unwrap_or(0)).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Temp(PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn put(p: PathBuf, text: &str) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }

    fn links(p: &Path) -> u64 {
        facts(p).unwrap().links
    }

    fn set_up() -> (Temp, PathBuf, PathBuf, PathBuf) {
        let t = Temp(std::env::temp_dir().join(format!("momw-arc-{}", new_id())));
        let (store, a, b) = (t.0.join("store"), t.0.join("a"), t.0.join("b"));
        prepare(&store).unwrap();
        (t, store, a, b)
    }

    static NO: AtomicBool = AtomicBool::new(false);

    #[test]
    fn a_download_is_kept_once_and_used_by_both_lists() {
        let (_t, store, a, b) = set_up();
        put(a.join("archive-cache/Nice/Main_2.archive"), "main");
        put(a.join("archive-cache/Nice/Half_1.archive.part"), "ha");
        put(a.join("archive-cache/Other/Extra_1.archive"), "extra");
        let given = give(&store, &a, false, &NO);
        assert_eq!(given, Given { added: 2, ..Default::default() });
        assert!(!store.join("archive-cache/Nice/Half_1.archive.part").exists(), "half downloads stay");
        assert_eq!(links(&store.join("archive-cache/Nice/Main_2.archive")), 2);
        // Again: nothing new.
        assert_eq!(give(&store, &a, true, &NO), Given::default());

        // The second list wants one of them, in this version only.
        let wants = |m: &str, s: &str| (m, s) == ("Nice", "Main_2") || (m, s) == ("Nice", "Main_3");
        let taken = take(&store, &b, &wants, &NO);
        assert_eq!(taken, Taken { linked: 1, copied: 0, bytes: 4 });
        let got = b.join("archive-cache/Nice/Main_2.archive");
        assert_eq!(fs::read_to_string(&got).unwrap(), "main");
        assert_eq!(links(&got), 3);
        assert!(!b.join("archive-cache/Other").exists());
        assert_eq!(take(&store, &b, &wants, &NO), Taken::default(), "already there");

        // Space: shown as shared, and deleting it here frees nothing.
        let s = crate::downloads::storage(&b.join("mods"), &b, None);
        assert_eq!(s.shared_bytes, 4);
        let d = crate::downloads::delete(&b, crate::downloads::Which::All, None).unwrap();
        assert_eq!((d.bytes, d.shared), (0, 4));
        assert_eq!(fs::read_to_string(store.join("archive-cache/Nice/Main_2.archive")).unwrap(), "main");
    }

    #[test]
    fn separate_copies_become_one() {
        let (_t, store, a, b) = set_up();
        put(a.join("archive-cache/Nice/Main_2.archive"), "main");
        put(b.join("archive-cache/Nice/Main_2.archive"), "main");
        put(b.join("archive-cache/Nice/Odd_1.archive"), "new!");
        put(a.join("archive-cache/Nice/Odd_1.archive"), "old?");
        assert_eq!(duplicates(&[a.clone(), b.clone()]), 8);
        give(&store, &a, false, &NO);
        // Without comparing, same-size files are left alone.
        assert_eq!(give(&store, &b, false, &NO), Given::default());
        let given = give(&store, &b, true, &NO);
        assert_eq!(given, Given { added: 1, merged: 1, freed: 4, elsewhere: 0 });
        assert_eq!(links(&b.join("archive-cache/Nice/Main_2.archive")), 3);
        // They differed: the shared folder now has b's, and a keeps its own.
        let odd = |r: &Path| fs::read_to_string(r.join("archive-cache/Nice/Odd_1.archive")).unwrap();
        assert_eq!((odd(&store), odd(&a), odd(&b)), ("new!".into(), "old?".into(), "new!".into()));
        assert_eq!(duplicates(&[a.clone(), b.clone(), store.clone()]), 4, "only the differing one");
        // Different sizes are replaced even without comparing.
        // umo puts a new download in place under another name, never writing into the old one.
        fs::remove_file(a.join("archive-cache/Nice/Main_2.archive")).unwrap();
        put(a.join("archive-cache/Nice/Main_2.archive"), "main, fixed");
        assert_eq!(give(&store, &a, false, &NO).added, 1);
        assert_eq!(
            fs::read_to_string(store.join("archive-cache/Nice/Main_2.archive")).unwrap(),
            "main, fixed"
        );
    }

    #[test]
    fn unused_downloads_can_be_removed() {
        let (_t, store, a, _b) = set_up();
        put(a.join("archive-cache/Nice/Main_2.archive"), "main");
        put(a.join("archive-cache/Nice/Gone_1.archive"), "gone");
        give(&store, &a, false, &NO);
        fs::remove_file(a.join("archive-cache/Nice/Gone_1.archive")).unwrap();
        assert_eq!(info(&store), StoreInfo { files: 2, bytes: 8, unused_files: 1, unused_bytes: 4 });
        assert_eq!(remove_unused(&store), Deleted { bytes: 4, shared: 0, failed: 0 });
        assert!(store.join("archive-cache/Nice/Main_2.archive").exists());
        assert!(!store.join("archive-cache/Nice/Gone_1.archive").exists());
        assert!(store.join(NOTE).is_file());
    }

    #[test]
    fn stopping_stops() {
        let (_t, store, a, _b) = set_up();
        put(a.join("archive-cache/Nice/Main_2.archive"), "main");
        assert_eq!(give(&store, &a, false, &AtomicBool::new(true)), Given::default());
    }

    /// A list on another drive gets copies, and its downloads aren't shared.
    /// MOMW_OTHER_DRIVE: an empty folder on another drive than the temp folder.
    #[test]
    #[ignore]
    fn another_drive_gets_copies() {
        let (_t, store, a, _b) = set_up();
        let other = Temp(PathBuf::from(std::env::var("MOMW_OTHER_DRIVE").unwrap()).join(new_id()));
        put(a.join("archive-cache/Nice/Main_2.archive"), "main");
        give(&store, &a, false, &NO);
        let taken = take(&store, &other.0, &|_, _| true, &NO);
        assert_eq!(taken, Taken { linked: 0, copied: 1, bytes: 4 });
        let got = other.0.join("archive-cache/Nice/Main_2.archive");
        assert_eq!((fs::read_to_string(&got).unwrap(), links(&got)), ("main".into(), 1));
        put(other.0.join("archive-cache/Nice/New_1.archive"), "new");
        let given = give(&store, &other.0, true, &NO);
        assert_eq!(given, Given { elsewhere: 2, ..Default::default() });
        assert!(!store.join("archive-cache/Nice/New_1.archive").exists());
    }
}
