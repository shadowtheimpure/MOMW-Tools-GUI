//! Reading and extracting zip / tar.gz pack archives.
//!
//! Listing runs first (no files written) so `core::archive_rules` can check
//! everything; extraction re-reads the archive and writes only entries that
//! passed those checks.

use std::fs::{self, File};
use std::io::{self, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::domain::archive_rules::{
    normalize_entry_path, symlink_target_is_safe, EntryKind, Inspection, RawEntry,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Zip,
    TarGz,
}

const INCOMPLETE: &str =
    "The file couldn't be read completely. The download may have been interrupted; try downloading it again.";

/// Identify the archive from its first bytes, not its file name.
pub fn detect_format(path: &Path) -> Result<Format, String> {
    let mut f = File::open(path).map_err(|e| format!("Can't open {}: {e}", path.display()))?;
    let mut magic = [0u8; 4];
    let n = f.read(&mut magic).map_err(|e| format!("Can't read {}: {e}", path.display()))?;
    if n >= 4 && magic[0] == b'P' && magic[1] == b'K' && (magic[2], magic[3]) == (3, 4) {
        Ok(Format::Zip)
    } else if n >= 2 && magic[0] == 0x1f && magic[1] == 0x8b {
        Ok(Format::TarGz)
    } else if n == 0 {
        Err("The file is empty. The download may not have finished.".into())
    } else {
        Err("This isn't a .zip or .tar.gz archive.".into())
    }
}

pub struct Listing {
    pub format: Format,
    pub entries: Vec<RawEntry>,
    /// (normalised path, contents) of every small `version.txt` at depth ≤ 1.
    version_txts: Vec<(String, String)>,
}

impl Listing {
    /// Contents of the pack's version.txt, given the detected root folder.
    pub fn version_txt(&self, root_prefix: &str) -> Option<&str> {
        let want = format!("{root_prefix}version.txt");
        self.version_txts.iter().find(|(p, _)| *p == want).map(|(_, c)| c.as_str())
    }
}

fn is_version_candidate(name: &str) -> bool {
    match normalize_entry_path(name) {
        Ok(Some(n)) => n == "version.txt" || (n.ends_with("/version.txt") && n.matches('/').count() == 1),
        _ => false,
    }
}

const MAX_VERSION_TXT: u64 = 64 * 1024;
/// Longest link target accepted. Real ones are short; a huge one is an attack.
const MAX_LINK_TARGET: usize = 4096;
const S_IFMT: u32 = 0o170000;
const S_IFLNK: u32 = 0o120000;

/// Read a small text file. The pack mixes UTF-8 and UTF-16 (umo's own
/// version.txt), so odd text must never make the archive look damaged.
fn read_text(r: &mut impl Read) -> Result<String, String> {
    let mut bytes = Vec::new();
    r.take(MAX_VERSION_TXT).read_to_end(&mut bytes).map_err(|e| format!("{INCOMPLETE} ({e})"))?;
    Ok(decode_text(&bytes))
}

pub(crate) fn decode_text(bytes: &[u8]) -> String {
    let utf16 = |rest: &[u8], unit: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = rest.chunks_exact(2).map(|c| unit([c[0], c[1]])).collect();
        String::from_utf16_lossy(&units)
    };
    match bytes {
        [0xFF, 0xFE, rest @ ..] => utf16(rest, u16::from_le_bytes),
        [0xFE, 0xFF, rest @ ..] => utf16(rest, u16::from_be_bytes),
        _ => String::from_utf8_lossy(bytes).into_owned(),
    }
}

pub fn list(path: &Path) -> Result<Listing, String> {
    match detect_format(path)? {
        Format::Zip => list_zip(path),
        Format::TarGz => list_tar_gz(path),
    }
}

fn open_zip(path: &Path) -> Result<zip::ZipArchive<BufReader<File>>, String> {
    let file = File::open(path).map_err(|e| format!("Can't open {}: {e}", path.display()))?;
    zip::ZipArchive::new(BufReader::new(file)).map_err(|e| format!("{INCOMPLETE} ({e})"))
}

fn list_zip(path: &Path) -> Result<Listing, String> {
    let mut za = open_zip(path)?;
    let mut entries = Vec::with_capacity(za.len());
    let mut version_txts = Vec::new();
    for i in 0..za.len() {
        let mut f = za.by_index(i).map_err(|e| format!("{INCOMPLETE} ({e})"))?;
        let name = f.name().map_err(|e| format!("{INCOMPLETE} ({e})"))?.into_owned();
        let mode = f.unix_mode();
        let is_link = mode.map(|m| m & S_IFMT == S_IFLNK).unwrap_or(false);
        let kind = if f.is_dir() {
            EntryKind::Dir
        } else if is_link {
            let mut target = String::new();
            read_link_target(&mut f, &mut target)?;
            EntryKind::Symlink { target }
        } else {
            EntryKind::File
        };
        if kind == EntryKind::File && f.size() <= MAX_VERSION_TXT && is_version_candidate(&name) {
            let s = read_text(&mut f)?;
            if let Ok(Some(n)) = normalize_entry_path(&name) {
                version_txts.push((n, s));
            }
        }
        entries.push(RawEntry { path: name, kind, size: f.size(), mode });
    }
    Ok(Listing { format: Format::Zip, entries, version_txts })
}

