//! Makes sure that this system will start the tools and the game.
//!
//! On Linux and macOS a program needs permission to run. It is lost when a
//! folder is copied over a drive or a network that can't hold it. Some drives
//! also don't let anything on them start. Both only say "Permission denied".

use std::path::{Path, PathBuf};

use crate::domain::platform::Platform;
use crate::instance::Instance;
use crate::pack::InstalledPack;

/// Check the tools and OpenMW, before umo or MOMW Configurator is started.
pub fn tools(inst: &Instance, platform: &Platform, pack: Option<&InstalledPack>) -> Result<(), String> {
    let (dir, ours) = match (inst.paths().tools, pack) {
        (Some(own), _) => (own, inst.root.is_some()),
        (None, Some(p)) => (p.dir.clone(), !p.in_place),
        // Said better by whoever needs them.
        (None, None) => return Ok(()),
    };
    #[cfg(unix)]
    {
        // Of the user's own files, only the needed ones matter.
        let layout = platform.tool_layout().into_iter().filter(|s| s.executable && (ours || s.required));
        let extra = if ours { platform.extra_executables() } else { vec![] };
        let files = layout.map(|s| s.rel_path).chain(extra).map(|rel| dir.join(rel)).collect();
        unix::check(
            &dir,
            files,
            ours,
            "Add the Tools Pack's downloaded file on the Tools Pack screen instead.",
        )?;
    }
    let _ = (dir, ours, platform);
    engine(inst)
}

/// Check OpenMW's programs, before the game is started.
pub fn engine(inst: &Instance) -> Result<(), String> {
    let dir: PathBuf = inst.paths().openmw;
    #[cfg(unix)]
    {
        let ours = inst.root.is_some();
        let files = if ours {
            unix::programs(&dir)
        } else {
            vec![crate::play::program(inst), dir.join("openmw-iniimporter")]
        };
        unix::check(&dir, files, ours, "Unpack OpenMW again, or allow them to run.")?;
    }
    let _: &Path = &dir;
    Ok(())
}

