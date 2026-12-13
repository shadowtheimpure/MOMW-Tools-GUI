//! Starts the game, and says what happened when it closes.

pub mod launcher;

#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use serde::Serialize;

use crate::domain::game_log::{self, LogFacts};
use crate::instance::Instance;
use crate::process;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Played {
    pub ok: bool,
    pub message: String,
    /// What the game said was wrong.
    pub problems: Vec<String>,
    /// Portable only: anything used or changed outside the folder.
    pub outside: Vec<String>,
    /// Portable only: saves made this time, all inside the folder.
    pub saves: usize,
    /// The check for things outside could be made.
    pub checked: bool,
    pub log: Option<PathBuf>,
}

/// Emitted as `play-changed`.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub running: bool,
    pub instance: String,
    pub result: Option<Played>,
}

#[derive(Clone, Default)]
pub struct Games(Arc<Mutex<Snapshot>>);

impl Games {
    pub fn snapshot(&self) -> Snapshot {
        self.0.lock().unwrap().clone()
    }

    /// Settings and mods mustn't change under a running game.
    pub fn refuse_if_running(&self, id: &str) -> Result<(), String> {
        let s = self.0.lock().unwrap();
        if s.running && s.instance == id {
            return Err("The game is running. Close it first.".into());
        }
        Ok(())
    }

    pub fn start(&self, id: &str) -> Result<(), String> {
        let mut s = self.0.lock().unwrap();
        if s.running {
            return Err("The game is already running.".into());
        }
        *s = Snapshot { running: true, instance: id.into(), result: None };
        Ok(())
    }

    pub fn end(&self, result: Option<Played>) {
        let mut s = self.0.lock().unwrap();
        s.running = false;
        s.result = result;
    }
}

pub(crate) fn program(inst: &Instance) -> PathBuf {
    let name = inst.record.program.clone();
    let name = name.unwrap_or_else(|| if cfg!(windows) { "openmw.exe".into() } else { "openmw".into() });
    inst.paths().openmw.join(name)
}

fn command(inst: &Instance) -> Result<Command, String> {
    let exe = program(inst);
    if !exe.is_file() {
        return Err(format!("{} is missing.", exe.display()));
    }
    let mut cmd = process::command(&exe);
    cmd.current_dir(inst.paths().openmw);
    #[cfg(target_os = "linux")]
    process::find_own_libraries(&mut cmd, &inst.paths().openmw, &[exe]);
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    Ok(cmd)
}

/// A game that was started. It keeps running if this app closes.
pub struct Session {
    child: std::process::Child,
    started: SystemTime,
    watched: Vec<PathBuf>,
    before: BTreeMap<PathBuf, (u64, SystemTime)>,
}

/// `normal_dirs`: where OpenMW keeps things when it isn't portable.
pub fn start(inst: &Instance, normal_dirs: &[PathBuf]) -> Result<Session, String> {
    let mut cmd = command(inst)?;
    let watched = if inst.root.is_some() { normal_dirs.to_vec() } else { vec![] };
    let before = files(&watched);
    let started = SystemTime::now();
    let child = cmd.spawn().map_err(|e| format!("The game couldn't be started: {e}"))?;
    Ok(Session { child, started, watched, before })
}

impl Session {
    /// Waits until the game closes.
    pub fn finish(mut self, inst: &Instance) -> Result<Played, String> {
        let status = self.child.wait().map_err(|e| format!("Lost track of the game: {e}"))?;
        let p = inst.paths();
        let log = p.config.join("openmw.log");
        let fresh = modified(&log).is_some_and(|t| t >= self.started);
        let text = if fresh { fs::read(&log).ok() } else { None };
        let facts = text.map(|b| game_log::read(&String::from_utf8_lossy(&b)));
        let mut out = judge(status.code(), status.success(), facts.as_ref());
        out.log = fresh.then_some(log);
        if let Some(root) = &inst.root {
            out.checked = facts.is_some();
            if let Some(f) = &facts {
                out.outside = f.folders.iter().filter(|d| !inside(d, root)).cloned().collect();
            }
            for (file, seen) in files(&self.watched) {
                if self.before.get(&file) != Some(&seen) {
                    out.outside.push(format!("Changed while you played: {}", file.display()));
                }
            }
            out.saves = new_files(&p.user_data.join("saves"), self.started);
        }
        Ok(out)
    }
}

fn judge(code: Option<i32>, success: bool, facts: Option<&LogFacts>) -> Played {
    let mut problems = facts.map(|f| f.fatal.clone()).unwrap_or_default();
    let ok = success && problems.is_empty();
    let message = if ok {
        "The game closed normally.".to_string()
    } else if let Some(help) = problems.iter().find_map(|p| game_log::help(p)) {
        help.to_string()
    } else if !problems.is_empty() {
        "The game stopped because of an error.".into()
    } else {
        // Some engines' last errors say what went wrong.
        problems = facts.map(|f| f.errors.clone()).unwrap_or_default();
        let code = code.map_or("unknown".into(), |c| c.to_string());
        format!("The game closed unexpectedly (code {code}).")
    };
    Played { ok, message, problems, outside: vec![], saves: 0, checked: false, log: None }
}

fn inside(dir: &str, root: &Path) -> bool {
    let dir = Path::new(dir);
    match (dir.canonicalize(), root.canonicalize()) {
        (Ok(d), Ok(r)) => d.starts_with(r),
        // Not made yet, such as the screenshots folder.
        _ => {
            use crate::domain::openmw_cfg::{AbsPath, PathStyle};
            let abs = |p: &Path| AbsPath::parse(&p.to_string_lossy(), PathStyle::current());
            match (abs(dir), abs(root)) {
                (Some(d), Some(r)) => d.is_inside(&r),
                _ => false,
            }
        }
    }
}

fn modified(p: &Path) -> Option<SystemTime> {
    fs::metadata(p).and_then(|m| m.modified()).ok()
}

fn walk(dir: &Path, depth: usize, each: &mut dyn FnMut(PathBuf, fs::Metadata)) {
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        // Links aren't followed.
        let Ok(m) = e.metadata() else { continue };
        if m.is_dir() && depth > 0 {
            walk(&e.path(), depth - 1, each);
        } else if m.is_file() {
            each(e.path(), m);
        }
    }
}

fn files(dirs: &[PathBuf]) -> BTreeMap<PathBuf, (u64, SystemTime)> {
    let mut out = BTreeMap::new();
    for d in dirs {
        walk(d, 6, &mut |p, m| {
            if let Ok(t) = m.modified() {
                out.insert(p, (m.len(), t));
            }
        });
    }
    out
}

fn new_files(dir: &Path, since: SystemTime) -> usize {
    let mut n = 0;
    walk(dir, 3, &mut |_, m| n += usize::from(m.modified().is_ok_and(|t| t >= since)));
    n
}
