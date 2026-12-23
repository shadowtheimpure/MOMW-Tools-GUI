//! Brings a setup made directly with umo into a new mod list of this app.
//!
//! umo leaves a mod alone only if its folder is there and its record in
//! `cache.db` equals the list's details. Without the record it deletes the
//! folder and starts that mod over. So finished mods are copied together with
//! their records. The records hold no folder paths, so they work anywhere.
//!
//! The mods are copied, not linked, because umo changes them in place.
//! Downloads are linked where possible, as in `archives`. The original folders
//! are only read, and umo's settings file, which holds the Nexus key, is never
//! opened. Only this list's finished mods are taken from the records: not the
//! other lists, and not the temporary Nexus links.
//!
//! Mods are copied to a folder beside the final one and moved into place at the
//! end, so a stopped import can be continued and never looks like an install.

#[cfg(test)]
mod tests;

use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use rusqlite::{Connection, ErrorCode, OpenFlags, OptionalExtension};
use serde::Serialize;
use serde_json::{Map, Value};

use crate::archives;
use crate::downloads::{archives as archives_in, Archive};
use crate::instance::create::{self, copy_all, done_bytes, walk, CopyProgress, Item, SPARE_BYTES};
use crate::instance::{new_id, update, Instance};
use crate::umo::Umo;

/// Unfinished copies. Short, because Windows limits the length of a path.
const STAGING: &str = ".import";
const DB: &str = "cache.db";
/// The row of `cache.db` with what is installed.
const INSTALLED: i64 = 5;
/// umo listens here while it downloads.
const UMO_PORT: u16 = 6666;
const UMO_RUNS: &str = "umo is running. Wait for it to finish, or stop it with Ctrl+C, then try again.";
const STOPPED: &str = "Stopped. What was copied is kept. To continue, import from the same folders again. If you click Install instead, the unfinished copy is removed.";

/// What an import would bring.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    pub mods: usize,
    pub mods_bytes: u64,
    /// In the records, but not finished, so these are installed again.
    pub unfinished: usize,
    /// Without them no mod can be kept.
    pub has_records: bool,
    pub downloads: usize,
    pub downloads_bytes: u64,
    /// Copied by an import that was stopped.
    pub done_bytes: u64,
    /// Space still needed, without the spare room.
    pub need_bytes: u64,
    pub free_bytes: u64,
    pub problem: Option<String>,
}

#[derive(Default)]
struct Scan {
    /// This list's records of the mods to copy.
    records: Map<String, Value>,
    /// Folders of those mods, inside the list's folder.
    folders: BTreeSet<PathBuf>,
    items: Vec<Item>,
    unfinished: usize,
    has_records: bool,
    downloads: Vec<Archive>,
}

/// Where umo keeps its records and downloads, unless told otherwise. `base` is
/// the system's folder for such files.
pub fn usual_cache(base: &Path, windows: bool) -> Option<PathBuf> {
    let dir = base.join("umomwd");
    let dir = if windows { dir.join("umomwd").join("Cache") } else { dir };
    is_cache(&dir).then_some(dir)
}

fn is_cache(dir: &Path) -> bool {
    dir.join(DB).is_file() || dir.join("archive-cache").is_dir()
}

/// The user may choose the folder itself, one above it, or one inside it.
fn find_cache(chosen: &Path) -> Result<PathBuf, String> {
    let inner = chosen.join("umomwd").join("Cache");
    [
        Some(chosen.to_path_buf()),
        Some(chosen.join("umomwd").join("umomwd").join("Cache")),
        Some(inner),
        Some(chosen.join("umomwd")),
        chosen.parent().filter(|_| chosen.ends_with("archive-cache")).map(Path::to_path_buf),
    ]
    .into_iter()
    .flatten()
    .find(|d| is_cache(d))
    .ok_or_else(|| {
        format!(
            "{} isn't umo's cache folder. It has a cache.db file or an archive-cache folder in it.",
            chosen.display()
        )
    })
}

