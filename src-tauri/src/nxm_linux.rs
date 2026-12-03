//! Which program opens Nexus links on Linux.
//!
//! Works on any desktop: the choice is a line in `mimeapps.list`, as the
//! freedesktop.org standard says. Nothing but that line is changed, and it is
//! saved to a file before anything changes.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::instance::write_atomic;

const ENTRY: &str = "momw-tools-gui-nxm.desktop";
const SECTION: &str = "[Default Applications]";
const KEY: &str = "x-scheme-handler/nxm";

/// Where the settings are, so tests can use their own folders.
pub struct Places {
    /// XDG_CONFIG_HOME
    pub config: PathBuf,
    /// XDG_DATA_HOME
    pub data: PathBuf,
    /// XDG_CURRENT_DESKTOP, such as "ubuntu:GNOME"
    pub desktop: String,
}

impl Places {
    pub fn real() -> Option<Places> {
        let home = std::env::var_os("HOME").map(PathBuf::from).filter(|h| h.is_absolute());
        // The standard says to ignore paths that aren't full ones.
        let dir = |name: &str, rest: &str| {
            let set = std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute());
            set.or_else(|| home.as_ref().map(|h| h.join(rest)))
        };
        Some(Places {
            config: dir("XDG_CONFIG_HOME", ".config")?,
            data: dir("XDG_DATA_HOME", ".local/share")?,
            desktop: std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default(),
        })
    }

    fn entry(&self) -> PathBuf {
        self.data.join("applications").join(ENTRY)
    }

    /// The list that decides: a desktop's own one counts before the shared one.
    fn list(&self) -> Result<PathBuf, String> {
        for d in self.desktop.split(':').filter(|d| !d.is_empty() && !d.contains('/')) {
            let file = self.config.join(format!("{}-mimeapps.list", d.to_ascii_lowercase()));
            if read(&file)?.is_some_and(|t| value(&t).is_some()) {
                return Ok(file);
            }
        }
        Ok(self.config.join("mimeapps.list"))
    }
}

#[derive(Serialize, Deserialize)]
struct Backup {
    list: PathBuf,
    /// All of the list before and after the change.
    before: Option<String>,
    after: String,
}

fn read(file: &Path) -> Result<Option<String>, String> {
    match fs::read_to_string(file) {
        Ok(t) => Ok(Some(t)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("Couldn't read {}: {e}", file.display())),
    }
}

/// Keeps a link to the file a link, and its permissions as they are.
fn save(file: &Path, text: &str) -> Result<(), String> {
    let real = file.canonicalize().unwrap_or_else(|_| file.to_path_buf());
    let mode = fs::metadata(&real).map(|m| m.permissions()).ok();
    if mode.as_ref().is_some_and(|m| m.readonly()) {
        return Err(format!("{} can't be changed, so this app can't receive Nexus links.", real.display()));
    }
    write_atomic(&real, text.as_bytes())?;
    if let Some(m) = mode {
        let _ = fs::set_permissions(&real, m);
    }
    Ok(())
}

/// Line number and value of the choice.
fn find(text: &str) -> Option<(usize, &str)> {
    let mut inside = false;
    for (i, line) in text.lines().enumerate() {
        let l = line.trim();
        if l.starts_with('[') {
            inside = l == SECTION;
        } else if let (true, Some((k, v))) = (inside, l.split_once('=')) {
            if k.trim() == KEY {
                return Some((i, v.trim()));
            }
        }
    }
    None
}

fn value(text: &str) -> Option<&str> {
    find(text).map(|f| f.1)
}

/// The same text with another choice, or none.
fn with_value(text: &str, new: Option<&str>) -> String {
    let line = new.map(|v| format!("{KEY}={v}\n"));
    let mut lines: Vec<String> = text.split_inclusive('\n').map(String::from).collect();
    match (find(text), line) {
        (Some((i, _)), Some(l)) => lines[i] = l,
        (Some((i, _)), None) => {
            lines.remove(i);
        }
        (None, Some(l)) => {
            if let Some(last) = lines.last_mut().filter(|l| !l.ends_with('\n')) {
                last.push('\n');
            }
            match lines.iter().position(|l| l.trim() == SECTION) {
                Some(i) => lines.insert(i + 1, l),
                None => lines.push(format!("{SECTION}\n{l}")),
            }
        }
        (None, None) => {}
    }
    lines.concat()
}

fn is_ours(v: &str) -> bool {
    v.split(';').next() == Some(ENTRY)
}

/// Not every desktop understands quotes, so a path that needs them is reached
/// through a link with a simple name instead.
fn program_text(program: &str, backup: &Path) -> Result<String, String> {
    let plain = |p: &str| p.chars().all(|c| c.is_alphanumeric() || "/._-+@:,".contains(c));
    if plain(program) {
        return Ok(program.into());
    }
    let link = link(backup);
    match link.to_str().filter(|l| plain(l)) {
        Some(l) => {
            make_link(program, &link).map_err(|e| format!("Couldn't create {l}: {e}"))?;
            Ok(l.into())
        }
        None => Ok(quoted(program)),
    }
}

