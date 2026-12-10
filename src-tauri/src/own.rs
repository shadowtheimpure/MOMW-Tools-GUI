//! Mods the user added to a list.
//!
//! The app keeps a copy next to the list's own folder, so umo never touches it
//! and a Portable folder stays complete. Configure puts them in `openmw.cfg`.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use serde::{Deserialize, Serialize};

use crate::domain::archive_rules::{normalize_entry_path, EntryKind, Inspection, RawEntry};
use crate::domain::openmw_cfg::{entries, path_too_long, AbsPath, PathStyle};
use crate::instance::create::free_space;
use crate::instance::{new_id, write_atomic, Instance};
use crate::lists::ListMod;
use crate::pack::{archive, sevenzip};
use crate::skip::{mark_pending, masters};

const FILE: &str = "own.json";
/// Made by the tools from everything else, so they stay last.
pub(crate) const MADE_BY_TOOLS: [&str; 5] = [
    "delta-merged.omwaddon",
    "groundcover.omwaddon",
    "deleted_groundcover.omwaddon",
    "lumenaire.omwaddon",
    "s3lightfixes.omwaddon",
];
/// Where MOMW Configurator puts what the tools make. With a
/// `momw-customizations.toml` (Wraithguard writes one) it uses the second.
pub(crate) const TOOLS_FOLDERS: [&str; 2] = ["MOMWToolsPack", "MOMWToolsPackCustom"];

/// A folder the tools write their files into.
pub(crate) fn is_tools_folder(dir: &Path) -> bool {
    TOOLS_FOLDERS.iter().any(|t| dir.ends_with(t))
}

/// A file the tools make again on every Configure.
pub(crate) fn made_by_tools(name: &str) -> bool {
    MADE_BY_TOOLS.iter().any(|t| t.eq_ignore_ascii_case(name))
}
/// Subfolders that show a folder holds game files.
const GAME_FOLDERS: [&str; 18] = [
    "animations",
    "bookart",
    "distantland",
    "fonts",
    "icons",
    "l10n",
    "materials",
    "meshes",
    "music",
    "mygui",
    "particles",
    "scripts",
    "shaders",
    "sound",
    "splash",
    "textures",
    "vfs-mappings",
    "video",
];
const MAX_BYTES: u64 = 100 * 1024 * 1024 * 1024;
const MAX_FILES: usize = 500_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Use {
    Off,
    On,
    /// As grass: drawn, but can't be touched.
    Grass,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plugin {
    pub file: String,
    #[serde(rename = "use")]
    pub used: Use,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Folder {
    /// Inside the mod, with `/`. "" is the mod itself.
    pub path: String,
    pub on: bool,
    pub plugins: Vec<Plugin>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum At {
    End,
    Before,
    After,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    pub at: At,
    /// The list's mod to be next to.
    pub key: String,
}

/// In load order, for mods with the same place.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnMod {
    pub id: String,
    pub name: String,
    /// Name of the app's copy.
    pub dir: String,
    pub on: bool,
    pub folders: Vec<Folder>,
    pub place: Place,
}

/// Where the app's copies are.
pub fn home(inst: &Instance) -> PathBuf {
    inst.paths().mods.join(format!("own-{}", inst.record.mod_list))
}

fn plain(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('.') && !name.contains(['/', '\\', ':', '\n', '\r', '\0'])
}

/// The file may come with a Portable folder from somewhere else.
fn is_safe(m: &OwnMod) -> bool {
    let inner = |p: &str| p.is_empty() || p.split('/').all(|c| plain(c) && c != "..");
    plain(&m.dir) && m.folders.iter().all(|f| inner(&f.path) && f.plugins.iter().all(|p| plain(&p.file)))
}

/// An unreadable file is an error: going on would lose the user's mods.
pub fn load(inst: &Instance) -> Result<Vec<OwnMod>, String> {
    let file = inst.paths().state.join(FILE);
    let bytes = match fs::read(&file) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        other => other.map_err(|e| format!("Couldn't read {}: {e}.", file.display()))?,
    };
    let all: Vec<OwnMod> = serde_json::from_slice(&bytes)
        .map_err(|_| format!("The list of your own mods is damaged: {}", file.display()))?;
    Ok(all.into_iter().filter(is_safe).collect())
}

fn store(inst: &Instance, mods: &[OwnMod]) -> Result<(), String> {
    let state = inst.paths().state;
    fs::create_dir_all(&state).map_err(|e| format!("Couldn't create {}: {e}.", state.display()))?;
    mark_pending(inst)?;
    let json = serde_json::to_vec_pretty(mods).map_err(|e| e.to_string())?;
    write_atomic(&state.join(FILE), &json)
}

/// Save the user's choices. Names and folders can't be changed this way.
pub fn save(inst: &Instance, wanted: &[OwnMod]) -> Result<(), String> {
    let now = load(inst)?;
    let mut out: Vec<OwnMod> = vec![];
    for w in wanted {
        let Some(m) = now.iter().find(|m| m.id == w.id && !out.iter().any(|o| o.id == w.id)) else {
            return Err("Your mods have changed. Open this screen again.".into());
        };
        let mut m = m.clone();
        m.on = w.on;
        m.place = w.place.clone();
        for f in &mut m.folders {
            let Some(wf) = w.folders.iter().find(|x| x.path == f.path) else { continue };
            f.on = wf.on;
            for p in &mut f.plugins {
                if let Some(wp) = wf.plugins.iter().find(|x| x.file == p.file) {
                    p.used = wp.used;
                }
            }
        }
        out.push(m);
    }
    if out.len() != now.len() {
        return Err("Your mods have changed. Open this screen again.".into());
    }
    if out == now {
        return Ok(());
    }
    store(inst, &out)
}

/// Delete the app's copy for good.
pub fn remove(inst: &Instance, id: &str) -> Result<(), String> {
    let mut all = load(inst)?;
    let Some(i) = all.iter().position(|m| m.id == id) else {
        return Err("This mod isn't there any more.".into());
    };
    let m = all.remove(i);
    let dir = real_home(inst)?.join(&m.dir);
    // Out of the way first, so that it is all there or not there at all.
    let away = dir.with_file_name(format!(".removed-{}", new_id()));
    match fs::rename(&dir, &away) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            return Err(format!("Couldn't delete {}: {e}. Another program may be using it.", dir.display()))
        }
        _ => {}
    }
    if let Err(e) = store(inst, &all) {
        let _ = fs::rename(&away, &dir);
        return Err(e);
    }
    let _ = fs::remove_dir_all(&away);
    Ok(())
}

