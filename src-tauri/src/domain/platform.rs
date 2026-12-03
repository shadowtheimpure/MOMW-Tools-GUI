//! Which MOMW Tools Pack the user needs, and where each tool lives inside it.
//!
//! Layouts are taken from MOMW Tools Pack 1.60 (see docs/PLAN.md §2). Since
//! pack 1.43 every tool sits in the archive root.

use std::fmt;

/// Official download page. The GUI never downloads the pack itself (D3).
pub const DOWNLOAD_PAGE: &str = "https://modding-openmw.gitlab.io/momw-tools-pack/";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Os {
    Windows,
    MacOs,
    Linux,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arch {
    Amd64,
    Arm64,
}

impl Os {
    pub fn id(self) -> &'static str {
        match self {
            Os::Windows => "windows",
            Os::MacOs => "macos",
            Os::Linux => "linux",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Os::Windows => "Windows",
            Os::MacOs => "macOS",
            Os::Linux => "Linux",
        }
    }

    /// File name of the official download for this OS.
    pub fn archive_file_name(self) -> &'static str {
        match self {
            Os::Windows => "momw-tools-pack-windows.zip",
            Os::MacOs => "momw-tools-pack-macos.zip",
            Os::Linux => "momw-tools-pack-linux.tar.gz",
        }
    }

    /// Prefix a downloaded pack's file name starts with. Browsers may append
    /// " (1)" or similar, so matching is by prefix + extension.
    pub fn archive_name_prefix(self) -> String {
        format!("momw-tools-pack-{}", self.id())
    }
}

impl Arch {
    pub fn id(self) -> &'static str {
        match self {
            Arch::Amd64 => "amd64",
            Arch::Arm64 => "arm64",
        }
    }

    /// Map a Rust `std::env::consts::ARCH` value.
    pub fn from_rust_arch(arch: &str) -> Option<Arch> {
        match arch {
            "x86_64" => Some(Arch::Amd64),
            "aarch64" => Some(Arch::Arm64),
            _ => None,
        }
    }
}

impl fmt::Display for Os {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.display_name())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Platform {
    pub os: Os,
    pub arch: Arch,
}

/// What a tool is used for. The GUI looks tools up by role, never by file name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ToolRole {
    Umo,
    Configurator,
    Tes3cmd,
    DeltaPlugin,
    SevenZip,
    GoCoverify,
    Lumenaire,
    Validator,
    MergedLands,
    Wraithguard,
}

impl ToolRole {
    pub fn id(self) -> &'static str {
        match self {
            ToolRole::Umo => "umo",
            ToolRole::Configurator => "momw-configurator",
            ToolRole::Tes3cmd => "tes3cmd",
            ToolRole::DeltaPlugin => "delta-plugin",
            ToolRole::SevenZip => "7zmo",
            ToolRole::GoCoverify => "gocoverify",
            ToolRole::Lumenaire => "lumenaire",
            ToolRole::Validator => "openmw-validator",
            ToolRole::MergedLands => "merged-lands",
            ToolRole::Wraithguard => "wraithguard",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            ToolRole::Umo => "umo",
            ToolRole::Configurator => "MOMW Configurator",
            ToolRole::Tes3cmd => "TES3CMD",
            ToolRole::DeltaPlugin => "Delta Plugin",
            ToolRole::SevenZip => "7-Zip",
            ToolRole::GoCoverify => "GoCoverify",
            ToolRole::Lumenaire => "Lumenaire",
            ToolRole::Validator => "OpenMW-Validator",
            ToolRole::MergedLands => "Merged Lands",
            ToolRole::Wraithguard => "Wraithguard Toolkit",
        }
    }
}

/// One tool inside an extracted pack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolSpec {
    pub role: ToolRole,
    /// Path relative to the pack root, always with `/` separators.
    pub rel_path: String,
    /// Required for installing and configuring a mod list.
    pub required: bool,
    /// Must be marked executable after extraction (Unix only).
    pub executable: bool,
}

fn spec(role: ToolRole, rel_path: impl Into<String>, required: bool) -> ToolSpec {
    ToolSpec { role, rel_path: rel_path.into(), required, executable: true }
}

