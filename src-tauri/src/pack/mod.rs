//! PackManager: import a user-downloaded MOMW Tools Pack archive, check it,
//! extract it into a versioned folder, and track which pack is current.
//!
//! Layout under the app's local data folder:
//! ```text
//! packs/
//!   1.60/            extracted pack
//!   .incoming-…/     extraction in progress (removed on failure)
//! pack-state.json    installed packs + current version
//! ```

pub mod archive;
pub mod sevenzip;
pub mod smoke;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::domain::archive_rules::{inspect, verdict, Inspection, Verdict};
use crate::domain::compat::{assess, Compatibility};
use crate::domain::platform::{is_pack_archive_name, Arch, Os, Platform, ToolRole};
use crate::domain::version::{parse_version_txt, PackVersionInfo};

// ------------------------------------------------------------ platform

/// The platform this app is running on, correcting for emulation.
pub fn current_platform() -> Result<Platform, String> {
    let os = if cfg!(target_os = "windows") {
        Os::Windows
    } else if cfg!(target_os = "macos") {
        Os::MacOs
    } else if cfg!(target_os = "linux") {
        Os::Linux
    } else {
        return Err("This operating system isn't supported by the MOMW Tools Pack.".into());
    };
    #[allow(unused_mut)]
    let mut arch = Arch::from_rust_arch(std::env::consts::ARCH)
        .ok_or_else(|| format!("Unsupported CPU architecture: {}", std::env::consts::ARCH))?;

    // An x86-64 build of this app may be running under Rosetta (macOS) or
    // Prism (Windows on ARM). Pick the pack for the real hardware.
    #[cfg(target_os = "macos")]
    if arch == Arch::Amd64 {
        if let Ok(c) = crate::process::run_captured(
            Path::new("/usr/sbin/sysctl"),
            &["-in", "sysctl.proc_translated"],
            None,
            std::time::Duration::from_secs(5),
        ) {
            if c.stdout.trim() == "1" {
                arch = Arch::Arm64;
            }
        }
    }
    #[cfg(target_os = "windows")]
    {
        let native = std::env::var("PROCESSOR_ARCHITEW6432")
            .or_else(|_| std::env::var("PROCESSOR_ARCHITECTURE"))
            .unwrap_or_default();
        if native.eq_ignore_ascii_case("ARM64") {
            arch = Arch::Arm64;
        }
    }
    Ok(Platform { os, arch })
}

