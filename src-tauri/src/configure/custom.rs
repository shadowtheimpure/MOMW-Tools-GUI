//! MOMW Configurator's customizations: a `momw-customizations.toml` that it
//! applies on every Configure. Wraithguard writes one when the user exports a
//! load order. What it adds comes back even after the user removes a mod in
//! this app, so the app says that the file is used, and what in it points to
//! nothing.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::domain::openmw_cfg::entries;
use crate::instance::{write_atomic, Instance};

const NAME: &str = "momw-customizations.toml";
/// Files the configurator said it loaded, at the last Configure.
const SEEN: &str = "customizations-used.json";
/// What the configurator writes when it reads one.
const LOADING: &str = "Loading customizations from file: ";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomFile {
    pub path: PathBuf,
    /// It has changes for this list.
    pub applies: bool,
    /// Lines it adds or replaces, and lines it removes.
    pub adds: usize,
    pub removes: usize,
    /// What it adds that isn't there.
    pub problems: Vec<String>,
}

/// The customization files Configure uses for this list, checked against its
/// folders now.
pub fn check(inst: &Instance) -> Vec<CustomFile> {
    let p = inst.paths();
    // The app names the one next to a Standard list's settings. The
    // configurator may also find one next to its own settings.
    let mut files: BTreeSet<PathBuf> = [p.config.join(NAME), p.state.join(NAME)].into_iter().collect();
    files.extend(seen(inst));
    let dirs = data_dirs(inst);
    files.into_iter().filter(|f| f.is_file()).map(|f| check_file(&f, &inst.record.mod_list, &dirs)).collect()
}

/// Remember the files the configurator said it loaded.
pub fn note_log(inst: &Instance, log: &[String]) {
    let found: BTreeSet<String> = log
        .iter()
        .filter_map(|l| l.split_once(LOADING).map(|(_, f)| f.trim().trim_matches('"').to_string()))
        .filter(|f| !f.is_empty())
        .collect();
    let file = inst.paths().state.join(SEEN);
    if found.is_empty() {
        let _ = fs::remove_file(file);
    } else if let Ok(json) = serde_json::to_vec_pretty(&found) {
        let _ = write_atomic(&file, &json);
    }
}

fn seen(inst: &Instance) -> Vec<PathBuf> {
    let bytes = fs::read(inst.paths().state.join(SEEN)).unwrap_or_default();
    serde_json::from_slice::<Vec<PathBuf>>(&bytes).unwrap_or_default()
}

/// The folders the game loads from, as the settings name them now.
fn data_dirs(inst: &Instance) -> Vec<PathBuf> {
    let p = inst.paths();
    let mut out = vec![p.data_files.clone()];
    for dir in [&p.openmw, &p.config] {
        let text = fs::read_to_string(dir.join("openmw.cfg")).unwrap_or_default();
        out.extend(entries(&text).into_iter().filter(|(k, _)| k == "data").map(|(_, v)| dir.join(v)));
    }
    out
}

fn check_file(path: &Path, list: &str, dirs: &[PathBuf]) -> CustomFile {
    let mut out =
        CustomFile { path: path.to_path_buf(), applies: false, adds: 0, removes: 0, problems: vec![] };
    let text = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) => {
            out.problems.push(format!("It can't be read: {e}."));
            return out;
        }
    };
    let doc: toml::Table = match text.parse() {
        Ok(d) => d,
        Err(e) => {
            let why = e.message().to_string();
            out.problems.push(format!("It isn't valid TOML, so MOMW Configurator can't use it: {why}"));
            return out;
        }
    };
    let ours = doc
        .get("Customizations")
        .and_then(|c| c.as_array())
        .into_iter()
        .flatten()
        .filter_map(|c| c.as_table())
        .filter(|c| c.get("listName").and_then(|n| n.as_str()) == Some(list));
    let mut added: Vec<String> = vec![];
    for c in ours {
        out.applies = true;
        for key in ["removeData", "removeContent", "removeFallback", "removeGroundcover"] {
            out.removes += c.get(key).and_then(|v| v.as_array()).map_or(0, |a| a.len());
        }
        let each = |name: &str| {
            c.get(name).and_then(|v| v.as_array()).into_iter().flatten().filter_map(|t| t.as_table())
        };
        for t in each("insert") {
            added.extend(texts(t, "insert", "insertBlock"));
        }
        for t in each("replace") {
            added.extend(texts(t, "dest", "destBlock"));
        }
        for t in each("append") {
            added.extend(texts(t, "append", "appendBlock"));
        }
    }
    out.adds = added.len();
    for line in added {
        if let Some(problem) = missing(&line, dirs) {
            out.problems.push(problem);
        }
    }
    out
}

/// One line, or each line of a block.
fn texts(t: &toml::Table, one: &str, block: &str) -> Vec<String> {
    let one = t.get(one).and_then(|v| v.as_str()).map(|s| vec![s.to_string()]).unwrap_or_default();
    let block = t.get(block).and_then(|v| v.as_str()).unwrap_or_default();
    let lines = block.lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from);
    one.into_iter().chain(lines).collect()
}

const PLUGINS: [&str; 6] = ["esp", "esm", "omwaddon", "omwgame", "omwscripts", "bsa"];

