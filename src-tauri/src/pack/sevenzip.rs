//! Opening .7z and .rar files with the Tools Pack's 7-Zip.
//!
//! Like `archive`: everything is listed and checked before anything is
//! written. What was written is checked again by `own`.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::domain::archive_rules::{EntryKind, RawEntry};
use crate::process::{capture, command, Captured, Tree};

const LIST_TIME: Duration = Duration::from_secs(5 * 60);
const EXTRACT_TIME: Duration = Duration::from_secs(60 * 60);

/// 7-Zip's name for the kind of file, told by its first bytes.
pub fn detect(path: &Path) -> Option<&'static str> {
    let mut head = vec![];
    File::open(path).ok()?.take(8).read_to_end(&mut head).ok()?;
    if head.starts_with(b"7z\xbc\xaf\x27\x1c") {
        Some("7z")
    } else if head.starts_with(b"Rar!\x1a\x07\x01\x00") {
        Some("Rar5")
    } else if head.starts_with(b"Rar!\x1a\x07\x00") {
        Some("Rar")
    } else {
        None
    }
}

/// 7-Zip's name for a Windows installer made with NSIS, like OpenMW's.
const INSTALLER: &str = "Nsis";

/// True for an NSIS installer. It is a Windows program with the installer's
/// data after it, which starts on a multiple of 512 bytes.
pub fn is_installer(path: &Path) -> bool {
    let look = || -> std::io::Result<bool> {
        let mut f = File::open(path)?;
        let mut head = [0u8; 20];
        f.read_exact(&mut head)?;
        if !head.starts_with(b"MZ") {
            return Ok(false);
        }
        for block in 1..8192u64 {
            f.seek(SeekFrom::Start(block * 512))?;
            f.read_exact(&mut head)?;
            if &head[4..] == b"\xef\xbe\xad\xdeNullsoftInst" {
                return Ok(true);
            }
        }
        Ok(false)
    };
    look().unwrap_or(false)
}

/// A 7-Zip command. It is told the kind, so it never guesses another one, and a
/// made-up password, so it never asks.
fn base(tool: &Path, what: &str, kind: &str) -> Command {
    let mut cmd = command(tool);
    cmd.args([what, "-y", "-bd", "-spd", "-sccUTF-8", "-pnone"]).arg(format!("-t{kind}"));
    cmd
}

fn add_file(cmd: &mut Command, path: &Path) -> Result<(), String> {
    let full = path.canonicalize().map_err(|e| format!("Can't open {}: {e}", path.display()))?;
    cmd.arg("--").arg(simple(full));
    Ok(())
}

const DAMAGED: &str = "7-Zip couldn't open this file completely. The download may have been interrupted; try downloading it again.";

fn run(mut cmd: Command, path: &Path, limit: Duration) -> Result<Captured, String> {
    add_file(&mut cmd, path)?;
    let out = capture(cmd, limit).map_err(|e| format!("7-Zip couldn't be started: {e}."))?;
    if out.code() == Some(0) {
        return Ok(out);
    }
    let said = format!("{}\n{}", out.stdout, out.stderr);
    Err(if out.status.is_none() {
        "7-Zip took too long and was stopped.".into()
    } else if said.contains("password") || said.contains("encrypted") {
        "This file is locked with a password. Unpack it yourself and add the folder.".into()
    } else if said.contains("Missing volume") {
        "This file is one part of several. Put all the parts in one folder and add the first part.".into()
    } else {
        DAMAGED.into()
    })
}

/// Without `\\?\`, which 7-Zip may not understand.
fn simple(p: PathBuf) -> PathBuf {
    let s = p.to_string_lossy();
    match s.strip_prefix(r"\\?\") {
        Some(r) if !r.starts_with("UNC") => PathBuf::from(r),
        _ => p,
    }
}

pub fn list(tool: &Path, kind: &str, path: &Path) -> Result<Vec<RawEntry>, String> {
    if !tool.is_file() {
        return Err(
            "7-Zip from the MOMW Tools Pack is needed for this file. Add the Tools Pack first.".into()
        );
    }
    let mut cmd = base(tool, "l", kind);
    cmd.args(["-slt", "-ba"]);
    parse(&run(cmd, path, LIST_TIME)?.stdout, kind != INSTALLER)
}