impl Platform {
    /// Tools the GUI expects in a pack for this platform.
    pub fn tool_layout(&self) -> Vec<ToolSpec> {
        use ToolRole::*;
        let a = self.arch.id();
        match self.os {
            Os::Windows => vec![
                spec(Umo, "umo.exe", true),
                spec(Configurator, "momw-configurator.exe", true),
                spec(Tes3cmd, "tes3cmd.exe", true),
                spec(DeltaPlugin, "delta_plugin.exe", true),
                spec(SevenZip, "7zmo.exe", true),
                spec(GoCoverify, "gocoverify-windows-amd64.exe", true),
                spec(Lumenaire, "lumenaire-windows-amd64.exe", true),
                spec(Validator, "openmw-validator.exe", true),
                spec(MergedLands, "merged_lands.exe", false),
                spec(Wraithguard, "wraithguard-toolkit.exe", false),
            ],
            Os::MacOs => vec![
                // Run the binary inside the app bundle directly; the `umo`
                // wrapper in the pack hard-codes /Applications/umo.app.
                spec(Umo, "umo.app/Contents/MacOS/umo", true),
                spec(Configurator, format!("momw-configurator-macos-{a}"), true),
                spec(Tes3cmd, "tes3cmd", true),
                spec(DeltaPlugin, "delta_plugin", true),
                spec(SevenZip, "7zmo", true),
                spec(GoCoverify, format!("gocoverify-macos-{a}"), true),
                spec(Lumenaire, format!("lumenaire-macos-{a}"), true),
                spec(Validator, format!("openmw-validator-macos-{a}"), true),
                spec(MergedLands, format!("merged_lands-macos-{a}"), false),
                spec(Wraithguard, format!("wraithguard-toolkit-macos-{a}"), false),
            ],
            Os::Linux => vec![
                spec(Umo, "umo", true),
                spec(Configurator, format!("momw-configurator-linux-{a}"), true),
                spec(Tes3cmd, "tes3cmd", true),
                spec(DeltaPlugin, "delta_plugin", true),
                spec(SevenZip, "7zmo", true),
                spec(GoCoverify, format!("gocoverify-linux-{a}"), true),
                spec(Lumenaire, format!("lumenaire-linux-{a}"), true),
                spec(Validator, format!("openmw-validator-linux-{a}"), true),
                spec(MergedLands, format!("merged_lands-linux-{a}"), false),
                spec(Wraithguard, "wraithguard-toolkit", false),
            ],
        }
    }

    /// Extra files that must be executable but aren't tools the GUI calls.
    pub fn extra_executables(&self) -> Vec<String> {
        match self.os {
            Os::Windows => vec![],
            Os::MacOs => vec![format!("tes3cmd-macos-{}/tes3cmd", self.arch.id()), "umo".into()],
            Os::Linux => vec![
                format!("tes3cmd-linux-{}/tes3cmd", self.arch.id()),
                format!("tes3cmd-linux-{}/libexec/tes3cmd", self.arch.id()),
                "wraithguard".into(),
                "wraithguard-toolkit-x86_64.AppImage".into(),
            ],
        }
    }

    /// Known limits of the pack on this platform, as of pack 1.60.
    /// `Err` = can't be used at all; `Ok(notes)` = usable, with caveats.
    pub fn support(&self) -> Result<Vec<String>, String> {
        match (self.os, self.arch) {
            (Os::Windows, Arch::Arm64) => Ok(vec![
                "The Tools Pack only has x86-64 builds for Windows. They should run under Windows on ARM's emulation, but this is untested.".into(),
            ]),
            (Os::Linux, Arch::Arm64) => Err(
                "The MOMW Tools Pack's umo, 7-Zip and Delta Plugin are x86-64 only on Linux, so mod lists can't be installed on ARM64 Linux.".into(),
            ),
            (Os::MacOs, Arch::Arm64) => Ok(vec![
                "Delta Plugin is Intel-only on macOS and needs Rosetta 2 on Apple Silicon.".into(),
            ]),
            _ => Ok(vec![]),
        }
    }
}

/// Guess which OS a pack archive was built for from its entry names.
pub fn detect_pack_os<'a>(entries: impl IntoIterator<Item = &'a str>) -> Option<Os> {
    let mut found = None;
    for name in entries {
        let n = name.trim_end_matches('/');
        let os = if n == "umo.exe" || n == "momw-configurator.exe" {
            Some(Os::Windows)
        } else if n == "umo.app" || n.starts_with("umo.app/") || n.starts_with("momw-configurator-macos-") {
            Some(Os::MacOs)
        } else if n.starts_with("momw-configurator-linux-") || n.starts_with("tes3cmd-linux-") {
            Some(Os::Linux)
        } else {
            None
        };
        if let Some(os) = os {
            match found {
                None => found = Some(os),
                Some(prev) if prev != os => return None, // mixed: not a real pack
                _ => {}
            }
        }
    }
    found
}

/// True if a file name looks like a downloaded pack for `os`, including
/// browser renames such as "momw-tools-pack-linux (1).tar.gz".
pub fn is_pack_archive_name(file_name: &str, os: Os) -> bool {
    let lower = file_name.to_ascii_lowercase();
    let ext_ok = lower.ends_with(".zip") || lower.ends_with(".tar.gz") || lower.ends_with(".tgz");
    ext_ok && lower.starts_with(&os.archive_name_prefix())
}
