//! Nexus links on macOS. The app says in its `Info.plist` that it can open
//! `nxm://` links, and macOS hands them to the running app (see `lib.rs`).
//! During an install this app is made the default for them. The earlier
//! default is saved to a file first and made the default again afterwards.

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::instance::write_atomic;

/// This app's bundle id, from `tauri.conf.json`.
pub const OURS: &str = "com.momwtoolsgui.app";

/// The system's default app for `nxm://` links. Tests use their own.
pub trait Handlers {
    fn get(&self) -> Option<String>;
    fn set(&self, bundle_id: &str) -> Result<(), String>;
}

#[derive(Serialize, Deserialize)]
struct Saved {
    /// `None` if there was no default.
    before: Option<String>,
}

pub fn borrow(h: &dyn Handlers, backup: &Path) -> Result<(), String> {
    // A backup from an earlier run holds the real earlier default; keep it.
    if !backup.exists() {
        let before = h.get().filter(|b| !b.eq_ignore_ascii_case(OURS));
        let json = serde_json::to_vec(&Saved { before }).map_err(|e| e.to_string())?;
        if let Some(dir) = backup.parent() {
            fs::create_dir_all(dir).map_err(|e| format!("Couldn't create {}: {e}", dir.display()))?;
        }
        write_atomic(backup, &json)?;
    }
    h.set(OURS)
}

pub fn restore(h: &dyn Handlers, backup: &Path) -> Result<(), String> {
    let Ok(bytes) = fs::read(backup) else { return Ok(()) };
    let saved: Saved = serde_json::from_slice(&bytes).unwrap_or(Saved { before: None });
    // Left alone if another app has taken over since. With no earlier
    // default there is nothing to go back to, so this app stays it.
    let now = h.get();
    if let Some(before) = saved.before {
        if now.as_deref().is_none_or(|n| n.eq_ignore_ascii_case(OURS)) {
            h.set(&before).map_err(|e| format!("Couldn't put back the Nexus link setting: {e}"))?;
        }
    }
    fs::remove_file(backup).map_err(|e| format!("Couldn't remove {}: {e}", backup.display()))
}

/// The real setting, through Launch Services.
#[cfg(target_os = "macos")]
pub struct LaunchServices;

#[cfg(target_os = "macos")]
mod ls {
    use core_foundation::base::TCFType;
    use core_foundation::string::{CFString, CFStringRef};

    #[link(name = "CoreServices", kind = "framework")]
    extern "C" {
        fn LSCopyDefaultHandlerForURLScheme(scheme: CFStringRef) -> CFStringRef;
        fn LSSetDefaultHandlerForURLScheme(scheme: CFStringRef, handler: CFStringRef) -> i32;
    }

    pub fn get() -> Option<String> {
        let scheme = CFString::new("nxm");
        // SAFETY: a valid CFString goes in; the result is owned by us (a
        // "Copy" function) or null.
        let found = unsafe { LSCopyDefaultHandlerForURLScheme(scheme.as_concrete_TypeRef()) };
        if found.is_null() {
            return None;
        }
        // SAFETY: not null, and ours to release.
        Some(unsafe { CFString::wrap_under_create_rule(found) }.to_string())
    }

    pub fn set(bundle_id: &str) -> Result<(), String> {
        let (scheme, id) = (CFString::new("nxm"), CFString::new(bundle_id));
        // SAFETY: both are valid CFStrings for the length of the call.
        let status = unsafe {
            LSSetDefaultHandlerForURLScheme(scheme.as_concrete_TypeRef(), id.as_concrete_TypeRef())
        };
        if status == 0 {
            Ok(())
        } else {
            Err(format!("macOS didn't allow the change (error {status})."))
        }
    }
}

#[cfg(target_os = "macos")]
impl Handlers for LaunchServices {
    fn get(&self) -> Option<String> {
        ls::get()
    }
    fn set(&self, bundle_id: &str) -> Result<(), String> {
        ls::set(bundle_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct Fake(RefCell<Option<String>>);
    impl Handlers for Fake {
        fn get(&self) -> Option<String> {
            self.0.borrow().clone()
        }
        fn set(&self, id: &str) -> Result<(), String> {
            *self.0.borrow_mut() = Some(id.into());
            Ok(())
        }
    }

    #[test]
    fn puts_back_the_earlier_default() {
        let dir = std::env::temp_dir().join(format!("momw-nxm-mac-{}", crate::instance::new_id()));
        let file = dir.join("nxm-backup.json");
        let h = Fake(RefCell::new(Some("com.other.app".into())));
        borrow(&h, &file).unwrap();
        assert_eq!(h.get().as_deref(), Some(OURS));
        // A second borrow, after a crash, keeps the real earlier default.
        borrow(&h, &file).unwrap();
        restore(&h, &file).unwrap();
        assert_eq!(h.get().as_deref(), Some("com.other.app"));
        assert!(!file.exists());
        restore(&h, &file).unwrap();

        // Taken over by another app meanwhile: left alone.
        borrow(&h, &file).unwrap();
        h.set("com.newer.app").unwrap();
        restore(&h, &file).unwrap();
        assert_eq!(h.get().as_deref(), Some("com.newer.app"));

        // No earlier default: this app stays it.
        let h = Fake(RefCell::new(None));
        borrow(&h, &file).unwrap();
        restore(&h, &file).unwrap();
        assert_eq!(h.get().as_deref(), Some(OURS));
        assert!(!file.exists());
        let _ = fs::remove_dir_all(dir);
    }
}
