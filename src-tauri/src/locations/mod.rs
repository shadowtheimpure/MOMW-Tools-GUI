//! Where Morrowind and OpenMW are (docs/PLAN.md §4.5).
//!
//! Engines can be a folder the user already has, or an archive, installer or
//! macOS disk image they downloaded, which is extracted into the app's
//! `engines` folder. Forks are
//! welcome. The choices are saved in `locations.json`.

pub mod dmg;
pub mod download;
pub mod engine;
pub mod morrowind;
#[cfg(windows)]
mod registry;

#[cfg(test)]
mod tests;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

use crate::domain::platform::Os;
use crate::instance::{new_id, write_atomic};

use download::Download;
use engine::EngineInfo;
use morrowind::Morrowind;

const FILE: &str = "locations.json";

/// An OpenMW (or fork) the user added.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedEngine {
    pub id: String,
    pub name: String,
    pub dir: PathBuf,
    /// File name of the game program inside `dir`.
    pub program: String,
    pub version: Option<String>,
    /// Extracted by this app, so the app may delete it.
    pub managed: bool,
    #[serde(default)]
    pub warnings: Vec<String>,
    /// The downloaded file it was unpacked from.
    #[serde(default)]
    pub source: Option<String>,
    /// Unpacked into the app's own folder, so the app may delete its files.
    #[serde(default)]
    pub deletable: bool,
}

/// What deleting a copy of OpenMW would do.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineDeletePlan {
    pub dir: PathBuf,
    /// Bytes that will be deleted. 0 if the files are kept.
    pub bytes: u64,
    /// False for the user's own folders: they're only taken off the list.
    pub files: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Locations {
    pub morrowind: Option<Morrowind>,
    pub engines: Vec<SavedEngine>,
    /// Id of the engine in use.
    pub engine: Option<String>,
}

/// Emitted as `engine-import-progress`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportProgress {
    pub done_bytes: u64,
    pub total_bytes: u64,
}

pub struct Inner {
    data_dir: PathBuf,
    os: Os,
    state: Mutex<Locations>,
    busy: AtomicBool,
    cancel: AtomicBool,
}

#[derive(Clone)]
pub struct LocationStore(Arc<Inner>);

struct Busy<'a>(&'a AtomicBool);
impl Drop for Busy<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

impl LocationStore {
    pub fn load(data_dir: PathBuf, os: Os) -> LocationStore {
        let file = data_dir.join(FILE);
        let state = match fs::read(&file).map(|b| serde_json::from_slice::<Locations>(&b)) {
            Ok(Ok(s)) => s,
            Ok(Err(_)) => {
                // Keep a damaged file instead of overwriting it.
                let _ = fs::rename(&file, data_dir.join(format!("{FILE}.damaged-{}", new_id())));
                Locations::default()
            }
            Err(_) => Locations::default(),
        };
        LocationStore(Arc::new(Inner {
            data_dir,
            os,
            state: Mutex::new(state),
            busy: AtomicBool::new(false),
            cancel: AtomicBool::new(false),
        }))
    }

    /// Saved choices, with a warning on anything that has since gone missing.
    pub fn snapshot(&self) -> Locations {
        let mut s = self.0.state.lock().unwrap().clone();
        for e in &mut s.engines {
            e.deletable = self.files_deletable(e);
            if !e.dir.join(&e.program).is_file() {
                e.warnings = vec!["This copy can't be found any more. Was it moved or deleted?".into()];
            }
        }
        if let Some(m) = &mut s.morrowind {
            if let Err(e) = morrowind::inspect(&m.dir) {
                m.warnings = vec![e];
            }
        }
        s
    }

    fn change(&self, f: impl FnOnce(&mut Locations) -> Result<(), String>) -> Result<Locations, String> {
        let mut cur = self.0.state.lock().unwrap();
        let mut next = cur.clone();
        f(&mut next)?;
        let json = serde_json::to_vec_pretty(&next).map_err(|e| e.to_string())?;
        write_atomic(&self.0.data_dir.join(FILE), &json)?;
        *cur = next;
        drop(cur);
        Ok(self.snapshot())
    }

    pub fn set_morrowind(&self, picked: &Path) -> Result<Locations, String> {
        let m = morrowind::inspect(picked)?;
        self.change(|s| {
            s.morrowind = Some(m);
            Ok(())
        })
    }

    pub fn inspect_engine(&self, picked: &Path) -> Result<EngineInfo, String> {
        engine::inspect(picked, self.0.os)
    }

    /// Remember an engine and use it. Adding the same folder again updates it.
    pub fn add_engine(&self, picked: &Path, program: &str, name: &str) -> Result<Locations, String> {
        self.save_engine(self.inspect_engine(picked)?, program, name, false, None)
    }

