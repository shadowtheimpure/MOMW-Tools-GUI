//! Updates of this app itself, from its releases on GitHub.
//!
//! Nothing is downloaded until the user agrees. The file must have the size and
//! SHA-256 that GitHub gives for it. The old file is kept beside the new one
//! until the new version has started. On macOS the whole `.app` folder is
//! replaced; macOS's own `ditto` unpacks it, so its links and signature stay.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::domain::platform::Os;
use crate::instance::{new_id, write_atomic};

const FILE: &str = "app-update.json";
const MAX_LIST: u64 = 5 * 1024 * 1024;
const MAX_FILE: u64 = 500 * 1024 * 1024;
const EXE: &str = "MOMW Tools GUI.exe";

/// Where releases come from. Tests use their own.
#[derive(Debug, Clone)]
pub struct Source {
    list: String,
    files: String,
    https: bool,
}

impl Default for Source {
    fn default() -> Source {
        Source {
            list: "https://api.github.com/repos/shadowtheimpure/MOMW-Tools-GUI/releases?per_page=30".into(),
            files: "https://github.com/shadowtheimpure/MOMW-Tools-GUI/releases/".into(),
            https: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    pub page: String,
    /// `None` if there is no file for this system.
    pub file: Option<Asset>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asset {
    url: String,
    size: u64,
    sha256: String,
}

/// What the user is asked.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Offer {
    pub version: String,
    pub current: String,
    pub page: String,
    pub bytes: u64,
    /// Why the app can't do it itself, if so.
    pub by_hand: Option<String>,
}

/// Between commands: stopping a download, and what to start after closing.
#[derive(Default)]
pub struct AppUpdate {
    pub stop: AtomicBool,
    pub restart: Mutex<Option<PathBuf>>,
}

#[derive(Default, Serialize, Deserialize)]
struct Choice {
    #[serde(default)]
    skipped: Option<String>,
}

pub fn skipped(data_dir: &Path) -> Option<String> {
    let bytes = fs::read(data_dir.join(FILE)).ok()?;
    serde_json::from_slice::<Choice>(&bytes).ok()?.skipped
}

pub fn skip(data_dir: &Path, version: &str) -> Result<(), String> {
    let choice = Choice { skipped: Some(version.into()) };
    fs::create_dir_all(data_dir).map_err(|e| format!("Couldn't create {}: {e}.", data_dir.display()))?;
    write_atomic(&data_dir.join(FILE), &serde_json::to_vec(&choice).map_err(|e| e.to_string())?)
}

/// Only plain versions, such as 0.10.1.
fn numbers(v: &str) -> Option<[u64; 3]> {
    let mut parts = v.split('.').map(|p| {
        let plain = !p.is_empty() && p.len() < 10 && p.bytes().all(|b| b.is_ascii_digit());
        p.parse::<u64>().ok().filter(|_| plain)
    });
    let out = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(out)
}

fn file_name(os: Os, version: &str) -> Option<String> {
    match os {
        // One app for Apple Silicon and Intel Macs.
        Os::MacOs => Some(format!("MOMW-Tools-GUI-{version}-macos-universal.zip")),
        _ if !cfg!(target_arch = "x86_64") => None,
        Os::Windows => Some(format!("MOMW-Tools-GUI-{version}-windows-x64.zip")),
        Os::Linux => Some(format!("MOMW-Tools-GUI-{version}-x86_64.AppImage")),
    }
}

/// The newest release after `current`. Pre-releases count too.
fn newest(json: &str, current: &str, os: Os, source: &Source) -> Result<Option<Release>, String> {
    #[derive(Deserialize)]
    struct RawAsset {
        name: String,
        size: u64,
        #[serde(default)]
        digest: Option<String>,
        browser_download_url: String,
    }
    #[derive(Deserialize)]
    struct Raw {
        tag_name: String,
        html_url: String,
        #[serde(default)]
        draft: bool,
        #[serde(default)]
        assets: Vec<RawAsset>,
    }
    let all: Vec<Raw> =
        serde_json::from_str(json).map_err(|_| "GitHub's answer couldn't be understood.".to_string())?;
    let now = numbers(current).ok_or("This app's own version couldn't be understood.")?;
    let best = all
        .into_iter()
        .filter(|r| !r.draft && r.html_url.starts_with(&source.files))
        .filter_map(|r| Some((numbers(r.tag_name.strip_prefix('v')?)?, r)))
        .filter(|(n, _)| *n > now)
        .max_by_key(|(n, _)| *n);
    Ok(best.map(|(n, r)| {
        let version = n.map(|x| x.to_string()).join(".");
        let wanted = file_name(os, &version);
        let file = r.assets.into_iter().find(|a| Some(&a.name) == wanted.as_ref()).and_then(|a| {
            let sha256 = a.digest?.strip_prefix("sha256:")?.to_lowercase();
            let good = sha256.len() == 64
                && sha256.bytes().all(|b| b.is_ascii_hexdigit())
                && (1..=MAX_FILE).contains(&a.size)
                && a.browser_download_url.starts_with(&source.files);
            good.then_some(Asset { url: a.browser_download_url, size: a.size, sha256 })
        });
        Release { version, page: r.html_url, file }
    }))
}

fn agent(source: &Source, limit: Duration) -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(limit))
        .timeout_connect(Some(Duration::from_secs(20)))
        .https_only(source.https)
        .user_agent("modlist-gui")
        .build();
    ureq::Agent::new_with_config(config)
}

