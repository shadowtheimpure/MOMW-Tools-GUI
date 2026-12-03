//! Nexus Mods sign-in (docs/PLAN.md §4.3).
//!
//! The app gets an API key for umo, the way umo does itself. The key is kept
//! in the operating system's password storage. It is never sent to the UI and
//! never written to a file.

pub mod account;
pub mod key;
#[cfg(target_os = "linux")]
mod kwallet;
pub mod sso;

#[cfg(test)]
mod tests;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde::Serialize;

use account::{Account, CheckError};
use key::{ApiKey, KeyStore};

pub const API_KEYS_PAGE: &str = "https://next.nexusmods.com/settings/api-keys";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub signed_in: bool,
    /// False if the key is lost when the app closes.
    pub remembered: bool,
    pub account: Option<Account>,
    /// Why the account couldn't be checked, if it couldn't.
    pub problem: Option<String>,
    pub api_keys_page: &'static str,
}

/// Addresses, so tests can use local ones.
#[derive(Debug, Clone)]
pub struct Servers {
    pub sso: String,
    pub validate: String,
}

impl Default for Servers {
    fn default() -> Servers {
        Servers {
            sso: "wss://sso.nexusmods.com".into(),
            validate: "https://api.nexusmods.com/v1/users/validate.json".into(),
        }
    }
}

struct Inner {
    store: Box<dyn KeyStore>,
    servers: Servers,
    /// Used when the password storage doesn't work.
    session: Mutex<Option<ApiKey>>,
    busy: AtomicBool,
    cancel: AtomicBool,
}

#[derive(Clone)]
pub struct Nexus(Arc<Inner>);

/// Clears the busy flag however a sign-in ends.
struct Busy<'a>(&'a AtomicBool);
impl Drop for Busy<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

impl Nexus {
    pub fn new(store: Box<dyn KeyStore>, servers: Servers) -> Nexus {
        Nexus(Arc::new(Inner {
            store,
            servers,
            session: Mutex::default(),
            busy: AtomicBool::new(false),
            cancel: AtomicBool::new(false),
        }))
    }

    /// The saved key, for passing to umo.
    pub fn key(&self) -> Result<Option<ApiKey>, String> {
        if let Some(k) = self.0.session.lock().unwrap().clone() {
            return Ok(Some(k));
        }
        self.0.store.get()
    }

    /// Whether the user is signed in, and as what. Asks Nexus.
    pub fn status(&self) -> Status {
        match self.key() {
            Ok(Some(key)) => {
                let remembered = self.0.session.lock().unwrap().is_none();
                let (account, problem) = match account::check(&self.0.servers.validate, &key) {
                    Ok(a) => (Some(a), None),
                    Err(e) => (None, Some(e.to_string())),
                };
                Status { signed_in: true, remembered, account, problem, api_keys_page: API_KEYS_PAGE }
            }
            Ok(None) => signed_out(None),
            // No password storage: signing in still works until the app closes.
            Err(e) => signed_out(Some(e)),
        }
    }

    fn start(&self) -> Result<Busy<'_>, String> {
        if self.0.busy.swap(true, Ordering::SeqCst) {
            return Err("A sign-in is already running.".into());
        }
        self.0.cancel.store(false, Ordering::SeqCst);
        Ok(Busy(&self.0.busy))
    }

    /// Sign in through the Nexus website. `open` is given the page to show.
    pub fn sign_in(&self, open: &mut dyn FnMut(&str)) -> Result<Status, String> {
        let _busy = self.start()?;
        let key = sso::get_key(&self.0.servers.sso, &self.0.cancel, sso::WAIT, open)?;
        match account::check(&self.0.servers.validate, &key) {
            Ok(a) => Ok(self.save(key, Some(a), None)),
            // The key came from Nexus itself, so a failed check isn't fatal.
            Err(e @ CheckError::Unreachable(_)) => Ok(self.save(key, None, Some(e.to_string()))),
            Err(e) => Err(e.to_string()),
        }
    }

    pub fn cancel(&self) {
        self.0.cancel.store(true, Ordering::SeqCst);
    }

    /// Sign in with a key the user copied from the Nexus website.
    pub fn use_key(&self, text: &str) -> Result<Status, String> {
        let _busy = self.start()?;
        let key = ApiKey::parse(text).ok_or("That doesn't look like a Nexus key. Copy it again.")?;
        let account = account::check(&self.0.servers.validate, &key).map_err(|e| e.to_string())?;
        Ok(self.save(key, Some(account), None))
    }

    fn save(&self, key: ApiKey, account: Option<Account>, problem: Option<String>) -> Status {
        let mut session = self.0.session.lock().unwrap();
        let remembered = self.0.store.set(&key).is_ok();
        *session = if remembered { None } else { Some(key) };
        Status { signed_in: true, remembered, account, problem, api_keys_page: API_KEYS_PAGE }
    }

    /// Forget the key on this computer. It stays valid on the Nexus website.
    pub fn sign_out(&self) -> Result<Status, String> {
        let _busy = self.start()?;
        let mut session = self.0.session.lock().unwrap();
        let only_in_memory = session.take().is_some();
        match self.0.store.delete() {
            Ok(()) => Ok(signed_out(None)),
            Err(_) if only_in_memory => Ok(signed_out(None)),
            Err(e) => Err(e),
        }
    }
}

fn signed_out(problem: Option<String>) -> Status {
    Status { signed_in: false, remembered: false, account: None, problem, api_keys_page: API_KEYS_PAGE }
}