fn link(backup: &Path) -> PathBuf {
    backup.with_file_name("nxm-open")
}

fn remove_link(backup: &Path) {
    let l = link(backup);
    if fs::symlink_metadata(&l).is_ok_and(|m| m.file_type().is_symlink()) {
        let _ = fs::remove_file(l);
    }
}

#[cfg(unix)]
fn make_link(program: &str, link: &Path) -> std::io::Result<()> {
    let _ = fs::remove_file(link);
    std::os::unix::fs::symlink(program, link)
}

#[cfg(not(unix))]
fn make_link(_: &str, _: &Path) -> std::io::Result<()> {
    Err(ErrorKind::Unsupported.into())
}

/// A path as the standard for these files wants it.
fn quoted(path: &str) -> String {
    let mut out = String::from("\"");
    for c in path.chars() {
        match c {
            '\\' => out.push_str(r"\\\\"),
            '"' | '`' | '$' => {
                out.push_str(r"\\");
                out.push(c);
            }
            '%' => out.push_str("%%"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

pub fn borrow(p: &Places, backup: &Path, program: &str, flag: &str) -> Result<(), String> {
    if backup.exists() {
        return Err("An earlier Nexus link setting hasn't been put back yet. Restart the app.".into());
    }
    if program.contains(['\n', '\r', '=']) {
        return Err("This app's folder has a name that Nexus links can't use. Move the app.".into());
    }
    let list = p.list()?;
    let before = read(&list)?;
    let after = with_value(before.as_deref().unwrap_or(""), Some(&format!("{ENTRY};")));
    let b = Backup { list, before, after };
    // Saved before anything changes.
    write_atomic(backup, &serde_json::to_vec_pretty(&b).map_err(|e| e.to_string())?)?;
    let program = match program_text(program, backup) {
        Ok(p) => p,
        Err(e) => {
            let _ = restore(p, backup);
            return Err(e);
        }
    };
    let entry = format!(
        "[Desktop Entry]\nType=Application\nName=MOMW Tools GUI (Nexus links)\nExec={} {flag} %u\n\
         NoDisplay=true\nTerminal=false\nMimeType={KEY};\n",
        program
    );
    let done = write_atomic(&p.entry(), entry.as_bytes()).and_then(|()| save(&b.list, &b.after));
    if let Err(e) = done {
        let _ = restore(p, backup);
        return Err(format!("Couldn't change which program opens Nexus links. {e}"));
    }
    Ok(())
}

pub fn restore(p: &Places, backup: &Path) -> Result<(), String> {
    let Some(text) = read(backup)? else { return Ok(()) };
    let b: Backup = serde_json::from_str(&text).map_err(|_| {
        format!("{} is damaged, so the Nexus link setting wasn't put back.", backup.display())
    })?;
    match read(&b.list)? {
        Some(now) if now == b.after => match &b.before {
            Some(t) => save(&b.list, t)?,
            None => {
                fs::remove_file(&b.list).map_err(|e| format!("Couldn't remove {}: {e}", b.list.display()))?
            }
        },
        // Something else in it has changed since: only our line goes back.
        Some(now) if value(&now).is_some_and(is_ours) => {
            save(&b.list, &with_value(&now, b.before.as_deref().and_then(value)))?
        }
        // Another program has taken over, or nothing was changed yet.
        _ => {}
    }
    match fs::remove_file(p.entry()) {
        Err(e) if e.kind() != ErrorKind::NotFound => {
            return Err(format!("Couldn't remove {}: {e}", p.entry().display()))
        }
        _ => {}
    }
    remove_link(backup);
    fs::remove_file(backup).map_err(|e| format!("Couldn't remove {}: {e}", backup.display()))
}

/// KDE keeps its own copy of these settings. Harmless if it isn't there.
pub fn tell_desktop() {
    for program in ["kbuildsycoca6", "kbuildsycoca5"] {
        let t = std::time::Duration::from_secs(10);
        if crate::process::run_captured(Path::new(program), &[], None, t).is_ok() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OURS: &str = "momw-tools-gui-nxm.desktop;";

    struct T(PathBuf);
    impl Drop for T {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn setup(desktop: &str) -> (T, Places, PathBuf) {
        let t = std::env::temp_dir().join(format!("momw-nxml-{}", crate::instance::new_id()));
        fs::create_dir_all(t.join("config")).unwrap();
        let p = Places { config: t.join("config"), data: t.join("data"), desktop: desktop.into() };
        let backup = t.join("backup.json");
        (T(t), p, backup)
    }

    #[test]
    fn puts_back_exactly_what_was_there() {
        for before in [
            None,
            Some(""),
            Some("[Added Associations]\na=b;\n"),
            Some("[Default Applications]\ntext/html=f.desktop"),
            Some("# mine\n[Default Applications]\n x-scheme-handler/nxm = other.desktop;\nb=c\n\n[Removed Associations]\nx-scheme-handler/nxm=z;\n"),
            Some("[Default Applications]\r\nx-scheme-handler/nxm=other.desktop\r\n"),
        ] {
            let (_t, p, backup) = setup("");
            let list = p.config.join("mimeapps.list");
            if let Some(b) = before {
                fs::write(&list, b).unwrap();
            }
            restore(&p, &backup).unwrap();
            borrow(&p, &backup, "/opt/momw", "--forward-nxm").unwrap();
            let now = fs::read_to_string(&list).unwrap();
            assert_eq!(value(&now), Some(OURS), "{now}");
            assert_eq!(now.matches(ENTRY).count(), 1);
            let entry = fs::read_to_string(p.entry()).unwrap();
            assert!(entry.contains("Exec=/opt/momw --forward-nxm %u\n"), "{entry}");
            assert!(borrow(&p, &backup, "/x", "-").is_err(), "a second borrow would lose the backup");
            restore(&p, &backup).unwrap();
            assert_eq!(fs::read_to_string(&list).ok().as_deref(), before);
            assert!(!p.entry().exists() && !backup.exists());
        }
    }

    #[test]
    fn keeps_what_others_changed_meanwhile() {
        let (_t, p, backup) = setup("");
        let list = p.config.join("mimeapps.list");
        let old = "[Default Applications]\nx-scheme-handler/nxm=other.desktop\n";
        fs::write(&list, old).unwrap();
        borrow(&p, &backup, "/x", "-").unwrap();
        let more = fs::read_to_string(&list).unwrap() + "text/html=f.desktop\n";
        fs::write(&list, more).unwrap();
        restore(&p, &backup).unwrap();
        assert_eq!(fs::read_to_string(&list).unwrap(), format!("{old}text/html=f.desktop\n"));

        // Taken over by another program: left alone.
        borrow(&p, &backup, "/x", "-").unwrap();
        fs::write(&list, "[Default Applications]\nx-scheme-handler/nxm=newer.desktop\n").unwrap();
        restore(&p, &backup).unwrap();
        assert!(fs::read_to_string(&list).unwrap().contains("newer.desktop"));
        assert!(!backup.exists() && !p.entry().exists());

        // A crash between the backup and the change.
        borrow(&p, &backup, "/x", "-").unwrap();
        fs::write(&list, old).unwrap();
        fs::remove_file(p.entry()).unwrap();
        restore(&p, &backup).unwrap();
        assert_eq!(fs::read_to_string(&list).unwrap(), old);
    }

    #[test]
    fn a_desktops_own_list_counts_first() {
        let (_t, p, backup) = setup("ubuntu:GNOME");
        let own = p.config.join("gnome-mimeapps.list");
        fs::write(&own, "[Default Applications]\nx-scheme-handler/nxm=other.desktop\n").unwrap();
        borrow(&p, &backup, "/x", "-").unwrap();
        assert_eq!(value(&fs::read_to_string(&own).unwrap()), Some(OURS));
        assert!(!p.config.join("mimeapps.list").exists());
        restore(&p, &backup).unwrap();
        assert_eq!(value(&fs::read_to_string(&own).unwrap()), Some("other.desktop"));
    }

    #[test]
    fn quotes_odd_paths() {
        assert_eq!(quoted(r#"/a b/50%/$x"`\"#), r#""/a b/50%%/\\$x\\"\\`\\\\""#);
    }

    #[cfg(unix)]
    #[test]
    fn an_odd_folder_gets_a_simple_link() {
        let (_t, p, backup) = setup("");
        borrow(&p, &backup, "/my app 50%/x", "-").unwrap();
        let entry = fs::read_to_string(p.entry()).unwrap();
        let l = link(&backup);
        assert!(entry.contains(&format!("Exec={} - %u", l.display())), "{entry}");
        assert_eq!(fs::read_link(&l).unwrap(), Path::new("/my app 50%/x"));
        restore(&p, &backup).unwrap();
        assert!(fs::symlink_metadata(&l).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_link_stays_a_link_and_locked_files_are_left_alone() {
        use std::os::unix::fs::PermissionsExt;
        let (t, p, backup) = setup("");
        let list = p.config.join("mimeapps.list");
        let real = t.0.join("real.list");
        fs::write(&real, "[Default Applications]\n").unwrap();
        std::os::unix::fs::symlink(&real, &list).unwrap();
        borrow(&p, &backup, "/x", "-").unwrap();
        assert_eq!(value(&fs::read_to_string(&real).unwrap()), Some(OURS));
        restore(&p, &backup).unwrap();
        assert!(fs::symlink_metadata(&list).unwrap().file_type().is_symlink());
        fs::set_permissions(&real, fs::Permissions::from_mode(0o444)).unwrap();
        assert!(borrow(&p, &backup, "/x", "-").is_err());
        assert!(!backup.exists() && !p.entry().exists());
        assert_eq!(fs::read_to_string(&real).unwrap(), "[Default Applications]\n");
    }
}
