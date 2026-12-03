//! Copies of a mod list's settings, made before they are changed.

use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use super::settings_files;
use crate::instance::{new_id, write_atomic, Instance};

const MANIFEST: &str = "backup.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Backup {
    pub id: String,
    /// Seconds since 1970.
    pub made_at: u64,
    /// Files that were there. The others didn't exist.
    pub files: Vec<String>,
}

fn folder(inst: &Instance) -> PathBuf {
    inst.paths().state.join("backups")
}

pub fn make(inst: &Instance) -> Result<Backup, String> {
    let made_at = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let mut b = Backup { id: new_id(), made_at, files: vec![] };
    let dir = folder(inst).join(&b.id);
    for (name, file) in settings_files(inst) {
        match fs::read(&file) {
            Ok(bytes) => {
                write_atomic(&dir.join(name), &bytes)?;
                b.files.push(name.into());
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("Couldn't copy {}: {e}", file.display())),
        }
    }
    // Last: without it, this isn't a complete copy.
    let json = serde_json::to_vec_pretty(&b).map_err(|e| e.to_string())?;
    write_atomic(&dir.join(MANIFEST), &json)?;
    Ok(b)
}

/// Newest first.
pub fn list(inst: &Instance) -> Vec<Backup> {
    let dirs = fs::read_dir(folder(inst)).into_iter().flatten().flatten();
    let mut all: Vec<Backup> = dirs
        .filter_map(|d| {
            let b: Backup = serde_json::from_slice(&fs::read(d.path().join(MANIFEST)).ok()?).ok()?;
            (d.file_name().to_string_lossy() == b.id.as_str()).then_some(b)
        })
        .collect();
    all.sort_by(|a, b| (b.made_at, &b.id).cmp(&(a.made_at, &a.id)));
    all
}

pub fn put_back(inst: &Instance, b: &Backup) -> Result<(), String> {
    let dir = folder(inst).join(&b.id);
    // Read everything first, so a damaged copy changes nothing.
    let mut todo = vec![];
    for (name, file) in settings_files(inst) {
        let bytes = if b.files.iter().any(|f| f == name) {
            let from = dir.join(name);
            Some(fs::read(&from).map_err(|e| format!("Couldn't read {}: {e}", from.display()))?)
        } else {
            None
        };
        todo.push((file, bytes));
    }
    for (file, bytes) in todo {
        match bytes {
            Some(bytes) => write_atomic(&file, &bytes)?,
            None => match fs::remove_file(&file) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                    return Err(format!("Couldn't remove {}: {e}", file.display()))
                }
                _ => {}
            },
        }
    }
    Ok(())
}

/// Go back to an earlier copy. The settings being replaced are copied first.
pub fn restore(inst: &Instance, id: &str) -> Result<(), String> {
    let b = list(inst).into_iter().find(|b| b.id == id).ok_or("That copy isn't there any more.")?;
    make(inst)?;
    put_back(inst, &b)
}