/// The folder with the copies. Never a link to somewhere else.
fn real_home(inst: &Instance) -> Result<PathBuf, String> {
    let home = home(inst);
    fs::create_dir_all(&home).map_err(|e| format!("Couldn't create {}: {e}.", home.display()))?;
    let (real, above) = (home.canonicalize(), inst.paths().mods.canonicalize());
    match (real, above) {
        (Ok(r), Ok(a)) if r.parent() == Some(a.as_path()) => Ok(home),
        _ => Err(format!("{} is a link to another place. Remove the link first.", home.display())),
    }
}

/// Copy a folder or archive in, and look at what is in it. `tool`: 7-Zip.
pub fn add(inst: &Instance, source: &Path, tool: &Path) -> Result<OwnMod, String> {
    let home = real_home(inst)?;
    // Left by a crash.
    for e in fs::read_dir(&home).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with(".adding-") || name.starts_with(".removed-") {
            let _ = fs::remove_dir_all(e.path());
        }
    }
    let stage = home.join(format!(".adding-{}", new_id()));
    let result = add_from(inst, source, tool, &home, &stage);
    if result.is_err() {
        let _ = fs::remove_dir_all(&stage);
    }
    result
}

fn add_from(
    inst: &Instance,
    source: &Path,
    tool: &Path,
    home: &Path,
    stage: &Path,
) -> Result<OwnMod, String> {
    let name = if source.is_dir() { source.file_name() } else { source.file_stem() };
    let name = name.map(|n| n.to_string_lossy().trim().to_string()).unwrap_or_default();
    let name = name.strip_suffix(".tar").unwrap_or(&name).to_string();
    if name.is_empty() {
        return Err("Choose a folder, not a whole drive.".into());
    }
    let mut all = load(inst)?;
    let taken = |d: &str| home.join(d).exists() || all.iter().any(|m| m.dir.eq_ignore_ascii_case(d));
    let short = folder_name(&name);
    let dir = (1..)
        .map(|n| if n == 1 { short.clone() } else { format!("{short} ({n})") })
        .find(|d| !taken(d))
        .unwrap_or_default();
    let to = home.join(&dir);

    let copy: Box<dyn FnOnce() -> Result<(), String>> = if source.is_dir() {
        let (real, above) = (source.canonicalize(), home.canonicalize());
        if let (Ok(r), Ok(a)) = (real, above) {
            if a.starts_with(&r) || r.starts_with(&a) {
                return Err("This folder is already part of this mod list. Choose another.".into());
            }
        }
        let mut files = vec![];
        walk(source, Path::new(""), &mut files)?;
        check_size(&to, files.iter().map(|(p, n)| (p.to_string_lossy().into_owned(), *n)).collect())?;
        let (source, stage) = (source.to_path_buf(), stage.to_path_buf());
        Box::new(move || {
            for (rel, _) in files {
                let target = stage.join(&rel);
                let err = |e: std::io::Error| format!("Couldn't copy {}: {e}.", rel.display());
                fs::create_dir_all(target.parent().unwrap_or(&stage)).map_err(err)?;
                fs::copy(source.join(&rel), &target).map_err(err)?;
                unlock(&target);
            }
            Ok(())
        })
    } else {
        let kind = sevenzip::detect(source);
        let (format, list) = match kind {
            Some(kind) => (None, sevenzip::list(tool, kind, source)?),
            None => {
                let format = archive::detect_format(source).map_err(|_| {
                    "The app can't open this file. It can add .zip, .7z, .rar and .tar.gz files. Unpack others yourself and add the folder."
                        .to_string()
                })?;
                (Some(format), archive::list(source)?.entries)
            }
        };
        let total = check_size(&to, safe_files(&list)?)?;
        let ins = Inspection { total_bytes: total, ..Default::default() };
        let (source, stage, tool) = (source.to_path_buf(), stage.to_path_buf(), tool.to_path_buf());
        Box::new(move || {
            if let Some(kind) = kind {
                sevenzip::extract(&tool, kind, &source, &stage)?;
                // 7-Zip wrote these, so look at what it really did.
                return only_plain_files(&stage, total);
            }
            let Some(format) = format else { return Ok(()) };
            let never = AtomicBool::new(false);
            archive::extract(&source, format, &ins, &stage, &mut |_, _, _| {}, &never).map(|_| ())
        })
    };
    fs::create_dir_all(stage).map_err(|e| format!("Couldn't create {}: {e}.", stage.display()))?;
    copy()?;

    let folders = look(stage);
    if folders.is_empty() {
        return Err("No files that OpenMW can use were found in it.".into());
    }
    fs::rename(stage, &to).map_err(|e| format!("Couldn't create {}: {e}.", to.display()))?;
    let new = OwnMod {
        id: new_id(),
        name,
        dir,
        on: true,
        folders,
        place: Place { at: At::End, key: String::new() },
    };
    all.push(new.clone());
    if let Err(e) = store(inst, &all) {
        let _ = fs::remove_dir_all(&to);
        return Err(e);
    }
    Ok(new)
}

