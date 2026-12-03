//! A downloaded OpenMW archive, checked but not yet extracted.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use serde::Serialize;

use crate::domain::archive_rules::{normalize_entry_path, EntryKind, Inspection};
use crate::domain::engine_rules::{game_programs, inspect_engine_archive, unsupported_file_help};
use crate::domain::platform::Os;
use crate::pack::archive::{self, Format};

pub struct Download {
    pub file: PathBuf,
    pub programs: Vec<String>,
    pub total_bytes: u64,
    /// Length of the longest path inside.
    pub longest: usize,
    /// False if it can't run from its own folder.
    pub self_contained: bool,
    format: Format,
    ins: Inspection,
}

/// For the UI.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadInfo {
    pub path: PathBuf,
    pub file_name: String,
    pub programs: Vec<String>,
    pub total_bytes: u64,
}

pub fn file_name(file: &Path) -> String {
    file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

impl Download {
    /// Check an archive. Extracts nothing.
    pub fn open(file: &Path, os: Os) -> Result<Download, String> {
        if let Some(help) = unsupported_file_help(&file_name(file)) {
            return Err(help.into());
        }
        let listing = archive::list(file)?;
        let found = inspect_engine_archive(&listing.entries, os)?;
        let ins = Inspection {
            root_prefix: found.root_prefix,
            total_bytes: found.total_bytes,
            file_count: found.file_count,
            entry_count: listing.entries.len(),
            ..Default::default()
        };
        let inside: Vec<String> = listing
            .entries
            .iter()
            .filter(|e| matches!(e.kind, EntryKind::File))
            .filter_map(|e| normalize_entry_path(&e.path).ok().flatten())
            .filter_map(|p| ins.pack_relative(&p).map(str::to_string))
            .collect();
        let top: Vec<String> = inside.iter().filter(|p| !p.contains('/')).cloned().collect();
        Ok(Download {
            file: file.to_path_buf(),
            programs: game_programs(&top, os),
            total_bytes: found.total_bytes,
            longest: inside.iter().map(|p| p.encode_utf16().count()).max().unwrap_or(0),
            self_contained: top.iter().any(|p| p == "openmw.cfg")
                && inside.iter().any(|p| p.starts_with("resources/")),
            format: listing.format,
            ins,
        })
    }

    pub fn info(&self) -> DownloadInfo {
        DownloadInfo {
            path: self.file.clone(),
            file_name: file_name(&self.file),
            programs: self.programs.clone(),
            total_bytes: self.total_bytes,
        }
    }

    /// Extract into `dest`, which must be a new folder. The archive itself is
    /// never changed.
    pub fn extract(
        &self,
        dest: &Path,
        progress: &mut dyn FnMut(u64, u64),
        cancel: &AtomicBool,
    ) -> Result<(), String> {
        let mut p = |done: u64, total: u64, _: &str| progress(done, total);
        archive::extract(&self.file, self.format, &self.ins, dest, &mut p, cancel).map(|_| ())
    }
}