/// The files in an installer. Their sizes aren't known; see `measure_installer`.
pub fn list_installer(tool: &Path, path: &Path) -> Result<Vec<RawEntry>, String> {
    list(tool, INSTALLER, path)
}

fn installer_command(tool: &Path, leave_out: &[String]) -> Command {
    let mut cmd = base(tool, "x", INSTALLER);
    cmd.args(["-bso0", "-bsp0"]).args(leave_out.iter().map(|n| format!("-x!{n}")));
    cmd
}

/// Size of everything in an installer except the top names in `leave_out`.
/// Unpacks it without writing anything, and stops above `max`.
pub fn measure_installer(tool: &Path, path: &Path, leave_out: &[String], max: u64) -> Result<u64, String> {
    let mut cmd = installer_command(tool, leave_out);
    cmd.arg("-so");
    add_file(&mut cmd, path)?;
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    let (mut child, tree) = Tree::spawn(cmd).map_err(|e| format!("7-Zip couldn't be started: {e}."))?;
    let mut total = 0u64;
    let mut read = true;
    if let Some(mut out) = child.stdout.take() {
        let mut buf = vec![0u8; 256 * 1024];
        loop {
            match out.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => total += n as u64,
                Err(_) => read = false,
            }
            if total > max || !read {
                tree.kill();
                break;
            }
        }
    }
    let ended = child.wait();
    if total > max {
        return Err("This installer is far larger than OpenMW should be, so it won't be unpacked.".into());
    }
    if !read || !ended.is_ok_and(|s| s.success()) {
        return Err(DAMAGED.into());
    }
    Ok(total)
}

/// Unpack an installer into a new folder, without running it. Only after its
/// list was checked. `progress` gets the bytes written so far.
pub fn extract_installer(
    tool: &Path,
    path: &Path,
    leave_out: &[String],
    dest: &Path,
    progress: &mut dyn FnMut(u64),
    cancel: &AtomicBool,
) -> Result<(), String> {
    let mut cmd = installer_command(tool, leave_out);
    cmd.args(["-sns-", "-snl-", "-snh-"]);
    let mut to = std::ffi::OsString::from("-o");
    to.push(dest);
    cmd.arg(to);
    add_file(&mut cmd, path)?;
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    let (mut child, tree) = Tree::spawn(cmd).map_err(|e| format!("7-Zip couldn't be started: {e}."))?;
    let end = Instant::now() + EXTRACT_TIME;
    loop {
        match child.try_wait() {
            Ok(Some(s)) if s.success() => return Ok(()),
            Ok(Some(_)) => {
                return Err(
                    "7-Zip couldn't unpack this file. Check that the drive has enough space, or download the file again."
                        .into(),
                )
            }
            Ok(None) => {}
            Err(e) => {
                tree.kill();
                return Err(format!("7-Zip couldn't be watched: {e}."));
            }
        }
        let stop = cancel.load(Ordering::Relaxed);
        if stop || Instant::now() >= end {
            tree.kill();
            let _ = child.wait();
            return Err(if stop { "Cancelled." } else { "7-Zip took too long and was stopped." }.into());
        }
        progress(written(dest));
        std::thread::sleep(Duration::from_millis(200));
    }
}

fn written(dir: &Path) -> u64 {
    let Ok(list) = std::fs::read_dir(dir) else { return 0 };
    list.flatten()
        .map(|e| match e.metadata() {
            Ok(m) if m.is_dir() => written(&e.path()),
            Ok(m) => m.len(),
            Err(_) => 0,
        })
        .sum()
}