/// The list's folder: the chosen one, or inside it.
fn find_mods(chosen: &Path, list: &str) -> Result<PathBuf, String> {
    let inside = chosen.join(list);
    if inside.is_dir() {
        return Ok(inside);
    }
    if chosen.is_dir() && chosen.file_name().is_some_and(|n| n == list) {
        return Ok(chosen.to_path_buf());
    }
    Err(format!(
        "{} has no folder named “{list}”. Choose the folder where umo put its mods.",
        chosen.display()
    ))
}

struct TempDir(PathBuf);
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn query(db: &Path) -> rusqlite::Result<Option<String>> {
    let c = Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    c.busy_timeout(Duration::from_millis(500))?;
    c.query_row("SELECT data FROM cache WHERE id = ?1", [INSTALLED], |r| r.get(0)).optional()
}

/// What umo recorded as installed for a list. `None` without records.
fn read_records(cache: &Path, list: &str) -> Result<Option<Map<String, Value>>, String> {
    let db = cache.join(DB);
    if !db.is_file() {
        return Ok(None);
    }
    let bad = |e: String| format!("Couldn't read umo's records in {}: {e}", db.display());
    let beside = |end: &str| cache.join(format!("{DB}{end}"));
    // Opening a database with a `-wal` file would write next to it.
    let direct = if beside("-wal").exists() { None } else { Some(query(&db)) };
    let text = match direct {
        Some(Ok(t)) => t,
        Some(Err(e))
            if matches!(e.sqlite_error_code(), Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked)) =>
        {
            return Err(UMO_RUNS.into())
        }
        // Left over from a crash: SQLite repairs it, so work on a copy.
        _ => {
            let tmp = TempDir(std::env::temp_dir().join(format!("momw-import-{}", new_id())));
            fs::create_dir_all(&tmp.0).map_err(|e| bad(e.to_string()))?;
            for end in ["", "-journal", "-wal"] {
                if beside(end).is_file() {
                    fs::copy(beside(end), tmp.0.join(format!("{DB}{end}")))
                        .map_err(|e| bad(e.to_string()))?;
                }
            }
            let copy = tmp.0.join(DB);
            Connection::open(&copy)
                .and_then(|c| {
                    c.query_row("SELECT data FROM cache WHERE id = ?1", [INSTALLED], |r| r.get(0)).optional()
                })
                .map_err(|e| bad(e.to_string()))?
        }
    };
    let Some(text) = text else { return Ok(None) };
    let all: Value = serde_json::from_str(&text).map_err(|e| bad(e.to_string()))?;
    Ok(all.get(list).and_then(Value::as_object).cloned())
}

/// Adds the records of a list to a cache, made if needed.
fn write_records(cache: &Path, list: &str, records: &Map<String, Value>) -> Result<(), String> {
    let run = || -> Result<(), Box<dyn std::error::Error>> {
        fs::create_dir_all(cache)?;
        let mut c = Connection::open(cache.join(DB))?;
        let t = c.transaction()?;
        // The same table umo makes.
        t.execute_batch(
            "CREATE TABLE IF NOT EXISTS cache (
               id       INTEGER   PRIMARY KEY,
               data     JSON      DEFAULT '{}',
               modified DATETIME  DEFAULT CURRENT_TIMESTAMP,
               created  DATETIME  DEFAULT CURRENT_TIMESTAMP
             )",
        )?;
        let old: Option<String> =
            t.query_row("SELECT data FROM cache WHERE id = ?1", [INSTALLED], |r| r.get(0)).optional()?;
        let mut all: Map<String, Value> = match old {
            Some(o) => serde_json::from_str(&o)?,
            None => Map::new(),
        };
        all.insert(list.into(), Value::Object(records.clone()));
        t.execute(
            "INSERT INTO cache (id, data) VALUES (?1, ?2)
             ON CONFLICT (id) DO UPDATE SET data = excluded.data, modified = CURRENT_TIMESTAMP",
            (INSTALLED, Value::Object(all).to_string()),
        )?;
        t.commit()?;
        Ok(())
    };
    run().map_err(|e| format!("Couldn't save umo's records: {e}"))
}

