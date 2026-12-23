//! Installed mod lists ("instances"), each with its own paths
//! (docs/PLAN.md §4.6).
//!
//! - **Standard** records live in `instances.json` in the app's data folder.
//! - **Portable** records live inside the instance (`state/instance.json`) with
//!   relative paths, so they survive a move. The app only remembers the folder.

pub mod check;
pub mod create;
pub mod delete;
pub mod resume;
pub mod saves;
pub mod standard;
pub mod update;

#[cfg(test)]
mod tests;

use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::domain::platform::{Os, Platform, ToolRole};

const RECORD_FILE: &str = "state/instance.json";
/// Written after a successful Configure.
pub(crate) const CONFIGURED_FILE: &str = "configured.json";
const REGISTRY_FILE: &str = "instances.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    Standard,
    Portable,
}

/// Full paths for Standard instances; relative to the root for Portable ones.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstancePaths {
    pub openmw: PathBuf,
    pub data_files: PathBuf,
    pub morrowind_ini: PathBuf,
    pub mods: PathBuf,
    pub downloads: PathBuf,
    pub config: PathBuf,
    pub user_data: PathBuf,
    pub state: PathBuf,
    /// The instance's own Tools Pack. `None` = use the app's current pack.
    pub tools: Option<PathBuf>,
}

impl InstancePaths {
    pub fn portable_default() -> InstancePaths {
        InstancePaths {
            openmw: "OpenMW".into(),
            data_files: "Morrowind/Data Files".into(),
            morrowind_ini: "Morrowind/Morrowind.ini".into(),
            mods: "mods".into(),
            downloads: "downloads".into(),
            config: "config".into(),
            user_data: "userdata".into(),
            state: "state".into(),
            tools: None,
        }
    }

    fn all(&self) -> Vec<&PathBuf> {
        let mut v = vec![
            &self.openmw,
            &self.data_files,
            &self.morrowind_ini,
            &self.mods,
            &self.downloads,
            &self.config,
            &self.user_data,
            &self.state,
        ];
        v.extend(&self.tools);
        v
    }

