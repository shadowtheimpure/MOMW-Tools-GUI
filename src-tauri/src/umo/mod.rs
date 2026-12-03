//! umo's settings (docs/PLAN.md §4.2).
//!
//! umo must never be started without a complete settings file: it would open
//! its own Nexus sign-in. So the only way to start it is `Umo::command`, which
//! writes that file first. The file holds a placeholder instead of the Nexus
//! key; the real key is passed only to the running program.
//!
//! The user's own umo settings are never read or changed.

#[cfg(test)]
mod tests;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use serde_json::Value;

use crate::domain::platform::{Os, Platform, ToolRole};
use crate::instance::{write_atomic, Instance};
use crate::nexus::key::ApiKey;
use crate::process;

const NO_KEY: &str = "not-stored-here";

#[derive(Debug, Clone)]
pub struct Umo {
    os: Os,
    exe: PathBuf,
    tes3cmd: PathBuf,
    /// Settings folder.
    dir: PathBuf,
    mods: PathBuf,
    downloads: PathBuf,
}

impl Umo {
    /// umo for an installed mod list. `pack_dir` is used if the instance has
    /// no Tools Pack of its own.
    pub fn for_instance(instance: &Instance, platform: &Platform, pack_dir: &Path) -> Umo {
        let p = instance.paths();
        Umo {
            os: platform.os,
            exe: instance.tool(platform, pack_dir, ToolRole::Umo),
            tes3cmd: instance.tool(platform, pack_dir, ToolRole::Tes3cmd),
            dir: p.state.join("umo"),
            mods: p.mods,
            downloads: p.downloads,
        }
    }

    /// umo with everything inside one folder, for checks outside any mod list.
    pub fn in_folder(os: Os, exe: PathBuf, tes3cmd: PathBuf, folder: &Path) -> Umo {
        Umo {
            os,
            exe,
            tes3cmd,
            dir: folder.to_path_buf(),
            mods: folder.join("mods"),
            downloads: folder.join("downloads"),
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Where umo puts a mod list.
    pub fn list_dir(&self, mod_list: &str) -> PathBuf {
        self.mods.join(mod_list)
    }

    fn temp(&self) -> PathBuf {
        self.dir.join("tmp")
    }

    pub fn config_file(&self) -> PathBuf {
        self.dir.join("config.json")
    }

    /// On Windows this is where `umo list local` looks, whatever the settings
    /// say, so the records are kept there.
    pub fn cache_dir(&self) -> PathBuf {
        match self.os {
            Os::Windows => self.downloads.join("umomwd").join("umomwd").join("Cache"),
            _ => self.downloads.clone(),
        }
    }

    /// Made fresh every time, so it is right again after a move.
    fn write_config(&self) -> Result<(), String> {
        for dir in [&self.dir, &self.mods, &self.cache_dir(), &self.temp()] {
            fs::create_dir_all(dir).map_err(|e| format!("Couldn't create {}: {e}", dir.display()))?;
        }
        let text = |p: &Path| p.to_string_lossy().into_owned();
        let json = serde_json::json!({
            "NEXUS_API_KEY": NO_KEY,
            "TES3CMD": text(&self.tes3cmd),
            "BASEPATH": text(&self.mods),
            "CACHE_DIR": text(&self.cache_dir()),
        });
        write_atomic(&self.config_file(), json.to_string().as_bytes())
    }

    /// Whether the key ended up in umo's own files. It never should.
    pub fn holds(&self, key: &ApiKey) -> bool {
        let names = ["config.json", ".umo-url"].map(|n| self.dir.join(n));
        let records = ["cache.db", "cache.db-wal", "cache.db-journal"].map(|n| self.cache_dir().join(n));
        let secret = key.secret().as_bytes();
        names
            .iter()
            .chain(&records)
            .filter_map(|f| fs::read(f).ok())
            .any(|b| b.windows(secret.len()).any(|w| w == secret))
    }

    /// umo's records of a mod list. Doesn't contact Nexus. `None` if there are
    /// none yet.
    pub fn records(&self, kind: &str, mod_list: &str) -> Option<Value> {
        let mut cmd = self.command(None).ok()?;
        cmd.args(["cache", "query", kind, mod_list]);
        let out = process::capture(cmd, Duration::from_secs(60)).ok()?;
        serde_json::from_str(out.stdout[out.stdout.find('{')?..].trim()).ok()
    }

    /// The files the list wants. umo keeps the details of mods that an update
    /// took off the list, so those are left out here.
    pub fn wanted(&self, mod_list: &str) -> Option<Value> {
        let mut synced = self.records("synced", mod_list)?;
        if let Some(list) = self.records("momw", mod_list) {
            keep_listed(&mut synced, &list);
        }
        Some(synced)
    }

    /// Write the settings, then get umo ready to start.
    pub fn command(&self, key: Option<&ApiKey>) -> Result<Command, String> {
        for f in [&self.exe, &self.tes3cmd] {
            if !f.is_file() {
                return Err(format!("{} is missing from the Tools Pack.", f.display()));
            }
        }
        self.write_config()?;
        let mut cmd = process::command(&self.exe);
        // Settings the user may have for their own umo must not leak in.
        for (name, _) in std::env::vars_os() {
            let n = name.to_string_lossy().to_ascii_uppercase();
            if n.starts_with("UMO_") || n == "YAMZ" || n == "MODDING_OPENMW_HOST" {
                cmd.env_remove(&name);
            }
        }
        cmd.current_dir(&self.dir)
            .env("UMO_CONF_FILE", self.config_file())
            .env("UMO_CONF_DIR", &self.dir)
            .env("UMO_CACHE_DIR", self.cache_dir())
            .env("UMO_BASEPATH", &self.mods)
            .env("UMO_TES3CMD", &self.tes3cmd)
            .env("UMO_NO_NOTIFICATIONS", "1")
            .env("UMO_NEXUS_API_KEY", key.map_or(NO_KEY, ApiKey::secret))
            .env("PYTHONUTF8", "1");
        for name in ["TEMP", "TMP", "TMPDIR"] {
            cmd.env(name, self.temp());
        }
        if self.os == Os::Windows {
            cmd.env("WIN_PD_OVERRIDE_LOCAL_APPDATA", &self.downloads);
        }
        if self.os == Os::Linux {
            // It also keeps a second cache in the user's folders.
            cmd.env("XDG_CACHE_HOME", self.dir.join("cache"));
        }
        Ok(cmd)
    }
}

fn keep_listed(synced: &mut Value, list: &Value) {
    let names = list["mods_by_name"].as_object().filter(|n| !n.is_empty());
    if let (Some(names), Some(synced)) = (names, synced.as_object_mut()) {
        synced.retain(|name, _| names.contains_key(name));
    }
}

/// umo's records say this file is unpacked and set up, in the version the list
/// wants now.
pub fn is_finished(wanted: &Value, there: &Value) -> bool {
    let is = |what: &str| there[what].as_bool() == Some(true);
    let version = |v: &Value| v["generic_data"]["version"].as_str().unwrap_or_default().to_string();
    is("extracted") && is("actions_done") && version(wanted) == version(there)
}
