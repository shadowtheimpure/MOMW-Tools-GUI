//! A downloaded OpenMW archive, checked but not yet extracted.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use serde::Serialize;

use crate::domain::archive_rules::{normalize_entry_path, EntryKind, Inspection, RawEntry, MAX_TOTAL_BYTES};
use crate::domain::engine_rules::{game_programs, inspect_engine_archive, unsupported_file_help};
use crate::domain::platform::Os;
use crate::own::{only_plain_files, safe_files};
use crate::pack::archive::{self, Format};
use crate::pack::sevenzip;

pub struct Download {
    pub file: PathBuf,
    pub programs: Vec<String>,
    pub total_bytes: u64,
    /// Length of the longest path inside.
    pub longest: usize,
    /// False if it can't run from its own folder.
    pub self_contained: bool,
    kind: Kind,
    ins: Inspection,
}

enum Kind {
    Archive(Format),
    /// A Windows installer, unpacked with 7-Zip and never run.
    Installer {
        tool: PathBuf,
        leave_out: Vec<String>,
    },
}

/// The installer's own parts, which aren't OpenMW: names in the top folder.
fn installer_parts(list: &[RawEntry]) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for e in list {
        let top = e.path.split(['/', '\\']).next().unwrap_or_default();
        if (top.starts_with('$') || top.eq_ignore_ascii_case("uninstall.exe"))
            && !out.iter().any(|o| o == top)
        {
            out.push(top.into());
        }
    }
    out
}

fn open_installer(tool: &Path, file: &Path) -> Result<(Vec<RawEntry>, Kind, u64), String> {
    let mut list = sevenzip::list_installer(tool, file)?;
    let leave_out = installer_parts(&list);
    list.retain(|e| !leave_out.iter().any(|o| e.path.split(['/', '\\']).next() == Some(o)));
    let mut seen = std::collections::HashSet::new();
    if !safe_files(&list)?.iter().all(|f| seen.insert(f.0.to_lowercase())) {
        return Err(
            "This installer holds several versions of the same file, so the app can't unpack it. Run it yourself, then use \"Select folder\" to choose where it installed OpenMW."
                .into(),
        );
    }
    let bytes = sevenzip::measure_installer(tool, file, &leave_out, MAX_TOTAL_BYTES)?;
    Ok((list, Kind::Installer { tool: tool.to_path_buf(), leave_out }, bytes))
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
    /// Check an archive or installer. Extracts nothing. `tool` is 7-Zip, which
    /// only installers need.
    pub fn open(file: &Path, os: Os, tool: &Path) -> Result<Download, String> {
        let installer = sevenzip::is_installer(file);
        if !installer {
            if let Some(help) = unsupported_file_help(&file_name(file)) {
                return Err(help.into());
            }
        }
        let (entries, kind, measured) = if installer {
            let (list, kind, bytes) = open_installer(tool, file)?;
            (list, kind, Some(bytes))
        } else {
            let l = archive::list(file)?;
            (l.entries, Kind::Archive(l.format), None)
        };
        let mut found = inspect_engine_archive(&entries, os)?;
        if let Some(bytes) = measured {
            if !found.root_prefix.is_empty() {
                return Err(
                    "OpenMW isn't in the main folder of this installer, so the app can't unpack it.".into()
                );
            }
            found.total_bytes = bytes;
        }
        let ins = Inspection {
            root_prefix: found.root_prefix,
            total_bytes: found.total_bytes,
            file_count: found.file_count,
            entry_count: entries.len(),
            ..Default::default()
        };
        let inside: Vec<String> = entries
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
            kind,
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
        let total = self.total_bytes;
        match &self.kind {
            Kind::Archive(format) => {
                let mut p = |done: u64, total: u64, _: &str| progress(done, total);
                archive::extract(&self.file, *format, &self.ins, dest, &mut p, cancel).map(|_| ())
            }
            Kind::Installer { tool, leave_out } => {
                let mut p = |done: u64| progress(done.min(total), total);
                sevenzip::extract_installer(tool, &self.file, leave_out, dest, &mut p, cancel)?;
                // 7-Zip wrote these, so look at what it really did.
                only_plain_files(dest, total)?;
                progress(total, total);
                Ok(())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_installers_own_parts_are_left_out() {
        let e = |p: &str| RawEntry { path: p.into(), kind: EntryKind::File, size: 0, mode: None };
        let list =
            [e("$PLUGINSDIR\\a.dll"), e("$PLUGINSDIR/b.dll"), e("Uninstall.exe"), e("openmw.exe"), e("x/$a")];
        assert_eq!(installer_parts(&list), ["$PLUGINSDIR", "Uninstall.exe"]);
    }
}