    fn save_engine(
        &self,
        info: EngineInfo,
        program: &str,
        name: &str,
        managed: bool,
        source: Option<String>,
    ) -> Result<Locations, String> {
        if !info.programs.iter().any(|p| p == program) {
            return Err(format!("{program} isn't one of the game programs in this folder."));
        }
        let name = if name.trim().is_empty() { info.name.clone() } else { name.trim().to_string() };
        self.change(|s| {
            let old = s.engines.iter().position(|e| e.dir == info.dir).map(|i| s.engines.remove(i));
            let id = old.as_ref().map(|e| e.id.clone()).unwrap_or_else(new_id);
            s.engines.push(SavedEngine {
                id: id.clone(),
                name,
                dir: info.dir,
                program: program.into(),
                version: info.version,
                managed: managed || old.as_ref().is_some_and(|e| e.managed),
                warnings: info.warnings,
                source: source.or_else(|| old.and_then(|e| e.source)),
                deletable: false,
            });
            s.engine = Some(id);
            Ok(())
        })
    }

    /// Change the label shown for a copy.
    pub fn rename_engine(&self, id: &str, name: &str) -> Result<Locations, String> {
        let name = label(name)?;
        if name.is_empty() {
            return Err("Type a name.".into());
        }
        self.change(|s| {
            let e =
                s.engines.iter_mut().find(|e| e.id == id).ok_or("That copy of OpenMW isn't in the list.")?;
            e.name = name;
            Ok(())
        })
    }

    pub fn use_engine(&self, id: &str) -> Result<Locations, String> {
        self.change(|s| {
            if !s.engines.iter().any(|e| e.id == id) {
                return Err("That copy of OpenMW isn't in the list.".into());
            }
            s.engine = Some(id.into());
            Ok(())
        })
    }

    /// Take an engine off the list. Its files are always kept.
    pub fn forget_engine(&self, id: &str) -> Result<Locations, String> {
        self.change(|s| {
            s.engines.retain(|e| e.id != id);
            if s.engine.as_deref() == Some(id) {
                s.engine = s.engines.last().map(|e| e.id.clone());
            }
            Ok(())
        })
    }

    pub fn cancel_import(&self) {
        self.0.cancel.store(true, Ordering::SeqCst);
    }

    /// Check an archive, installer (opened with `tool`, which is 7-Zip) or
    /// disk image, extract it into the app's folder, and use it. The file
    /// itself is never changed.
    /// `name` is the label shown for it; empty uses the folder's name.
    pub fn import_engine(
        &self,
        file: &Path,
        tool: &Path,
        name: &str,
        on_progress: &mut dyn FnMut(ImportProgress),
    ) -> Result<Locations, String> {
        self.import_with(file, tool, name, &dmg::MacDisk, on_progress)
    }

    fn import_with(
        &self,
        file: &Path,
        tool: &Path,
        name: &str,
        disk: &dyn dmg::Disk,
        on_progress: &mut dyn FnMut(ImportProgress),
    ) -> Result<Locations, String> {
        let name = label(name)?;
        if self.0.busy.swap(true, Ordering::SeqCst) {
            return Err("An import is already running.".into());
        }
        let _busy = Busy(&self.0.busy);
        self.0.cancel.store(false, Ordering::SeqCst);

        let file_name = download::file_name(file);
        let download = if dmg::is_dmg(file) {
            if self.0.os != Os::MacOs {
                return Err("This is OpenMW for macOS. Download the version for this system.".into());
            }
            None
        } else {
            Some(Download::open(file, self.0.os, tool)?)
        };

        let engines = self.0.data_dir.join("engines");
        let tmp = engines.join(format!(".incoming-{}", new_id()));
        fs::create_dir_all(&tmp).map_err(|e| format!("Couldn't create {}: {e}", tmp.display()))?;
        let result = (|| {
            let mut last = std::time::Instant::now();
            let mut progress = |done: u64, total: u64| {
                if last.elapsed().as_millis() >= 100 || done >= total {
                    last = std::time::Instant::now();
                    on_progress(ImportProgress { done_bytes: done, total_bytes: total });
                }
            };
            match &download {
                Some(d) => d.extract(&tmp, &mut progress, &self.0.cancel)?,
                None => {
                    let mount = engines.join(format!(".mount-{}", new_id()));
                    dmg::extract(file, &tmp, &mount, disk, &mut progress, &self.0.cancel)?
                }
            }
            engine::inspect(&tmp, self.0.os)?;
            let target = free_folder(&engines, &folder_name(&file_name));
            fs::rename(&tmp, &target).map_err(|e| format!("Couldn't move OpenMW into place: {e}"))?;
            Ok(target)
        })();
        let target = match result {
            Ok(t) => t,
            Err(e) => {
                let _ = fs::remove_dir_all(&tmp);
                return Err(e);
            }
        };
        let info = engine::inspect(&target, self.0.os)?;
        let program = info.programs[0].clone();
        self.save_engine(info, &program, &name, true, Some(file_name))
    }

    /// The app unpacked this copy into its own folder, and nothing about
    /// it is a link, so its files may be deleted.
    fn files_deletable(&self, e: &SavedEngine) -> bool {
        let engines = self.0.data_dir.join("engines");
        e.managed
            && e.dir.parent() == Some(engines.as_path())
            && !e.dir.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'))
            && fs::symlink_metadata(&e.dir).is_ok_and(|m| m.is_dir())
            && fs::symlink_metadata(&engines).is_ok_and(|m| m.is_dir())
    }

