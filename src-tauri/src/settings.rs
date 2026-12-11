//! The app's own settings.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::instance::{new_id, write_atomic};

const FILE: &str = "settings.json";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// Where new mod lists go, unless the user picks another place.
    pub default_folder: Option<PathBuf>,
    /// Ask the site for updates when the app opens.
    pub check_on_start: bool,
    /// Look for a new version of this app when it opens.
    pub check_app_on_start: bool,
    /// Folder of downloads shared by mod lists (see `archives`). `None`: off.
    pub shared_downloads: Option<PathBuf>,
    /// Portable lists share too, not only Standard ones.
    pub share_portable: bool,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            default_folder: None,
            check_on_start: false,
            check_app_on_start: true,
            shared_downloads: None,
            share_portable: false,
        }
    }
}

pub fn load(data_dir: &Path) -> Settings {
    let file = data_dir.join(FILE);
    let Ok(bytes) = fs::read(&file) else { return Settings::default() };
    serde_json::from_slice(&bytes).unwrap_or_else(|_| {
        // Keep a damaged file instead of overwriting it.
        let _ = fs::rename(&file, data_dir.join(format!("{FILE}.damaged-{}", new_id())));
        Settings::default()
    })
}

pub fn save(data_dir: &Path, s: &Settings) -> Result<(), String> {
    // A folder that went missing later mustn't block the other settings.
    let old = load(data_dir);
    let new = old.default_folder != s.default_folder;
    if new && s.default_folder.as_ref().is_some_and(|d| !d.is_absolute() || !d.is_dir()) {
        return Err("This folder can't be found. Choose another.".into());
    }
    if let Some(d) = s.shared_downloads.as_ref().filter(|_| old.shared_downloads != s.shared_downloads) {
        if !d.is_absolute() || d.parent().is_none() {
            return Err("Choose a folder for shared downloads, not a whole drive.".into());
        }
        if !d.parent().is_some_and(Path::is_dir) {
            return Err("This folder can't be found. Choose another.".into());
        }
        crate::archives::prepare(d)?;
    }
    fs::create_dir_all(data_dir).map_err(|e| format!("Couldn't create {}: {e}.", data_dir.display()))?;
    write_atomic(&data_dir.join(FILE), &serde_json::to_vec_pretty(s).map_err(|e| e.to_string())?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_choices_and_survives_damage() {
        let t = std::env::temp_dir().join(format!("momw-set-{}", new_id()));
        assert_eq!(load(&t), Settings::default());
        let mut s = Settings {
            default_folder: Some(t.clone()),
            check_on_start: true,
            check_app_on_start: false,
            ..Default::default()
        };
        assert!(save(&t, &s).is_err(), "not there yet");
        fs::create_dir_all(&t).unwrap();
        save(&t, &s).unwrap();
        assert_eq!(load(&t), s);
        s.default_folder = Some("relative".into());
        assert!(save(&t, &s).is_err());
        let gone = Settings { default_folder: Some(t.join("gone")), ..Default::default() };
        fs::write(t.join(FILE), serde_json::to_vec(&gone).unwrap()).unwrap();
        save(&t, &Settings { check_on_start: true, ..gone }).unwrap();
        assert!(load(&t).check_on_start);
        // From a version before this setting.
        fs::write(t.join(FILE), r#"{"checkOnStart":true}"#).unwrap();
        assert!(load(&t).check_app_on_start);
        // Shared downloads: the folder is made, but not a whole drive.
        let shared = Settings { shared_downloads: Some(t.join("shared")), ..Default::default() };
        save(&t, &shared).unwrap();
        assert!(t.join("shared/README.txt").is_file());
        let root = t.ancestors().last().unwrap().to_path_buf();
        assert!(save(&t, &Settings { shared_downloads: Some(root), ..Default::default() }).is_err());
        assert!(
            save(&t, &Settings { shared_downloads: Some(t.join("no/such")), ..Default::default() }).is_err()
        );
        fs::write(t.join(FILE), "{").unwrap();
        assert_eq!(load(&t), Settings::default());
        assert!(fs::read_dir(&t)
            .unwrap()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().contains("damaged")));
        fs::remove_dir_all(t).unwrap();
    }
}
