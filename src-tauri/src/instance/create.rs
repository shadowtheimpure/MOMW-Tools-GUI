//! Create a Portable instance in an empty folder (docs/PLAN.md §4.6). OpenMW is
//! copied from a folder, or extracted from a download straight into place.
//! The originals are only read.
//!
//! The folder is an instance only once its record is written, which happens
//! last. After a failure or a stop, what was made is kept so that it can be
//! continued (see `resume`).

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use serde::Serialize;

use super::check::check;
use super::resume::{self, EngineFrom, Found, Setup};
use super::{
    engine_data_dir, new_id, write_atomic, write_record, Instance, InstancePaths, InstanceRecord,
    InstanceStore, Mode,
};
use crate::domain::openmw_cfg::path_too_long;
use crate::domain::platform::Os;
use crate::locations::download::Download;
use crate::locations::engine;
use crate::locations::morrowind::{find_entry, Morrowind};

pub const CANCELLED: &str = "Stopped. You can continue later, or delete the unfinished folder.";
/// Room kept free on the drive.
pub(crate) const SPARE_BYTES: u64 = 512 * 1024 * 1024;
/// Longest path inside `mods` seen in a real list (191), rounded up.
pub(super) const LONGEST_MOD_PATH: usize = 200;
/// Unknown folders larger than this aren't ticked for the user.
const BIG_FOLDER: u64 = 1024 * 1024 * 1024;

/// The copy of OpenMW (or a fork) to use.
#[derive(Debug, Clone)]
pub struct EngineSource {
    pub dir: PathBuf,
    pub program: String,
    /// Extracted by this app, so it holds nothing but the engine.
    pub managed: bool,
}

pub enum EngineChoice {
    Folder(EngineSource),
    /// A download and the game program to use from it.
    Download(Download, String),
}

impl EngineChoice {
    fn program(&self) -> &str {
        match self {
            EngineChoice::Folder(s) => &s.program,
            EngineChoice::Download(_, p) => p,
        }
    }

    fn scan(&self) -> Result<Engine, String> {
        match self {
            EngineChoice::Folder(s) => scan_engine(s),
            EngineChoice::Download(..) => Ok(Engine { files: vec![], folders: vec![], links: 0 }),
        }
    }