#[cfg(unix)]
mod unix {
    use std::fs;
    use std::io::Read;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};

    /// `ours`: the app made this folder, so it may be repaired.
    pub fn check(dir: &Path, files: Vec<PathBuf>, ours: bool, otherwise: &str) -> Result<(), String> {
        let mut not_allowed = vec![];
        for f in files {
            // Links could lead to files that aren't ours. Missing files are reported elsewhere.
            let Ok(m) = fs::symlink_metadata(&f) else { continue };
            if !m.is_file() || can_run(&f) {
                continue;
            }
            let allowed = |mode: u32| mode & 0o111 != 0;
            let mut mode = m.permissions().mode();
            if ours && mode & 0o100 == 0 {
                let _ = fs::set_permissions(&f, fs::Permissions::from_mode(mode | 0o755));
                if can_run(&f) {
                    continue;
                }
                // Some drives accept the change but don't keep it.
                mode = fs::metadata(&f).map_or(mode, |m| m.permissions().mode());
            }
            if allowed(mode) || ours {
                return Err(blocked(dir));
            }
            not_allowed.push(f.file_name().unwrap_or_default().to_string_lossy().into_owned());
        }
        if not_allowed.is_empty() {
            return Ok(());
        }
        Err(format!(
            "These programs in {} aren't allowed to run: {}. The app doesn't change your own folder. {otherwise}",
            dir.display(),
            not_allowed.join(", ")
        ))
    }

    fn blocked(dir: &Path) -> String {
        format!(
            "This system doesn't let programs start from {}. The drive may be formatted for Windows (exFAT, FAT or \
             NTFS), or connected with the \"noexec\" setting. Use a folder on the internal drive, or on a drive \
             formatted for Linux or Mac. A Portable folder can be moved there: then use \"Open a portable folder…\" \
             on My mod lists.",
            dir.display()
        )
    }

    /// Asks the system, which also knows about the drive.
    fn can_run(file: &Path) -> bool {
        let Ok(name) = std::ffi::CString::new(file.as_os_str().as_bytes()) else { return false };
        // SAFETY: `name` is a valid C string for the whole call.
        unsafe { libc::access(name.as_ptr(), libc::X_OK) == 0 }
    }

    /// Programs and scripts right inside OpenMW's folder, but not its libraries.
    pub fn programs(dir: &Path) -> Vec<PathBuf> {
        let is_program = |p: &PathBuf| {
            let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
            if name.ends_with(".so") || name.contains(".so.") || name.ends_with(".dylib") {
                return false;
            }
            let mut start = [0; 4];
            // Not a pipe or a device: opening one could wait forever.
            fs::symlink_metadata(p).is_ok_and(|m| m.is_file())
                && fs::File::open(p).and_then(|mut f| f.read_exact(&mut start)).is_ok()
                && (start.starts_with(b"#!")
                    || [*b"\x7fELF", *b"\xcf\xfa\xed\xfe", *b"\xca\xfe\xba\xbe"].contains(&start))
        };
        let all = fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path());
        all.filter(is_program).collect()
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::domain::platform::ToolRole;
        use crate::instance::{new_id, InstanceStore};
        use crate::pack::InstalledPack;

        fn put(p: &Path, text: &str, mode: u32) {
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, text).unwrap();
            fs::set_permissions(p, fs::Permissions::from_mode(mode)).unwrap();
        }

        fn mode(p: &Path) -> u32 {
            fs::metadata(p).unwrap().permissions().mode() & 0o777
        }

        const SCRIPT: &str = "#!/bin/sh\nexit 0\n";

        #[test]
        fn repairs_only_what_the_app_made() {
            let t = std::env::temp_dir().join(format!("momw-run-{}", new_id()));
            let store = InstanceStore::load(t.join("app")).unwrap();
            let mut inst = store.create_portable(&t.join("pb"), "T", "starter").unwrap();
            inst.record.paths.tools = Some("tools".into());
            let platform = crate::pack::current_platform().unwrap();
            let tool = inst.tool(&platform, Path::new(""), ToolRole::Configurator);
            let game = t.join("pb/OpenMW/openmw");
            let (cfg, lib) = (t.join("pb/OpenMW/openmw.cfg"), t.join("pb/OpenMW/libx.so.1"));
            put(&tool, SCRIPT, 0o644);
            put(&game, SCRIPT, 0o644);
            put(&cfg, "data=x", 0o644);
            put(&lib, "\x7fELF", 0o644);

            // As after a copy that lost the permissions.
            let denied = std::process::Command::new(&tool).status().unwrap_err();
            assert_eq!(denied.kind(), std::io::ErrorKind::PermissionDenied);
            super::super::tools(&inst, &platform, None).unwrap();
            assert!(std::process::Command::new(&tool).status().unwrap().success());
            assert_eq!([&tool, &game, &cfg, &lib].map(|p| mode(p)), [0o755, 0o755, 0o644, 0o644]);

            // The user's own Tools Pack is only looked at; the app's copy is repaired.
            inst.record.paths.tools = None;
            let mut pack = InstalledPack {
                version: "1".into(),
                dir: t.join("pack"),
                installed_at: 0,
                source_file: String::new(),
                components: vec![],
                in_place: true,
            };
            let tool = inst.tool(&platform, &pack.dir, ToolRole::Configurator);
            put(&tool, SCRIPT, 0o644);
            let e = super::super::tools(&inst, &platform, Some(&pack)).unwrap_err();
            assert!(e.contains("momw-configurator") && e.contains("Tools Pack screen"), "{e}");
            assert_eq!(mode(&tool), 0o644);
            pack.in_place = false;
            super::super::tools(&inst, &platform, Some(&pack)).unwrap();
            assert_eq!(mode(&tool), 0o755);
            fs::remove_dir_all(t).unwrap();
        }

        /// Needs a folder on a drive mounted with `noexec`.
        #[test]
        #[ignore]
        fn a_drive_that_blocks_programs_is_explained() {
            let dir = PathBuf::from(std::env::var_os("MOMW_TEST_NOEXEC").unwrap());
            for m in [0o644, 0o755] {
                let tool = dir.join("tool");
                put(&tool, SCRIPT, m);
                let e = check(&dir, vec![tool], true, "").unwrap_err();
                assert!(e.contains("noexec"), "{e}");
            }
        }
    }
}
