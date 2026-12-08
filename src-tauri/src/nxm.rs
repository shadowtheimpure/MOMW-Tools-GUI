//! Nexus download links (`nxm://`), for Free accounts (docs/PLAN.md §4.3).
//!
//! While an install runs, the system opens these links with this program, which
//! passes each one to umo and exits. On macOS the running app gets them
//! instead (see `nxm_mac`). The earlier setting is saved to a file
//! before anything changes, and is put back afterwards.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::time::Duration;

/// Where a running umo listens.
pub const UMO: SocketAddr = SocketAddr::new(std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST), 6666);
pub const FLAG: &str = "--forward-nxm";

/// If this program was started to pass on a link, do that and return true.
pub fn handle_args() -> bool {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() != Some(FLAG) {
        return false;
    }
    if let Some(link) = args.next() {
        let _ = forward(&link, UMO);
    }
    true
}

/// Returns whether umo was waiting for this link.
pub fn forward(link: &str, to: SocketAddr) -> std::io::Result<bool> {
    let ok = link.starts_with("nxm://") && link.len() < 2000 && link.bytes().all(|b| b.is_ascii_graphic());
    if !ok {
        return Ok(false);
    }
    let mut s = TcpStream::connect_timeout(&to, Duration::from_secs(5))?;
    s.set_read_timeout(Some(Duration::from_secs(10)))?;
    s.write_all(link.as_bytes())?;
    let mut buf = [0u8; 16];
    let n = s.read(&mut buf)?;
    Ok(buf[..n].starts_with(b"OK"))
}

#[cfg(windows)]
mod imp {
    use std::fs;
    use std::io::ErrorKind;
    use std::path::Path;

    use serde::{Deserialize, Serialize};
    use winreg::enums::{RegType, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE};
    use winreg::{RegKey, RegValue};

    use crate::instance::write_atomic;

    const PARTS: [&str; 4] = ["", r"\shell", r"\shell\open", r"\shell\open\command"];
    /// (part, value name) of everything that gets changed.
    const VALUES: [(usize, &str); 3] = [(0, ""), (0, "URL Protocol"), (3, "")];

    #[derive(Serialize, Deserialize)]
    struct Saved {
        bytes: Vec<u8>,
        expand: bool,
    }

    #[derive(Serialize, Deserialize)]
    struct Backup {
        ours: String,
        existed: [bool; 4],
        values: [Option<Saved>; 3],
    }

    fn open(path: &str) -> Result<Option<RegKey>, String> {
        match RegKey::predef(HKEY_CURRENT_USER).open_subkey(path) {
            Ok(k) => Ok(Some(k)),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!("Couldn't read the Nexus link setting: {e}")),
        }
    }

    /// `base` is the key under HKEY_CURRENT_USER, so tests can use their own.
    pub fn borrow(base: &str, backup: &Path, command: &str) -> Result<(), String> {
        if backup.exists() {
            return Err("An earlier Nexus link setting hasn't been put back yet. Restart the app.".into());
        }
        let mut b = Backup { ours: command.into(), existed: [false; 4], values: [None, None, None] };
        for (i, part) in PARTS.iter().enumerate() {
            b.existed[i] = open(&format!("{base}{part}"))?.is_some();
        }
        for (i, (part, name)) in VALUES.iter().enumerate() {
            let Some(k) = open(&format!("{base}{}", PARTS[*part]))? else { continue };
            b.values[i] = match k.get_raw_value(name) {
                Ok(v) if v.vtype == RegType::REG_SZ => Some(Saved { bytes: v.bytes.to_vec(), expand: false }),
                Ok(v) if v.vtype == RegType::REG_EXPAND_SZ => {
                    Some(Saved { bytes: v.bytes.to_vec(), expand: true })
                }
                Ok(_) => {
                    return Err(
                        "The Nexus link setting on this computer is unusual, so it wasn't changed.".into()
                    )
                }
                Err(e) if e.kind() == ErrorKind::NotFound => None,
                Err(e) => return Err(format!("Couldn't read the Nexus link setting: {e}")),
            };
        }
        // Saved before anything changes.
        let json = serde_json::to_vec_pretty(&b).map_err(|e| e.to_string())?;
        write_atomic(backup, &json)?;
        let claim = || -> std::io::Result<()> {
            let hkcu = RegKey::predef(HKEY_CURRENT_USER);
            let (root, _) = hkcu.create_subkey(base)?;
            root.set_value("", &"URL:nxm Protocol")?;
            root.set_value("URL Protocol", &"")?;
            hkcu.create_subkey(format!("{base}{}", PARTS[3]))?.0.set_value("", &command)
        };
        claim().map_err(|e| {
            let _ = put_back(base, &b);
            let _ = fs::remove_file(backup);
            format!("Couldn't change which program opens Nexus links: {e}")
        })
    }

    fn put_back(base: &str, b: &Backup) -> std::io::Result<()> {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        for (i, (part, name)) in VALUES.iter().enumerate() {
            let k = match hkcu.open_subkey_with_flags(format!("{base}{}", PARTS[*part]), KEY_READ | KEY_WRITE)
            {
                Ok(k) => k,
                Err(e) if e.kind() == ErrorKind::NotFound => continue,
                Err(e) => return Err(e),
            };
            match &b.values[i] {
                Some(s) => {
                    let vtype = if s.expand { RegType::REG_EXPAND_SZ } else { RegType::REG_SZ };
                    k.set_raw_value(name, &RegValue { bytes: s.bytes.clone().into(), vtype })?;
                }
                None => match k.delete_value(name) {
                    Err(e) if e.kind() != ErrorKind::NotFound => return Err(e),
                    _ => {}
                },
            }
        }
        // Remove only what wasn't there before; fails harmlessly if not empty.
        for i in (0..4).rev().filter(|i| !b.existed[*i]) {
            let _ = hkcu.delete_subkey(format!("{base}{}", PARTS[i]));
        }
        Ok(())
    }

    pub fn restore(base: &str, backup: &Path) -> Result<(), String> {
        let bytes = match fs::read(backup) {
            Ok(b) => b,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(format!("Couldn't read {}: {e}", backup.display())),
        };
        let b: Backup = serde_json::from_slice(&bytes).map_err(|_| {
            format!("{} is damaged, so the Nexus link setting wasn't put back.", backup.display())
        })?;
        let now: Option<String> = open(&format!("{base}{}", PARTS[3]))?.and_then(|k| k.get_value("").ok());
        // If another program has taken over since, or a change was cut short,
        // leave its command alone.
        if now.as_deref().is_none_or(|n| n == b.ours) {
            put_back(base, &b).map_err(|e| format!("Couldn't put back the Nexus link setting: {e}"))?;
        }
        fs::remove_file(backup).map_err(|e| format!("Couldn't remove {}: {e}", backup.display()))
    }

    /// Windows' own "default app" choice, which can't be changed here.
    pub fn user_choice() -> bool {
        let p = r"Software\Microsoft\Windows\Shell\Associations\UrlAssociations\nxm\UserChoice";
        RegKey::predef(HKEY_CURRENT_USER).open_subkey(p).is_ok()
    }
}