// ------------------------------------------------------------ DTOs

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComponentDto {
    pub name: String,
    pub version: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledPack {
    pub version: String,
    pub dir: PathBuf,
    /// Seconds since the Unix epoch.
    pub installed_at: u64,
    /// File name of the archive it came from (for display only).
    pub source_file: String,
    pub components: Vec<ComponentDto>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackState {
    pub current: Option<String>,
    pub installed: Vec<InstalledPack>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InspectResult {
    pub archive_path: String,
    pub file_name: String,
    pub pack_version: Option<String>,
    pub components: Vec<ComponentDto>,
    pub compatibility: String,
    pub file_count: usize,
    pub total_bytes: u64,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
    pub can_install: bool,
    /// True if this exact version is already installed.
    pub already_installed: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FoundArchive {
    pub path: String,
    pub file_name: String,
    pub size: u64,
    /// Seconds since the Unix epoch.
    pub modified: u64,
}

/// Progress event payload, emitted as `pack-install-progress`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallProgress {
    /// "checking" | "extracting" | "finishing"
    pub phase: &'static str,
    pub done_bytes: u64,
    pub total_bytes: u64,
    pub current_file: String,
}

fn components_of(info: Option<&PackVersionInfo>) -> Vec<ComponentDto> {
    info.map(|i| {
        i.components.iter().map(|c| ComponentDto { name: c.name.clone(), version: c.raw.clone() }).collect()
    })
    .unwrap_or_default()
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Folder-safe form of a version string.
fn version_dir_name(v: &str) -> String {
    let s: String = v
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' { c } else { '_' })
        .collect();
    let s = s.trim_matches('.').to_string();
    if s.is_empty() {
        "unknown".into()
    } else {
        s
    }
}

// ------------------------------------------------------------ store

pub struct PackStoreInner {
    /// The app's local data folder.
    pub data_dir: PathBuf,
    pub platform: Platform,
    pub state: Mutex<PackState>,
    pub cancel: AtomicBool,
    pub busy: AtomicBool,
}

/// Shared, cloneable handle managed by Tauri.
#[derive(Clone)]
pub struct PackStore(pub Arc<PackStoreInner>);

impl std::ops::Deref for PackStore {
    type Target = PackStoreInner;
    fn deref(&self) -> &PackStoreInner {
        &self.0
    }
}

/// Clears the busy flag however an install ends.
struct BusyGuard<'a>(&'a AtomicBool);
impl Drop for BusyGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

impl PackStore {
    pub fn load(data_dir: PathBuf, platform: Platform) -> PackStore {
        let mut state: PackState = fs::read(data_dir.join("pack-state.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        // Forget packs whose folder was deleted outside the app.
        state.installed.retain(|p| p.dir.is_dir());
        if let Some(cur) = &state.current {
            if !state.installed.iter().any(|p| &p.version == cur) {
                state.current = state.installed.last().map(|p| p.version.clone());
            }
        }
        PackStore(Arc::new(PackStoreInner {
            data_dir,
            platform,
            state: Mutex::new(state),
            cancel: AtomicBool::new(false),
            busy: AtomicBool::new(false),
        }))
    }

    pub fn packs_dir(&self) -> PathBuf {
        self.data_dir.join("packs")
    }

    pub fn snapshot(&self) -> PackState {
        self.state.lock().unwrap().clone()
    }

    pub fn current(&self) -> Option<InstalledPack> {
        let st = self.state.lock().unwrap();
        let cur = st.current.as_ref()?;
        st.installed.iter().find(|p| &p.version == cur).cloned()
    }

    /// Absolute path of a tool in the current pack.
    pub fn tool_path(&self, role: ToolRole) -> Option<PathBuf> {
        let pack = self.current()?;
        let spec = self.platform.tool_layout().into_iter().find(|s| s.role == role)?;
        let mut p = pack.dir.clone();
        for c in spec.rel_path.split('/') {
            p.push(c);
        }
        Some(p)
    }

    fn save(&self, st: &PackState) -> Result<(), String> {
        fs::create_dir_all(&self.data_dir).map_err(|e| e.to_string())?;
        let path = self.data_dir.join("pack-state.json");
        let tmp = self.data_dir.join("pack-state.json.tmp");
        let json = serde_json::to_vec_pretty(st).map_err(|e| e.to_string())?;
        fs::write(&tmp, json).map_err(|e| format!("Couldn't save pack state: {e}"))?;
        fs::rename(&tmp, &path).map_err(|e| format!("Couldn't save pack state: {e}"))
    }

    pub fn set_current(&self, version: &str) -> Result<(), String> {
        let mut st = self.state.lock().unwrap();
        if !st.installed.iter().any(|p| p.version == version) {
            return Err(format!("Tools Pack {version} isn't installed."));
        }
        st.current = Some(version.to_string());
        self.save(&st)
    }

    pub fn remove(&self, version: &str) -> Result<(), String> {
        if self.busy.load(Ordering::SeqCst) {
            return Err("Please wait for the current import to finish.".into());
        }
        let mut st = self.state.lock().unwrap();
        if st.current.as_deref() == Some(version) {
            return Err("This is the Tools Pack in use. Switch to another version before removing it.".into());
        }
        let Some(idx) = st.installed.iter().position(|p| p.version == version) else {
            return Err(format!("Tools Pack {version} isn't installed."));
        };
        let dir = st.installed[idx].dir.clone();
        // Only ever delete folders inside our own packs folder.
        if dir.starts_with(self.packs_dir()) && dir.is_dir() {
            fs::remove_dir_all(&dir).map_err(|e| format!("Couldn't delete {}: {e}", dir.display()))?;
        }
        st.installed.remove(idx);
        self.save(&st)
    }

    pub fn cancel_install(&self) {
        self.cancel.store(true, Ordering::SeqCst);
    }

    // -------------------------------------------------------- inspect

    fn inspect_inner(
        &self,
        archive: &Path,
    ) -> Result<(archive::Listing, Inspection, Option<PackVersionInfo>, Compatibility, Verdict), String> {
        let listing = archive::list(archive)?;
        let ins = inspect(&listing.entries, &self.platform);
        let info = listing.version_txt(&ins.root_prefix).and_then(parse_version_txt);
        let compat = assess(info.as_ref().and_then(|i| i.pack_version()).as_ref());
        let v = verdict(&ins, &self.platform, compat, info.as_ref().map(|i| i.pack.as_str()));
        Ok((listing, ins, info, compat, v))
    }

    /// Check an archive without extracting anything.
    pub fn inspect_archive(&self, archive: &Path) -> Result<InspectResult, String> {
        let (_, ins, info, compat, v) = self.inspect_inner(archive)?;
        let pack_version = info.as_ref().map(|i| i.pack.clone());
        let already_installed = pack_version
            .as_ref()
            .map(|pv| self.state.lock().unwrap().installed.iter().any(|p| &p.version == pv))
            .unwrap_or(false);
        Ok(InspectResult {
            archive_path: archive.to_string_lossy().into_owned(),
            file_name: file_name_of(archive),
            pack_version,
            components: components_of(info.as_ref()),
            compatibility: compat.id().into(),
            file_count: ins.file_count,
            total_bytes: ins.total_bytes,
            can_install: v.ok() && compat.allowed(),
            errors: v.errors,
            warnings: v.warnings,
            already_installed,
        })
    }

    // -------------------------------------------------------- install

    /// Check, extract and register a pack. The archive itself is never changed.
    pub fn install(
        &self,
        archive: &Path,
        on_progress: &mut dyn FnMut(InstallProgress),
    ) -> Result<InstalledPack, String> {
        if self.busy.swap(true, Ordering::SeqCst) {
            return Err("An import is already running.".into());
        }
        let _guard = BusyGuard(&self.busy);
        self.cancel.store(false, Ordering::SeqCst);

        on_progress(InstallProgress {
            phase: "checking",
            done_bytes: 0,
            total_bytes: 0,
            current_file: String::new(),
        });
        let (listing, ins, info, compat, v) = self.inspect_inner(archive)?;
        if !v.ok() || !compat.allowed() {
            let mut errs = v.errors;
            if errs.is_empty() {
                errs.push("This Tools Pack version can't be used.".into());
            }
            return Err(errs.join("\n"));
        }
        let info = info.ok_or("version.txt is missing.")?;
        let version = info.pack.clone();

        let packs = self.packs_dir();
        fs::create_dir_all(&packs).map_err(|e| format!("Couldn't create {}: {e}", packs.display()))?;
        let tmp = packs.join(format!(".incoming-{}-{}", std::process::id(), now_secs()));
        if tmp.exists() {
            let _ = fs::remove_dir_all(&tmp);
        }
        fs::create_dir_all(&tmp).map_err(|e| format!("Couldn't create {}: {e}", tmp.display()))?;

        let result = (|| -> Result<InstalledPack, String> {
            let mut last_emit: Option<std::time::Instant> = None;
            let mut cb = |done: u64, total: u64, file: &str| {
                let due = last_emit.map(|t| t.elapsed().as_millis() >= 100).unwrap_or(true);
                if due || done >= total {
                    last_emit = Some(std::time::Instant::now());
                    on_progress(InstallProgress {
                        phase: "extracting",
                        done_bytes: done,
                        total_bytes: total,
                        current_file: file.to_string(),
                    });
                }
            };
            archive::extract(archive, listing.format, &ins, &tmp, &mut cb, &self.cancel)?;

            on_progress(InstallProgress {
                phase: "finishing",
                done_bytes: ins.total_bytes,
                total_bytes: ins.total_bytes,
                current_file: String::new(),
            });
            post_extract_fixups(&tmp, &self.platform);

            // Every required tool must now exist on disk.
            let missing: Vec<String> = self
                .platform
                .tool_layout()
                .into_iter()
                .filter(|s| s.required && !rel_join(&tmp, &s.rel_path).is_file())
                .map(|s| s.rel_path)
                .collect();
            if !missing.is_empty() {
                return Err(format!(
                    "Extraction finished but these tools are missing: {}",
                    missing.join(", ")
                ));
            }

            let final_dir = packs.join(version_dir_name(&version));
            if final_dir.exists() {
                fs::remove_dir_all(&final_dir).map_err(|e| {
                    format!("Couldn't replace the existing {version} folder (is a tool from it still running?): {e}")
                })?;
            }
            fs::rename(&tmp, &final_dir).map_err(|e| format!("Couldn't move the pack into place: {e}"))?;

            Ok(InstalledPack {
                version: version.clone(),
                dir: final_dir,
                installed_at: now_secs(),
                source_file: file_name_of(archive),
                components: components_of(Some(&info)),
            })
        })();

        let pack = match result {
            Ok(p) => p,
            Err(e) => {
                let _ = fs::remove_dir_all(&tmp);
                return Err(e);
            }
        };

        let mut st = self.state.lock().unwrap();
        st.installed.retain(|p| p.version != pack.version);
        st.installed.push(pack.clone());
        st.current = Some(pack.version.clone());
        self.save(&st)?;
        Ok(pack)
    }
}

fn rel_join(base: &Path, rel: &str) -> PathBuf {
    let mut p = base.to_path_buf();
    for c in rel.split('/') {
        p.push(c);
    }
    p
}

fn file_name_of(p: &Path) -> String {
    p.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Make tools runnable after extraction.
fn post_extract_fixups(dir: &Path, platform: &Platform) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut paths: Vec<String> =
            platform.tool_layout().into_iter().filter(|s| s.executable).map(|s| s.rel_path).collect();
        paths.extend(platform.extra_executables());
        for rel in paths {
            let p = rel_join(dir, &rel);
            if let Ok(meta) = fs::metadata(&p) {
                if meta.is_file() {
                    let mode = meta.permissions().mode() | 0o755;
                    let _ = fs::set_permissions(&p, fs::Permissions::from_mode(mode));
                }
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        // Gatekeeper would otherwise block every unsigned tool on first run.
        let _ = crate::process::run_captured(
            Path::new("/usr/bin/xattr"),
            &["-dr", "com.apple.quarantine", &dir.to_string_lossy()],
            None,
            std::time::Duration::from_secs(60),
        );
    }
    let _ = (dir, platform);
}

/// Newest pack archive for this OS in `downloads`, if any.
pub fn find_downloaded(downloads: &Path, os: Os) -> Option<FoundArchive> {
    find_newest(downloads, &|name| is_pack_archive_name(name, os))
}

/// Newest non-empty file in `downloads` whose name `wanted` accepts.
pub fn find_newest(downloads: &Path, wanted: &dyn Fn(&str) -> bool) -> Option<FoundArchive> {
    let mut best: Option<FoundArchive> = None;
    for entry in fs::read_dir(downloads).ok()?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !wanted(&name) {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_file() || meta.len() == 0 {
            continue;
        }
        let modified = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        if best.as_ref().map(|b| modified > b.modified).unwrap_or(true) {
            best = Some(FoundArchive {
                path: entry.path().to_string_lossy().into_owned(),
                file_name: name,
                size: meta.len(),
                modified,
            });
        }
    }
    best
}
