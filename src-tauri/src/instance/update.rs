//! Which version of a mod list is installed.
//!
//! Modding-OpenMW.com has one version number for all its lists, and umo saves
//! it in `version.txt`. umo leaves that file alone when there was nothing to
//! change, so the app also remembers the version the details came from.

use std::cmp::Ordering;
use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::{write_atomic, Instance, CONFIGURED_FILE};

const FILE: &str = "update.json";
/// There while mods are being changed, and until everything is installed.
const CHANGING_FILE: &str = "installing.json";

#[derive(Debug, Default, Serialize, Deserialize)]
struct Known {
    /// From the latest details, not installed yet.
    #[serde(default)]
    details: Option<String>,
    #[serde(default)]
    installed: Option<String>,
    /// Everything wanted was installed once. umo may not have said so itself,
    /// if mods are turned off.
    #[serde(default)]
    complete: bool,
}

fn file(inst: &Instance) -> PathBuf {
    inst.paths().state.join(FILE)
}

fn load(inst: &Instance) -> Known {
    fs::read(file(inst)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn save(inst: &Instance, known: &Known) -> Result<(), String> {
    write_atomic(&file(inst), &serde_json::to_vec_pretty(known).map_err(|e| e.to_string())?)
}

/// `None` if it isn't made of numbers, such as `9.4.2-1`.
fn numbers(v: &str) -> Option<Vec<u64>> {
    let mut all: Vec<u64> =
        v.trim().split(['.', '-']).map(|p| p.parse().ok()).collect::<Option<Vec<u64>>>()?;
    while all.last() == Some(&0) {
        all.pop();
    }
    Some(all)
}

fn compare(a: &str, b: &str) -> Option<Ordering> {
    Some(numbers(a)?.cmp(&numbers(b)?))
}

pub fn installed(inst: &Instance) -> Option<String> {
    let p = inst.paths();
    let text = fs::read_to_string(p.mods.join(&inst.record.mod_list).join("version.txt")).ok();
    let own = load(inst).installed;
    let Some(umo) = text.map(|t| t.trim().to_string()).filter(|t| !t.is_empty()) else { return own };
    match own {
        Some(own) if compare(&own, &umo) == Some(Ordering::Greater) => Some(own),
        _ => Some(umo),
    }
}

/// The version of the latest details, if they aren't installed yet.
pub fn details(inst: &Instance) -> Option<String> {
    load(inst).details
}

/// The version that was installed with this app. For older lists, what umo says.
pub fn base(inst: &Instance) -> Option<String> {
    load(inst).installed.or_else(|| installed(inst))
}

pub fn same(a: &str, b: &str) -> bool {
    a.trim() == b.trim() || compare(a, b) == Some(Ordering::Equal)
}

/// An install has begun to change mods and isn't complete.
pub fn is_changing(inst: &Instance) -> bool {
    inst.paths().state.join(CHANGING_FILE).exists()
}

pub fn is_complete(inst: &Instance) -> bool {
    let p = inst.paths();
    !is_changing(inst)
        && (p.mods.join(&inst.record.mod_list).join("version.txt").is_file() || load(inst).complete)
}

/// umo started to change mods. The settings may no longer fit them.
pub fn begin_changes(inst: &Instance) -> Result<(), String> {
    let state = inst.paths().state;
    write_atomic(&state.join(CHANGING_FILE), b"{}")?;
    not_configured(inst)
}

fn not_configured(inst: &Instance) -> Result<(), String> {
    match fs::remove_file(inst.paths().state.join(CONFIGURED_FILE)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
        _ => Ok(()),
    }
}

/// New details are ready; `version` is what the site had when they were asked for.
pub fn note_details(inst: &Instance, version: Option<String>) -> Result<(), String> {
    let known = Known { details: version, ..load(inst) };
    save(inst, &known)
}

/// Everything is installed.
pub fn note_installed(inst: &Instance) -> Result<(), String> {
    let mut known = load(inst);
    let before = installed(inst);
    if let Some(v) = known.details.take() {
        // The load order may have changed, even if no mod did.
        if before.is_some_and(|b| compare(&b, &v) != Some(Ordering::Equal)) {
            not_configured(inst)?;
        }
        known.installed = Some(v);
    }
    known.complete = true;
    save(inst, &known)?;
    if let Some(v) = &known.installed {
        crate::saved::installed(inst, v);
    }
    match fs::remove_file(inst.paths().state.join(CHANGING_FILE)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
        _ => Ok(()),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    Current,
    Available,
    /// The site no longer has this list.
    Gone,
    /// The versions can't be compared.
    Unknown,
}

pub fn status(inst: &Instance, installed: &str, latest: &str, on_site: bool) -> Status {
    if inst.record.beta || inst.record.dev {
        return Status::Unknown;
    }
    if !on_site {
        return Status::Gone;
    }
    match compare(latest, installed) {
        Some(Ordering::Greater) => Status::Available,
        Some(_) => Status::Current,
        None if latest.trim() == installed.trim() => Status::Current,
        None => Status::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instance::{new_id, InstanceStore, Next};

    #[test]
    fn compares_versions() {
        assert_eq!(compare("9.4.10", "9.4.2-1"), Some(Ordering::Greater));
        assert_eq!(compare("9.4.2-2", "9.4.2-1"), Some(Ordering::Greater));
        assert_eq!(compare("9.4.2", "9.4.2-1"), Some(Ordering::Less));
        assert_eq!(compare("9.5", "9.5.0"), Some(Ordering::Equal));
        assert_eq!(compare("abc", "9.5"), None);
    }

    #[test]
    fn follows_an_update() {
        let t = std::env::temp_dir().join(format!("momw-upd-{}", new_id()));
        let store = InstanceStore::load(t.join("app")).unwrap();
        let i = store.create_portable(&t.join("pb"), "T", "starter").unwrap();
        let next = || store.list()[0].next;
        assert_eq!(installed(&i), None);
        let txt = t.join("pb/mods/starter/version.txt");
        fs::create_dir_all(txt.parent().unwrap()).unwrap();
        fs::write(&txt, "9.4.2-1\n").unwrap();
        fs::write(t.join("pb/state").join(CONFIGURED_FILE), "{}").unwrap();
        assert_eq!((installed(&i).as_deref(), next()), (Some("9.4.2-1"), Next::Play));
        let is = |latest: &str, on| status(&i, &installed(&i).unwrap(), latest, on);
        assert_eq!(is("9.4.2-1", true), Status::Current);
        // A stale answer from the site is not an update.
        assert_eq!(is("9.4.1", true), Status::Current);
        assert_eq!(is("9.5", true), Status::Available);
        assert_eq!(is("9.5", false), Status::Gone);
        assert_eq!(is("new", true), Status::Unknown);

        // Details alone change nothing.
        note_details(&i, Some("9.5".into())).unwrap();
        assert_eq!((is("9.5", true), next()), (Status::Available, Next::Play));
        // Stopped part-way: Install again, although the old version.txt is there.
        begin_changes(&i).unwrap();
        assert_eq!((is("9.5", true), next()), (Status::Available, Next::Install));
        // Done, with version.txt left alone by umo.
        note_installed(&i).unwrap();
        assert_eq!((is("9.5", true), next()), (Status::Current, Next::Configure));
        // Installing again doesn't lose it.
        note_installed(&i).unwrap();
        assert_eq!(installed(&i).as_deref(), Some("9.5"));
        fs::remove_dir_all(t).unwrap();
    }
}