/// The mod's own folder inside its category, from a record's `extract_to`,
/// such as `Mod/main`. `None` if it could lead anywhere else.
fn mod_folder(extract_to: &str) -> Option<PathBuf> {
    let text = extract_to.replace('\\', "/");
    let mut parts = Path::new(&text).components();
    let Some(Component::Normal(first)) = parts.next() else { return None };
    parts.all(|p| matches!(p, Component::Normal(_) | Component::CurDir)).then(|| PathBuf::from(first))
}

/// A mod's folders, if umo finished all its files.
fn finished_folders(files: &Value) -> Option<BTreeSet<PathBuf>> {
    let files = files.as_object().filter(|f| !f.is_empty())?;
    let is = |f: &Value, k: &str| f.get(k).and_then(Value::as_bool) == Some(true);
    files
        .values()
        .map(|f| {
            let to = f.get("mod_data")?.get("extract_to")?.as_str()?;
            (is(f, "extracted") && is(f, "actions_done")).then(|| mod_folder(to))?
        })
        .collect()
}

fn real_dir(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok_and(|m| m.is_dir())
}

fn scan(mods: Option<&Path>, cache: Option<&Path>, list: &str) -> Result<Scan, String> {
    let mut out = Scan::default();
    let records = cache.map(|c| read_records(c, list)).transpose()?.flatten();
    out.has_records = records.is_some();
    let known: Option<HashSet<String>> = records.as_ref().map(|r| r.keys().cloned().collect());

    let mut categories = vec![];
    if let Some(m) = mods {
        let err = |e: std::io::Error| format!("Couldn't read {}: {e}", m.display());
        for e in fs::read_dir(m).map_err(err)? {
            let e = e.map_err(err)?;
            if real_dir(&e.path()) {
                categories.push(PathBuf::from(e.file_name()));
            }
        }
    }
    'mods: for (name, mut files) in records.into_iter().flatten() {
        let mut items = vec![];
        let mut folders = BTreeSet::new();
        // The records don't say which category a mod is in.
        for folder in finished_folders(&files).unwrap_or_default() {
            let places: Vec<PathBuf> = categories
                .iter()
                .map(|c| c.join(&folder))
                .filter(|p| mods.is_some_and(|m| real_dir(&m.join(p))))
                .collect();
            if places.is_empty() {
                out.unfinished += 1;
                continue 'mods;
            }
            for place in places {
                // Two mods can share a folder.
                if out.folders.contains(&place) || !folders.insert(place.clone()) {
                    continue;
                }
                let mut links = 0;
                walk(
                    &mods.unwrap_or(Path::new("")).join(&place),
                    &place,
                    None,
                    false,
                    &mut items,
                    &mut links,
                )?;
                if links > 0 {
                    // It wouldn't be whole without them.
                    out.unfinished += 1;
                    continue 'mods;
                }
            }
        }
        if finished_folders(&files).is_none() {
            out.unfinished += 1;
            continue;
        }
        for f in files.as_object_mut().into_iter().flat_map(|f| f.values_mut()) {
            // Newer versions of umo keep a full path in it.
            f.as_object_mut().map(|f| f.remove("wrapper"));
        }
        out.items.extend(items);
        out.folders.extend(folders);
        out.records.insert(name, files);
    }
    if let Some(c) = cache {
        out.downloads = archives_in(c);
        out.downloads.retain(|a| a.finished() && known.as_ref().is_none_or(|k| k.contains(&a.folder)));
    }
    Ok(out)
}

/// Why nothing can be imported into this list now.
fn refuse(inst: &Instance) -> Option<String> {
    let dir = inst.paths().mods.join(&inst.record.mod_list);
    let used = fs::read_dir(&dir).is_ok_and(|mut d| d.next().is_some());
    (used || update::installed(inst).is_some() || update::is_changing(inst) || update::is_complete(inst)).then(|| {
        "This mod list already has mods. Import into a new one: create it on the “Choose a mod list” screen.".into()
    })
}

