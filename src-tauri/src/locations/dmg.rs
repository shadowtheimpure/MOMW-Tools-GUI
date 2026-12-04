//! OpenMW from a macOS disk image (.dmg). The image is opened read-only and
//! hidden from Finder, OpenMW.app is copied out of it, and the image is closed
//! again. Nothing in it is run.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::domain::platform::Os;
use crate::pack::archive::CANCELLED;

use super::engine;

pub fn is_dmg(file: &Path) -> bool {
    file.extension().is_some_and(|e| e.eq_ignore_ascii_case("dmg"))
}

/// What the import needs from macOS. Tests use a pretend one.
pub trait Disk {
    /// Open `image` read-only at `mount`, an empty folder.
    fn attach(&self, image: &Path, mount: &Path) -> Result<(), String>;
    fn detach(&self, mount: &Path);
    /// Copy the app at `from` to `to`, which doesn't exist yet. `go` is
    /// called often; the copy stops when it returns false.
    fn copy(&self, from: &Path, to: &Path, go: &mut dyn FnMut() -> bool) -> Result<(), String>;
    /// Take macOS's "downloaded from the internet" mark off the copy, as is
    /// done for the Tools Pack.
    fn unmark(&self, dir: &Path);
}

/// Copy OpenMW out of `image` into `dest`, a new folder. `mount` is a folder
/// that doesn't exist yet, used while the image is open.
pub fn extract(
    image: &Path,
    dest: &Path,
    mount: &Path,
    disk: &dyn Disk,
    progress: &mut dyn FnMut(u64, u64),
    cancel: &AtomicBool,
) -> Result<(), String> {
    fs::create_dir_all(mount).map_err(|e| format!("Couldn't create {}: {e}", mount.display()))?;
    if let Err(e) = disk.attach(image, mount) {
        let _ = fs::remove_dir(mount);
        return Err(format!(
            "Couldn't open this disk image: {e}\nOpen it yourself, drag OpenMW to your Applications folder, then use \"Select folder\"."
        ));
    }
    let result = copy_app(mount, dest, disk, progress, cancel);
    disk.detach(mount);
    // Only removes the folder if it is empty, so never anything in the image.
    let _ = fs::remove_dir(mount);
    result
}

fn copy_app(
    mount: &Path,
    dest: &Path,
    disk: &dyn Disk,
    progress: &mut dyn FnMut(u64, u64),
    cancel: &AtomicBool,
) -> Result<(), String> {
    let app = find_app(mount)?;
    let total = size_of(&app);
    let to = dest.join(app.file_name().ok_or("The app has no name.")?);
    let mut last = Instant::now();
    progress(0, total);
    disk.copy(&app, &to, &mut || {
        if cancel.load(Ordering::Relaxed) {
            return false;
        }
        if last.elapsed() >= Duration::from_millis(500) {
            last = Instant::now();
            progress(size_of(&to).min(total), total);
        }
        true
    })?;
    if cancel.load(Ordering::Relaxed) {
        return Err(CANCELLED.into());
    }
    disk.unmark(&to);
    progress(total, total);
    Ok(())
}

/// The one OpenMW app in the image's top folder.
fn find_app(mount: &Path) -> Result<PathBuf, String> {
    let entries = fs::read_dir(mount).map_err(|e| format!("Couldn't read the disk image: {e}"))?;
    let mut apps: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("app")))
        // A link could point outside the image.
        .filter(|p| fs::symlink_metadata(p).is_ok_and(|m| m.is_dir()))
        .filter(|p| engine::inspect(p, Os::MacOs).is_ok())
        .collect();
    match apps.len() {
        1 => Ok(apps.remove(0)),
        0 => Err("OpenMW wasn't found in this disk image.".into()),
        _ => Err("This disk image holds more than one copy of OpenMW. Open it yourself, drag the one you want to your Applications folder, then use \"Select folder\".".into()),
    }
}

/// Bytes in a folder. Links aren't followed.
fn size_of(dir: &Path) -> u64 {
    let mut total = 0;
    let mut left = vec![dir.to_path_buf()];
    while let Some(d) = left.pop() {
        for e in fs::read_dir(&d).into_iter().flatten().flatten() {
            let Ok(m) = fs::symlink_metadata(e.path()) else { continue };
            if m.is_dir() {
                left.push(e.path());
            } else {
                total += m.len();
            }
        }
    }
    total
}

/// The real thing, with tools that come with macOS.
pub struct MacDisk;

impl Disk for MacDisk {
    fn attach(&self, image: &Path, mount: &Path) -> Result<(), String> {
        let mut args = vec!["attach", "-readonly", "-nobrowse", "-noautoopen", "-mountpoint"];
        let (mount, image) = (mount.to_string_lossy(), image.to_string_lossy());
        args.extend([mount.as_ref(), image.as_ref()]);
        let c = crate::process::run_captured(Path::new(HDIUTIL), &args, None, Duration::from_secs(300))
            .map_err(|e| e.to_string())?;
        match c.code() {
            Some(0) => Ok(()),
            // An image with a licence to accept waits for an answer.
            None => Err("it took too long to open.".into()),
            Some(_) => Err(last_line(&c.stderr)),
        }
    }

    fn detach(&self, mount: &Path) {
        let m = mount.to_string_lossy();
        for extra in [None, Some("-force")] {
            let mut args = vec!["detach", m.as_ref()];
            args.extend(extra);
            let done = crate::process::run_captured(Path::new(HDIUTIL), &args, None, Duration::from_secs(60));
            if done.is_ok_and(|c| c.code() == Some(0)) {
                return;
            }
        }
    }

    fn copy(&self, from: &Path, to: &Path, go: &mut dyn FnMut() -> bool) -> Result<(), String> {
        // ditto keeps links, permissions and Apple's signature as they are.
        let mut cmd = crate::process::command("/usr/bin/ditto");
        cmd.arg(from).arg(to).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null());
        let mut child = cmd.spawn().map_err(|e| format!("Couldn't copy OpenMW: {e}"))?;
        loop {
            if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
                return if status.success() {
                    Ok(())
                } else {
                    Err("Couldn't copy OpenMW out of the disk image.".into())
                };
            }
            if !go() {
                let _ = child.kill();
                let _ = child.wait();
                return Err(CANCELLED.into());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    fn unmark(&self, dir: &Path) {
        let _ = crate::process::run_captured(
            Path::new("/usr/bin/xattr"),
            &["-dr", "com.apple.quarantine", &dir.to_string_lossy()],
            None,
            Duration::from_secs(60),
        );
    }
}

const HDIUTIL: &str = "/usr/bin/hdiutil";

fn last_line(text: &str) -> String {
    let line = text.lines().rev().map(str::trim).find(|l| !l.is_empty()).unwrap_or("no reason was given.");
    line.strip_prefix("hdiutil: ").unwrap_or(line).to_string()
}