/// Read a zip link entry's target, refusing one that is too long.
fn read_link_target(f: &mut impl Read, to: &mut String) -> Result<(), String> {
    f.take(MAX_LINK_TARGET as u64 + 1).read_to_string(to).map_err(|e| format!("{INCOMPLETE} ({e})"))?;
    if to.len() > MAX_LINK_TARGET {
        return Err(format!("{INCOMPLETE} (a link in it is too long)"));
    }
    Ok(())
}

fn open_tar_gz(path: &Path) -> Result<tar::Archive<flate2::read::GzDecoder<BufReader<File>>>, String> {
    let file = File::open(path).map_err(|e| format!("Can't open {}: {e}", path.display()))?;
    Ok(tar::Archive::new(flate2::read::GzDecoder::new(BufReader::new(file))))
}

fn tar_kind<R: Read>(e: &tar::Entry<'_, R>) -> Result<EntryKind, String> {
    let ty = e.header().entry_type();
    Ok(if ty.is_dir() {
        EntryKind::Dir
    } else if ty.is_file() {
        EntryKind::File
    } else if ty.is_symlink() {
        let target = e
            .link_name()
            .map_err(|err| format!("{INCOMPLETE} ({err})"))?
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        EntryKind::Symlink { target }
    } else {
        EntryKind::Other
    })
}

fn tar_path<R: Read>(e: &tar::Entry<'_, R>) -> Result<String, String> {
    Ok(e.path().map_err(|err| format!("{INCOMPLETE} ({err})"))?.to_string_lossy().replace('\\', "/"))
}

fn list_tar_gz(path: &Path) -> Result<Listing, String> {
    let mut ar = open_tar_gz(path)?;
    let mut entries = Vec::new();
    let mut version_txts = Vec::new();
    {
        let iter = ar.entries().map_err(|e| format!("{INCOMPLETE} ({e})"))?;
        for e in iter {
            let mut e = e.map_err(|err| format!("{INCOMPLETE} ({err})"))?;
            let name = tar_path(&e)?;
            let kind = tar_kind(&e)?;
            let size = e.header().size().unwrap_or(0);
            let mode = e.header().mode().ok();
            if kind == EntryKind::File && size <= MAX_VERSION_TXT && is_version_candidate(&name) {
                let s = read_text(&mut e)?;
                if let Ok(Some(n)) = normalize_entry_path(&name) {
                    version_txts.push((n, s));
                }
            }
            // Reading to the next entry decompresses (and so checks) this one.
            entries.push(RawEntry { path: name, kind, size, mode });
        }
    }
    // Read to the gzip trailer so its checksum is verified too.
    let mut rest = ar.into_inner();
    io::copy(&mut rest, &mut io::sink()).map_err(|e| format!("{INCOMPLETE} ({e})"))?;
    Ok(Listing { format: Format::TarGz, entries, version_txts })
}

// ---------------------------------------------------------------- extract

pub struct ExtractStats {
    pub files: usize,
    pub bytes: u64,
    pub skipped: usize,
}

/// Called with (bytes written so far, total bytes, current file).
pub type ProgressFn<'a> = dyn FnMut(u64, u64, &str) + 'a;

pub const CANCELLED: &str = "Cancelled.";

struct Ctx<'a, 'b> {
    dest: &'a Path,
    ins: &'a Inspection,
    total: u64,
    done: u64,
    stats: ExtractStats,
    progress: &'a mut ProgressFn<'b>,
    cancel: &'a AtomicBool,
    /// Links this drive can't hold: the file, and what it points to.
    copies: Vec<(PathBuf, PathBuf)>,
}

impl Ctx<'_, '_> {
    fn check_cancel(&self) -> Result<(), String> {
        if self.cancel.load(Ordering::Relaxed) {
            Err(CANCELLED.into())
        } else {
            Ok(())
        }
    }

    /// Destination for an archive entry, or `None` to skip it.
    fn target(&self, raw_path: &str) -> Option<(String, PathBuf)> {
        let n = normalize_entry_path(raw_path).ok()??;
        let rel = self.ins.pack_relative(&n)?.to_string();
        let mut p = self.dest.to_path_buf();
        for c in rel.split('/') {
            p.push(c);
        }
        // Defence in depth: components are already validated.
        if !p.starts_with(self.dest) {
            return None;
        }
        Some((rel, p))
    }

