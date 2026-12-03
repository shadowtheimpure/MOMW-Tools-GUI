//! Reading (never writing) the Windows registry.

use std::path::PathBuf;

use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY};
use winreg::RegKey;

fn open_all(key: &str) -> Vec<RegKey> {
    let mut out = vec![];
    for hive in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        // 32-bit programs, such as Steam and GOG, have their own view.
        for view in [KEY_WOW64_64KEY, KEY_WOW64_32KEY] {
            out.extend(RegKey::predef(hive).open_subkey_with_flags(key, KEY_READ | view));
        }
    }
    out
}

/// Every non-empty folder stored under `key` / `value`.
pub fn read(key: &str, value: &str) -> Vec<PathBuf> {
    open_all(key)
        .iter()
        .filter_map(|k| k.get_value::<String, _>(value).ok())
        .map(|s| s.trim().trim_matches('"').to_string())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .collect()
}

pub fn subkeys(key: &str) -> Vec<String> {
    let mut names: Vec<String> =
        open_all(key).iter().flat_map(|k| k.enum_keys().flatten().collect::<Vec<_>>()).collect();
    names.sort();
    names.dedup();
    names.into_iter().map(|n| format!(r"{key}\{n}")).collect()
}
