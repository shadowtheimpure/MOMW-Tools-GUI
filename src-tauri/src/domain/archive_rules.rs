//! Checks on an archive's entry list, run before anything is extracted.
//!
//! Pure logic: the archive readers in `pack::archive` turn zip/tar entries
//! into `RawEntry` values, and everything here is unit-testable.

use super::compat::{Compatibility, MIN_PACK};
use super::platform::{detect_pack_os, Platform, ToolRole};

/// Upper bounds that catch archive bombs. Pack 1.60 is ~0.6 GB unpacked
/// with ~2,500 entries on Windows, so these leave plenty of room.
pub const MAX_TOTAL_BYTES: u64 = 6 * 1024 * 1024 * 1024;
pub const MAX_ENTRIES: usize = 200_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntryKind {
    File,
    Dir,
    Symlink {
        target: String,
    },
    /// Hard links, devices, FIFOs… never extracted.
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawEntry {
    pub path: String,
    pub kind: EntryKind,
    pub size: u64,
    /// Unix permission bits if the archive stores them.
    pub mode: Option<u32>,
}

/// Normalise an archive path to `a/b/c` form, rejecting anything that could
/// escape the target folder. `Ok(None)` means "the root itself; skip".
pub fn normalize_entry_path(path: &str) -> Result<Option<String>, String> {
    let p = path.replace('\\', "/");
    if p.starts_with('/') {
        return Err(format!("absolute path: {path}"));
    }
    let bytes = p.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic() {
        return Err(format!("drive-letter path: {path}"));
    }
    let mut parts = Vec::new();
    for comp in p.split('/') {
        match comp {
            "" | "." => continue,
            ".." => return Err(format!("parent-directory path: {path}")),
            c => {
                if c.contains('\0') {
                    return Err(format!("invalid character in path: {path}"));
                }
                parts.push(c);
            }
        }
    }
    if parts.is_empty() {
        Ok(None)
    } else {
        Ok(Some(parts.join("/")))
    }
}

/// True if a symlink at `link_path` pointing at `target` stays inside the root.
pub fn symlink_target_is_safe(link_path: &str, target: &str) -> bool {
    let t = target.replace('\\', "/");
    if t.starts_with('/') || (t.len() >= 2 && t.as_bytes()[1] == b':') {
        return false;
    }
    // Start from the link's parent directory.
    let mut depth: i64 = link_path.split('/').filter(|s| !s.is_empty()).count() as i64 - 1;
    for comp in t.split('/') {
        match comp {
            "" | "." => {}
            ".." => {
                depth -= 1;
                if depth < 0 {
                    return false;
                }
            }
            _ => depth += 1,
        }
    }
    true
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissingTool {
    pub role: ToolRole,
    pub rel_path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Inspection {
    /// "" if tools are at the archive root, or "folder/" if everything is
    /// wrapped in a single folder.
    pub root_prefix: String,
    pub detected_os: Option<super::platform::Os>,
    pub has_version_txt: bool,
    pub file_count: usize,
    pub dir_count: usize,
    pub total_bytes: u64,
    pub unsafe_entries: Vec<String>,
    pub skipped_entries: Vec<String>,
    pub missing_required: Vec<MissingTool>,
    pub missing_optional: Vec<MissingTool>,
    pub entry_count: usize,
}

impl Inspection {
    /// Map a normalised archive path to its path relative to the pack root,
    /// or `None` if it lies outside the root folder (or is the root itself).
    pub fn pack_relative<'a>(&self, normalized: &'a str) -> Option<&'a str> {
        if self.root_prefix.is_empty() {
            return Some(normalized);
        }
        normalized.strip_prefix(&self.root_prefix).filter(|s| !s.is_empty())
    }
}

/// Inspect an archive's entries for the given platform.
pub fn inspect(entries: &[RawEntry], platform: &Platform) -> Inspection {
    let mut ins = Inspection { entry_count: entries.len(), ..Default::default() };

    // Normalise once; keep (normalized, entry) for the safe ones.
    let mut safe: Vec<(String, &RawEntry)> = Vec::with_capacity(entries.len());
    for e in entries {
        match normalize_entry_path(&e.path) {
            Err(reason) => ins.unsafe_entries.push(reason),
            Ok(None) => {}
            Ok(Some(n)) => {
                if let EntryKind::Symlink { target } = &e.kind {
                    if !symlink_target_is_safe(&n, target) {
                        ins.unsafe_entries.push(format!("link leaving the pack: {n} -> {target}"));
                        continue;
                    }
                }
                safe.push((n, e));
            }
        }
    }

    // Root folder detection.
    if safe.iter().any(|(n, _)| n == "version.txt") {
        ins.root_prefix.clear();
    } else {
        let mut tops = safe.iter().map(|(n, _)| n.split('/').next().unwrap_or(""));
        if let Some(first) = tops.next() {
            if tops.all(|t| t == first) {
                let candidate = format!("{first}/");
                if safe.iter().any(|(n, _)| *n == format!("{candidate}version.txt")) {
                    ins.root_prefix = candidate;
                }
            }
        }
    }

    let mut rel_files: Vec<&str> = Vec::new();
    let mut rel_all: Vec<&str> = Vec::new();
    for (n, e) in &safe {
        let Some(rel) = ins.pack_relative(n) else { continue };
        rel_all.push(rel);
        match e.kind {
            EntryKind::File => {
                ins.file_count += 1;
                ins.total_bytes = ins.total_bytes.saturating_add(e.size);
                rel_files.push(rel);
            }
            EntryKind::Symlink { .. } => {
                ins.file_count += 1;
                rel_files.push(rel);
            }
            EntryKind::Dir => ins.dir_count += 1,
            EntryKind::Other => ins.skipped_entries.push(rel.to_string()),
        }
    }

    ins.has_version_txt = rel_files.contains(&"version.txt");
    ins.detected_os = detect_pack_os(rel_all.iter().copied());

    for spec in platform.tool_layout() {
        if !rel_files.contains(&spec.rel_path.as_str()) {
            let m = MissingTool { role: spec.role, rel_path: spec.rel_path.clone() };
            if spec.required {
                ins.missing_required.push(m);
            } else {
                ins.missing_optional.push(m);
            }
        }
    }
    ins
}

/// Human-readable result of an inspection.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Verdict {
    /// Any error blocks installation.
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}

