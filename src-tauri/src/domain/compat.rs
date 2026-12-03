//! Which pack versions this GUI has been tested with.
//!
//! This project is independent of the MOMW team (D5), so any new pack may
//! change tool behaviour. Add a version to `TESTED_PACKS` only after a full
//! install + configure run on every supported OS.

use super::version::Version;

/// Oldest pack we accept: first with MOMW Configurator 1.28, Lumenaire and
/// GoCoverify, which current mod lists rely on. Decided 2026-12-02.
pub const MIN_PACK: &str = "1.58";

/// Pack versions verified end-to-end with this GUI build.
pub const TESTED_PACKS: &[&str] = &["1.60"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Compatibility {
    /// Verified with this GUI version.
    Tested,
    /// Between MIN_PACK and the newest tested pack, but not itself verified.
    SupportedUntested,
    /// Newer than anything tested. Probably fine; tool behaviour may differ.
    NewerUntested,
    /// Older than MIN_PACK. Lists may install or configure incorrectly.
    TooOld,
    /// version.txt missing or unreadable.
    Unknown,
}

impl Compatibility {
    pub fn id(self) -> &'static str {
        match self {
            Compatibility::Tested => "tested",
            Compatibility::SupportedUntested => "supported-untested",
            Compatibility::NewerUntested => "newer-untested",
            Compatibility::TooOld => "too-old",
            Compatibility::Unknown => "unknown",
        }
    }

    /// Whether the GUI lets the user install this pack. Too-old packs are
    /// blocked; everything else is allowed with an appropriate message.
    pub fn allowed(self) -> bool {
        !matches!(self, Compatibility::TooOld | Compatibility::Unknown)
    }
}

pub fn assess(pack_version: Option<&Version>) -> Compatibility {
    let Some(v) = pack_version else { return Compatibility::Unknown };
    let min = Version::parse(MIN_PACK).expect("MIN_PACK is valid");
    if *v < min {
        return Compatibility::TooOld;
    }
    let tested: Vec<Version> = TESTED_PACKS.iter().filter_map(|s| Version::parse(s)).collect();
    if tested.iter().any(|t| t == v) {
        return Compatibility::Tested;
    }
    match tested.iter().max() {
        Some(newest) if v > newest => Compatibility::NewerUntested,
        _ => Compatibility::SupportedUntested,
    }
}
