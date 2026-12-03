//! The Nexus API key and where it is kept.

use std::fmt;

/// Can't be printed or serialized by accident.
#[derive(Clone, PartialEq, Eq)]
pub struct ApiKey(String);

impl ApiKey {
    /// Accepts only what a key can contain, so error text or a web page is
    /// never saved as a key.
    pub fn parse(text: &str) -> Option<ApiKey> {
        let t = text.trim();
        let ok = (16..=512).contains(&t.len())
            && t.chars().all(|c| c.is_ascii_alphanumeric() || "+/=-_.".contains(c));
        ok.then(|| ApiKey(t.to_string()))
    }

    pub fn secret(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for ApiKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ApiKey(hidden)")
    }
}

pub trait KeyStore: Send + Sync {
    fn get(&self) -> Result<Option<ApiKey>, String>;
    fn set(&self, key: &ApiKey) -> Result<(), String>;
    /// Succeeds if there was nothing to delete.
    fn delete(&self) -> Result<(), String>;
}

const USER: &str = "nexus-api-key";
const OWN_WALLET: &str = "MOMW Tools GUI";

/// Windows Credential Manager, macOS Keychain or the Linux Secret Service.
pub struct OsKeyStore {
    service: String,
}

impl OsKeyStore {
    pub fn new(service: &str) -> OsKeyStore {
        OsKeyStore { service: service.into() }
    }

    fn entry(&self) -> Result<keyring::Entry, String> {
        keyring::Entry::new(&self.service, USER).map_err(|e| self.error(e))
    }

    /// Where the key goes if there is password storage without a main wallet,
    /// as on a desktop where it was never used. It is made when needed.
    fn own_wallet(&self) -> Result<keyring::Entry, String> {
        keyring::Entry::new_with_target(OWN_WALLET, &self.service, USER).map_err(|e| self.error(e))
    }

    fn error(&self, e: keyring::Error) -> String {
        // Some variants carry the stored bytes, so don't print those.
        match e {
            keyring::Error::BadEncoding(_) => "The saved Nexus key is damaged. Sign in again.".into(),
            keyring::Error::PlatformFailure(e) if cfg!(target_os = "linux") => format!(
                "No password storage was found. Turn on GNOME Keyring, KWallet or KeePassXC (Secret Service) to stay signed in. ({e})"
            ),
            e => format!("This computer's password storage didn't work: {e}"),
        }
    }
}

impl KeyStore for OsKeyStore {
    fn get(&self) -> Result<Option<ApiKey>, String> {
        #[cfg(target_os = "linux")]
        if let Some(k) = super::kwallet::find() {
            // An empty or odd value is no key: the user can just sign in again.
            return Ok(k.get(&self.service)?.and_then(|t| ApiKey::parse(&t)));
        }
        let entry = self.entry()?;
        let found = match entry.get_password() {
            // Also if a main wallet was made after the key was saved.
            Err(e) if no_main_wallet(&e) || nothing_there(&e) => self.own_wallet()?.get_password(),
            r => r,
        };
        match found {
            Ok(t) => match ApiKey::parse(&t) {
                Some(k) => Ok(Some(k)),
                None => Err("The saved Nexus key is damaged. Sign in again.".into()),
            },
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(self.error(e)),
        }
    }

    fn set(&self, key: &ApiKey) -> Result<(), String> {
        #[cfg(target_os = "linux")]
        if let Some(k) = super::kwallet::find() {
            k.set(&self.service, key.secret())?;
            return match k.get(&self.service)? {
                Some(t) if t == key.secret() => Ok(()),
                _ => Err("KWallet did not save the Nexus key.".into()),
            };
        }
        let entry = self.entry()?;
        match entry.set_password(key.secret()) {
            Err(e) if no_main_wallet(&e) => self.own_wallet()?.set_password(key.secret()),
            r => r,
        }
        .map_err(|e| self.error(e))
    }

    fn delete(&self) -> Result<(), String> {
        #[cfg(target_os = "linux")]
        if let Some(k) = super::kwallet::find() {
            return k.delete(&self.service);
        }
        let entry = self.entry()?;
        let done = match entry.delete_credential() {
            Err(e) if no_main_wallet(&e) => self.own_wallet()?.delete_credential(),
            // There may be an older one.
            Ok(()) | Err(keyring::Error::NoEntry) if cfg!(target_os = "linux") => {
                self.own_wallet()?.delete_credential()
            }
            r => r,
        };
        match done {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(self.error(e)),
        }
    }
}

fn nothing_there(e: &keyring::Error) -> bool {
    cfg!(target_os = "linux") && matches!(e, keyring::Error::NoEntry)
}

/// Linux only. A cancelled password prompt is a different error.
fn no_main_wallet(e: &keyring::Error) -> bool {
    if !cfg!(target_os = "linux") {
        return false;
    }
    let text = e.to_string();
    match e {
        keyring::Error::NoStorageAccess(_) => text.contains("result not returned"),
        // Named as the main one, but not there (seen on Mint 22).
        keyring::Error::PlatformFailure(_) => {
            (text.contains("UnknownMethod") || text.contains("UnknownObject"))
                && text.contains("/org/freedesktop/secrets/collection/")
        }
        _ => false,
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn knows_a_missing_main_wallet() {
        let e = |t: &str| keyring::Error::PlatformFailure(t.into());
        assert!(no_main_wallet(&e("zbus error: org.freedesktop.DBus.Error.UnknownMethod: Object does not exist at path \u{201c}/org/freedesktop/secrets/collection/login\u{201d}")));
        assert!(!no_main_wallet(&e("zbus error: org.freedesktop.DBus.Error.ServiceUnknown: no such name")));
        assert!(!no_main_wallet(&keyring::Error::NoEntry));
    }
}