#[cfg(windows)]
const BASE: &str = r"Software\Classes\nxm";
const FILE: &str = "nxm-backup.json";

/// Nexus links go to this program until it is dropped.
pub struct Borrowed(std::path::PathBuf);

impl Drop for Borrowed {
    fn drop(&mut self) {
        let _ = restore(&self.0);
    }
}

#[cfg(windows)]
pub fn borrow(data_dir: &Path) -> Result<Borrowed, String> {
    if imp::user_choice() {
        return Err("Windows has a fixed program for Nexus links, so this app can't receive them. Remove the NXM choice in Windows Settings > Apps > Default apps, or use a Premium account.".into());
    }
    let exe = std::env::current_exe().map_err(|e| format!("Couldn't find this program: {e}"))?;
    imp::borrow(BASE, &data_dir.join(FILE), &format!("\"{}\" {FLAG} \"%1\"", exe.display()))?;
    Ok(Borrowed(data_dir.to_path_buf()))
}

#[cfg(target_os = "linux")]
pub fn borrow(data_dir: &Path) -> Result<Borrowed, String> {
    // An AppImage runs from a temporary folder; this names the file itself.
    let exe = match std::env::var_os("APPIMAGE") {
        Some(p) => p.into(),
        None => std::env::current_exe().map_err(|e| format!("Couldn't find this program: {e}"))?,
    };
    let exe = exe.to_str().ok_or("This app's folder has a name that Nexus links can't use. Move the app.")?;
    let places = crate::nxm_linux::Places::real().ok_or(NO_HOME)?;
    crate::nxm_linux::borrow(&places, &data_dir.join(FILE), exe, FLAG)?;
    crate::nxm_linux::tell_desktop();
    Ok(Borrowed(data_dir.to_path_buf()))
}

#[cfg(target_os = "linux")]
const NO_HOME: &str = "Your home folder couldn't be found.";