    pub(crate) fn under(&self, root: &Path) -> InstancePaths {
        // Pushing part by part gives the right separators on every OS.
        let j = |p: &PathBuf| p.components().fold(root.to_path_buf(), |acc, c| acc.join(c));
        InstancePaths {
            openmw: j(&self.openmw),
            data_files: j(&self.data_files),
            morrowind_ini: j(&self.morrowind_ini),
            mods: j(&self.mods),
            downloads: j(&self.downloads),
            config: j(&self.config),
            user_data: j(&self.user_data),
            state: j(&self.state),
            tools: self.tools.as_ref().map(j),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstanceRecord {
    pub id: String,
    pub name: String,
    /// Mod list name as umo and the configurator know it.
    pub mod_list: String,
    pub mode: Mode,
    #[serde(default)]
    pub beta: bool,
    #[serde(default)]
    pub dev: bool,
    /// Game program inside the OpenMW folder; forks may rename it.
    #[serde(default)]
    pub program: Option<String>,
    pub paths: InstancePaths,
}

impl InstanceRecord {
    fn validate(&self) -> Result<(), String> {
        if self.name.trim().is_empty() || self.mod_list.trim().is_empty() {
            return Err("An instance needs a name and a mod list.".into());
        }
        if let Some(f) = &self.program {
            let mut parts = Path::new(f).components();
            if !matches!((parts.next(), parts.next()), (Some(Component::Normal(_)), None)) {
                return Err(format!("{f} isn't a plain file name."));
            }
        }
        for p in self.paths.all() {
            let ok = match self.mode {
                Mode::Standard => p.is_absolute(),
                Mode::Portable => {
                    !p.as_os_str().is_empty() && p.components().all(|c| matches!(c, Component::Normal(_)))
                }
            };
            if !ok {
                return Err(match self.mode {
                    Mode::Standard => format!("{} isn't a full path.", p.display()),
                    Mode::Portable => format!("{} points outside the portable folder.", p.display()),
                });
            }
        }
        // The app finds the record here, so this one can't be changed.
        if self.mode == Mode::Portable && self.paths.state != Path::new("state") {
            return Err("A portable instance must keep its state in the \"state\" folder.".into());
        }
        Ok(())
    }
}

/// A record together with where it is on this computer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Instance {
    pub record: InstanceRecord,
    /// Set for Portable instances.
    pub root: Option<PathBuf>,
}

impl Instance {
    /// Full paths on this computer.
    pub fn paths(&self) -> InstancePaths {
        match &self.root {
            Some(root) => self.record.paths.under(root),
            None => self.record.paths.clone(),
        }
    }

    /// Full path of a tool. `pack_dir` is used if the instance has no Tools
    /// Pack of its own.
    pub fn tool(&self, platform: &Platform, pack_dir: &Path, role: ToolRole) -> PathBuf {
        let tools = self.paths().tools.unwrap_or_else(|| pack_dir.to_path_buf());
        let spec = platform.tool_layout().into_iter().find(|s| s.role == role);
        spec.map(|s| s.rel_path.split('/').fold(tools, |acc, c| acc.join(c))).unwrap_or_default()
    }

    /// Text of `momw-configurator.toml`. Made fresh from the record, so it is
    /// right again after a move. `pack_dir` is used if the instance has no
    /// Tools Pack of its own.
    pub fn configurator_toml(&self, platform: &Platform, pack_dir: &Path) -> String {
        let mut out = String::from("[FilePaths]\n");
        for (key, path) in self.configurator_paths(platform, pack_dir) {
            out.push_str(&format!("{key} = {}\n", toml_string(&path.to_string_lossy())));
        }
        out
    }

    /// Everything the configurator needs to be told.
    pub(crate) fn configurator_paths(
        &self,
        platform: &Platform,
        pack_dir: &Path,
    ) -> [(&'static str, PathBuf); 10] {
        let p = self.paths();
        let tool = |role: ToolRole| self.tool(platform, pack_dir, role);
        let exe = if platform.os == Os::Windows { ".exe" } else { "" };
        let engine = |name: &str| p.openmw.join(format!("{name}{exe}"));
        [
            ("DeltaPluginExe", tool(ToolRole::DeltaPlugin)),
            ("GoCoverifyExe", tool(ToolRole::GoCoverify)),
            ("LumenaireExe", tool(ToolRole::Lumenaire)),
            ("ValidatorExe", tool(ToolRole::Validator)),
            ("IniImporterExe", engine("openmw-iniimporter")),
            ("NavmeshtoolExe", engine("openmw-navmeshtool")),
            (
                "OpenmwExe",
                self.record.program.as_ref().map_or_else(|| engine("openmw"), |f| p.openmw.join(f)),
            ),
            ("MorrowindDotIniPath", p.morrowind_ini.clone()),
            ("ModBaseDir", p.mods.clone()),
            ("MorrowindDataFiles", p.data_files.clone()),
        ]
    }

    /// Write the configurator's settings into the instance's own folder.
    pub fn write_configurator_toml(&self, platform: &Platform, pack_dir: &Path) -> Result<PathBuf, String> {
        let file = self.paths().state.join("momw-configurator.toml");
        write_atomic(&file, self.configurator_toml(platform, pack_dir).as_bytes())?;
        Ok(file)
    }
}

fn toml_string(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if c.is_control() => out.push_str(&format!("\\u{:04X}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let err = |e: std::io::Error| format!("Couldn't save {}: {e}", path.display());
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(err)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    fs::write(&tmp, bytes).map_err(err)?;
    fs::rename(&tmp, path).map_err(err)
}

pub(crate) fn new_id() -> String {
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    format!("{nanos:x}-{:x}-{:x}", std::process::id(), COUNTER.fetch_add(1, Ordering::SeqCst))
}

// ------------------------------------------------------------ registry

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PortableEntry {
    id: String,
    name: String,
    root: PathBuf,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Registry {
    #[serde(default)]
    standard: Vec<InstanceRecord>,
    #[serde(default)]
    portable: Vec<PortableEntry>,
    /// Folders of Portable setups that were started but not finished.
    #[serde(default)]
    unfinished: Vec<PathBuf>,
}

/// One row for the home screen.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ListedInstance {
    pub id: String,
    pub name: String,
    pub mode: Mode,
    pub root: Option<PathBuf>,
    /// Where its files are, for showing to the user.
    pub folder: Option<PathBuf>,
    /// `None` if the instance can't be opened; see `problem`.
    pub instance: Option<Instance>,
    pub problem: Option<String>,
    pub next: Next,
    /// Standard only: OpenMW's shared settings are for this one.
    pub active: bool,
    pub installed_version: Option<String>,
    /// Its saved games, if it has that folder.
    pub saves: Option<PathBuf>,
}

fn saves(inst: &Instance) -> Option<PathBuf> {
    Some(inst.paths().user_data.join("saves")).filter(|d| d.is_dir())
}

/// What is left to do for a mod list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Next {
    Install,
    Configure,
    Play,
}

impl Next {
    fn of(inst: &Instance) -> Next {
        let p = inst.paths();
        // umo writes this only when every mod is there.
        if !update::is_complete(inst) {
            Next::Install
        } else if !p.state.join(CONFIGURED_FILE).is_file()
            || crate::skip::is_pending(inst)
            || !check::is_active(inst)
        {
            Next::Configure
        } else {
            Next::Play
        }
    }
}

pub struct InstanceStore {
    data_dir: PathBuf,
    registry: Mutex<Registry>,
}

fn read_record(root: &Path) -> Result<InstanceRecord, String> {
    let file = root.join(RECORD_FILE);
    let bytes = fs::read(&file).map_err(|e| format!("Couldn't read {}: {e}", file.display()))?;
    let record: InstanceRecord = serde_json::from_slice(&bytes)
        .map_err(|e| format!("{} is damaged or not an instance: {e}", file.display()))?;
    if record.mode != Mode::Portable {
        return Err(format!("{} isn't a portable instance.", root.display()));
    }
    record.validate()?;
    Ok(record)
}

/// The tools and OpenMW in a Portable folder only run on the system it was
/// made on.
/// Where OpenMW keeps its own `openmw.cfg` and `resources`: next to the
/// program, or in `Contents/Resources` of a macOS app.
pub fn engine_data_dir(openmw: &Path) -> PathBuf {
    match openmw.parent() {
        Some(contents) if openmw.ends_with("Contents/MacOS") => contents.join("Resources"),
        _ => openmw.to_path_buf(),
    }
}

/// The system this app runs on.
pub(crate) fn this_os() -> Os {
    if cfg!(windows) {
        Os::Windows
    } else if cfg!(target_os = "macos") {
        Os::MacOs
    } else {
        Os::Linux
    }
}

/// A Portable folder only works on the kind of system it was made on.
fn wrong_system(program: &str, openmw: &Path, os: Os) -> Result<(), String> {
    let made_on = if program.to_lowercase().ends_with(".exe") {
        Os::Windows
    } else if openmw.ends_with("Contents/MacOS") {
        Os::MacOs
    } else {
        Os::Linux
    };
    if made_on == os {
        return Ok(());
    }
    Err(format!("This portable folder was made on {}. It only works there.", made_on.display_name()))
}

fn write_record(root: &Path, record: &InstanceRecord) -> Result<(), String> {
    let json = serde_json::to_vec_pretty(record).map_err(|e| e.to_string())?;
    write_atomic(&root.join(RECORD_FILE), &json)
}

impl InstanceStore {
    pub fn load(data_dir: PathBuf) -> Result<InstanceStore, String> {
        let file = data_dir.join(REGISTRY_FILE);
        let registry = match fs::read(&file) {
            Ok(bytes) => match serde_json::from_slice(&bytes) {
                Ok(r) => r,
                Err(_) => {
                    // Keep a damaged list instead of overwriting it.
                    let kept = data_dir.join(format!("{REGISTRY_FILE}.damaged-{}", new_id()));
                    fs::rename(&file, kept).map_err(|e| format!("Couldn't set aside a damaged list: {e}"))?;
                    Registry::default()
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Registry::default(),
            Err(e) => return Err(format!("Couldn't read {}: {e}", file.display())),
        };
        Ok(InstanceStore { data_dir, registry: Mutex::new(registry) })
    }

    /// Save first, so a failed save never leaves memory and disk different.
    fn commit(&self, current: &mut Registry, next: Registry) -> Result<(), String> {
        let json = serde_json::to_vec_pretty(&next).map_err(|e| e.to_string())?;
        write_atomic(&self.data_dir.join(REGISTRY_FILE), &json)?;
        *current = next;
        Ok(())
    }

    #[cfg(test)]
    pub fn add_standard(&self, name: &str, mod_list: &str, paths: InstancePaths) -> Result<Instance, String> {
        self.add_standard_with(name, mod_list, None, paths)
    }

    fn add_standard_with(
        &self,
        name: &str,
        mod_list: &str,
        program: Option<String>,
        paths: InstancePaths,
    ) -> Result<Instance, String> {
        let record = InstanceRecord {
            id: new_id(),
            name: name.trim().into(),
            mod_list: mod_list.trim().into(),
            mode: Mode::Standard,
            beta: false,
            dev: false,
            program,
            paths,
        };
        record.validate()?;
        let mut reg = self.registry.lock().unwrap();
        let mut next = reg.clone();
        next.standard.push(record.clone());
        self.commit(&mut reg, next)?;
        Ok(Instance { record, root: None })
    }

    /// Create the record for a new Portable instance in `root`.
    #[cfg(test)]
    pub fn create_portable(&self, root: &Path, name: &str, mod_list: &str) -> Result<Instance, String> {
        if !root.is_absolute() {
            return Err("Choose a full folder path.".into());
        }
        if root.join(RECORD_FILE).exists() {
            return Err(format!("{} already holds an instance.", root.display()));
        }
        let record = InstanceRecord {
            id: new_id(),
            name: name.trim().into(),
            mod_list: mod_list.trim().into(),
            mode: Mode::Portable,
            beta: false,
            dev: false,
            program: None,
            paths: InstancePaths::portable_default(),
        };
        record.validate()?;
        write_record(root, &record)?;
        self.register(root, record)
    }

    /// Open a Portable folder, for example after it was moved. If the original
    /// is still where it was, this is a copy and gets its own id.
    pub fn open_portable(&self, root: &Path) -> Result<Instance, String> {
        if !root.is_absolute() {
            return Err("Choose a full folder path.".into());
        }
        let mut record = read_record(root)?;
        if let Some(p) = &record.program {
            wrong_system(p, &record.paths.openmw, this_os())?;
        }
        let old = {
            let reg = self.registry.lock().unwrap();
            reg.portable.iter().find(|e| e.id == record.id).map(|e| e.root.clone())
        };
        if let Some(old) = old {
            let same_folder = match (old.canonicalize(), root.canonicalize()) {
                (Ok(a), Ok(b)) => a == b,
                _ => old == root,
            };
            let original_exists = read_record(&old).map(|r| r.id == record.id).unwrap_or(false);
            if !same_folder && original_exists {
                record.id = new_id();
                write_record(root, &record)?;
            }
        }
        self.register(root, record)
    }

    fn register(&self, root: &Path, record: InstanceRecord) -> Result<Instance, String> {
        let mut reg = self.registry.lock().unwrap();
        let mut next = reg.clone();
        next.portable.retain(|e| e.id != record.id && e.root != root);
        next.unfinished.retain(|r| r != root);
        next.portable.push(PortableEntry {
            id: record.id.clone(),
            name: record.name.clone(),
            root: root.to_path_buf(),
        });
        self.commit(&mut reg, next)?;
        Ok(Instance { record, root: Some(root.to_path_buf()) })
    }

    /// Only one folder is created or deleted at a time, even by a second copy
    /// of the app. The system releases the lock if the app crashes.
    fn creating(&self) -> Result<fs::File, String> {
        let file = self.data_dir.join("create.lock");
        let open = || {
            fs::create_dir_all(&self.data_dir)?;
            fs::File::options().create(true).truncate(false).write(true).open(&file)
        };
        let f = open().map_err(|e| format!("Couldn't open {}: {e}", file.display()))?;
        // On Linux, a program that is just starting holds it for a moment.
        for _ in 0..20 {
            if f.try_lock().is_ok() {
                return Ok(f);
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        Err("Another copy of this app is creating a folder. Wait for it to finish.".into())
    }

    fn unfinished_roots(&self) -> Vec<PathBuf> {
        self.registry.lock().unwrap().unfinished.clone()
    }

    fn note_unfinished(&self, root: &Path) -> Result<(), String> {
        let mut reg = self.registry.lock().unwrap();
        let mut next = reg.clone();
        next.unfinished.retain(|r| r != root);
        next.unfinished.push(root.to_path_buf());
        self.commit(&mut reg, next)
    }

    fn forget_unfinished(&self, root: &Path) -> Result<(), String> {
        let mut reg = self.registry.lock().unwrap();
        let mut next = reg.clone();
        next.unfinished.retain(|r| r != root);
        self.commit(&mut reg, next)
    }

    /// Every known instance. One whose folder is gone stays listed, with a
    /// problem, so the user can point the app at its new place.
    pub fn list(&self) -> Vec<ListedInstance> {
        let reg = self.registry.lock().unwrap().clone();
        let standard = reg.standard.into_iter().map(|record| {
            let inst = Instance { record, root: None };
            ListedInstance {
                id: inst.record.id.clone(),
                name: inst.record.name.clone(),
                mode: Mode::Standard,
                root: None,
                folder: inst.record.paths.mods.parent().map(Path::to_path_buf),
                problem: inst.record.validate().err(),
                next: Next::of(&inst),
                active: check::is_active(&inst),
                installed_version: update::installed(&inst),
                saves: saves(&inst),
                instance: Some(inst),
            }
        });
        let portable = reg.portable.into_iter().map(|e| {
            let found = read_record(&e.root).and_then(|r| {
                if r.id == e.id {
                    Ok(r)
                } else {
                    Err(format!("{} now holds a different instance.", e.root.display()))
                }
            });
            let problem = found.as_ref().err().cloned();
            let instance = found.ok().map(|record| Instance { record, root: Some(e.root.clone()) });
            ListedInstance {
                id: e.id,
                name: e.name,
                mode: Mode::Portable,
                folder: Some(e.root.clone()),
                root: Some(e.root),
                next: instance.as_ref().map_or(Next::Install, Next::of),
                active: false,
                installed_version: instance.as_ref().and_then(update::installed),
                saves: instance.as_ref().and_then(saves),
                instance,
                problem,
            }
        });
        standard.chain(portable).collect()
    }

    /// Remove an instance from the list. Never deletes its files.
    pub fn forget(&self, id: &str) -> Result<(), String> {
        let mut reg = self.registry.lock().unwrap();
        let mut next = reg.clone();
        next.standard.retain(|r| r.id != id);
        next.portable.retain(|e| e.id != id);
        self.commit(&mut reg, next)
    }
}