impl Verdict {
    pub fn ok(&self) -> bool {
        self.errors.is_empty()
    }
}

/// Turn an inspection (plus the pack's version assessment) into messages.
pub fn verdict(
    ins: &Inspection,
    platform: &Platform,
    compat: Compatibility,
    pack_version: Option<&str>,
) -> Verdict {
    let mut v = Verdict::default();
    let need = platform.os.archive_file_name();

    if let Err(e) = platform.support() {
        v.errors.push(e);
    }
    if ins.entry_count == 0 {
        v.errors.push("The archive is empty.".into());
        return v;
    }
    if ins.entry_count > MAX_ENTRIES || ins.total_bytes > MAX_TOTAL_BYTES {
        v.errors
            .push("The archive is far larger than a Tools Pack should be, so it won't be extracted.".into());
    }
    if !ins.unsafe_entries.is_empty() {
        let sample: Vec<_> = ins.unsafe_entries.iter().take(3).cloned().collect();
        v.errors.push(format!(
            "The archive contains {} unsafe file path(s) that could write outside the install folder (e.g. {}). It won't be extracted.",
            ins.unsafe_entries.len(),
            sample.join("; ")
        ));
    }

    match ins.detected_os {
        None if !ins.has_version_txt => {
            v.errors.push(format!(
                "This doesn't look like a MOMW Tools Pack. Download {need} from the Tools Pack page."
            ));
            return v;
        }
        Some(os) if os != platform.os => {
            v.errors.push(format!(
                "This is the {} version of the Tools Pack. On {} you need {need}.",
                os.display_name(),
                platform.os.display_name()
            ));
            return v;
        }
        _ => {}
    }

    if !ins.has_version_txt {
        v.errors.push("version.txt is missing, so the pack version can't be checked.".into());
    }

    if !ins.missing_required.is_empty() {
        let names: Vec<_> = ins
            .missing_required
            .iter()
            .map(|m| format!("{} ({})", m.role.display_name(), m.rel_path))
            .collect();
        v.errors.push(format!(
            "Tools needed for your system ({}, {}) are missing: {}.",
            platform.os.display_name(),
            platform.arch.id(),
            names.join(", ")
        ));
    }

    let pv = pack_version.unwrap_or("unknown");
    match compat {
        Compatibility::TooOld => v.errors.push(format!(
            "Tools Pack {pv} is older than {MIN_PACK}, the oldest version this app supports. Download the latest pack."
        )),
        Compatibility::NewerUntested => v.warnings.push(format!(
            "Tools Pack {pv} is newer than the versions this app has been tested with. It will probably work, but tool behaviour may have changed."
        )),
        Compatibility::SupportedUntested => v.warnings.push(format!(
            "Tools Pack {pv} is supported but hasn't been fully tested with this app."
        )),
        Compatibility::Tested | Compatibility::Unknown => {}
    }

    if !ins.missing_optional.is_empty() {
        let names: Vec<_> = ins.missing_optional.iter().map(|m| m.role.display_name()).collect();
        v.warnings.push(format!("Optional tools not found: {}.", names.join(", ")));
    }
    if !ins.skipped_entries.is_empty() {
        v.warnings.push(format!(
            "{} special file(s) (links or devices) will be skipped.",
            ins.skipped_entries.len()
        ));
    }
    if let Ok(notes) = platform.support() {
        v.warnings.extend(notes);
    }
    v
}