/// The files, if nothing in the archive could end up somewhere else.
pub(crate) fn safe_files(list: &[RawEntry]) -> Result<Vec<(String, u64)>, String> {
    let mut files = vec![];
    for e in list {
        let path = normalize_entry_path(&e.path)
            .map_err(|why| format!("This archive isn't safe to unpack ({why})."))?;
        let Some(path) = path else { continue };
        if path.contains(':') || matches!(e.kind, EntryKind::Symlink { .. } | EntryKind::Other) {
            return Err(format!("This archive isn't safe to unpack ({path})."));
        }
        if e.kind == EntryKind::File {
            files.push((path, e.size));
        }
    }
    Ok(files)
}

pub(crate) fn only_plain_files(dir: &Path, expected: u64) -> Result<(), String> {
    fn look(dir: &Path, total: &mut u64) -> Result<(), String> {
        let err = |e: std::io::Error| format!("Couldn't read {}: {e}.", dir.display());
        for e in fs::read_dir(dir).map_err(err)? {
            let e = e.map_err(err)?;
            let meta = fs::symlink_metadata(e.path()).map_err(err)?;
            if meta.is_dir() {
                look(&e.path(), total)?;
            } else if meta.is_file() {
                *total += meta.len();
                unlock(&e.path());
            } else {
                return Err(format!("This archive isn't safe to unpack ({}).", e.path().display()));
            }
        }
        Ok(())
    }
    let mut total = 0;
    look(dir, &mut total)?;
    if total != expected {
        return Err(
            "7-Zip didn't unpack everything. The file may be damaged; try downloading it again.".into()
        );
    }
    Ok(())
}

/// Files copied from a read-only place must still be deletable.
fn unlock(file: &Path) {
    if let Ok(meta) = fs::metadata(file) {
        let mut p = meta.permissions();
        if p.readonly() {
            #[allow(clippy::permissions_set_readonly_false)]
            p.set_readonly(false);
            let _ = fs::set_permissions(file, p);
        }
    }
}