    /// What deleting a copy would do. Changes nothing.
    pub fn delete_plan(&self, id: &str) -> Result<EngineDeletePlan, String> {
        let e = self.find(id)?;
        let files = self.files_deletable(&e);
        let bytes = if files { crate::downloads::folder_bytes(&e.dir) } else { 0 };
        Ok(EngineDeletePlan { dir: e.dir, bytes, files })
    }

    /// Take a copy off the list and, if the app unpacked it, delete its
    /// files. The user's own folders are never deleted.
    pub fn delete_engine(&self, id: &str) -> Result<Locations, String> {
        if self.0.busy.load(Ordering::SeqCst) {
            return Err("OpenMW is being unpacked. Wait for that to finish.".into());
        }
        let e = self.find(id)?;
        if self.files_deletable(&e) {
            if let Err(x) = fs::remove_dir_all(&e.dir) {
                if e.dir.exists() {
                    return Err(format!(
                        "Couldn't delete all of {}: {x}. Close OpenMW and anything showing that folder, then try again.",
                        e.dir.display()
                    ));
                }
            }
        }
        self.forget_engine(id)
    }

    /// Copies the app unpacked that are no longer on the list, such as ones
    /// taken off it before they could be deleted. Halfway unpacks too.
    pub fn orphans(&self) -> Vec<EngineDeletePlan> {
        let engines = self.0.data_dir.join("engines");
        let listed: Vec<PathBuf> =
            self.0.state.lock().unwrap().engines.iter().map(|e| e.dir.clone()).collect();
        let mut out: Vec<EngineDeletePlan> = fs::read_dir(&engines)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|d| !listed.contains(d) && fs::symlink_metadata(d).is_ok_and(|m| m.is_dir()))
            .map(|dir| EngineDeletePlan { bytes: crate::downloads::folder_bytes(&dir), dir, files: true })
            .collect();
        out.sort_by(|a, b| a.dir.cmp(&b.dir));
        out
    }

    /// Delete one of `orphans`.
    pub fn delete_orphan(&self, dir: &Path) -> Result<(), String> {
        if self.0.busy.load(Ordering::SeqCst) {
            return Err("OpenMW is being unpacked. Wait for that to finish.".into());
        }
        if !self.orphans().iter().any(|o| o.dir == dir) {
            return Err("That folder isn't an unused copy of OpenMW, so nothing was deleted.".into());
        }
        fs::remove_dir_all(dir).map_err(|x| {
            format!(
                "Couldn't delete all of {}: {x}. Close anything using that folder, then try again.",
                dir.display()
            )
        })
    }

    fn find(&self, id: &str) -> Result<SavedEngine, String> {
        let s = self.0.state.lock().unwrap();
        s.engines
            .iter()
            .find(|e| e.id == id)
            .cloned()
            .ok_or_else(|| "That copy of OpenMW isn't in the list.".into())
    }

    /// A download was already unpacked into one of the saved copies.
    pub fn has_imported(&self, file_name: &str) -> bool {
        let stem = folder_name(file_name);
        let s = self.0.state.lock().unwrap();
        s.engines.iter().any(|e| {
            if let Some(src) = &e.source {
                return src.eq_ignore_ascii_case(file_name);
            }
            // Copies unpacked before the file name was kept.
            let dir = e.dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            e.managed && (dir == stem || dir.strip_prefix(&stem).is_some_and(|r| r.starts_with(' ')))
        })
    }

    pub fn os(&self) -> Os {
        self.0.os
    }
}

const MAX_LABEL: usize = 60;

/// A label typed by the user, trimmed. Empty means "use the default".
fn label(name: &str) -> Result<String, String> {
    let name: String = name.trim().chars().filter(|c| !c.is_control()).collect();
    if name.chars().count() > MAX_LABEL {
        return Err(format!("Use a shorter name, up to {MAX_LABEL} letters."));
    }
    Ok(name)
}

/// Archive name without its ending, safe to use as a folder name.
fn folder_name(file_name: &str) -> String {
    let lower = file_name.to_lowercase();
    let cut = [".tar.gz", ".tgz", ".zip", ".exe", ".dmg"]
        .iter()
        .find(|e| lower.ends_with(**e))
        .map_or(0, |e| e.len());
    let stem = file_name.get(..file_name.len() - cut).unwrap_or(file_name);
    let safe: String = stem
        .chars()
        .map(|c| if c.is_alphanumeric() || " .-_()".contains(c) { c } else { '_' })
        .take(60)
        .collect();
    let safe = safe.trim_matches(['.', ' ']).to_string();
    if safe.is_empty() {
        "OpenMW".into()
    } else {
        safe
    }
}

/// A folder that doesn't exist yet, so an earlier import is never replaced.
fn free_folder(parent: &Path, name: &str) -> PathBuf {
    let first = parent.join(name);
    if !first.exists() {
        return first;
    }
    (2..).map(|n| parent.join(format!("{name} {n}"))).find(|p| !p.exists()).unwrap_or(first)
}