#[cfg(target_os = "macos")]
pub fn borrow(data_dir: &Path) -> Result<Borrowed, String> {
    crate::nxm_mac::borrow(&crate::nxm_mac::LaunchServices, &data_dir.join(FILE))?;
    Ok(Borrowed(data_dir.to_path_buf()))
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
pub fn borrow(_: &Path) -> Result<Borrowed, String> {
    Err("Free Nexus accounts aren't supported on this system yet. Premium accounts are.".into())
}

/// Put back a setting that an earlier run left changed.
#[cfg(windows)]
pub fn restore(data_dir: &Path) -> Result<(), String> {
    imp::restore(BASE, &data_dir.join(FILE))
}

#[cfg(target_os = "linux")]
pub fn restore(data_dir: &Path) -> Result<(), String> {
    let file = data_dir.join(FILE);
    if !file.exists() {
        return Ok(());
    }
    crate::nxm_linux::restore(&crate::nxm_linux::Places::real().ok_or(NO_HOME)?, &file)?;
    crate::nxm_linux::tell_desktop();
    Ok(())
}

#[cfg(target_os = "macos")]
pub fn restore(data_dir: &Path) -> Result<(), String> {
    crate::nxm_mac::restore(&crate::nxm_mac::LaunchServices, &data_dir.join(FILE))
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
pub fn restore(_: &Path) -> Result<(), String> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn forwards_only_real_links() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        for bad in ["http://x", "nxm://a b", "nxm://a\r\nb", ""] {
            assert!(!forward(bad, addr).unwrap());
        }
        let t = std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let mut buf = [0u8; 100];
            let n = s.read(&mut buf).unwrap();
            s.write_all(b"OK").unwrap();
            String::from_utf8_lossy(&buf[..n]).into_owned()
        });
        let link = "nxm://morrowind/mods/1/files/2?key=a&expires=3&user_id=4";
        assert!(forward(link, addr).unwrap());
        assert_eq!(t.join().unwrap(), link);
    }

    /// Uses a registry key of its own, never the real one.
    #[cfg(windows)]
    #[test]
    fn puts_back_exactly_what_was_there() {
        use winreg::enums::{RegType, HKEY_CURRENT_USER};
        use winreg::{RegKey, RegValue};
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let id = crate::instance::new_id();
        let top = format!(r"Software\momw-gui-test-{id}");
        let base = format!(r"{top}\nxm");
        let dir = std::env::temp_dir().join(format!("momw-nxm-{id}"));
        let file = dir.join("b.json");
        hkcu.create_subkey(&top).unwrap();
        let command = || -> Option<String> {
            hkcu.open_subkey(format!(r"{base}\shell\open\command")).ok().and_then(|k| k.get_value("").ok())
        };

        // Nothing there before: nothing there after.
        imp::borrow(&base, &file, "ours").unwrap();
        assert_eq!(command().as_deref(), Some("ours"));
        assert!(imp::borrow(&base, &file, "ours").is_err(), "a second borrow would lose the backup");
        imp::restore(&base, &file).unwrap();
        assert!(hkcu.open_subkey(&base).is_err() && !file.exists());
        imp::restore(&base, &file).unwrap();

        // Another program's setting, of the "expand" kind, with extra keys.
        let (k, _) = hkcu.create_subkey(format!(r"{base}\shell\open\command")).unwrap();
        let bytes: Vec<u8> =
            "\"%X%\\other.exe\" \"%1\"\0".encode_utf16().flat_map(u16::to_le_bytes).collect();
        k.set_raw_value("", &RegValue { bytes: bytes.clone().into(), vtype: RegType::REG_EXPAND_SZ })
            .unwrap();
        let (root, _) = hkcu.create_subkey(&base).unwrap();
        root.set_value("", &"Theirs").unwrap();
        hkcu.create_subkey(format!(r"{base}\DefaultIcon")).unwrap().0.set_value("", &"icon").unwrap();
        imp::borrow(&base, &file, "ours").unwrap();
        imp::restore(&base, &file).unwrap();
        let v = hkcu.open_subkey(format!(r"{base}\shell\open\command")).unwrap().get_raw_value("").unwrap();
        assert_eq!((v.bytes.to_vec(), v.vtype), (bytes, RegType::REG_EXPAND_SZ));
        assert_eq!(root.get_value::<String, _>("").unwrap(), "Theirs");
        assert!(root.get_raw_value("URL Protocol").is_err());
        assert!(hkcu.open_subkey(format!(r"{base}\DefaultIcon")).is_ok());

        // Taken over by another program meanwhile: left alone.
        imp::borrow(&base, &file, "ours").unwrap();
        k.set_value("", &"newer").unwrap();
        imp::restore(&base, &file).unwrap();
        assert_eq!(command().as_deref(), Some("newer"));
        assert!(!file.exists());

        hkcu.delete_subkey_all(&top).unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Borrows the real setting. Use a HOME of its own, and set APPIMAGE to
    /// the built program and MOMW_TEST_OPEN to a program that opens links.
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore]
    fn real_link() {
        use std::process::Command;
        let dir = std::env::temp_dir().join(format!("momw-link-{}", crate::instance::new_id()));
        let ask = || {
            let o = Command::new("xdg-mime").args(["query", "default", "x-scheme-handler/nxm"]).output();
            String::from_utf8_lossy(&o.unwrap().stdout).trim().to_string()
        };
        let before = ask();
        let l = TcpListener::bind(UMO).unwrap();
        let held = borrow(&dir).unwrap();
        println!("before {before:?}, during {:?}", ask());
        let link = "nxm://morrowind/mods/1/files/2?key=FAKE&expires=3&user_id=4";
        let mut open = Command::new("sh");
        open.args(["-c", &std::env::var("MOMW_TEST_OPEN").unwrap(), "sh", link]).spawn().unwrap();
        let (mut s, _) = l.accept().unwrap();
        let mut buf = [0u8; 200];
        let n = s.read(&mut buf).unwrap();
        s.write_all(b"OK").unwrap();
        assert_eq!(String::from_utf8_lossy(&buf[..n]), link);
        drop(held);
        assert_eq!(ask(), before);
        let _ = std::fs::remove_dir_all(dir);
    }
}