/// Short, and safe as a folder name on every system.
fn folder_name(name: &str) -> String {
    let safe = |c: char| if c.is_alphanumeric() || " -_()".contains(c) { c } else { '_' };
    let s: String = name.chars().map(safe).take(40).collect();
    let s = s.trim().to_string();
    // Names such as CON and NUL mean something else on Windows.
    if s.len() < 5 {
        format!("Mod {s}").trim().to_string()
    } else {
        s
    }
}

fn walk(dir: &Path, rel: &Path, out: &mut Vec<(PathBuf, u64)>) -> Result<(), String> {
    let err = |e: std::io::Error| format!("Couldn't read {}: {e}.", dir.display());
    for e in fs::read_dir(dir).map_err(err)? {
        let e = e.map_err(err)?;
        let kind = e.file_type().map_err(err)?;
        let to = rel.join(e.file_name());
        // Links could lead anywhere.
        if kind.is_dir() {
            walk(&e.path(), &to, out)?;
        } else if kind.is_file() {
            out.push((to, e.metadata().map_err(err)?.len()));
        }
        if out.len() > MAX_FILES {
            return Err("This folder holds far more files than a mod should.".into());
        }
    }
    Ok(())
}

fn check_size(to: &Path, files: Vec<(String, u64)>) -> Result<u64, String> {
    let total = files.iter().fold(0u64, |a, f| a.saturating_add(f.1));
    if files.is_empty() {
        return Err("It is empty.".into());
    }
    if files.len() > MAX_FILES || total > MAX_BYTES {
        return Err("It is far larger than a mod should be.".into());
    }
    // Some room to spare.
    if total.saturating_add(512 * 1024 * 1024) > free_space(to)? {
        return Err("There isn't enough free space on the drive.".into());
    }
    let longest = files.iter().map(|f| f.0.encode_utf16().count()).max().unwrap_or(0);
    if cfg!(windows) && path_too_long(&to.to_string_lossy(), longest) {
        return Err("Some file names in it are too long for Windows in this folder.".into());
    }
    Ok(total)
}

fn extension(name: &str) -> String {
    Path::new(name).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

fn is_plugin(name: &str) -> bool {
    ["esp", "esm", "omwaddon", "omwgame", "omwscripts", "bsa", "ba2"].contains(&extension(name).as_str())
}

fn is_archive(name: &str) -> bool {
    ["bsa", "ba2"].contains(&extension(name).as_str())
}

/// The folders of a mod that can be loaded.
fn look(root: &Path) -> Vec<Folder> {
    let mut out = vec![];
    look_in(root, "", 0, &mut out);
    // Several usually means choices: start with the main one.
    let main = |f: &Folder| {
        let last = f.path.rsplit('/').next().unwrap_or_default().to_lowercase();
        f.path.is_empty() || last.starts_with("00") || last == "data files"
    };
    let any = out.iter().any(main);
    for (i, f) in out.iter_mut().enumerate() {
        f.on = if any { main(f) } else { i == 0 };
    }
    out
}

fn look_in(dir: &Path, rel: &str, depth: usize, out: &mut Vec<Folder>) {
    let (mut dirs, mut files) = (vec![], vec![]);
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        match e.file_type() {
            Ok(t) if t.is_dir() => dirs.push(name),
            Ok(t) if t.is_file() && is_plugin(&name) && plain(&name) => files.push(name),
            _ => {}
        }
    }
    dirs.sort_by_key(|d| d.to_lowercase());
    files.sort_by_key(|f| f.to_lowercase());
    let game = |d: &String| GAME_FOLDERS.contains(&d.to_lowercase().as_str());
    if !files.is_empty() || dirs.iter().any(game) {
        let plugins = in_order(dir, files);
        let plugins = plugins.into_iter().map(|file| Plugin { file, used: Use::On }).collect();
        out.push(Folder { path: rel.to_string(), on: false, plugins });
    }
    for d in dirs.iter().filter(|d| !game(d) && plain(d) && depth < 6) {
        let lower = d.to_lowercase();
        if lower == "fomod" || lower == "__macosx" || lower == "mwse" {
            continue;
        }
        let sub = if rel.is_empty() { d.clone() } else { format!("{rel}/{d}") };
        look_in(&dir.join(d), &sub, depth + 1, out);
    }
}

/// Plugins after the ones they need.
fn in_order(dir: &Path, mut left: Vec<String>) -> Vec<String> {
    left.sort_by_key(|f| extension(f) != "esm");
    let mut out: Vec<String> = vec![];
    while !left.is_empty() {
        let waits = |f: &String| {
            let needs = masters(&dir.join(f));
            needs.iter().any(|m| left.iter().any(|l| l != f && l.eq_ignore_ascii_case(m)))
        };
        let next = left.iter().position(|f| !waits(f)).unwrap_or(0);
        out.push(left.remove(next));
    }
    out
}