    fn write_file<R: Read>(
        &mut self,
        rel: &str,
        target: &Path,
        mut r: R,
        mode: Option<u32>,
    ) -> Result<(), String> {
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| io_err("create folder", parent, e))?;
        }
        let mut out = File::create(target).map_err(|e| io_err("create", target, e))?;
        let mut buf = vec![0u8; 256 * 1024];
        loop {
            self.check_cancel()?;
            let n = r.read(&mut buf).map_err(|e| format!("{INCOMPLETE} ({rel}: {e})"))?;
            if n == 0 {
                break;
            }
            out.write_all(&buf[..n]).map_err(|e| io_err("write", target, e))?;
            self.done += n as u64;
            (self.progress)(self.done, self.total, rel);
        }
        out.flush().map_err(|e| io_err("write", target, e))?;
        drop(out);
        apply_mode(target, mode);
        self.stats.files += 1;
        Ok(())
    }

    fn make_symlink(&mut self, rel: &str, target: &Path, link_to: &str) -> Result<(), String> {
        if !symlink_target_is_safe(rel, link_to) {
            self.stats.skipped += 1;
            return Ok(());
        }
        #[cfg(unix)]
        {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(|e| io_err("create folder", parent, e))?;
            }
            let _ = fs::remove_file(target);
            if std::os::unix::fs::symlink(link_to, target).is_err() {
                // Such as on exFAT. Its file may not be extracted yet.
                let from = target.parent().unwrap_or(target).join(link_to);
                self.copies.push((target.to_path_buf(), from));
            }
            self.stats.files += 1;
        }
        #[cfg(not(unix))]
        {
            let _ = target;
            self.stats.skipped += 1;
        }
        Ok(())
    }
}

fn io_err(what: &str, p: &Path, e: io::Error) -> String {
    format!("Couldn't {what} {}: {e}", p.display())
}

#[cfg(unix)]
fn apply_mode(p: &Path, mode: Option<u32>) {
    use std::os::unix::fs::PermissionsExt;
    if let Some(m) = mode {
        let bits = m & 0o777; // never setuid/setgid/sticky
        if bits != 0 {
            let _ = fs::set_permissions(p, fs::Permissions::from_mode(bits | 0o600));
        }
    }
}

#[cfg(not(unix))]
fn apply_mode(_p: &Path, _mode: Option<u32>) {}

/// Extract every entry that passed inspection into `dest` (which must exist
/// and be empty). Entries are re-validated as they're written.
pub fn extract(
    path: &Path,
    format: Format,
    ins: &Inspection,
    dest: &Path,
    progress: &mut ProgressFn<'_>,
    cancel: &AtomicBool,
) -> Result<ExtractStats, String> {
    let mut ctx = Ctx {
        dest,
        ins,
        total: ins.total_bytes.max(1),
        done: 0,
        stats: ExtractStats { files: 0, bytes: 0, skipped: 0 },
        progress,
        cancel,
        copies: vec![],
    };
    match format {
        Format::Zip => extract_zip(path, &mut ctx)?,
        Format::TarGz => extract_tar_gz(path, &mut ctx)?,
    }
    make_copies(std::mem::take(&mut ctx.copies), cancel)?;
    ctx.stats.bytes = ctx.done;
    Ok(ctx.stats)
}

/// A copy instead of each link. A link may point to another link, so this goes
/// round until nothing is left.
fn make_copies(mut left: Vec<(PathBuf, PathBuf)>, cancel: &AtomicBool) -> Result<(), String> {
    while !left.is_empty() {
        let before = left.len();
        let mut later = vec![];
        for (to, from) in left {
            if cancel.load(Ordering::Relaxed) {
                return Err(CANCELLED.into());
            }
            if from.is_file() {
                fs::copy(&from, &to).map_err(|e| io_err("create", &to, e))?;
            } else {
                later.push((to, from));
            }
        }
        if later.len() == before {
            return Err(format!("Couldn't create link {}.", later[0].0.display()));
        }
        left = later;
    }
    Ok(())
}

fn extract_zip(path: &Path, ctx: &mut Ctx<'_, '_>) -> Result<(), String> {
    let mut za = open_zip(path)?;
    for i in 0..za.len() {
        ctx.check_cancel()?;
        let mut f = za.by_index(i).map_err(|e| format!("{INCOMPLETE} ({e})"))?;
        let name = f.name().map_err(|e| format!("{INCOMPLETE} ({e})"))?.into_owned();
        let Some((rel, target)) = ctx.target(&name) else { continue };
        let mode = f.unix_mode();
        if f.is_dir() {
            fs::create_dir_all(&target).map_err(|e| io_err("create folder", &target, e))?;
        } else if mode.map(|m| m & S_IFMT == S_IFLNK).unwrap_or(false) {
            let mut link_to = String::new();
            read_link_target(&mut f, &mut link_to)?;
            ctx.make_symlink(&rel, &target, &link_to)?;
        } else {
            // ZipFile verifies the CRC when read to the end.
            ctx.write_file(&rel, &target, &mut f, mode)?;
        }
    }
    Ok(())
}