pub fn check(source: &Source, current: &str, os: Os) -> Result<Option<Release>, String> {
    let fail = |e: ureq::Error| format!("Couldn't check for a new version of this app: {e}");
    let mut res = agent(source, Duration::from_secs(20))
        .get(&source.list)
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(fail)?;
    let text = res.body_mut().with_config().limit(MAX_LIST).read_to_string().map_err(fail)?;
    newest(&text, current, os, source)
}

/// The file the user starts. `Err` says why it can't be replaced.
pub fn target(os: Os) -> Result<PathBuf, String> {
    if cfg!(debug_assertions) {
        return Err("This is a development build.".into());
    }
    let file = match os {
        Os::Windows => std::env::current_exe().map_err(|e| e.to_string())?,
        Os::Linux => std::env::var_os("APPIMAGE")
            .map(PathBuf::from)
            .ok_or("The app wasn't started from the AppImage.")?,
        Os::MacOs => {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let app = exe.ancestors().find(|p| p.extension().is_some_and(|e| e == "app"));
            app.map(Path::to_path_buf).ok_or("The app wasn't started from its .app folder.")?
        }
    };
    can_replace(&file)?;
    // The real file, if this is a link to it.
    match os {
        Os::Linux => file.canonicalize().map_err(|e| e.to_string()),
        _ => Ok(file),
    }
}

fn can_replace(file: &Path) -> Result<(), String> {
    let real = file.canonicalize().map_err(|_| format!("{} can't be found.", file.display()))?;
    let dir = real.parent().ok_or("The app's folder can't be found.")?;
    let probe = dir.join(format!(".momw-update-{}", new_id()));
    File::create(&probe).map_err(|_| format!("The app may not change its folder, {}.", dir.display()))?;
    let _ = fs::remove_file(probe);
    Ok(())
}

pub fn offer(release: &Release, current: &str, os: Os) -> Offer {
    let by_hand = match (&release.file, target(os)) {
        (None, _) => Some("This version has no file for your system that the app can check.".into()),
        (_, Err(why)) => Some(why),
        _ => None,
    };
    Offer {
        version: release.version.clone(),
        current: current.into(),
        page: release.page.clone(),
        bytes: release.file.as_ref().map_or(0, |f| f.size),
        by_hand,
    }
}

/// The old version, kept until the new one has started. On macOS, a folder.
fn old_file(target: &Path) -> PathBuf {
    let name = target.file_name().unwrap_or_default().to_string_lossy().into_owned();
    target.with_file_name(format!(".{name}.momw-old"))
}