    fn errors(&self, os: Os) -> Vec<String> {
        match self {
            // A Mac app is copied whole; an archive is unpacked flat.
            EngineChoice::Download(..) if os == Os::MacOs => vec![
                "On macOS, add the downloaded OpenMW on the Locations screen first, then use it from the list there."
                    .into(),
            ],
            EngineChoice::Folder(s) => source_errors(s),
            EngineChoice::Download(d, p) if !d.programs.contains(p) => {
                vec![format!("{p} isn't one of the game programs in this file.")]
            }
            EngineChoice::Download(d, _) if !d.self_contained => {
                vec!["This OpenMW can't run from a folder of its own. Choose another download.".into()]
            }
            EngineChoice::Download(..) => vec![],
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineFolder {
    pub name: String,
    pub bytes: u64,
    /// Ticked for the user at first.
    pub suggested: bool,
    /// Needed by every copy of OpenMW, so it can't be unticked.
    pub required: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    /// Files directly in the OpenMW folder; always copied.
    pub engine_file_bytes: u64,
    pub folders: Vec<EngineFolder>,
    pub morrowind_bytes: u64,
    pub tools_bytes: u64,
    pub free_bytes: u64,
    pub spare_bytes: u64,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
    /// An earlier attempt in this folder would be continued.
    pub resumes: bool,
    /// How much of it is already there.
    pub done_bytes: u64,
}

/// Emitted as `portable-progress`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CopyProgress {
    pub done_bytes: u64,
    pub total_bytes: u64,
    pub current_file: String,
}

/// One file to copy: where from, and where to inside the instance.
#[derive(Debug, Clone)]
pub(crate) struct Item {
    pub from: PathBuf,
    pub to: PathBuf,
    pub bytes: u64,
    /// Made as a link to this, instead of copying a file. macOS apps need
    /// the links inside them.
    link: Option<PathBuf>,
}

impl Item {
    pub fn file(from: PathBuf, to: PathBuf, bytes: u64) -> Item {
        Item { from, to, bytes, link: None }
    }

    /// Already copied by an earlier attempt.
    fn done(&self, root: &Path) -> bool {
        if let Some(link) = &self.link {
            return fs::read_link(root.join(&self.to)).is_ok_and(|l| &l == link);
        }
        let Ok(there) = fs::symlink_metadata(root.join(&self.to)) else { return false };
        if !there.is_file() || there.len() != self.bytes {
            return false;
        }
        match (fs::metadata(&self.from).and_then(|m| m.modified()), there.modified()) {
            // Some drives only store dates to the nearest 2 seconds.
            (Ok(a), Ok(b)) => {
                a.duration_since(b).or_else(|_| b.duration_since(a)).is_ok_and(|d| d.as_secs() <= 2)
            }
            _ => false,
        }
    }
}

pub(crate) fn done_bytes(items: &[Item], root: &Path) -> u64 {
    items.iter().filter(|i| i.done(root)).map(|i| i.bytes).sum()
}

/// Links to a file inside `within` become that file, or with `keep_links`
/// stay links to anything inside it. Others are only counted.
pub(crate) fn walk(
    dir: &Path,
    to: &Path,
    within: Option<&Path>,
    keep_links: bool,
    out: &mut Vec<Item>,
    links: &mut usize,
) -> Result<(), String> {
    let err = |e: std::io::Error| format!("Couldn't read {}: {e}", dir.display());
    for entry in fs::read_dir(dir).map_err(err)? {
        let entry = entry.map_err(err)?;
        let kind = entry.file_type().map_err(err)?;
        let target = to.join(entry.file_name());
        if kind.is_symlink() {
            // A link could lead out of the folder, or round in a circle.
            if let Some(link) = within.filter(|_| keep_links).and_then(|w| inner_link(&entry.path(), w)) {
                out.push(Item { from: entry.path(), to: target, bytes: 0, link: Some(link) });
                continue;
            }
            match within.and_then(|w| linked_file(&entry.path(), w)) {
                Some((from, bytes)) => out.push(Item::file(from, target, bytes)),
                None => *links += 1,
            }
        } else if kind.is_dir() {
            walk(&entry.path(), &target, within, keep_links, out, links)?;
        } else {
            let bytes = entry.metadata().map_err(err)?.len();
            out.push(Item::file(entry.path(), target, bytes));
        }
    }
    Ok(())
}

/// A link's own text, if it is relative and leads to something inside
/// `within`. Such a link still works after the folder is copied or moved.
fn inner_link(link: &Path, within: &Path) -> Option<PathBuf> {
    let text = fs::read_link(link).ok()?;
    if text.is_absolute() {
        return None;
    }
    let real = link.canonicalize().ok()?;
    real.starts_with(within.canonicalize().ok()?).then_some(text)
}

/// The `.app` folder of a macOS OpenMW, if `dir` is its `Contents/MacOS`.
fn mac_app(dir: &Path) -> Option<&Path> {
    let app = dir.parent()?.parent()?;
    (dir.ends_with("Contents/MacOS") && app.extension().is_some_and(|e| e == "app")).then_some(app)
}

/// Where OpenMW's programs go inside the instance.
fn engine_place(engine: &EngineChoice) -> PathBuf {
    match engine {
        EngineChoice::Folder(s) => match mac_app(&s.dir).and_then(Path::file_name) {
            Some(app) => Path::new("OpenMW").join(app).join("Contents").join("MacOS"),
            None => "OpenMW".into(),
        },
        EngineChoice::Download(..) => "OpenMW".into(),
    }
}

/// The file a link stands for. Linux versions of OpenMW use these for their
/// libraries. Copies also work on drives that can't hold links.
fn linked_file(link: &Path, within: &Path) -> Option<(PathBuf, u64)> {
    let real = link.canonicalize().ok()?;
    let meta = fs::metadata(&real).ok()?;
    (meta.is_file() && real.starts_with(within.canonicalize().ok()?)).then_some((real, meta.len()))
}

fn total(items: &[Item]) -> u64 {
    items.iter().map(|i| i.bytes).sum()
}

fn is_core_folder(name: &str) -> bool {
    let n = name.to_lowercase();
    n == "resources" || n == "lib" || n.starts_with("osgplugins")
}

/// Folders people keep next to OpenMW that aren't part of it.
fn is_user_folder(name: &str) -> bool {
    let n = name.to_lowercase();
    let known = [
        "mods",
        "mod",
        "data files",
        "profile",
        "profiles",
        "saves",
        "screenshots",
        "downloads",
        "cache",
        "config",
        "userdata",
        "logs",
    ];
    known.contains(&n.as_str()) || n.starts_with("momw-tools") || n.starts_with("morrowind")
}

struct Engine {
    files: Vec<Item>,
    folders: Vec<(EngineFolder, Vec<Item>)>,
    links: usize,
}

fn scan_engine(src: &EngineSource) -> Result<Engine, String> {
    let err = |e: std::io::Error| format!("Couldn't read {}: {e}", src.dir.display());
    let mut out = Engine { files: vec![], folders: vec![], links: 0 };
    // A macOS app is copied whole, with the links in it.
    if let Some(app) = mac_app(&src.dir) {
        let name = app.file_name().unwrap_or_default();
        let mut items = vec![];
        walk(app, &Path::new("OpenMW").join(name), Some(app), true, &mut items, &mut out.links)?;
        let folder = EngineFolder {
            name: name.to_string_lossy().into_owned(),
            bytes: total(&items),
            suggested: true,
            required: true,
        };
        out.folders.push((folder, items));
        return Ok(out);
    }
    for entry in fs::read_dir(&src.dir).map_err(err)? {
        let entry = entry.map_err(err)?;
        let kind = entry.file_type().map_err(err)?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let to = Path::new("OpenMW").join(entry.file_name());
        if kind.is_symlink() {
            match linked_file(&entry.path(), &src.dir) {
                Some((from, bytes)) => out.files.push(Item::file(from, to, bytes)),
                None => out.links += 1,
            }
        } else if kind.is_dir() {
            let mut items = vec![];
            walk(&entry.path(), &to, Some(&src.dir), false, &mut items, &mut out.links)?;
            let bytes = total(&items);
            let required = is_core_folder(&name);
            let suggested = required || src.managed || (!is_user_folder(&name) && bytes < BIG_FOLDER);
            out.folders.push((EngineFolder { name, bytes, suggested, required }, items));
        } else {
            let bytes = entry.metadata().map_err(err)?.len();
            out.files.push(Item::file(entry.path(), to, bytes));
        }
    }
    out.folders.sort_by_key(|f| f.0.name.to_lowercase());
    Ok(out)
}

fn scan_morrowind(m: &Morrowind, links: &mut usize) -> Result<Vec<Item>, String> {
    let mut items = vec![];
    walk(&m.data_files, &Path::new("Morrowind").join("Data Files"), None, false, &mut items, links)?;
    let bytes = fs::metadata(&m.ini).map_err(|e| format!("Couldn't read {}: {e}", m.ini.display()))?.len();
    items.push(Item::file(m.ini.clone(), Path::new("Morrowind").join("Morrowind.ini"), bytes));
    Ok(items)
}

/// The part of `p` that exists now, in its real form, plus the rest.
pub(super) fn real_path(p: &Path) -> PathBuf {
    for a in p.ancestors() {
        if let Ok(real) = a.canonicalize() {
            return match p.strip_prefix(a) {
                Ok(rest) if !rest.as_os_str().is_empty() => real.join(rest),
                _ => real,
            };
        }
    }
    p.to_path_buf()
}

pub(super) fn existing_parent(p: &Path) -> Option<&Path> {
    p.ancestors().find(|a| a.is_dir())
}

/// Problems with the chosen folder itself.
fn target_errors(target: &Path, sources: &[&Path]) -> Vec<String> {
    let mut errors = vec![];
    if !target.is_absolute() || target.parent().is_none() {
        return vec!["Choose a folder, not a whole drive.".into()];
    }
    if target.components().any(|c| matches!(c, std::path::Component::ParentDir)) {
        return vec!["Choose a folder path without \"..\".".into()];
    }
    match resume::look(target) {
        Found::New | Found::Unfinished(_) => {}
        Found::Finished => errors.push(
            "This folder already holds a finished mod list. Go to the Install screen to continue with it, or choose another folder."
                .into(),
        ),
        Found::Other(why) => errors.push(why),
    }
    if !target.exists() && existing_parent(target).is_none() {
        errors.push("This drive or folder doesn't exist.".into());
    }
    let real = real_path(target);
    for s in sources {
        let s = real_path(s);
        if real.starts_with(&s) || s.starts_with(&real) {
            errors.push(format!(
                "This folder overlaps {}, which is being copied. Choose another.",
                s.display()
            ));
        }
    }
    errors.extend(protected_folder(target));
    errors
}

pub(super) fn protected_folder(target: &Path) -> Option<String> {
    if cfg!(windows) {
        let lower = target.to_string_lossy().to_lowercase();
        if lower.contains(r":\program files")
            || lower.contains(r":\windows\")
            || lower.ends_with(r":\windows")
        {
            return Some(
                "Windows protects this folder. Choose another, such as C:\\Games\\My Modlist.".into(),
            );
        }
    }
    None
}

pub(crate) fn free_space(target: &Path) -> Result<u64, String> {
    existing_parent(target).map_or(Ok(0), |p| {
        // The real path also works for drive letters that stand for a folder.
        let real = p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
        fs4::available_space(real).map_err(|e| format!("Couldn't read the free space on this drive: {e}"))
    })
}

/// OpenMW's own settings file, changed to keep everything in the instance.
/// `up` leads from the file's folder to the instance, such as `../`.
fn portable_engine_cfg(original: &str, up: &str) -> String {
    let mut out = format!("data-local={up}userdata/data\nuser-data={up}userdata\nconfig={up}config\n");
    for line in original.lines() {
        let key = line.split_once('=').map(|(k, _)| k.trim()).unwrap_or("");
        if !["data-local", "user-data", "config", "replace"].contains(&key) {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

/// Starting settings. MOMW Configurator replaces them.
fn starting_cfg(data_files: &Path) -> String {
    let mut out = String::from("data=../Morrowind/Data Files\n");
    for name in ["Morrowind", "Tribunal", "Bloodmoon"] {
        if find_entry(data_files, &format!("{name}.bsa")).is_some() {
            out.push_str(&format!("fallback-archive={name}.bsa\n"));
        }
    }
    for name in ["Morrowind", "Tribunal", "Bloodmoon"] {
        if find_entry(data_files, &format!("{name}.esm")).is_some() {
            out.push_str(&format!("content={name}.esm\n"));
        }
    }
    out
}

fn longest(items: &[Item]) -> usize {
    items.iter().map(|i| i.to.to_string_lossy().encode_utf16().count()).max().unwrap_or(0)
}

fn source_errors(engine: &EngineSource) -> Vec<String> {
    let mut errors = vec![];
    let data = engine_data_dir(&engine.dir);
    if !engine.dir.join(&engine.program).is_file() {
        errors.push(format!("{} is missing from the OpenMW folder.", engine.program));
    } else if !data.join("resources").is_dir() || !data.join("openmw.cfg").is_file() {
        errors.push(
            "This OpenMW keeps its data somewhere else, so it can't be copied. Add a downloaded version instead."
                .into(),
        );
    }
    errors
}

/// Work out what a copy would need. Changes nothing.
pub fn plan(
    target: &Path,
    engine: &EngineChoice,
    m: &Morrowind,
    tools: &Path,
    os: Os,
) -> Result<Plan, String> {
    let mut sources: Vec<&Path> = vec![&m.dir, tools];
    if let EngineChoice::Folder(s) = engine {
        sources.push(&s.dir);
    }
    let mut errors = target_errors(target, &sources);
    errors.extend(engine.errors(os));
    let scanned = engine.scan()?;
    let (download_bytes, download_longest) = match engine {
        EngineChoice::Download(d, _) => (d.total_bytes, "OpenMW\\".len() + d.longest),
        EngineChoice::Folder(_) => (0, 0),
    };
    let mut links = scanned.links;
    let game = scan_morrowind(m, &mut links)?;
    let tool_files = scan_tools(tools)?;
    let mut warnings = vec![];
    if links > 0 {
        warnings.push(format!("{links} shortcut link(s) to other files or folders won't be copied."));
    }
    if cfg!(windows) {
        let root = target.to_string_lossy();
        let needed = scanned.folders.iter().filter(|f| f.0.suggested).map(|f| longest(&f.1));
        let most = needed
            .chain([longest(&game), longest(&scanned.files), longest(&tool_files), download_longest])
            .max()
            .unwrap_or(0);
        if path_too_long(&root, most) {
            errors.push("This folder's path is too long for Windows. Choose a shorter one.".into());
        } else if path_too_long(&root, "mods\\".len() + LONGEST_MOD_PATH) {
            warnings.push("Some mods may not work because this folder's path is long. A shorter one, such as C:\\Games\\My Modlist, is safer.".into());
        }
    }
    let found = resume::look(target);
    let resumes = matches!(found, Found::Unfinished(_));
    let mut done = 0;
    if let Found::Unfinished(old) = found {
        let parts = |from: fn(&Setup) -> &PathBuf, now: &Path| old.as_ref().is_none_or(|s| from(s) == now);
        if parts(|s| &s.morrowind, &m.dir) {
            done += done_bytes(&game, target);
        }
        if parts(|s| &s.tools, tools) {
            done += done_bytes(&tool_files, target);
        }
        if let Some(old) = &old {
            match (&old.engine, engine) {
                (EngineFrom::Download { .. }, EngineChoice::Download(d, _))
                    if old.extracted && old.engine == EngineFrom::new(engine, &[]) =>
                {
                    done += d.total_bytes
                }
                (EngineFrom::Folder { dir, folders, .. }, EngineChoice::Folder(s)) if *dir == s.dir => {
                    done += done_bytes(&scanned.files, target);
                    for (_, files) in scanned.folders.iter().filter(|f| folders.contains(&f.0.name)) {
                        done += done_bytes(files, target);
                    }
                }
                _ => {}
            }
        }
    }
    Ok(Plan {
        resumes,
        done_bytes: done,
        engine_file_bytes: total(&scanned.files) + download_bytes,
        morrowind_bytes: total(&game),
        tools_bytes: total(&tool_files),
        folders: scanned.folders.into_iter().map(|f| f.0).collect(),
        free_bytes: free_space(target)?,
        spare_bytes: SPARE_BYTES,
        errors,
        warnings,
    })
}

pub struct Request<'a> {
    pub target: &'a Path,
    pub name: &'a str,
    pub mod_list: &'a str,
    pub engine: &'a EngineChoice,
    pub morrowind: &'a Morrowind,
    /// The Tools Pack to copy in.
    pub tools: &'a Path,
    /// Names of the OpenMW subfolders to copy.
    pub folders: &'a [String],
    pub os: Os,
    /// The user agreed to continue an earlier attempt in this folder.
    pub resume: bool,
}

/// Copy everything and register the new instance.
pub fn create(
    store: &InstanceStore,
    req: &Request<'_>,
    cancel: &AtomicBool,
    on_progress: &mut dyn FnMut(CopyProgress),
) -> Result<Instance, String> {
    let _lock = store.creating()?;
    let p = plan(req.target, req.engine, req.morrowind, req.tools, req.os)?;
    if !p.errors.is_empty() {
        return Err(p.errors.join("\n"));
    }
    let old = match resume::look(req.target) {
        Found::Unfinished(old) if req.resume => old,
        Found::New => None,
        _ => return Err("This folder holds an unfinished setup. Check again, then continue it.".into()),
    };
    let record = InstanceRecord {
        id: old.as_ref().map_or_else(new_id, |s| s.id.clone()),
        name: req.name.trim().into(),
        mod_list: req.mod_list.trim().into(),
        mode: Mode::Portable,
        beta: false,
        dev: false,
        program: Some(req.engine.program().into()),
        paths: InstancePaths {
            openmw: engine_place(req.engine),
            tools: Some(TOOLS.into()),
            ..InstancePaths::portable_default()
        },
    };
    record.validate()?;

    let scanned = req.engine.scan()?;
    let mut items = scanned.files;
    let mut folders = vec![];
    for (folder, files) in scanned.folders {
        if folder.required || req.folders.contains(&folder.name) {
            items.extend(files);
            folders.push(folder.name);
        }
    }
    items.extend(scan_morrowind(req.morrowind, &mut 0)?);
    items.extend(scan_tools(req.tools)?);
    let extract_bytes = match req.engine {
        EngineChoice::Download(d, _) => d.total_bytes,
        EngineChoice::Folder(_) => 0,
    };
    let bytes = total(&items) + extract_bytes;
    let from = EngineFrom::new(req.engine, &folders);
    let same_engine = old.as_ref().is_some_and(|s| s.engine == from);
    let extracted = same_engine && old.as_ref().is_some_and(|s| s.extracted);
    if bytes.saturating_sub(p.done_bytes) + SPARE_BYTES > p.free_bytes {
        return Err("There isn't enough free space on this drive.".into());
    }
    if cfg!(windows) && path_too_long(&req.target.to_string_lossy(), longest(&items)) {
        return Err("This folder's path is too long for Windows. Choose a shorter one.".into());
    }

    fs::create_dir_all(req.target).map_err(|e| format!("Couldn't create {}: {e}", req.target.display()))?;
    let mut setup = Setup {
        id: record.id.clone(),
        name: record.name.clone(),
        mod_list: record.mod_list.clone(),
        engine: from,
        morrowind: req.morrowind.dir.clone(),
        tools: req.tools.to_path_buf(),
        extracted,
    };
    // Parts left from other sources would be mixed with the new ones. The old
    // marker stays until they are gone, so stopping here is safe.
    if let Some(old) = &old {
        let mut stale = vec![];
        if !same_engine || (matches!(req.engine, EngineChoice::Download(..)) && !extracted) {
            stale.push("OpenMW");
        }
        if old.morrowind != setup.morrowind {
            stale.push("Morrowind");
        }
        if old.tools != setup.tools {
            stale.push(TOOLS);
        }
        if stale.contains(&"OpenMW") {
            Setup { extracted: false, ..old.clone() }.save(req.target)?;
        }
        for part in stale {
            resume::remove_dir(&req.target.join(part))?;
        }
    } else {
        // Which OpenMW an attempt without a marker used isn't known.
        resume::remove_dir(&req.target.join("OpenMW"))?;
    }
    setup.save(req.target)?;
    store.note_unfinished(req.target)?;
    for name in PARTS {
        let p = req.target.join(name);
        fs::create_dir_all(&p).map_err(|e| format!("Couldn't create {}: {e}", p.display()))?;
    }
    #[cfg(unix)]
    can_run_programs(&req.target.join("state"))?;
    if let EngineChoice::Download(d, _) = req.engine {
        if !setup.extracted {
            extract_engine(d, req, bytes, cancel, on_progress)?;
            setup.extracted = true;
            setup.save(req.target)?;
        }
    }
    copy_all(&items, extract_bytes, bytes, req.target, cancel, on_progress)?;
    finish(store, req, &record)
}

/// Some drives are set up so that nothing on them can be started.
#[cfg(unix)]
fn can_run_programs(dir: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let file = dir.join("run-test.sh");
    let made = fs::write(&file, "#!/bin/sh\nexit 0\n")
        .and_then(|()| fs::set_permissions(&file, fs::Permissions::from_mode(0o755)));
    let denied = made.is_ok()
        && crate::process::command(&file)
            .status()
            .is_err_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied);
    let _ = fs::remove_file(&file);
    if denied {
        return Err("This drive doesn't let programs start, so the game couldn't run from it. Delete this unfinished setup and choose a folder on another drive.".into());
    }
    Ok(())
}

/// Replace links with copies, so the folder can be moved to any drive.
fn replace_links(dir: &Path, within: &Path) -> Result<(), String> {
    let err = |p: &Path, e: std::io::Error| format!("Couldn't copy {}: {e}", p.display());
    for entry in fs::read_dir(dir).map_err(|e| err(dir, e))? {
        let entry = entry.map_err(|e| err(dir, e))?;
        let (p, kind) = (entry.path(), entry.file_type().map_err(|e| err(dir, e))?);
        if kind.is_dir() {
            replace_links(&p, within)?;
        } else if kind.is_symlink() {
            let Some((real, _)) = linked_file(&p, within) else { continue };
            let mut part = p.clone().into_os_string();
            part.push(".part");
            fs::copy(&real, &part).and_then(|_| fs::rename(&part, &p)).map_err(|e| err(&p, e))?;
        }
    }
    Ok(())
}

/// Top folders of a Portable instance.
pub(super) const PARTS: [&str; 8] =
    ["OpenMW", "Morrowind", "config", "userdata", "mods", "downloads", "state", TOOLS];
pub(super) const TOOLS: &str = "tools";

fn scan_tools(dir: &Path) -> Result<Vec<Item>, String> {
    let mut items = vec![];
    // umo on macOS is an app, which needs the links in it.
    walk(dir, Path::new(TOOLS), Some(dir), cfg!(target_os = "macos"), &mut items, &mut 0)?;
    Ok(items)
}

fn is_real_dir(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink())
}

/// Whether every file is already there with the same contents.
fn same_files(items: &[Item], root: &Path, cancel: &AtomicBool) -> Result<bool, String> {
    let read_all = |p: &Path| fs::read(p).map_err(|e| format!("Couldn't read {}: {e}", p.display()));
    for i in items {
        if cancel.load(Ordering::Relaxed) {
            return Err(CANCELLED.into());
        }
        let to = root.join(&i.to);
        let there = fs::symlink_metadata(&to);
        if !there.is_ok_and(|m| m.is_file() && m.len() == i.bytes) || read_all(&to)? != read_all(&i.from)? {
            return Ok(false);
        }
    }
    Ok(!items.is_empty())
}

/// Copy the Tools Pack into an older Portable instance that has none.
pub fn add_tools(
    store: &InstanceStore,
    inst: &Instance,
    tools: &Path,
    cancel: &AtomicBool,
    on_progress: &mut dyn FnMut(CopyProgress),
) -> Result<Instance, String> {
    let Some(root) = inst.root.as_deref().filter(|_| inst.record.paths.tools.is_none()) else {
        return Ok(inst.clone());
    };
    let items = scan_tools(tools)?;
    if total(&items).saturating_sub(done_bytes(&items, root)) + SPARE_BYTES > free_space(root)? {
        return Err("There isn't enough free space for the modding tools.".into());
    }
    if cfg!(windows) && path_too_long(&root.to_string_lossy(), longest(&items)) {
        return Err("This folder's path is too long for Windows. Move it to a shorter one.".into());
    }
    let dir = root.join(TOOLS);
    // Continues an earlier attempt, but never uses a folder the user made.
    let marker = root.join(resume::TOOLS_MARKER);
    if !marker.is_file() {
        // The same tools are already there, but the record doesn't say so.
        if is_real_dir(&dir) && same_files(&items, root, cancel)? {
            let mut record = inst.record.clone();
            record.paths.tools = Some(TOOLS.into());
            write_record(root, &record)?;
            return store.register(root, record);
        }
        if dir.exists() {
            return Err(format!("{} doesn't match the Tools Pack. Rename it and try again.", dir.display()));
        }
        write_atomic(&marker, b"")?;
    }
    fs::create_dir_all(&dir).map_err(|e| format!("Couldn't create {}: {e}", dir.display()))?;
    let mut record = inst.record.clone();
    record.paths.tools = Some(TOOLS.into());
    let result = copy_all(&items, 0, total(&items), root, cancel, on_progress)
        .and_then(|()| write_record(root, &record))
        .and_then(|()| store.register(root, record));
    if result.is_err() {
        let _ = write_record(root, &inst.record);
    } else {
        let _ = fs::remove_file(marker);
    }
    result
}

/// Extract a download straight into the new folder.
fn extract_engine(
    d: &Download,
    req: &Request<'_>,
    total_bytes: u64,
    cancel: &AtomicBool,
    on_progress: &mut dyn FnMut(CopyProgress),
) -> Result<(), String> {
    let to = req.target.join("OpenMW");
    let mut last: Option<std::time::Instant> = None;
    let mut progress = |done: u64, _: u64| {
        if last.is_none_or(|t| t.elapsed().as_millis() >= 100) {
            last = Some(std::time::Instant::now());
            on_progress(CopyProgress { done_bytes: done, total_bytes, current_file: "OpenMW".into() });
        }
    };
    let result = d.extract(&to, &mut progress, cancel);
    if cancel.load(Ordering::Relaxed) {
        return Err(CANCELLED.into());
    }
    result?;
    replace_links(&to, &to)?;
    let found = engine::inspect(&to, req.os)?;
    if found.dir != to || !found.programs.iter().any(|p| p == req.engine.program()) {
        return Err("The extracted OpenMW isn't complete. Download it again.".into());
    }
    Ok(())
}

pub(crate) fn copy_all(
    items: &[Item],
    already_done: u64,
    total_bytes: u64,
    root: &Path,
    cancel: &AtomicBool,
    on_progress: &mut dyn FnMut(CopyProgress),
) -> Result<(), String> {
    let mut done = already_done;
    let mut last: Option<std::time::Instant> = None;
    let mut buf = vec![0u8; 1024 * 1024];
    for item in items {
        let to = root.join(&item.to);
        let err = |e: std::io::Error| format!("Couldn't copy {}: {e}", item.from.display());
        if let Some(dir) = to.parent() {
            fs::create_dir_all(dir).map_err(err)?;
        }
        if cancel.load(Ordering::Relaxed) {
            return Err(CANCELLED.into());
        }
        if item.done(root) {
            done += item.bytes;
            continue;
        }
        if let Some(link) = &item.link {
            make_link(link, &to)?;
            continue;
        }
        // Replaced rather than written into, in case it is a link to a file
        // somewhere else.
        match fs::remove_file(&to) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(err(e)),
            _ => {}
        }
        let mut from = File::open(&item.from).map_err(err)?;
        let mut out = File::create(&to).map_err(err)?;
        let mut copied = 0u64;
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(CANCELLED.into());
            }
            let n = from.read(&mut buf).map_err(err)?;
            if n == 0 {
                break;
            }
            out.write_all(&buf[..n]).map_err(err)?;
            copied += n as u64;
            done += n as u64;
            if last.is_none_or(|t| t.elapsed().as_millis() >= 100) {
                last = Some(std::time::Instant::now());
                on_progress(CopyProgress {
                    done_bytes: done,
                    total_bytes,
                    current_file: item.to.to_string_lossy().into_owned(),
                });
            }
        }
        if copied != item.bytes {
            return Err(format!("{} changed while it was being copied. Try again.", item.from.display()));
        }
        // Keep file dates where possible; some tools sort plugins by date.
        if let Ok(t) = from.metadata().and_then(|m| m.modified()) {
            let _ = out.set_modified(t);
        }
        #[cfg(unix)]
        if let Ok(m) = from.metadata() {
            let _ = fs::set_permissions(&to, m.permissions());
        }
    }
    on_progress(CopyProgress { done_bytes: done, total_bytes, current_file: String::new() });
    Ok(())
}