/// Checks the chosen folders against the list's own.
fn sources(
    inst: &Instance,
    umo: &Umo,
    mods: Option<&Path>,
    cache: Option<&Path>,
) -> Result<(Option<PathBuf>, Option<PathBuf>), String> {
    if mods.is_none() && cache.is_none() {
        return Err("Choose your umo folders first.".into());
    }
    let mods = mods.map(|m| find_mods(m, &inst.record.mod_list)).transpose()?;
    let cache = cache.map(find_cache).transpose()?;
    let real = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    let p = inst.paths();
    let own: Vec<PathBuf> = [&p.mods, &umo.cache_dir()].map(|d| real(d)).to_vec();
    for from in mods.iter().chain(&cache).map(|d| real(d)) {
        if own.iter().any(|o| o.starts_with(&from) || from.starts_with(o)) {
            return Err(
                "These folders belong to this mod list. Choose the folders of your other setup.".into()
            );
        }
    }
    Ok((mods, cache))
}

/// Unfinished mods still need their downloads. Finished ones don't, so those
/// aren't worth a real copy.
fn worth_copying(s: &Scan, a: &Archive) -> bool {
    !s.records.contains_key(&a.folder)
}

/// What an import would bring, and whether it fits. Changes nothing.
pub fn inspect(
    inst: &Instance,
    umo: &Umo,
    mods: Option<&Path>,
    cache: Option<&Path>,
    same_drive: &dyn Fn(&Path, &Path) -> bool,
) -> Result<Found, String> {
    if let Some(problem) = refuse(inst) {
        return Err(problem);
    }
    let (mods, cache) = sources(inst, umo, mods, cache)?;
    let s = scan(mods.as_deref(), cache.as_deref(), &inst.record.mod_list)?;
    let p = inst.paths();
    let linked = cache.as_ref().is_some_and(|c| same_drive(c, &p.downloads));
    let taken: Vec<&Archive> = s.downloads.iter().filter(|a| linked || worth_copying(&s, a)).collect();
    let downloads_bytes = taken.iter().map(|a| a.bytes).sum();
    let mods_bytes = s.items.iter().map(|i| i.bytes).sum();
    let done = done_bytes(&s.items, &p.mods.join(STAGING));
    let copied = if linked { 0 } else { downloads_bytes };
    let mut found = Found {
        mods: s.records.len(),
        mods_bytes,
        unfinished: s.unfinished,
        has_records: s.has_records,
        downloads: taken.len(),
        downloads_bytes,
        done_bytes: done,
        need_bytes: mods_bytes - done + copied,
        free_bytes: create::free_space(&p.mods)?,
        problem: None,
    };
    found.problem = if found.mods == 0 && found.downloads == 0 {
        Some("There is nothing to import for this mod list in these folders.".into())
    } else if found.need_bytes + SPARE_BYTES > found.free_bytes {
        Some("There isn't enough free space on the drive of this mod list.".into())
    } else {
        None
    };
    Ok(found)
}

/// Removes files that aren't part of this import, left by an earlier one.
fn prune(dir: &Path, rel: &Path, keep: &HashSet<&Path>) -> std::io::Result<()> {
    for e in fs::read_dir(dir)? {
        let e = e?;
        let rel = rel.join(e.file_name());
        if e.file_type()?.is_dir() {
            prune(&e.path(), &rel, keep)?;
        } else if !keep.contains(rel.as_path()) {
            fs::remove_file(e.path())?;
        }
    }
    Ok(())
}

/// Moves a finished copy into place. Virus scanners on Windows can hold a new
/// file for a moment.
fn move_into_place(from: &Path, to: &Path) -> Result<(), String> {
    let mut tries = 0;
    loop {
        match fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(_) if tries < 10 => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(300));
            }
            Err(e) => {
                return Err(format!(
                    "Couldn't move the copied mods into place: {e}. Import again to continue."
                ))
            }
        }
    }
}

/// Removes what a stopped import left. Only this app makes these folders.
pub fn clear_unfinished(inst: &Instance, umo: &Umo) {
    for dir in [inst.paths().mods.join(STAGING), umo.cache_dir().join(STAGING)] {
        if real_dir(&dir) {
            let _ = fs::remove_dir_all(dir);
        }
    }
}

