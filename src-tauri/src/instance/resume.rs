//! Portable setups that were started but not finished.
//!
//! A marker file is written into the new folder before anything else, and
//! removed once the folder is a finished instance. Folders from before there
//! was a marker are recognised by their shape.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::create::{EngineChoice, PARTS, TOOLS};
use super::{write_atomic, InstanceStore, RECORD_FILE};

pub(super) const MARKER: &str = ".setup-incomplete.json";
/// Made by the copying of tools into an older folder.
pub(super) const TOOLS_MARKER: &str = "state/tools-incomplete";

/// Where OpenMW comes from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum EngineFrom {
    #[serde(rename_all = "camelCase")]
    Folder { dir: PathBuf, program: String, folders: Vec<String> },
    #[serde(rename_all = "camelCase")]
    Download { file: PathBuf, bytes: u64, program: String },
}

impl EngineFrom {
    pub fn new(engine: &EngineChoice, folders: &[String]) -> EngineFrom {
        match engine {
            EngineChoice::Folder(s) => {
                let mut folders = folders.to_vec();
                folders.sort();
                EngineFrom::Folder { dir: s.dir.clone(), program: s.program.clone(), folders }
            }
            EngineChoice::Download(d, program) => {
                EngineFrom::Download { file: d.file.clone(), bytes: d.total_bytes, program: program.clone() }
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Setup {
    pub id: String,
    pub name: String,
    pub mod_list: String,
    pub engine: EngineFrom,
    pub morrowind: PathBuf,
    pub tools: PathBuf,
    /// A download has been extracted completely.
    #[serde(default)]
    pub extracted: bool,
}

impl Setup {
    pub fn save(&self, root: &Path) -> Result<(), String> {
        let json = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
        write_atomic(&root.join(MARKER), &json)
    }
}

#[derive(Debug)]
pub enum Found {
    /// Empty, or not there yet.
    New,
    /// `None`: from before there was a marker.
    Unfinished(Option<Setup>),
    Finished,
    /// Holds something else, for this reason.
    Other(String),
}

/// What is in a folder. Changes nothing.
pub fn look(root: &Path) -> Found {
    let names: Vec<String> = match fs::read_dir(root) {
        Ok(d) => d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Found::New,
        Err(e) => return Found::Other(format!("This folder can't be opened: {e}")),
    };
    if names.is_empty() {
        return Found::New;
    }
    if root.join(RECORD_FILE).exists() {
        return Found::Finished;
    }
    // Following a link would change files somewhere else.
    for part in PARTS {
        if let Ok(m) = fs::symlink_metadata(root.join(part)) {
            if !m.is_dir() || m.file_type().is_symlink() {
                return Found::Other(format!("{part} in this folder isn't a normal folder."));
            }
        }
    }
    if let Ok(bytes) = fs::read(root.join(MARKER)) {
        if let Ok(setup) = serde_json::from_slice(&bytes) {
            return Found::Unfinished(Some(setup));
        }
    }
    let known = |n: &String| PARTS.contains(&n.as_str()) || n.starts_with(MARKER);
    let complete = PARTS.iter().filter(|p| **p != TOOLS).all(|p| root.join(p).is_dir());
    let empty = |p: &str| fs::read_dir(root.join(p)).is_ok_and(|mut d| d.next().is_none());
    let no_saves = !root.join("userdata/saves").exists();
    if names.iter().all(known) && complete && empty("mods") && empty("downloads") && no_saves {
        return Found::Unfinished(None);
    }
    Found::Other("This folder isn't empty. Choose an empty folder or a new one.".into())
}

/// One row for the "Unfinished" list.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Unfinished {
    pub root: PathBuf,
    pub setup: Setup,
}

/// Unfinished setups this app knows about. One that turns out to be finished
/// is added to the normal list instead.
pub fn list(store: &InstanceStore) -> Vec<Unfinished> {
    let mut out = vec![];
    for root in store.unfinished_roots() {
        match look(&root) {
            Found::Unfinished(Some(setup)) => out.push(Unfinished { root, setup }),
            Found::Finished => {
                let _ = store.open_portable(&root);
            }
            // Nothing to continue. A drive may only be unplugged, so it stays
            // remembered unless the folder is really empty.
            Found::New if root.is_dir() => {
                let _ = store.forget_unfinished(&root);
            }
            _ => {}
        }
    }
    out
}

/// Delete what an unfinished setup made. Anything else in the folder stays.
pub fn delete(store: &InstanceStore, root: &Path) -> Result<(), String> {
    let _lock = store.creating()?;
    if !matches!(look(root), Found::Unfinished(Some(_))) {
        return Err("This folder isn't an unfinished setup, so nothing was deleted.".into());
    }
    for part in PARTS {
        remove_dir(&root.join(part))?;
    }
    // Last, so an interrupted delete can be done again.
    fs::remove_file(root.join(MARKER)).map_err(|e| format!("Couldn't delete {MARKER}: {e}"))?;
    // Only succeeds if it's empty.
    let _ = fs::remove_dir(root);
    store.forget_unfinished(root)
}

pub(super) fn remove_dir(dir: &Path) -> Result<(), String> {
    match fs::remove_dir_all(dir) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            Err(format!("Couldn't delete {}: {e}", dir.display()))
        }
        _ => Ok(()),
    }
}
