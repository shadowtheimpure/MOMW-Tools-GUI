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
        self.save_engine(self.inspect_engine(picked)?, program, name, false)
    }

    fn save_engine(
        &self,
        info: EngineInfo,
        program: &str,
        name: &str,
        managed: bool,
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
                managed: managed || old.is_some_and(|e| e.managed),
                warnings: info.warnings,
            });
            s.engine = Some(id);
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
    pub fn import_engine(
        &self,
        file: &Path,
        tool: &Path,
        on_progress: &mut dyn FnMut(ImportProgress),
    ) -> Result<Locations, String> {
        self.import_with(file, tool, &dmg::MacDisk, on_progress)
    }

    fn import_with(
        &self,
        file: &Path,
        tool: &Path,
        disk: &dyn dmg::Disk,
        on_progress: &mut dyn FnMut(ImportProgress),
    ) -> Result<Locations, String> {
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
        self.save_engine(info, &program, "", true)
    }

    pub fn os(&self) -> Os {
        self.0.os
    }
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