fn extract_tar_gz(path: &Path, ctx: &mut Ctx<'_, '_>) -> Result<(), String> {
    let mut ar = open_tar_gz(path)?;
    let iter = ar.entries().map_err(|e| format!("{INCOMPLETE} ({e})"))?;
    for e in iter {
        ctx.check_cancel()?;
        let mut e = e.map_err(|err| format!("{INCOMPLETE} ({err})"))?;
        let name = tar_path(&e)?;
        let Some((rel, target)) = ctx.target(&name) else { continue };
        match tar_kind(&e)? {
            EntryKind::Dir => {
                fs::create_dir_all(&target).map_err(|err| io_err("create folder", &target, err))?;
            }
            EntryKind::File => {
                let mode = e.header().mode().ok();
                ctx.write_file(&rel, &target, &mut e, mode)?;
            }
            EntryKind::Symlink { target: link_to } => ctx.make_symlink(&rel, &target, &link_to)?,
            EntryKind::Other => ctx.stats.skipped += 1,
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drives_without_links_get_copies() {
        let dir = std::env::temp_dir().join(format!("momw-gui-links-{}", crate::instance::new_id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("libx.so.1.2"), "library").unwrap();
        let pair = |to: &str, from: &str| (dir.join(to), dir.join(from));
        let go = AtomicBool::new(false);
        // The first one points to a link that is made after it.
        make_copies(vec![pair("libx.so", "libx.so.1"), pair("libx.so.1", "libx.so.1.2")], &go).unwrap();
        assert_eq!(fs::read_to_string(dir.join("libx.so")).unwrap(), "library");
        assert!(make_copies(vec![pair("a", "b"), pair("b", "a")], &go).is_err());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn utf16_version_file_is_not_a_broken_download() {
        let dir = std::env::temp_dir().join(format!("momw-gui-zip-{}", crate::instance::new_id()));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("pack.zip");
        let mut z = zip::ZipWriter::new(File::create(&file).unwrap());
        let opts = zip::write::SimpleFileOptions::default();
        z.start_file("umo/version.txt", opts).unwrap();
        z.write_all(&[0xFF, 0xFE, b'V', 0, b'1', 0]).unwrap();
        z.start_file("version.txt", opts).unwrap();
        z.write_all(b"MOMW Tools Pack version:\t1.60\n").unwrap();
        z.finish().unwrap();
        let listing = list(&file).unwrap();
        assert_eq!(listing.version_txt(""), Some("MOMW Tools Pack version:\t1.60\n"));
        assert_eq!(listing.version_txt("umo/"), Some("V1"));
        assert_eq!(decode_text(&[b'a', 0x80]), "a\u{FFFD}");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn links_are_read_but_huge_ones_are_refused() {
        let dir = std::env::temp_dir().join(format!("momw-gui-ziplink-{}", crate::instance::new_id()));
        fs::create_dir_all(&dir).unwrap();
        let make = |name: &str, target: &str| {
            let file = dir.join(name);
            let mut z = zip::ZipWriter::new(File::create(&file).unwrap());
            z.add_symlink("lib/link", target, zip::write::SimpleFileOptions::default()).unwrap();
            z.finish().unwrap();
            file
        };
        let ok = list(&make("ok.zip", "real.so")).unwrap();
        assert_eq!(ok.entries[0].kind, EntryKind::Symlink { target: "real.so".into() });
        let huge = "a/".repeat(MAX_LINK_TARGET);
        let Err(e) = list(&make("huge.zip", &huge)) else { panic!("a huge link was accepted") };
        assert!(e.contains("too long"), "{e}");
        fs::remove_dir_all(&dir).unwrap();
    }

    /// `MOMW_TEST_PACK=<file> cargo test real_pack_import -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_pack_import() {
        let file = std::env::var("MOMW_TEST_PACK").expect("set MOMW_TEST_PACK");
        let dir = std::env::temp_dir().join(format!("momw-gui-pack-{}", crate::instance::new_id()));
        let store = crate::pack::PackStore::load(dir.clone(), crate::pack::current_platform().unwrap());
        let check = store.inspect_archive(Path::new(&file));
        let installed = store.install(Path::new(&file), &mut |_| {});
        let tools = crate::pack::smoke::run(&store);
        let _ = fs::remove_dir_all(&dir);
        println!("{tools:#?}");
        println!("{:#?}", check.unwrap());
        println!("installed {}", installed.unwrap().version);
    }
}
