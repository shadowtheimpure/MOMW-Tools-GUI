//! A file in the portable folder that starts the game without this app.

use std::fs;
use std::path::{Path, PathBuf};

use crate::domain::platform::Os;
use crate::instance::{this_os, write_atomic, Instance};

const MARK: &str = "Made by MOMW Tools GUI";

/// macOS opens a `.command` file in Terminal when it is double-clicked.
pub fn name(os: Os) -> &'static str {
    match os {
        Os::Windows => "Play.cmd",
        Os::MacOs => "play.command",
        Os::Linux => "play.sh",
    }
}

/// Only uses paths next to itself, so it works after a move.
fn text(windows: bool, engine: &Path, program: &str) -> String {
    let parts: Vec<String> =
        engine.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
    if windows {
        let safe = |s: &str| s.replace('%', "%%");
        let lines = [
            "@echo off".to_string(),
            format!("rem {MARK}"),
            "chcp 65001 >nul".into(),
            format!("pushd \"%~dp0{}\" || (pause & exit /b 1)", safe(&parts.join("\\"))),
            format!("start \"\" \".\\{}\"", safe(program)),
            "popd".into(),
        ];
        lines.join("\r\n") + "\r\n"
    } else {
        let quote = |s: &str| format!("'{}'", s.replace('\'', r"'\''"));
        format!(
            "#!/bin/sh\n# {MARK}\ncd \"$(dirname \"$0\")\"/{} || exit 1\nexec ./{}\n",
            quote(&parts.join("/")),
            quote(program)
        )
    }
}

/// Make or refresh it. A file of the same name that isn't ours is left alone.
pub fn write(inst: &Instance) -> Result<Option<PathBuf>, String> {
    let Some(root) = &inst.root else { return Ok(None) };
    let os = this_os();
    let windows = os == Os::Windows;
    let file = root.join(name(os));
    if let Ok(old) = fs::read(&file) {
        if !String::from_utf8_lossy(&old).contains(MARK) {
            return Ok(None);
        }
    }
    let program = super::program(inst);
    let program = program.file_name().unwrap_or_default().to_string_lossy();
    let new = text(windows, &inst.record.paths.openmw, &program);
    if fs::read_to_string(&file).ok().as_deref() != Some(new.as_str()) {
        write_atomic(&file, new.as_bytes())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&file, fs::Permissions::from_mode(0o755));
        }
    }
    Ok(Some(file))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uses_only_relative_paths() {
        let w = text(true, Path::new("OpenMW"), "100% fork.exe");
        assert!(w.contains("pushd \"%~dp0OpenMW\"") && w.contains("\".\\100%% fork.exe\""), "{w}");
        assert!(!w.contains(":\\"));
        let u = text(false, Path::new("OpenMW"), "it's");
        assert!(u.contains("cd \"$(dirname \"$0\")\"/'OpenMW'") && u.contains(r"exec ./'it'\''s'"), "{u}");
    }
}