/// Imports, and returns what was brought.
pub fn run(
    inst: &Instance,
    umo: &Umo,
    mods: Option<&Path>,
    cache: Option<&Path>,
    stop: &AtomicBool,
    on_progress: &mut dyn FnMut(CopyProgress),
) -> Result<Found, String> {
    if let Some(problem) = refuse(inst) {
        return Err(problem);
    }
    if TcpStream::connect_timeout(
        &SocketAddr::from((Ipv4Addr::LOCALHOST, UMO_PORT)),
        Duration::from_millis(300),
    )
    .is_ok()
    {
        return Err(UMO_RUNS.into());
    }
    let list = &inst.record.mod_list;
    let (mods, cache) = sources(inst, umo, mods, cache)?;
    let s = scan(mods.as_deref(), cache.as_deref(), list)?;
    if s.records.is_empty() && s.downloads.is_empty() {
        return Err("There is nothing to import for this mod list in these folders.".into());
    }
    let stopped = || stop.load(Ordering::SeqCst);
    let (own_mods, own_cache) = (inst.paths().mods, umo.cache_dir());
    let (new_mods, new_files) = (own_mods.join(STAGING), own_cache.join(STAGING));

    // Links first: they take no space.
    let mut found = Found { mods: s.records.len(), unfinished: s.unfinished, ..Default::default() };
    let mut copies: Vec<(Item, PathBuf)> = vec![];
    for a in &s.downloads {
        if stopped() {
            return Err(STOPPED.into());
        }
        let to = archives::place(&own_cache, a);
        if fs::symlink_metadata(&to).is_ok() {
            continue;
        }
        let made = to.parent().map_or(Ok(()), fs::create_dir_all);
        made.map_err(|e| format!("Couldn't create {}: {e}", to.display()))?;
        if fs::hard_link(&a.path, &to).is_err() {
            if !worth_copying(&s, a) {
                continue;
            }
            let name = to.strip_prefix(&own_cache).unwrap_or(&to).to_path_buf();
            copies.push((Item::file(a.path.clone(), name, a.bytes), to));
        }
        found.downloads += 1;
        found.downloads_bytes += a.bytes;
    }
    let files: Vec<Item> = copies.iter().map(|(i, _)| i.clone()).collect();
    let size = |l: &[Item]| l.iter().map(|i| i.bytes).sum::<u64>();
    found.mods_bytes = size(&s.items);
    let total = found.mods_bytes + size(&files);
    let need = total - done_bytes(&s.items, &new_mods) - done_bytes(&files, &new_files);
    if need + SPARE_BYTES > create::free_space(&own_mods)? {
        return Err(
            "There isn't enough free space on the drive of this mod list. Free some space, then try again."
                .into(),
        );
    }

    let mut copy = |items: &[Item], before: u64, root: &Path| {
        copy_all(items, before, total, root, stop, on_progress).map_err(|e| {
            if stopped() {
                STOPPED.to_string()
            } else {
                e
            }
        })
    };
    copy(&files, 0, &new_files)?;
    for (item, to) in &copies {
        move_into_place(&new_files.join(&item.to), to)?;
    }
    copy(&s.items, size(&files), &new_mods)?;

    if !s.records.is_empty() {
        let place = own_mods.join(list);
        let err = |e: std::io::Error| format!("Couldn't finish the copied mods: {e}");
        for f in &s.folders {
            fs::create_dir_all(new_mods.join(f)).map_err(err)?;
        }
        prune(&new_mods, Path::new(""), &s.items.iter().map(|i| i.to.as_path()).collect()).map_err(err)?;
        if real_dir(&place) {
            // Empty, or `refuse` would have said so.
            fs::remove_dir(&place).map_err(err)?;
        }
        move_into_place(&new_mods, &place)?;
        if let Err(e) = write_records(&own_cache, list, &s.records) {
            // Without its records an install would delete the copy.
            let _ = fs::rename(&place, &new_mods);
            return Err(e);
        }
    }
    clear_unfinished(inst, umo);
    Ok(found)
}