/// A link inside a macOS app, made again in the copy.
fn make_link(link: &Path, to: &Path) -> Result<(), String> {
    if fs::symlink_metadata(to).is_ok() {
        fs::remove_file(to).map_err(|e| format!("Couldn't replace {}: {e}", to.display()))?;
    }
    #[cfg(unix)]
    let made = std::os::unix::fs::symlink(link, to);
    // Only macOS apps have them.
    #[cfg(not(unix))]
    let made: std::io::Result<()> = {
        let _ = link;
        Err(std::io::ErrorKind::Unsupported.into())
    };
    made.map_err(|e| {
        format!(
            "Couldn't copy {}: {e}. This drive can't hold the links that Mac apps need. Choose a folder on a Mac drive (APFS or Mac OS Extended).",
            to.display()
        )
    })
}

fn finish(store: &InstanceStore, req: &Request<'_>, record: &InstanceRecord) -> Result<Instance, String> {
    let root = req.target;
    let write =
        |p: &Path, text: &str| fs::write(p, text).map_err(|e| format!("Couldn't save {}: {e}", p.display()));
    fs::create_dir_all(root.join("userdata/data")).map_err(|e| format!("Couldn't create userdata: {e}"))?;
    // OpenMW's own settings file is in the engine folder, or inside the app.
    let data = engine_data_dir(&record.paths.openmw);
    let engine_cfg = root.join(&data).join("openmw.cfg");
    let cfg = fs::read_to_string(&engine_cfg).map_err(|e| format!("Couldn't read OpenMW's settings: {e}"))?;
    write(&engine_cfg, &portable_engine_cfg(&cfg, &"../".repeat(data.components().count())))?;
    write(&root.join("config/openmw.cfg"), &starting_cfg(&root.join("Morrowind/Data Files")))?;

    let built = Instance { record: record.clone(), root: Some(root.to_path_buf()) };
    let report = check(&built)?;
    if !report.ok() {
        let mut all = report.leaks;
        all.extend(report.missing_folders.iter().map(|m| format!("Missing folder: {m}")));
        all.extend(report.missing_files.iter().map(|m| format!("Missing file: {m}")));
        return Err(format!("The new folder didn't pass its check:\n{}", all.join("\n")));
    }
    // Last, so a half-made folder is never taken for a finished one.
    write_record(root, record)?;
    let _ = fs::remove_file(root.join(resume::MARKER));
    let _ = crate::play::launcher::write(&built);
    store.register(root, record.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Temp(PathBuf);
    impl Temp {
        fn new() -> Temp {
            let p = std::env::temp_dir().join(format!("momw-gui-new-{}", new_id()));
            fs::create_dir_all(&p).unwrap();
            Temp(p)
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn put(p: PathBuf, text: &str) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }

    fn pack(t: &Temp) -> PathBuf {
        put(t.0.join("pack/umo.exe"), "tool");
        t.0.join("pack")
    }

    #[test]
    fn tools_are_included_and_added_to_older_folders() {
        let t = Temp::new();
        let target = t.0.join("new");
        let (store, r) = run(&t, &target, &[], false);
        let mut inst = r.unwrap();
        assert!(target.join("tools/umo.exe").is_file());
        let platform = crate::pack::current_platform().unwrap();
        let umo = inst.tool(&platform, &t.0.join("elsewhere"), crate::domain::platform::ToolRole::Umo);
        assert!(umo.starts_with(&target), "{umo:?}");

        // Made before tools were included.
        fs::remove_dir_all(target.join("tools")).unwrap();
        inst.record.paths.tools = None;
        write_record(&target, &inst.record).unwrap();
        assert_eq!(check(&inst).unwrap().notes.len(), 1);
        // Someone else's folder is refused; the same tools are accepted.
        put(target.join("tools/umo.exe"), "TOOL");
        let go = AtomicBool::new(false);
        assert!(add_tools(&store, &inst, &pack(&t), &go, &mut |_| {}).is_err());
        assert_eq!(fs::read_to_string(target.join("tools/umo.exe")).unwrap(), "TOOL");
        put(target.join("tools/umo.exe"), "tool");
        let same = add_tools(&store, &inst, &pack(&t), &go, &mut |_| {}).unwrap();
        assert_eq!(same.record.paths.tools, Some("tools".into()));
        fs::remove_dir_all(target.join("tools")).unwrap();
        write_record(&target, &inst.record).unwrap();
        let no = AtomicBool::new(true);
        assert!(add_tools(&store, &inst, &pack(&t), &no, &mut |_| {}).is_err());
        let inst = add_tools(&store, &inst, &pack(&t), &AtomicBool::new(false), &mut |_| {}).unwrap();
        assert!(target.join("tools/umo.exe").is_file() && check(&inst).unwrap().ok());
        assert!(check(&inst).unwrap().notes.is_empty());
        assert_eq!(super::super::read_record(&target).unwrap().paths.tools, Some("tools".into()));
    }

    fn sources(t: &Temp, managed: bool) -> (EngineChoice, Morrowind) {
        let e = t.0.join("engine");
        put(e.join("fork.exe"), "game");
        put(e.join("resources/version"), "0.51.0");
        put(e.join("resources/vfs-mw/x"), "x");
        put(e.join("plugins/p.dll"), "p");
        put(e.join("mods/big.bin"), "not the engine");
        put(
            e.join("openmw.cfg"),
            "data-local=\"?userdata?data\"\nuser-data=\"?userdata?\"\nconfig=\"?userconfig?\"\nresources=./resources\ndata=./resources/vfs-mw\n",
        );
        let m = t.0.join("mw");
        for f in ["Morrowind.esm", "Morrowind.bsa", "Tribunal.esm"] {
            put(m.join("Data Files").join(f), f);
        }
        put(m.join("Morrowind.ini"), "[General]");
        put(m.join("Morrowind.exe"), "not needed");
        let engine = EngineSource { dir: e, program: "fork.exe".into(), managed };
        (EngineChoice::Folder(engine), crate::locations::morrowind::inspect(&m).unwrap())
    }

    fn run(
        t: &Temp,
        target: &Path,
        folders: &[&str],
        cancel: bool,
    ) -> (InstanceStore, Result<Instance, String>) {
        let (engine, morrowind) = sources(t, false);
        let store = InstanceStore::load(t.0.join("app")).unwrap();
        let folders: Vec<String> = folders.iter().map(|s| s.to_string()).collect();
        let req = Request {
            target,
            name: "Test",
            mod_list: "starter",
            engine: &engine,
            morrowind: &morrowind,
            tools: &pack(t),
            folders: &folders,
            os: Os::Windows,
            resume: true,
        };
        let r = create(&store, &req, &AtomicBool::new(cancel), &mut |_| {});
        (store, r)
    }

    /// A macOS OpenMW is copied as a whole app, with the links in it, and its
    /// own settings point back to the instance.
    #[cfg(unix)]
    #[test]
    fn copies_a_mac_app_whole() {
        use std::os::unix::fs::symlink;
        let t = Temp::new();
        let (_, morrowind) = sources(&t, false);
        let app = t.0.join("Apps/OpenMW.app/Contents");
        for f in ["MacOS/openmw", "MacOS/openmw-iniimporter", "Resources/resources/version"] {
            put(app.join(f), "x");
        }
        put(app.join("Resources/resources/vfs-mw/x"), "x");
        put(app.join("Resources/openmw.cfg"), GOOD_CFG);
        put(app.join("Frameworks/X.framework/Versions/A/X"), "lib");
        symlink("A", app.join("Frameworks/X.framework/Versions/Current")).unwrap();
        symlink("Versions/Current/X", app.join("Frameworks/X.framework/X")).unwrap();
        symlink(t.0.join("mw"), app.join("outside")).unwrap();
        let engine = EngineChoice::Folder(EngineSource {
            dir: app.join("MacOS"),
            program: "openmw".into(),
            managed: false,
        });
        let p = plan(&t.0.join("new"), &engine, &morrowind, &pack(&t), Os::MacOs).unwrap();
        assert!(p.errors.is_empty(), "{:?}", p.errors);
        assert_eq!(p.folders.len(), 1);
        assert!(p.folders[0].required && p.folders[0].name == "OpenMW.app");

        let store = InstanceStore::load(t.0.join("app")).unwrap();
        let target = t.0.join("new");
        let req = Request {
            target: &target,
            name: "Mac",
            mod_list: "starter",
            engine: &engine,
            morrowind: &morrowind,
            tools: &pack(&t),
            folders: &[],
            os: Os::MacOs,
            resume: false,
        };
        let inst = create(&store, &req, &AtomicBool::new(false), &mut |_| {}).unwrap();
        assert_eq!(inst.record.paths.openmw, Path::new("OpenMW/OpenMW.app/Contents/MacOS"));
        let copy = target.join("OpenMW/OpenMW.app/Contents");
        assert!(copy.join("MacOS/openmw").is_file());
        let current = copy.join("Frameworks/X.framework/Versions/Current");
        assert_eq!(fs::read_link(&current).unwrap(), Path::new("A"));
        assert_eq!(fs::read_to_string(copy.join("Frameworks/X.framework/X")).unwrap(), "lib");
        assert!(fs::symlink_metadata(copy.join("outside")).is_err(), "links that lead out aren't copied");
        let cfg = fs::read_to_string(copy.join("Resources/openmw.cfg")).unwrap();
        assert!(cfg.starts_with("data-local=../../../../userdata/data\n"), "{cfg}");
        assert!(check(&inst).unwrap().ok(), "{:?}", check(&inst).unwrap());
        // The originals are only read.
        assert!(fs::read_to_string(app.join("Resources/openmw.cfg")).unwrap() == GOOD_CFG);
    }

    #[test]
    fn creates_a_folder_that_passes_its_check() {
        let t = Temp::new();
        let target = t.0.join("new/list");
        let (store, r) = run(&t, &target, &["plugins"], false);
        let inst = r.unwrap();
        assert!(check(&inst).unwrap().ok());
        assert_eq!(inst.record.program.as_deref(), Some("fork.exe"));
        for f in
            ["OpenMW/fork.exe", "OpenMW/plugins/p.dll", "OpenMW/resources/version", "state/instance.json"]
        {
            assert!(target.join(f).is_file(), "{f}");
        }
        assert!(target.join("Morrowind/Data Files/Morrowind.esm").is_file());
        assert!(!target.join("OpenMW/mods").exists() && !target.join("Morrowind/Morrowind.exe").exists());
        assert_eq!(store.list().len(), 1);
        let left = fs::read_dir(&target).unwrap().flatten();
        assert!(left.into_iter().all(|e| !e.file_name().to_string_lossy().starts_with('.')));
        // The original settings are untouched.
        assert!(fs::read_to_string(t.0.join("engine/openmw.cfg")).unwrap().contains("?userconfig?"));
    }

    fn marker(target: &Path) -> Setup {
        match resume::look(target) {
            Found::Unfinished(Some(s)) => s,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_stopped_copy_can_be_continued() {
        let t = Temp::new();
        let target = t.0.join("new");
        let (store, r) = run(&t, &target, &["plugins"], true);
        assert_eq!(r.unwrap_err(), CANCELLED);
        let id = marker(&target).id;
        assert_eq!(resume::list(&store).len(), 1);

        // Continuing keeps what is there and replaces what is half done.
        let half = target.join("Morrowind/Data Files/Morrowind.esm");
        put(half.clone(), "Mor");
        // Same size, but a different date.
        let dated = target.join("Morrowind/Data Files/Tribunal.esm");
        put(dated.clone(), "tribunal.ESM");
        let old_date = std::time::SystemTime::UNIX_EPOCH;
        File::options().write(true).open(&dated).unwrap().set_modified(old_date).unwrap();
        let (engine, m) = sources(&t, false);
        put(target.join("Morrowind/Morrowind.ini"), "[general]");
        let p = plan(&target, &engine, &m, &pack(&t), Os::Windows).unwrap();
        // Only the last file counts as copied.
        assert!(p.resumes && p.errors.is_empty() && p.done_bytes == 9, "{p:?}");
        let inst = run(&t, &target, &["plugins"], false).1;
        let inst = inst.unwrap();
        assert_eq!(inst.record.id, id);
        assert_eq!(fs::read_to_string(half).unwrap(), "Morrowind.esm");
        assert_eq!(fs::read_to_string(dated).unwrap(), "Tribunal.esm");
        assert!(check(&inst).unwrap().ok() && !target.join(resume::MARKER).exists());
        let store = InstanceStore::load(t.0.join("app")).unwrap();
        assert!(resume::list(&store).is_empty() && store.list().len() == 1);
        // Now it is finished.
        let e = run(&t, &target, &[], false).1.unwrap_err();
        assert!(e.contains("finished mod list"), "{e}");
    }

    #[test]
    fn continuing_needs_the_users_agreement() {
        let t = Temp::new();
        let target = t.0.join("new");
        let (store, _) = run(&t, &target, &[], true);
        let (engine, m) = sources(&t, false);
        let req = Request {
            target: &target,
            name: "T",
            mod_list: "s",
            engine: &engine,
            morrowind: &m,
            tools: &pack(&t),
            folders: &[],
            os: Os::Windows,
            resume: false,
        };
        assert!(create(&store, &req, &AtomicBool::new(false), &mut |_| {}).is_err());
        // A second copy of the app can't work on it at the same time.
        let _lock = store.creating().unwrap();
        let req = Request { resume: true, ..req };
        let other = InstanceStore::load(t.0.join("app")).unwrap();
        assert!(create(&other, &req, &AtomicBool::new(false), &mut |_| {}).is_err());
    }

    #[test]
    fn changed_choices_replace_the_old_parts() {
        let t = Temp::new();
        let target = t.0.join("new");
        assert!(run(&t, &target, &["plugins"], true).1.is_err());
        put(target.join("OpenMW/old-fork.dll"), "old");
        put(target.join("Morrowind/Data Files/Keep.esm"), "kept: same Morrowind");
        let inst = run(&t, &target, &[], false).1.unwrap();
        assert!(!target.join("OpenMW/old-fork.dll").exists());
        assert!(target.join("Morrowind/Data Files/Keep.esm").is_file());
        assert!(check(&inst).unwrap().ok());
    }

    #[test]
    fn older_attempts_are_recognised_but_other_folders_are_not() {
        let t = Temp::new();
        let old = t.0.join("old");
        for p in PARTS.iter().filter(|p| **p != TOOLS) {
            fs::create_dir_all(old.join(p)).unwrap();
        }
        put(old.join("OpenMW/half.dll"), "x");
        assert!(matches!(resume::look(&old), Found::Unfinished(None)));
        for bad in ["holiday.jpg", "mods/mod.esp", "downloads/a.zip", "userdata/saves/a.omwsave"] {
            put(old.join(bad), "keep");
            assert!(matches!(resume::look(&old), Found::Other(_)), "{bad}");
            fs::remove_file(old.join(bad)).unwrap();
        }
        fs::remove_dir(old.join("userdata/saves")).unwrap();
        let inst = run(&t, &old, &[], false).1.unwrap();
        assert!(check(&inst).unwrap().ok() && !old.join("OpenMW/half.dll").exists());
    }

    #[test]
    fn deleting_removes_only_what_was_made() {
        let t = Temp::new();
        let target = t.0.join("new");
        let (store, _) = run(&t, &target, &[], true);
        put(target.join("notes.txt"), "mine");
        resume::delete(&store, &target).unwrap();
        let left: Vec<_> = fs::read_dir(&target).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(left, ["notes.txt"]);
        assert!(resume::list(&store).is_empty() && resume::delete(&store, &target).is_err());
        // Nothing but an unfinished setup is ever deleted.
        let made = t.0.join("made");
        run(&t, &made, &[], false).1.unwrap();
        assert!(resume::delete(&store, &made).is_err() && made.join("OpenMW/fork.exe").is_file());
    }

    #[test]
    fn a_folder_finished_just_before_a_crash_is_added() {
        let t = Temp::new();
        let target = t.0.join("new");
        let (store, r) = run(&t, &target, &[], false);
        let mut record = r.unwrap().record;
        store.forget(&record.id).unwrap();
        // Windows programs are refused elsewhere.
        if !cfg!(windows) {
            record.program = Some("fork".into());
            // A folder from Linux is refused on macOS.
            if cfg!(target_os = "macos") {
                record.paths.openmw = "OpenMW/OpenMW.app/Contents/MacOS".into();
            }
            write_record(&target, &record).unwrap();
        }
        store.note_unfinished(&target).unwrap();
        assert!(resume::list(&store).is_empty());
        assert_eq!(store.list().len(), 1);
        assert!(store.unfinished_roots().is_empty());
    }
    #[test]
    fn refuses_unsafe_folders() {
        let t = Temp::new();
        put(t.0.join("full/file.txt"), "keep me");
        for bad in ["full", "engine/inside", "mw/inside", "", "mw/Data Files/x"] {
            let target = if bad.is_empty() { t.0.clone() } else { t.0.join(bad) };
            assert!(run(&t, &target, &[], false).1.is_err(), "{bad:?} was accepted");
        }
        assert_eq!(fs::read_to_string(t.0.join("full/file.txt")).unwrap(), "keep me");
        assert!(!t.0.join("engine/inside").exists());
    }

    fn download(t: &Temp, extra: &str) -> Download {
        use zip::write::SimpleFileOptions;
        let file = t.0.join("OpenMW-fork.zip");
        let mut z = zip::ZipWriter::new(File::create(&file).unwrap());
        for (f, text) in [
            ("wrap/fork.exe", "game"),
            ("wrap/openmw-iniimporter.exe", "x"),
            ("wrap/resources/version", "0.51.0"),
            ("wrap/resources/vfs-mw/x", "x"),
            ("wrap/openmw.cfg", extra),
        ] {
            z.start_file(f, SimpleFileOptions::default()).unwrap();
            z.write_all(text.as_bytes()).unwrap();
        }
        z.finish().unwrap();
        Download::open(&file, Os::Windows, Path::new("")).unwrap()
    }

    fn run_download(t: &Temp, target: &Path, cfg: &str, cancel: bool) -> Result<Instance, String> {
        let (_, m) = sources(t, false);
        let store = InstanceStore::load(t.0.join("app")).unwrap();
        let req = Request {
            target,
            name: "T",
            mod_list: "s",
            engine: &EngineChoice::Download(download(t, cfg), "fork.exe".into()),
            morrowind: &m,
            tools: &pack(t),
            folders: &[],
            os: Os::Windows,
            resume: true,
        };
        // Cancels part-way, while OpenMW is already in place.
        let stop = AtomicBool::new(false);
        let mut last = 0;
        let r = create(&store, &req, &stop, &mut |p| {
            assert!(p.done_bytes >= last && p.done_bytes <= p.total_bytes);
            last = p.done_bytes;
            assert!(target.join("OpenMW").is_dir());
            stop.store(cancel, Ordering::Relaxed);
        });
        // Nothing is extracted anywhere but the target.
        assert!(!t.0.join("app/engines").exists());
        r
    }

    const GOOD_CFG: &str = "config=\"?userconfig?\"\nresources=./resources\ndata=./resources/vfs-mw\n";

    #[test]
    fn extracts_a_download_straight_into_place() {
        let t = Temp::new();
        let target = t.0.join("new");
        let inst = run_download(&t, &target, GOOD_CFG, false).unwrap();
        assert!(check(&inst).unwrap().ok());
        assert!(
            target.join("OpenMW/fork.exe").is_file() && target.join("OpenMW/resources/version").is_file()
        );
        let mut names: Vec<_> =
            fs::read_dir(&target).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        let mut parts = PARTS.to_vec();
        parts.push(crate::play::launcher::name(crate::instance::this_os()));
        parts.sort();
        assert_eq!(names, parts);
        assert!(t.0.join("OpenMW-fork.zip").is_file());
    }

    #[test]
    fn a_stopped_download_can_be_continued() {
        let t = Temp::new();
        let target = t.0.join("new");
        assert_eq!(run_download(&t, &target, GOOD_CFG, true).unwrap_err(), CANCELLED);
        put(target.join("OpenMW/fork.exe"), "half");
        marker(&target);
        let inst = run_download(&t, &target, GOOD_CFG, false).unwrap();
        assert!(check(&inst).unwrap().ok());
        assert_eq!(fs::read_to_string(target.join("OpenMW/fork.exe")).unwrap(), "game");

        // A bad OpenMW can be replaced with another.
        let target = t.0.join("bad");
        assert!(run_download(&t, &target, "data=?global?/x\n", false).is_err());
        assert!(marker(&target).extracted);
        assert!(run(&t, &target, &[], false).1.is_ok());
    }
    #[test]
    fn suggests_engine_folders_but_not_mods() {
        let t = Temp::new();
        let target = t.0.join("new");
        let ticked = |managed| {
            let (e, m) = sources(&t, managed);
            let p = plan(&target, &e, &m, &pack(&t), Os::Windows).unwrap();
            assert!(p.errors.is_empty(), "{:?}", p.errors);
            p.folders.into_iter().filter(|f| f.suggested).map(|f| f.name).collect::<Vec<_>>()
        };
        assert_eq!(ticked(false), ["plugins", "resources"]);
        assert_eq!(ticked(true), ["mods", "plugins", "resources"]);
    }

    #[test]
    fn a_leaky_engine_is_refused() {
        let t = Temp::new();
        sources(&t, false);
        let target = t.0.join("new");
        let (engine, m) = sources(&t, false);
        let cfg = t.0.join("engine/openmw.cfg");
        let text = fs::read_to_string(&cfg).unwrap();
        fs::write(&cfg, text + "data=?global?/x\n").unwrap();
        let store = InstanceStore::load(t.0.join("app")).unwrap();
        let req = Request {
            target: &target,
            name: "T",
            mod_list: "s",
            engine: &engine,
            morrowind: &m,
            tools: &pack(&t),
            folders: &[],
            os: Os::Windows,
            resume: true,
        };
        let e = create(&store, &req, &AtomicBool::new(false), &mut |_| {}).unwrap_err();
        assert!(e.contains("?global?"), "{e}");
        assert!(store.list().is_empty() && !target.join("state/instance.json").exists());
    }

    #[cfg(unix)]
    #[test]
    fn links_inside_openmw_become_files() {
        use std::os::unix::fs::symlink;
        let t = Temp::new();
        sources(&t, false);
        let lib = t.0.join("engine/lib");
        put(lib.join("libx.so.1.2"), "library");
        put(t.0.join("secret"), "outside");
        symlink("libx.so.1.2", lib.join("libx.so.1")).unwrap();
        symlink("libx.so.1", lib.join("libx.so")).unwrap();
        symlink(t.0.join("secret"), lib.join("out")).unwrap();
        symlink("missing", lib.join("broken")).unwrap();
        let target = t.0.join("new");
        // "lib" is always copied.
        run(&t, &target, &[], false).1.unwrap();
        for f in ["libx.so", "libx.so.1", "libx.so.1.2"] {
            let m = fs::symlink_metadata(target.join("OpenMW/lib").join(f)).unwrap();
            assert!(m.is_file() && m.len() == 7, "{f}");
        }
        assert!(!target.join("OpenMW/lib/out").exists() && !target.join("OpenMW/lib/broken").exists());

        replace_links(&lib, &lib).unwrap();
        assert!(fs::symlink_metadata(lib.join("libx.so")).unwrap().is_file());
        assert!(fs::symlink_metadata(lib.join("out")).unwrap().is_symlink());
        assert!(!target.join("state/run-test.sh").exists());
    }

    /// Makes a real copy. Needs MOMW_NEW_TARGET, MOMW_ENGINE and MOMW_GAME.
    #[test]
    #[ignore]
    fn real_create() {
        let var = |n: &str| PathBuf::from(std::env::var(n).expect(n));
        let t = Temp::new();
        // A folder, or a downloaded zip.
        let from = var("MOMW_ENGINE");
        let os = crate::pack::current_platform().unwrap().os;
        let program = crate::domain::engine_rules::exe_name("openmw", os);
        let exe_7z = crate::domain::engine_rules::exe_name("7zmo", os);
        let engine = if from.is_dir() {
            EngineChoice::Folder(EngineSource { dir: from, program, managed: false })
        } else {
            EngineChoice::Download(
                Download::open(&from, os, &var("MOMW_TEST_PACK").join(exe_7z)).unwrap(),
                program,
            )
        };
        let m = crate::locations::morrowind::inspect(&var("MOMW_GAME")).unwrap();
        let target = var("MOMW_NEW_TARGET");
        let tools = var("MOMW_TEST_PACK");
        let p = plan(&target, &engine, &m, &tools, os).unwrap();
        println!("{p:#?}");
        let folders: Vec<String> = p.folders.iter().filter(|f| f.suggested).map(|f| f.name.clone()).collect();
        let store = InstanceStore::load(t.0.join("app")).unwrap();
        let req = Request {
            target: &target,
            name: "Real test",
            mod_list: "morrowind-starter-pack",
            engine: &engine,
            morrowind: &m,
            tools: &tools,
            folders: &folders,
            os,
            resume: true,
        };
        let inst = create(&store, &req, &AtomicBool::new(false), &mut |_| {}).unwrap();
        println!("{:#?}", check(&inst).unwrap());
    }
}