/// Blocks of `Key = value` lines, each starting with `Path`.
fn parse(text: &str, need_sizes: bool) -> Result<Vec<RawEntry>, String> {
    const ODD: &str = "7-Zip's list of this file couldn't be understood.";
    let mut out: Vec<RawEntry> = vec![];
    let mut size_known: Vec<bool> = vec![];
    for line in text.lines().map(|l| l.trim_end_matches('\r')) {
        if line.is_empty() {
            continue;
        }
        let (key, value) = line.split_once(" =").ok_or(ODD)?;
        let value = value.strip_prefix(' ').unwrap_or(value);
        if key == "Path" {
            out.push(RawEntry { path: value.into(), kind: EntryKind::File, size: 0, mode: None });
            size_known.push(false);
            continue;
        }
        let (Some(e), Some(known)) = (out.last_mut(), size_known.last_mut()) else {
            return Err(ODD.into());
        };
        match key {
            "Size" => {
                if let Ok(n) = value.parse() {
                    e.size = n;
                    *known = true;
                }
            }
            "Folder" if value == "+" && e.kind == EntryKind::File => e.kind = EntryKind::Dir,
            // Windows folders, and links of every sort.
            "Attributes" => {
                let first = value.split(' ').next().unwrap_or_default();
                let unix = value.split(' ').nth(1).unwrap_or_default();
                if first.contains('L') || unix.starts_with('l') {
                    e.kind = EntryKind::Other;
                } else if first.contains('D') && e.kind == EntryKind::File {
                    e.kind = EntryKind::Dir;
                }
            }
            "Symbolic Link" | "Hard Link" | "Copy Link" if !value.is_empty() && value != "-" => {
                e.kind = EntryKind::Other;
            }
            "Alternate Stream" | "Anti" if value == "+" => e.kind = EntryKind::Other,
            _ => {}
        }
    }
    let unknown = out.iter().zip(&size_known).any(|(e, known)| e.kind == EntryKind::File && !known);
    if unknown && need_sizes {
        return Err("The size of some files in it isn't known, so it can't be unpacked safely.".into());
    }
    Ok(out)
}

/// Unpack into an empty folder. Only after the list was checked.
pub fn extract(tool: &Path, kind: &str, path: &Path, dest: &Path) -> Result<(), String> {
    let mut cmd = base(tool, "x", kind);
    // No file streams, no links.
    cmd.args(["-sns-", "-snl-", "-snh-", "-bso0", "-bsp0"]);
    let mut to = std::ffi::OsString::from("-o");
    to.push(dest);
    cmd.arg(to);
    run(cmd, path, EXTRACT_TIME).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_list() {
        let t = "Path = a\\b = c.esp\r\nFolder = -\r\nSize = 12\r\nAttributes = A\r\n\r\nPath = d\r\nSize = 0\r\nAttributes = D\r\n\
                 \r\nPath = l\r\nSize = 3\r\nAttributes = A lrwxrwxrwx\r\n\r\nPath = h\r\nSize = 3\r\nHard Link = a\r\n";
        let e = parse(t, true).unwrap();
        let kinds: Vec<_> = e.iter().map(|e| e.kind.clone()).collect();
        assert_eq!(kinds, [EntryKind::File, EntryKind::Dir, EntryKind::Other, EntryKind::Other]);
        assert_eq!((e[0].path.as_str(), e[0].size), ("a\\b = c.esp", 12));
        assert!(parse("Path = x\nSize = \n", true).is_err());
        assert_eq!(parse("Path = x\nSize = \n", false).unwrap()[0].path, "x");
        assert!(parse("what", false).is_err() && parse("Size = 1", true).is_err());
        assert!(parse("", true).unwrap().is_empty());
    }

    #[test]
    fn tells_installers_apart() {
        let f = std::env::temp_dir().join(format!("momw-nsis-{}", crate::instance::new_id()));
        let check = |d: &[u8]| {
            std::fs::write(&f, d).unwrap();
            is_installer(&f)
        };
        let mut d = vec![0u8; 4096];
        d[..2].copy_from_slice(b"MZ");
        assert!(!check(&d) && !check(b"MZ") && !check(b""));
        d[1028..1044].copy_from_slice(b"\xef\xbe\xad\xdeNullsoftInst");
        assert!(check(&d));
        d[0] = b'X';
        assert!(!check(&d));
        let _ = std::fs::remove_file(&f);
    }
}
