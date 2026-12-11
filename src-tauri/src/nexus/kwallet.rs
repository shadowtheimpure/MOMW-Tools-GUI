//! KWallet, asked directly.
//!
//! KWallet 5 also offers the Secret Service, but forgets there which program
//! opened the wallet once that program disconnects. It then returns an empty
//! secret without an error (seen on Kubuntu 24.04).

use zbus::blocking::fdo::DBusProxy;
use zbus::blocking::{Connection, Proxy};
use zbus::names::{BusName, WellKnownName};

const APP: &str = "MOMW Tools GUI";
const FOLDER: &str = "MOMW Tools GUI";
const SECRETS: &str = "org.freedesktop.secrets";
const NAMES: [(&str, &str); 2] =
    [("org.kde.kwalletd6", "/modules/kwalletd6"), ("org.kde.kwalletd5", "/modules/kwalletd5")];

pub struct KWallet(Proxy<'static>);

/// KWallet, if it is this desktop's password storage. It is started if there
/// is no other: nothing may have done that yet.
pub fn find() -> Option<KWallet> {
    let bus = Connection::session().ok()?;
    let dbus = DBusProxy::new(&bus).ok()?;
    let owner = |n: &str| Some(dbus.get_name_owner(BusName::try_from(n.to_string()).ok()?).ok()?.to_string());
    if owner(SECRETS).is_none() {
        // Another storage that starts when asked.
        if dbus.list_activatable_names().ok()?.iter().any(|n| n.as_str() == SECRETS) {
            return None;
        }
        NAMES.iter().find(|(n, _)| {
            WellKnownName::try_from(*n).is_ok_and(|n| dbus.start_service_by_name(n, 0).is_ok())
        })?;
        // It may not offer the Secret Service at all.
        for _ in 0..30 {
            if owner(SECRETS).is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }
    // Newer versions leave the Secret Service to a program of its own.
    let secrets = owner(SECRETS);
    let (name, path) =
        *NAMES.iter().find(|(n, _)| owner(n).is_some_and(|o| secrets.as_ref().is_none_or(|s| *s == o)))?;
    let wallet = KWallet(Proxy::new(&bus, name, path, "org.kde.KWallet").ok()?);
    wallet.0.call::<_, _, bool>("isEnabled", &()).ok()?.then_some(wallet)
}

impl KWallet {
    fn call<A, R>(&self, method: &str, args: &A) -> Result<R, String>
    where
        A: serde::Serialize + zbus::zvariant::DynamicType,
        R: for<'d> zbus::zvariant::DynamicDeserialize<'d>,
    {
        self.0.call(method, args).map_err(|e| format!("KWallet didn't work: {e}"))
    }

    /// May ask the user for the wallet's password.
    fn open(&self) -> Result<i32, String> {
        let wallet: String = self.call("networkWallet", &())?;
        match self.call("open", &(wallet, 0i64, APP))? {
            h if h >= 0 => Ok(h),
            _ => Err("KWallet wasn't opened.".into()),
        }
    }

    fn with<T>(&self, f: impl FnOnce(i32) -> Result<T, String>) -> Result<T, String> {
        let h = self.open()?;
        let done = f(h);
        let _ = self.call::<_, i32>("close", &(h, false, APP));
        done
    }

    /// Whether there is surely no such entry. Asked without opening the wallet,
    /// so no password window shows, nor the one that makes a new wallet. While
    /// that one is open, KWallet answers nothing at all (seen on CachyOS).
    fn none(&self, key: &str) -> Result<bool, String> {
        let wallet: String = self.call("networkWallet", &())?;
        self.call("keyDoesNotExist", &(wallet, FOLDER, key))
    }

    pub fn get(&self, key: &str) -> Result<Option<String>, String> {
        if self.none(key)? {
            return Ok(None);
        }
        self.with(|h| {
            if !self.call::<_, bool>("hasEntry", &(h, FOLDER, key, APP))? {
                return Ok(None);
            }
            self.call("readPassword", &(h, FOLDER, key, APP)).map(Some)
        })
    }

    pub fn set(&self, key: &str, value: &str) -> Result<(), String> {
        self.with(|h| {
            if !self.call::<_, bool>("hasFolder", &(h, FOLDER, APP))? {
                self.call::<_, bool>("createFolder", &(h, FOLDER, APP))?;
            }
            match self.call("writePassword", &(h, FOLDER, key, value, APP))? {
                0 => Ok(()),
                _ => Err("KWallet couldn't save the Nexus key.".into()),
            }
        })
    }

    /// Succeeds if there was nothing to delete.
    pub fn delete(&self, key: &str) -> Result<(), String> {
        if self.none(key)? {
            return Ok(());
        }
        self.with(|h| {
            if self.call::<_, bool>("hasEntry", &(h, FOLDER, key, APP))?
                && self.call::<_, i32>("removeEntry", &(h, FOLDER, key, APP))? != 0
            {
                return Err("KWallet couldn't remove the Nexus key.".into());
            }
            Ok(())
        })
    }
}