struct Lines<'a> {
    text: Vec<&'a str>,
    /// (line number, key, value)
    entries: Vec<(usize, String, String)>,
}

impl Lines<'_> {
    /// Put after the line. 0 is the very start.
    fn after_last(&self, key: &str, is: impl Fn(&str) -> bool) -> Option<usize> {
        self.entries.iter().rev().find(|(_, k, v)| k == key && is(v)).map(|(n, _, _)| n + 1)
    }

    fn before_first(&self, key: &str, is: impl Fn(&str) -> bool) -> Option<usize> {
        self.entries.iter().find(|(_, k, v)| k == key && is(v)).map(|(n, _, _)| *n)
    }
}

/// Put the mods that are on into `openmw.cfg`. `mods`: the whole list, in order.
pub fn apply(
    own: &[OwnMod],
    mods: &[ListMod],
    text: &str,
    cfg_dir: &Path,
    list_dir: &Path,
    home: &Path,
) -> Result<String, String> {
    let abs = |p: &Path| {
        AbsPath::parse(&p.to_string_lossy(), PathStyle::current())
            .ok_or_else(|| format!("{} isn't a full path.", p.display()))
    };
    let (cfg, list) = (abs(cfg_dir)?, abs(list_dir)?);
    let mut lines = Lines { text: text.split_inclusive('\n').collect(), entries: vec![] };
    for (n, l) in lines.text.iter().enumerate() {
        lines.entries.extend(entries(l).into_iter().map(|(k, v)| (n, k, v)));
    }
    let here = |m: &ListMod, v: &str| {
        let full = AbsPath::parse(v, PathStyle::current()).unwrap_or_else(|| cfg.join(v));
        let category = list.join(&m.category);
        full.is_inside(&category.join(&m.dir))
            || m.folders
                .iter()
                .any(|f| full.is_inside(&category.join(f)) && category.join(f).is_inside(&full))
    };
    let names = |m: &ListMod, v: &str| m.plugins.iter().any(|p| p.eq_ignore_ascii_case(v));
    let by_tools = |v: &str| made_by_tools(v) || is_tools_folder(Path::new(&v.replace('\\', "/")));
    let find = |m: &ListMod, key: &str, v: &str| if key == "data" { here(m, v) } else { names(m, v) };
    let end = |key: &str| {
        lines
            .after_last(key, |v| !by_tools(v))
            .or_else(|| lines.before_first(key, by_tools))
            .unwrap_or(lines.text.len())
    };
    // A mod without such a line passes its place on to its neighbour.
    let place = |p: &Place, key: &str| -> (usize, bool) {
        let at = mods.iter().position(|m| m.key() == p.key);
        let found = match (p.at, at) {
            (At::After, Some(i)) => {
                mods[..=i].iter().rev().find_map(|m| lines.after_last(key, |v| find(m, key, v)))
            }
            (At::Before, Some(i)) => {
                mods[i..].iter().find_map(|m| lines.before_first(key, |v| find(m, key, v)))
            }
            _ => None,
        };
        found.map_or_else(|| (end(key), true), |n| (n, false))
    };

    let mut loaded: HashSet<String> = lines
        .entries
        .iter()
        .filter(|(_, k, _)| ["content", "groundcover", "fallback-archive"].contains(&k.as_str()))
        .map(|(_, _, v)| v.to_lowercase())
        .collect();
    // By line. Mods for the very end come after others at the same line.
    let mut put: BTreeMap<(usize, bool), Vec<String>> = BTreeMap::new();
    for m in own.iter().filter(|m| m.on) {
        for f in m.folders.iter().filter(|f| f.on) {
            let mut dir = home.join(&m.dir);
            dir.extend(f.path.split('/').filter(|c| !c.is_empty()));
            put.entry(place(&m.place, "data")).or_default().push(format!("data={}", dir.display()));
            for p in &f.plugins {
                let key = match p.used {
                    Use::Off => continue,
                    _ if is_archive(&p.file) => "fallback-archive",
                    Use::On => "content",
                    Use::Grass => "groundcover",
                };
                // A file the list has too is replaced by this mod's, in its place.
                if loaded.insert(p.file.to_lowercase()) {
                    put.entry(place(&m.place, key)).or_default().push(format!("{key}={}", p.file));
                }
            }
        }
    }
    let mut out = String::with_capacity(text.len() + 1024);
    for n in 0..=lines.text.len() {
        for l in [false, true].into_iter().flat_map(|last| put.remove(&(n, last)).unwrap_or_default()) {
            if !out.is_empty() && !out.ends_with('\n') {
                out.push('\n');
            }
            out.push_str(&l);
            out.push('\n');
        }
        out.push_str(lines.text.get(n).unwrap_or(&""));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instance::{InstanceStore, Next};
    use std::io::Write;

    struct T {
        dir: PathBuf,
        store: InstanceStore,
        inst: Instance,
    }
    impl Drop for T {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    fn new() -> T {
        let dir = std::env::temp_dir().join(format!("momw-own-{}", new_id()));
        let store = InstanceStore::load(dir.join("app")).unwrap();
        let inst = store.create_portable(&dir.join("pb"), "T", "starter").unwrap();
        fs::create_dir_all(inst.paths().mods.join("starter")).unwrap();
        T { dir, store, inst }
    }

    fn zip(to: &Path, files: &[&str]) {
        let mut z = zip::ZipWriter::new(fs::File::create(to).unwrap());
        for f in files {
            z.start_file(*f, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(b"x").unwrap();
        }
        z.finish().unwrap();
    }

    fn paths(m: &OwnMod) -> Vec<(&str, bool)> {
        m.folders.iter().map(|f| (f.path.as_str(), f.on)).collect()
    }

    #[test]
    fn adds_changes_and_removes() {
        let t = new();
        let a = t.dir.join("My Mod-1.zip");
        zip(
            &a,
            &["Wrap/00 Core/A.esp", "Wrap/00 Core/Meshes/a.nif", "Wrap/01 More/b.ESM", "Wrap/fomod/x.esp"],
        );
        let one = add(&t.inst, &a, Path::new("no 7-Zip")).unwrap();
        assert_eq!(paths(&one), [("Wrap/00 Core", true), ("Wrap/01 More", false)]);
        let two = add(&t.inst, &a, Path::new("no 7-Zip")).unwrap();
        assert_eq!((one.dir.as_str(), two.dir.as_str()), ("My Mod-1", "My Mod-1 (2)"));
        assert!(home(&t.inst).join("My Mod-1/Wrap/01 More/b.ESM").is_file());
        assert!(crate::skip::is_pending(&t.inst));
        // A folder, from outside only.
        let f = t.dir.join("Plain");
        fs::create_dir_all(f.join("textures")).unwrap();
        fs::write(f.join("textures/x.dds"), "x").unwrap();
        assert_eq!(paths(&add(&t.inst, &f, Path::new("no 7-Zip")).unwrap()), [("", true)]);
        assert!(add(&t.inst, &t.inst.paths().mods, Path::new("no 7-Zip")).is_err());

        let mut all = load(&t.inst).unwrap();
        all.swap(0, 1);
        all[0].on = false;
        all[0].dir = "../../x".into();
        save(&t.inst, &all).unwrap();
        let now = load(&t.inst).unwrap();
        assert_eq!(
            (now[0].id.as_str(), now[0].on, now[0].dir.as_str()),
            (two.id.as_str(), false, "My Mod-1 (2)")
        );
        assert!(save(&t.inst, &all[..1]).is_err());

        remove(&t.inst, &two.id).unwrap();
        assert!(!home(&t.inst).join("My Mod-1 (2)").exists() && home(&t.inst).join("My Mod-1").exists());
        assert!(remove(&t.inst, &two.id).is_err());
        assert_eq!(load(&t.inst).unwrap().len(), 2);
        assert!(a.exists() && f.join("textures/x.dds").exists());
    }

    #[test]
    fn unsafe_or_useless_files_are_refused_and_leave_nothing() {
        let t = new();
        for (n, files) in [("up", ["../evil.esp"]), ("ads", ["a/b:c.esp"]), ("doc", ["readme.txt"])] {
            let a = t.dir.join(format!("{n}.zip"));
            zip(&a, &files);
            assert!(add(&t.inst, &a, Path::new("no 7-Zip")).is_err(), "{n}");
        }
        let seven = t.dir.join("x.7z");
        fs::write(&seven, b"7z\xbc\xaf\x27\x1c").unwrap();
        assert!(add(&t.inst, &seven, Path::new("no 7-Zip")).unwrap_err().contains("7-Zip"));
        assert_eq!(fs::read_dir(home(&t.inst)).unwrap().count(), 0);
        assert!(!t.dir.join("evil.esp").exists());
        // From a Portable folder made by someone else.
        let bad = r#"[{"id":"1","name":"x","dir":"../starter","on":true,"folders":[],"place":{"at":"end","key":""}}]"#;
        fs::write(t.inst.paths().state.join(FILE), bad).unwrap();
        assert!(load(&t.inst).unwrap().is_empty() && remove(&t.inst, "1").is_err());
        fs::write(t.inst.paths().state.join(FILE), "{}").unwrap();
        assert!(load(&t.inst).is_err());
    }

    fn lm(dir: &str, plugins: &[&str]) -> ListMod {
        ListMod {
            category: "C".into(),
            dir: dir.into(),
            name: dir.into(),
            slug: "x".into(),
            folders: vec![],
            plugins: plugins.iter().map(|s| s.to_string()).collect(),
        }
    }

    fn own(name: &str, at: At, key: &str, plugins: &[(&str, Use)]) -> OwnMod {
        let plugins = plugins.iter().map(|(f, u)| Plugin { file: f.to_string(), used: *u }).collect();
        OwnMod {
            id: name.into(),
            name: name.into(),
            dir: name.into(),
            on: true,
            folders: vec![Folder { path: "d".into(), on: true, plugins }],
            place: Place { at, key: key.into() },
        }
    }

    #[test]
    fn loads_where_the_user_wants() {
        // With customizations, the tools write to another folder.
        for folder in ["MOMWToolsPack", "MOMWToolsPackCustom"] {
            let t = std::env::temp_dir();
            let l = t.join("mods/starter");
            let p = |d: &str| format!("data={}", l.join("C").join(d).display());
            let text = format!(
                "data=x\n{}\n{}\ndata={}\ncontent=M.esm\ncontent=One.esp\ncontent=Three.esp\ncontent=delta-merged.omwaddon\ngroundcover=groundcover.omwaddon",
                p("One"),
                p("Two"),
                l.join("Tools").join(folder).display()
            );
            let mods = [lm("One", &["one.esp"]), lm("Two", &[]), lm("Three", &["Three.esp"])];
            let mut off = own("off", At::End, "", &[("off.esp", Use::On)]);
            off.on = false;
            let mine = [
                own("e1", At::End, "", &[("e1.esp", Use::On), ("no.esp", Use::Off), ("THREE.esp", Use::On)]),
                off,
                own(
                    "e2",
                    At::After,
                    "gone",
                    &[("e2.esp", Use::On), ("g.esp", Use::Grass), ("x.bsa", Use::On)],
                ),
                own("a1", At::After, "C/Two", &[("a1.esp", Use::On)]),
                own("a2", At::After, "C/Two", &[("a2.esp", Use::On)]),
                own("b", At::Before, "C/One", &[("b.esp", Use::On)]),
            ];
            let new = apply(&mine, &mods, &text, &t, &l, &t.join("own")).unwrap();
            let got: Vec<String> = entries(&new)
                .into_iter()
                .map(|(k, v)| {
                    let v = v.replace('\\', "/");
                    let short = v.strip_suffix("/d").unwrap_or(&v);
                    format!("{k}={}", short.rsplit('/').next().unwrap())
                })
                .collect();
            assert_eq!(
                got.join(" "),
                format!(
                    "data=x data=b data=One data=Two data=a1 data=a2 data=e1 data=e2 data={folder} \
                 content=M.esm content=b.esp content=One.esp content=a1.esp content=a2.esp content=Three.esp \
                 content=e1.esp content=e2.esp content=delta-merged.omwaddon groundcover=g.esp \
                 groundcover=groundcover.omwaddon fallback-archive=x.bsa"
                )
            );
            assert_eq!(apply(&[], &mods, &text, &t, &l, &t).unwrap(), text);
        }
    }

    #[test]
    fn asks_for_configure() {
        let t = new();
        fs::write(t.inst.paths().mods.join("starter/version.txt"), "1").unwrap();
        fs::create_dir_all(&t.inst.paths().state).unwrap();
        fs::write(t.inst.paths().state.join("configured.json"), "{}").unwrap();
        assert_eq!(t.store.list()[0].next, Next::Play);
        let a = t.dir.join("Mod.zip");
        zip(&a, &["A.esp"]);
        add(&t.inst, &a, Path::new("no 7-Zip")).unwrap();
        assert_eq!(t.store.list()[0].next, Next::Configure);
    }

    /// One stored file in a RAR 5 archive. `kind`: 0, or 1 for a symbolic link.
    fn rar5(name: &str, link: Option<&str>) -> Vec<u8> {
        let block = |body: Vec<u8>| {
            let mut sized = vec![body.len() as u8];
            sized.extend(body);
            let mut crc = flate2::Crc::new();
            crc.update(&sized);
            [crc.sum().to_le_bytes().to_vec(), sized].concat()
        };
        let mut out = b"Rar!\x1a\x07\x01\x00".to_vec();
        out.extend(block(vec![1, 0, 0]));
        let data: &[u8] = if link.is_some() { b"" } else { b"x" };
        let mut crc = flate2::Crc::new();
        crc.update(data);
        let extra = link.map(|l| {
            let mut rec = vec![5u8, 1, 0, l.len() as u8];
            rec.extend(l.as_bytes());
            [vec![rec.len() as u8], rec].concat()
        });
        let mut body = vec![2, if extra.is_some() { 3 } else { 2 }];
        if let Some(x) = &extra {
            body.push(x.len() as u8);
        }
        // Data size, file flags (CRC), size, attributes, CRC, method, system, name.
        body.extend([data.len() as u8, 4, data.len() as u8, 0x20]);
        body.extend(crc.sum().to_le_bytes());
        body.extend([0, 0, name.len() as u8]);
        body.extend(name.as_bytes());
        body.extend(extra.unwrap_or_default());
        out.extend(block(body));
        out.extend(data);
        out.extend(block(vec![5, 0, 0]));
        out
    }

    /// MOMW_TEST_PACK. MOMW_TEST_FILES: real archives to add too, with ";"
    /// between them.
    #[test]
    #[ignore]
    fn real_7zip() {
        use std::process::Command;
        let pack = PathBuf::from(std::env::var("MOMW_TEST_PACK").unwrap());
        let platform = crate::pack::current_platform().unwrap();
        let role = crate::domain::platform::ToolRole::SevenZip;
        let spec = platform.tool_layout().into_iter().find(|s| s.role == role).unwrap();
        let tool = pack.join(spec.rel_path);
        let t = new();
        let src = t.dir.join("src");
        fs::create_dir_all(src.join("00 Core/textures")).unwrap();
        fs::write(src.join("00 Core/Ünï.esp"), "x").unwrap();
        fs::write(src.join("00 Core/textures/a.dds"), vec![7u8; 100_000]).unwrap();
        let seven = |args: &[&str]| {
            let out = Command::new(&tool).current_dir(&src).args(args).output().unwrap();
            assert!(out.status.success(), "{args:?} {}", String::from_utf8_lossy(&out.stdout));
        };
        seven(&["a", "../good.7z", "00 Core"]);
        seven(&["a", "../locked.7z", "-psecret", "00 Core"]);
        seven(&["a", "../hidden.7z", "-psecret", "-mhe=on", "00 Core"]);
        seven(&["a", "../up.7z", "00 Core"]);
        seven(&["rn", "../up.7z", "00 Core\\Ünï.esp", "..\\..\\evil.esp"]);
        let good = add(&t.inst, &t.dir.join("good.7z"), &tool).unwrap();
        assert_eq!(good.folders[0].plugins[0].file, "Ünï.esp");
        let whole = fs::read(t.dir.join("good.7z")).unwrap();
        fs::write(t.dir.join("cut.7z"), &whole[..whole.len() - 20]).unwrap();
        for (n, r) in [
            ("good.rar", rar5("Meshes/a.nif", None)),
            ("up.rar", rar5("../../evil.esp", None)),
            ("drive.rar", rar5("C:/evil.esp", None)),
            ("stream.rar", rar5("a.esp:evil", None)),
            ("link.rar", rar5("Meshes", Some("../../.."))),
        ] {
            fs::write(t.dir.join(n), r).unwrap();
        }
        let before = fs::read_dir(home(&t.inst)).unwrap().count();
        let rar = add(&t.inst, &t.dir.join("good.rar"), &tool).unwrap();
        assert_eq!(fs::read(home(&t.inst).join(&rar.dir).join("Meshes/a.nif")).unwrap(), b"x");
        for n in
            ["locked.7z", "hidden.7z", "up.7z", "cut.7z", "up.rar", "drive.rar", "stream.rar", "link.rar"]
        {
            println!("{n}: {}", add(&t.inst, &t.dir.join(n), &tool).unwrap_err());
        }
        assert_eq!(fs::read_dir(home(&t.inst)).unwrap().count(), before + 1);
        for f in std::env::var("MOMW_TEST_FILES").unwrap_or_default().split(';').filter(|f| !f.is_empty()) {
            let start = std::time::Instant::now();
            match add(&t.inst, Path::new(f), &tool) {
                Ok(m) => println!(
                    "{f}: {:?} parts {} plugins {}",
                    start.elapsed(),
                    m.folders.len(),
                    m.folders.iter().map(|f| f.plugins.len()).sum::<usize>()
                ),
                Err(e) => println!("{f}: {e}"),
            }
        }
    }
}