/// What is wrong with a line it adds: a folder or plugin that isn't there.
/// Lines for other settings are left alone.
fn missing(line: &str, dirs: &[PathBuf]) -> Option<String> {
    // Appended lines have their key; inserted ones don't.
    let (key, value) = match line.split_once('=') {
        Some((k, v)) if !k.contains(['/', '\\']) => (Some(k.trim()), v.trim()),
        _ => (None, line.trim()),
    };
    if key.is_some_and(|k| !["data", "content", "groundcover", "fallback-archive"].contains(&k)) {
        return None;
    }
    let value = expand(value.trim_matches('"'));
    let ext = Path::new(&value).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let is_plugin = PLUGINS.contains(&ext.as_str()) && !value.contains(['/', '\\']);
    if is_plugin {
        let found = dirs.iter().any(|d| has_file(d, &value));
        return (!found).then(|| format!("It loads {value}, which isn't in any of the list's folders."));
    }
    let path = Path::new(&value);
    // Parts of names, as removals use, can't be checked.
    if !path.is_absolute() {
        return None;
    }
    (!path.is_dir()).then(|| format!("It adds the folder {value}, which doesn't exist."))
}

/// OpenMW finds plugins whatever their case.
fn has_file(dir: &Path, name: &str) -> bool {
    dir.join(name).is_file()
        || fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case(name))
}

/// `$HOME`, `${HOME}` and `%USERPROFILE%`, as the configurator expands them.
fn expand(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find(['$', '%']) {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        let (name, used) = if let Some(t) = tail.strip_prefix("${") {
            t.find('}').map_or(("", 0), |e| (&t[..e], e + 3))
        } else if let Some(t) = tail.strip_prefix('%') {
            t.find('%').map_or(("", 0), |e| (&t[..e], e + 2))
        } else {
            let t = &tail[1..];
            let e = t.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).unwrap_or(t.len());
            (&t[..e], e + 1)
        };
        match std::env::var(name) {
            Ok(v) if !name.is_empty() => {
                out.push_str(&v);
                rest = &tail[used..];
            }
            _ => {
                out.push_str(&tail[..1]);
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_what_points_to_nothing() {
        let t = std::env::temp_dir().join(format!("momw-custom-{}", crate::instance::new_id()));
        let data = t.join("data");
        fs::create_dir_all(data.join("Here")).unwrap();
        fs::write(data.join("Here.ESP"), "x").unwrap();
        let file = t.join(NAME);
        let here = data.join("Here").to_string_lossy().replace('\\', "\\\\");
        let gone = t.join("Gone Mod").to_string_lossy().replace('\\', "\\\\");
        fs::write(
            &file,
            format!(
                r#"
[[Customizations]]
listName = "expanded-vanilla"
removeContent = ["Adventurer's backpack no-choice.esp"]

[[Customizations.insert]]
insert = "{here}"
after = "x"

[[Customizations.insert]]
insert = "{gone}"
after = "x"

[[Customizations.insert]]
insert = "here.esp"
before = "x"

[[Customizations.replace]]
source = "y"
dest = "Mid Mushroom Overhaul.ESP"

[[Customizations.append]]
appendBlock = """
groundcover=Rem_BC.esp
resources=/nowhere
"""

[[Customizations]]
listName = "other-list"
removeContent = ["a", "b"]
"#
            ),
        )
        .unwrap();
        let got = check_file(&file, "expanded-vanilla", std::slice::from_ref(&data));
        assert!(got.applies);
        assert_eq!((got.adds, got.removes), (6, 1));
        assert_eq!(
            got.problems,
            [
                format!("It adds the folder {}, which doesn't exist.", t.join("Gone Mod").display()),
                "It loads Mid Mushroom Overhaul.ESP, which isn't in any of the list's folders.".to_string(),
                "It loads Rem_BC.esp, which isn't in any of the list's folders.".to_string(),
            ]
        );
        let other = check_file(&file, "i-heart-vanilla", &[data]);
        assert!(!other.applies && other.problems.is_empty());

        fs::write(&file, "[[Customizations]\n").unwrap();
        assert!(check_file(&file, "x", &[]).problems[0].contains("isn't valid TOML"));
        let _ = fs::remove_dir_all(&t);
    }

    #[test]
    fn expands_like_the_configurator() {
        let home = std::env::var("PATH").unwrap();
        assert_eq!(expand("$PATH/x"), format!("{home}/x"));
        assert_eq!(expand("${PATH}x"), format!("{home}x"));
        assert_eq!(expand("%PATH%\\x"), format!("{home}\\x"));
        assert_eq!(expand("100% $"), "100% $");
        assert_eq!(expand("$NOT_SET_ANYWHERE_X/a"), "$NOT_SET_ANYWHERE_X/a");
    }

    #[test]
    fn remembers_the_files_it_was_told() {
        let t = std::env::temp_dir().join(format!("momw-custom-{}", crate::instance::new_id()));
        let store = crate::instance::InstanceStore::load(t.join("app")).unwrap();
        let i = store.create_portable(&t.join("pb"), "T", "starter").unwrap();
        fs::create_dir_all(i.paths().state).unwrap();
        let mine = t.join("elsewhere").join(NAME);
        fs::create_dir_all(mine.parent().unwrap()).unwrap();
        fs::write(&mine, "[[Customizations]]\nlistName = \"starter\"\nremoveData = [\"x\"]\n").unwrap();
        note_log(&i, &["Applying customizations".into(), format!("{LOADING}{}", mine.display())]);
        let got = check(&i);
        assert_eq!(got.len(), 1);
        assert_eq!((got[0].path.clone(), got[0].applies, got[0].removes), (mine, true, 1));
        note_log(&i, &[]);
        assert!(check(&i).is_empty());
        let _ = fs::remove_dir_all(&t);
    }
}
