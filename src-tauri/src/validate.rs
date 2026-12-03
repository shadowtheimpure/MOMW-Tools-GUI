//! Runs OpenMW-Validator on a mod list's settings. It only reads.
//!
//! It is told where to write its log, as it otherwise uses the user's Documents
//! folder, even when asked to print.
//! It looks for relative paths from where it is started, while OpenMW uses the
//! folder of `openmw.cfg`, so it is started there.

use std::fs;
use std::path::Path;
use std::time::Duration;

use serde::Serialize;

use crate::instance::Instance;
use crate::process::{capture, command};

const TIME: Duration = Duration::from_secs(10 * 60);

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Group {
    pub title: String,
    /// Worth knowing, but the game still works.
    pub minor: bool,
    pub items: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Found {
    pub files: u64,
    pub plugins: u64,
    pub groups: Vec<Group>,
}

pub fn run(inst: &Instance, tool: &Path) -> Result<Found, String> {
    if !tool.is_file() {
        return Err("OpenMW-Validator from the MOMW Tools Pack is needed. Add the Tools Pack first.".into());
    }
    let dir = inst.paths().config;
    let cfg = dir.join("openmw.cfg");
    if !cfg.is_file() {
        return Err("There are no settings to check yet. Run Configure first.".into());
    }
    let temp = inst.paths().state.join("tmp");
    fs::create_dir_all(&temp).map_err(|e| format!("Couldn't create {}: {e}.", temp.display()))?;
    let log = temp.join("validator.log");
    let _ = fs::remove_file(&log);
    let mut cmd = command(tool);
    cmd.current_dir(&dir).arg("--cfg").arg(&cfg).args(["--quiet", "--no-replace", "--out"]).arg(&log);
    let out = capture(cmd, TIME).map_err(|e| format!("OpenMW-Validator couldn't be started: {e}."))?;
    // It holds full paths, so it isn't kept.
    let text = fs::read(&log).map(|b| String::from_utf8_lossy(&b).into_owned());
    let _ = fs::remove_file(&log);
    if out.status.is_none() {
        return Err("OpenMW-Validator took too long and was stopped.".into());
    }
    let said = format!("{}\n{}", out.stdout, out.stderr);
    if out.code() != Some(0) {
        let last = said.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or_default();
        return Err(format!("OpenMW-Validator failed. It said: {last}"));
    }
    parse(&text.map_err(|e| format!("OpenMW-Validator left no results: {e}."))?)
}

fn title(heading: &str) -> (String, bool) {
    let (t, minor) = match heading {
        "Bad paths" => ("Folders that are missing or can't be used", false),
        "Bad content files" => ("Plugins that are missing", false),
        "Bad fallback archives" => ("Archives that are missing", false),
        "Bad groundcover files" => ("Grass plugins that are missing", false),
        "Duplicate content files" => ("Plugins that are listed twice", false),
        "Duplicate paths" => ("Folders that are listed twice", true),
        "Empty paths" => ("Folders with nothing for the game in them", true),
        "Fully replaced paths" => ("Folders whose files are all replaced by other mods", true),
        other => (other, false),
    };
    (t.to_string(), minor)
}

fn parse(text: &str) -> Result<Found, String> {
    let mut found = Found::default();
    let mut finished = false;
    for line in text.lines() {
        let line = without_time(line.trim());
        let count = |start: &str| line.strip_prefix(start).and_then(|n| n.trim().parse::<u64>().ok());
        if let Some(n) = count("Total data files found:") {
            found.files = n;
        } else if let Some(n) = count("Total content files found:") {
            found.plugins = n;
        } else if let Some(h) = line.strip_suffix(" were configured:") {
            let (title, minor) = title(h);
            found.groups.push(Group { title, minor, items: vec![] });
        } else if line.starts_with("Validation completed!") {
            finished = true;
        } else if line.is_empty() || line.starts_with('=') {
            // Nothing to read.
        } else if let Some(g) = found.groups.last_mut().filter(|_| !finished) {
            // Usually "line 8: name".
            let numbered = line.strip_prefix("line ").and_then(|l| l.split_once(": "));
            let item = match numbered {
                Some((n, item)) if n.chars().all(|c| c.is_ascii_digit()) => item,
                _ => line,
            };
            if !g.items.iter().any(|i| i == item) {
                g.items.push(item.to_string());
            }
        }
    }
    if !finished {
        return Err("OpenMW-Validator's answer couldn't be understood.".into());
    }
    found.groups.retain(|g| !g.items.is_empty());
    found.groups.sort_by_key(|g| g.minor);
    Ok(found)
}

/// Without `2026/12/02 14:24:46 `, if it is there.
fn without_time(line: &str) -> &str {
    let b = line.as_bytes();
    let has =
        b.len() >= 19 && b[4] == b'/' && b[7] == b'/' && b[10] == b' ' && b[13] == b':' && b[16] == b':';
    if has {
        line.get(19..).unwrap_or(line).trim_start()
    } else {
        line
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_answer() {
        let t = "Validation completed, log written to: C:\\x.log\n\n======== Validation summary:\n\nTotal data files found: 12\n\
                 Total content files found: 3\n\n======== Some problems were detected:\n\nEmpty paths were configured:\n2026/12/02 14:24:46 \n../empty\n\n\
                 Bad content files were configured:\n\n2026/12/02 14:24:46 line 8: A: b.esp\nline 9: A: b.esp\n\n\
                 New things were configured:\n\nline 1: x\n\nValidation completed!\n";
        let f = parse(t).unwrap();
        assert_eq!((f.files, f.plugins), (12, 3));
        let g: Vec<_> = f.groups.iter().map(|g| (g.title.as_str(), g.minor, g.items.join(","))).collect();
        assert_eq!(
            g,
            [
                ("Plugins that are missing", false, "A: b.esp".to_string()),
                ("New things", false, "x".to_string()),
                ("Folders with nothing for the game in them", true, "../empty".to_string()),
            ]
        );
        assert!(parse("Great Job! No problems detected.\nValidation completed!").unwrap().groups.is_empty());
        assert!(parse("Validation completed, log written to: x").is_err());
    }

    /// MOMW_TEST_PACK and MOMW_TEST_INSTANCE. Only reads the instance.
    #[test]
    #[ignore]
    fn real_validator() {
        use crate::domain::platform::ToolRole;
        use crate::instance::{new_id, InstanceStore};
        let var = |n: &str| std::path::PathBuf::from(std::env::var(n).unwrap());
        let t = std::env::temp_dir().join(format!("momw-val-{}", new_id()));
        let store = InstanceStore::load(t.join("app")).unwrap();
        let inst = store.open_portable(&var("MOMW_TEST_INSTANCE")).unwrap();
        let platform = crate::pack::current_platform().unwrap();
        let tool = inst.tool(&platform, &var("MOMW_TEST_PACK"), ToolRole::Validator);
        println!("{:#?}", run(&inst, &tool));
        std::fs::remove_dir_all(t).unwrap();
    }
}