/// Removed when it goes out of scope, unless it was moved away.
struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// Download, check, and put it in the place of `target`.
pub fn install(
    source: &Source,
    asset: &Asset,
    os: Os,
    target: &Path,
    stop: &AtomicBool,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<(), String> {
    let beside = || target.with_file_name(format!(".momw-update-{}", new_id()));
    let got = Temp(beside());
    download(source, asset, &got.0, stop, progress)?;
    if os == Os::MacOs {
        return replace_app(&got.0, target, &beside());
    }
    let new = match os {
        Os::Windows => {
            let exe = Temp(beside());
            unzip(&got.0, &exe.0)?;
            exe
        }
        _ => got,
    };
    let magic: &[u8] = if os == Os::Windows { b"MZ" } else { b"\x7fELF" };
    let mut head = vec![0; magic.len()];
    let read = File::open(&new.0).and_then(|mut f| f.read_exact(&mut head));
    if read.is_err() || head != magic {
        return Err("The downloaded file isn't a program. Nothing was changed.".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(target).map(|m| m.permissions().mode()).unwrap_or(0o755);
        fs::set_permissions(&new.0, fs::Permissions::from_mode(mode | 0o100)).map_err(|e| e.to_string())?;
    }
    // Windows lets a running program be renamed, but not overwritten.
    let old = old_file(target);
    let _ = fs::remove_file(&old);
    fs::rename(target, &old)
        .map_err(|e| format!("The app's file couldn't be replaced: {e}. Nothing was changed."))?;
    if let Err(e) = fs::rename(&new.0, target) {
        return Err(match fs::rename(&old, target) {
            Ok(()) => format!("The app's file couldn't be replaced: {e}. Nothing was changed."),
            Err(_) => format!(
                "The app's file couldn't be replaced: {e}. The earlier version is now {}.",
                old.display()
            ),
        });
    }
    Ok(())
}

/// Removed with everything in it when it goes out of scope.
struct TempDir(PathBuf);
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// macOS: unpack the downloaded zip and put the `.app` in it in the place of
/// `target`, which is the running app's `.app` folder.
fn replace_app(zip: &Path, target: &Path, work: &Path) -> Result<(), String> {
    let dir = TempDir(work.to_path_buf());
    fs::create_dir(&dir.0)
        .map_err(|e| format!("Couldn't unpack the new version: {e}. Nothing was changed."))?;
    unpack_with_ditto(zip, &dir.0)?;
    let apps: Vec<PathBuf> = fs::read_dir(&dir.0)
        .map_err(|e| e.to_string())?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "app"))
        .collect();
    let [new] = apps.as_slice() else {
        return Err("The downloaded zip doesn't hold one app. Nothing was changed.".into());
    };
    if !is_mac_app(new) {
        return Err("The downloaded file isn't a program. Nothing was changed.".into());
    }
    let old = old_file(target);
    let _ = fs::remove_dir_all(&old);
    fs::rename(target, &old)
        .map_err(|e| format!("The app couldn't be replaced: {e}. Nothing was changed."))?;
    if let Err(e) = fs::rename(new, target) {
        return Err(match fs::rename(&old, target) {
            Ok(()) => format!("The app couldn't be replaced: {e}. Nothing was changed."),
            Err(_) => {
                format!("The app couldn't be replaced: {e}. The earlier version is now {}.", old.display())
            }
        });
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn unpack_with_ditto(zip: &Path, to: &Path) -> Result<(), String> {
    let out = crate::process::run_captured(
        Path::new("/usr/bin/ditto"),
        &["-x", "-k", &zip.to_string_lossy(), &to.to_string_lossy()],
        None,
        Duration::from_secs(10 * 60),
    )
    .map_err(|e| format!("The downloaded zip can't be unpacked: {e}. Nothing was changed."))?;
    if out.code() != Some(0) {
        return Err("The downloaded zip can't be unpacked. Nothing was changed.".into());
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn unpack_with_ditto(_: &Path, _: &Path) -> Result<(), String> {
    Err("Only macOS can unpack this.".into())
}

/// A real `.app` folder with a Mac program in it.
fn is_mac_app(app: &Path) -> bool {
    let real_dir = |p: &Path| fs::symlink_metadata(p).is_ok_and(|m| m.is_dir());
    if !real_dir(app) || !app.join("Contents/Info.plist").is_file() {
        return false;
    }
    // Universal, or 64-bit only.
    let magic = |f: &Path| {
        let mut head = [0u8; 4];
        File::open(f).and_then(|mut f| f.read_exact(&mut head)).is_ok()
            && (head == [0xca, 0xfe, 0xba, 0xbe] || head == [0xcf, 0xfa, 0xed, 0xfe])
    };
    fs::read_dir(app.join("Contents/MacOS")).into_iter().flatten().flatten().any(|e| magic(&e.path()))
}

fn download(
    source: &Source,
    asset: &Asset,
    to: &Path,
    stop: &AtomicBool,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<(), String> {
    let fail = |e: &dyn std::fmt::Display| format!("The download failed: {e}. Nothing was changed.");
    let mut res = agent(source, Duration::from_secs(60 * 60)).get(&asset.url).call().map_err(|e| fail(&e))?;
    let mut from = res.body_mut().with_config().limit(asset.size + 1).reader();
    let mut out = File::create(to).map_err(|e| fail(&e))?;
    let mut hash = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut done = 0u64;
    loop {
        if stop.load(Ordering::SeqCst) {
            return Err("Stopped. Nothing was changed.".into());
        }
        let n = from.read(&mut buf).map_err(|e| fail(&e))?;
        if n == 0 {
            break;
        }
        done += n as u64;
        if done > asset.size {
            break;
        }
        hash.update(&buf[..n]);
        out.write_all(&buf[..n]).map_err(|e| fail(&e))?;
        progress(done, asset.size);
    }
    out.sync_all().map_err(|e| fail(&e))?;
    let sum: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if done != asset.size || sum != asset.sha256 {
        return Err("The download is damaged or was changed. Nothing was changed on your computer.".into());
    }
    Ok(())
}

fn unzip(zip: &Path, to: &Path) -> Result<(), String> {
    let bad = |_| "The downloaded zip can't be used. Nothing was changed.".to_string();
    let file = File::open(zip).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(file).map_err(bad)?;
    let entry = zip.by_name(EXE).map_err(bad)?;
    let size = entry.size();
    let mut out = File::create(to).map_err(|e| e.to_string())?;
    let n = std::io::copy(&mut entry.take(MAX_FILE), &mut out)
        .map_err(|e| format!("The downloaded zip can't be unpacked: {e}. Nothing was changed."))?;
    out.sync_all().map_err(|e| e.to_string())?;
    if n != size {
        return Err("The downloaded zip can't be used. Nothing was changed.".into());
    }
    Ok(())
}

/// The new version works, so the old one can go. It may still be closing.
pub fn clean_up(os: Os) {
    let Ok(target) = target(os) else { return };
    let old = old_file(&target);
    std::thread::spawn(move || {
        for _ in 0..20 {
            let gone = if old.is_dir() { fs::remove_dir_all(&old) } else { fs::remove_file(&old) };
            if !old.exists() || gone.is_ok() {
                return;
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;

    struct Dir(PathBuf);
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn dir() -> Dir {
        let d = std::env::temp_dir().join(format!("momw-app-{}", new_id()));
        fs::create_dir_all(&d).unwrap();
        Dir(d)
    }

    fn sum(b: &[u8]) -> String {
        Sha256::digest(b).iter().map(|b| format!("{b:02x}")).collect()
    }

    fn release(v: &str, base: &str, size: usize, sha: &str) -> serde_json::Value {
        let asset = |name: String| {
            serde_json::json!({"name": name, "size": size, "digest": format!("sha256:{sha}"),
                "browser_download_url": format!("{base}download/{name}")})
        };
        serde_json::json!({"tag_name": format!("v{v}"), "html_url": format!("{base}tag/v{v}"), "draft": false,
        "prerelease": true, "assets": [
            asset(format!("MOMW-Tools-GUI-{v}-windows-x64.zip")),
            asset(format!("MOMW-Tools-GUI-{v}-x86_64.AppImage")),
            asset(format!("MOMW-Tools-GUI-{v}-macos-universal.zip")),
        ]})
    }

    #[test]
    #[cfg_attr(not(target_arch = "x86_64"), ignore = "updates are only published for x86-64")]
    fn finds_the_newest_release() {
        let s = Source::default();
        let sha = "a".repeat(64);
        let mut draft = release("9.0.0", &s.files, 5, &sha);
        draft["draft"] = true.into();
        let all = serde_json::json!([
            release("0.9.9", &s.files, 5, &sha),
            release("0.10.2", &s.files, 5, &sha),
            release("0.10.10", &s.files, 5, &sha),
            release("test", &s.files, 5, &sha),
            release("0.11.0", "https://github.com/someone-else/x/releases/", 5, &sha),
            draft,
        ])
        .to_string();
        let r = newest(&all, "0.10.1", Os::Windows, &s).unwrap().unwrap();
        assert_eq!(r.version, "0.10.10");
        assert!(r.file.unwrap().url.ends_with("-windows-x64.zip"));
        let r = newest(&all, "0.10.1", Os::Linux, &s).unwrap().unwrap();
        assert!(r.file.unwrap().url.ends_with(".AppImage"));
        assert!(newest(&all, "0.10.1", Os::MacOs, &s)
            .unwrap()
            .unwrap()
            .file
            .unwrap()
            .url
            .ends_with("-macos-universal.zip"));
        assert_eq!(newest(&all, "0.10.10", Os::Windows, &s).unwrap(), None);
        assert_eq!(newest(&all, "1.0.0", Os::Windows, &s).unwrap(), None);
        assert!(newest("<html>", "0.10.1", Os::Windows, &s).is_err());
        // Nothing to check the file with.
        let mut odd = release("0.10.2", &s.files, 5, "short");
        assert!(newest(&serde_json::json!([odd]).to_string(), "0.10.1", Os::Linux, &s)
            .unwrap()
            .unwrap()
            .file
            .is_none());
        odd = release("0.10.2", &s.files, 5, &sha);
        odd["assets"][1]["browser_download_url"] = "https://example.com/x".into();
        let odd = serde_json::json!([odd]).to_string();
        assert!(newest(&odd, "0.10.1", Os::Linux, &s).unwrap().unwrap().file.is_none());
    }

    #[test]
    fn remembers_the_version_not_to_mention() {
        let d = dir();
        assert_eq!(skipped(&d.0), None);
        skip(&d.0, "0.10.2").unwrap();
        assert_eq!(skipped(&d.0).as_deref(), Some("0.10.2"));
        fs::write(d.0.join(FILE), "{").unwrap();
        assert_eq!(skipped(&d.0), None);
    }

    /// Serves the list and one file.
    fn serve(os: Os, body: Vec<u8>, sha: &str, size: usize) -> Source {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}/", l.local_addr().unwrap());
        let _ = os;
        let list = serde_json::json!([release("0.10.2", &base, size, sha)]).to_string().into_bytes();
        std::thread::spawn(move || {
            for c in l.incoming().flatten() {
                let mut r = BufReader::new(c.try_clone().unwrap());
                let mut first = String::new();
                let _ = r.read_line(&mut first);
                let mut line = String::new();
                while r.read_line(&mut line).is_ok_and(|n| n > 2) {
                    line.clear();
                }
                let b = if first.contains("/list") { &list } else { &body };
                let mut c = c;
                let _ =
                    write!(c, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", b.len());
                let _ = c.write_all(b);
            }
        });
        Source { list: format!("{base}list"), files: base, https: false }
    }

    fn zipped(name: &str, body: &[u8]) -> Vec<u8> {
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
        z.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(body).unwrap();
        z.finish().unwrap().into_inner()
    }

    fn go(
        os: Os,
        body: Vec<u8>,
        sha: Option<&str>,
        size: Option<usize>,
        target: &Path,
    ) -> Result<(), String> {
        let real = sum(&body);
        let size = size.unwrap_or(body.len());
        let s = serve(os, body, sha.unwrap_or(&real), size);
        let r = check(&s, "0.10.1", os)?.unwrap();
        let mut seen = 0;
        install(&s, &r.file.unwrap(), os, target, &AtomicBool::new(false), &mut |n, _| seen = n)?;
        assert_eq!(seen, size as u64);
        Ok(())
    }

    #[test]
    #[cfg_attr(not(target_arch = "x86_64"), ignore = "updates are only published for x86-64")]
    fn replaces_the_app_only_with_the_right_file() {
        let d = dir();
        let app = d.0.join("My app");
        let new = || fs::read(&app).unwrap();
        for (os, good) in [(Os::Windows, zipped(EXE, b"MZnew")), (Os::Linux, b"\x7fELFnew".to_vec())] {
            fs::write(&app, "old").unwrap();
            let bad = [
                go(os, good.clone(), Some(&"b".repeat(64)), None, &app),
                go(os, good.clone(), None, Some(good.len() + 1), &app),
                go(os, good.clone(), None, Some(good.len() - 1), &app),
                go(os, b"not a program".to_vec(), None, None, &app),
                go(Os::Windows, zipped("../evil.exe", b"MZ"), None, None, &app),
                go(Os::Windows, zipped(EXE, b"not a program"), None, None, &app),
            ];
            assert!(bad.iter().all(Result::is_err), "{bad:?}");
            assert_eq!(new(), b"old");
            assert_eq!(fs::read_dir(&d.0).unwrap().count(), 1, "nothing left behind");
            go(os, good, None, None, &app).unwrap();
            assert!(new().ends_with(b"new"));
            assert_eq!(fs::read(old_file(&app)).unwrap(), b"old");
            assert_eq!(fs::read_dir(&d.0).unwrap().count(), 2);
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                assert!(fs::metadata(&app).unwrap().permissions().mode() & 0o100 != 0);
            }
            fs::remove_file(old_file(&app)).unwrap();
        }
    }

    #[test]
    #[cfg_attr(not(target_arch = "x86_64"), ignore = "updates are only published for x86-64")]
    fn can_be_stopped() {
        let d = dir();
        let app = d.0.join("app");
        fs::write(&app, "old").unwrap();
        let body = b"\x7fELFnew".to_vec();
        let s = serve(Os::Linux, body.clone(), &sum(&body), body.len());
        let r = check(&s, "0.10.1", Os::Linux).unwrap().unwrap();
        let e = install(&s, &r.file.unwrap(), Os::Linux, &app, &AtomicBool::new(true), &mut |_, _| {});
        assert!(e.unwrap_err().starts_with("Stopped"));
        assert_eq!(fs::read_dir(&d.0).unwrap().count(), 1);
    }

    /// A program that is running can be replaced.
    #[test]
    #[cfg(windows)]
    fn a_running_program_is_replaced() {
        let d = dir();
        let app = d.0.join("app.exe");
        let ping = PathBuf::from(std::env::var("SystemRoot").unwrap()).join("System32/ping.exe");
        fs::copy(ping, &app).unwrap();
        let mut c = crate::process::command(&app);
        c.args(["-n", "30", "127.0.0.1"]).stdout(std::process::Stdio::null());
        let mut child = c.spawn().unwrap();
        let done = go(Os::Windows, zipped(EXE, b"MZnew"), None, None, &app);
        let _ = child.kill();
        let _ = child.wait();
        done.unwrap();
        assert_eq!(fs::read(&app).unwrap(), b"MZnew");
    }

    fn fake_app(at: &Path, program: &[u8]) {
        fs::create_dir_all(at.join("Contents/MacOS")).unwrap();
        fs::write(at.join("Contents/Info.plist"), "<plist/>").unwrap();
        fs::write(at.join("Contents/MacOS/momw-tools-gui"), program).unwrap();
    }

    #[test]
    fn knows_a_mac_app() {
        let d = dir();
        let app = d.0.join("A.app");
        fake_app(&app, b"\xca\xfe\xba\xbenew");
        assert!(is_mac_app(&app));
        fake_app(&app, b"#!/bin/sh");
        assert!(!is_mac_app(&app));
        assert!(!is_mac_app(&d.0.join("missing.app")));
    }

    /// The whole `.app` is replaced, and its links are kept.
    #[test]
    #[cfg(target_os = "macos")]
    fn replaces_the_mac_app() {
        let d = dir();
        let make_zip = |name: &str, program: &[u8]| {
            let src = d.0.join(format!("src-{}", new_id()));
            let app = src.join(name);
            fake_app(&app, program);
            fs::create_dir_all(app.join("Contents/Frameworks/X.framework/Versions/A")).unwrap();
            std::os::unix::fs::symlink("A", app.join("Contents/Frameworks/X.framework/Versions/Current"))
                .unwrap();
            let zip = d.0.join(format!("{}.zip", new_id()));
            let out = crate::process::run_captured(
                Path::new("/usr/bin/ditto"),
                &["-c", "-k", "--keepParent", &app.to_string_lossy(), &zip.to_string_lossy()],
                None,
                Duration::from_secs(60),
            )
            .unwrap();
            assert_eq!(out.code(), Some(0));
            fs::remove_dir_all(&src).unwrap();
            zip
        };
        let target = d.0.join("Apps/MOMW Tools GUI.app");
        fake_app(&target, b"\xca\xfe\xba\xbeold");
        let work = || d.0.join(format!(".work-{}", new_id()));
        let bad = make_zip("Other.app", b"not a program");
        assert!(replace_app(&bad, &target, &work()).is_err());
        let good = make_zip("MOMW Tools GUI.app", b"\xca\xfe\xba\xbenew");
        replace_app(&good, &target, &work()).unwrap();
        assert!(fs::read(target.join("Contents/MacOS/momw-tools-gui")).unwrap().ends_with(b"new"));
        let link = target.join("Contents/Frameworks/X.framework/Versions/Current");
        assert!(fs::symlink_metadata(link).unwrap().file_type().is_symlink());
        assert!(old_file(&target).join("Contents/MacOS/momw-tools-gui").is_file());
        assert!(fs::read_dir(&d.0)
            .unwrap()
            .flatten()
            .all(|e| !e.file_name().to_string_lossy().starts_with(".work")));
    }

    #[test]
    fn plain_http_is_refused() {
        let body = b"\x7fELFnew".to_vec();
        let mut s = serve(Os::Linux, body.clone(), &sum(&body), body.len());
        s.https = true;
        assert!(check(&s, "0.10.1", Os::Linux).is_err());
    }

    /// The real releases. Downloads the newest one into a temporary folder.
    #[test]
    #[ignore]
    fn real_release() {
        let os = crate::pack::current_platform().unwrap().os;
        let s = Source::default();
        let r = check(&s, "0.0.1", os).unwrap().unwrap();
        println!("{r:#?}");
        let d = dir();
        let app = d.0.join("app");
        fs::write(&app, "old").unwrap();
        install(&s, &r.file.unwrap(), os, &app, &AtomicBool::new(false), &mut |_, _| {}).unwrap();
        println!("{} bytes, sha256 {}", fs::metadata(&app).unwrap().len(), sum(&fs::read(&app).unwrap()));
        assert_eq!(check(&s, &r.version, os).unwrap(), None);
    }
}
