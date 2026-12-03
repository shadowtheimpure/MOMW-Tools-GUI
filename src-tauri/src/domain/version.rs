//! Parsing the pack's `version.txt` and comparing version numbers.
//!
//! Format (pack 1.60), tab-separated with varying padding:
//! ```text
//! MOMW Tools Pack version:		1.60
//! umo version:					0.11.4
//! Lumenaire version:				1.0-test (b8f490016195)
//! 7-zip version:                  2602
//! ```

use std::cmp::Ordering;

/// Numeric dotted version. "1.0-test (b8f4…)" → [1, 0]; "1.60" → [1, 60].
/// Missing trailing components compare as zero, so 1.6 == 1.6.0.
#[derive(Debug, Clone)]
pub struct Version(pub Vec<u64>);

impl PartialEq for Version {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Version {}

impl Version {
    pub fn parse(s: &str) -> Option<Version> {
        let s = s.trim().trim_start_matches(['v', 'V']);
        // Keep the leading run of digits and dots.
        let numeric: String = s.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
        let parts: Vec<u64> = numeric
            .split('.')
            .filter(|p| !p.is_empty())
            .map(|p| p.parse::<u64>())
            .collect::<Result<_, _>>()
            .ok()?;
        if parts.is_empty() {
            None
        } else {
            Some(Version(parts))
        }
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        let n = self.0.len().max(other.0.len());
        for i in 0..n {
            let a = self.0.get(i).copied().unwrap_or(0);
            let b = other.0.get(i).copied().unwrap_or(0);
            match a.cmp(&b) {
                Ordering::Equal => continue,
                o => return o,
            }
        }
        Ordering::Equal
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// One line of version.txt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComponentVersion {
    /// e.g. "umo", "MOMW Configurator", "7-zip"
    pub name: String,
    /// Raw value as written, e.g. "1.0-test (b8f490016195)"
    pub raw: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackVersionInfo {
    /// Raw pack version, e.g. "1.60"
    pub pack: String,
    /// Every other component, in file order.
    pub components: Vec<ComponentVersion>,
}

impl PackVersionInfo {
    pub fn pack_version(&self) -> Option<Version> {
        Version::parse(&self.pack)
    }

    #[cfg(test)]
    pub fn component(&self, name: &str) -> Option<&ComponentVersion> {
        self.components.iter().find(|c| c.name.eq_ignore_ascii_case(name))
    }
}

const PACK_KEY: &str = "MOMW Tools Pack";

/// Parse version.txt. Returns `None` if the pack version line is missing.
pub fn parse_version_txt(text: &str) -> Option<PackVersionInfo> {
    let mut pack = None;
    let mut components = Vec::new();
    for line in text.lines() {
        let line = line.trim_start_matches('\u{feff}').trim();
        if line.is_empty() {
            continue;
        }
        let Some((key, value)) = line.split_once(':') else { continue };
        let value = value.trim();
        let key = key.trim();
        let name = key
            .strip_suffix(" version")
            .or_else(|| key.strip_suffix(" Version"))
            .unwrap_or(key)
            .trim()
            .to_string();
        if value.is_empty() {
            continue;
        }
        if name.eq_ignore_ascii_case(PACK_KEY) {
            pack = Some(value.to_string());
        } else {
            components.push(ComponentVersion { name, raw: value.to_string() });
        }
    }
    pack.map(|pack| PackVersionInfo { pack, components })
}
