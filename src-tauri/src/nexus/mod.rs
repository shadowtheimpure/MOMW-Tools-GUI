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
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;

use account::{Account, CheckError};
use key::{ApiKey, KeyStore};

pub const API_KEYS_PAGE: &str = "https://next.nexusmods.com/settings/api-keys";

/// How long to wait for the password storage, which may be asking the user
/// for its own password.
const STORE_WAIT: Duration = Duration::from_secs(90);
pub const STORE_SLOW: &str = "Your computer's password storage didn't answer. It may be waiting for you to \
     enter its own password (KWallet, GNOME Keyring or KeePassXC): look for its window, which may be behind this one, \
     then click Try again.";

/// The key as the password storage last gave it. Reading it can show the
/// storage's password window, so it is read once and not by two at a time.
/// Every screen shares one read and one wait.
#[derive(Default)]
struct Saved {
    known: Option<Option<ApiKey>>,
    /// When the read still waiting for the user began.
    asking: Option<Instant>,
    /// Why the last read failed. Kept until the user tries again, so that
    /// opening a screen doesn't show the storage's window again.
    failed: Option<String>,
}

impl Saved {
    /// What a sign-in or sign-out left. A read still waiting is outdated.
    fn set(&mut self, known: Option<Option<ApiKey>>) {
        *self = Saved { known, ..Saved::default() };
    }
}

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
    saved: Mutex<Saved>,
    /// Signalled when a read of the password storage ends.
    answered: Condvar,
    wait: Duration,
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
        Nexus::waiting(store, servers, STORE_WAIT)
    }

    fn waiting(store: Box<dyn KeyStore>, servers: Servers, wait: Duration) -> Nexus {
        Nexus(Arc::new(Inner {
            store,
            saved: Mutex::default(),
            answered: Condvar::new(),
            wait,
            servers,
            session: Mutex::default(),
            busy: AtomicBool::new(false),
            cancel: AtomicBool::new(false),
        }))
    }

    /// The saved key, for passing to umo.
    pub fn key(&self) -> Result<Option<ApiKey>, String> {
        self.read_key(false)
    }

    /// `again`: the user asked to try again, so a read that failed is
    /// tried again. A read still waiting for the user is never started twice.
    fn read_key(&self, again: bool) -> Result<Option<ApiKey>, String> {
        if let Some(k) = self.0.session.lock().unwrap().clone() {
            return Ok(Some(k));
        }
        let mut saved = self.0.saved.lock().unwrap();
        if let Some(k) = &saved.known {
            return Ok(k.clone());
        }
        let began = match saved.asking {
            Some(t) => t,
            None => {
                if let (Some(e), false) = (&saved.failed, again) {
                    return Err(e.clone());
                }
                let began = Instant::now();
                saved.asking = Some(began);
                saved.failed = None;
                let inner = self.0.clone();
                std::thread::spawn(move || {
                    let read = inner.store.get();
                    let mut saved = inner.saved.lock().unwrap();
                    // Unless a sign-in or sign-out came first.
                    if saved.asking == Some(began) {
                        match read {
                            Ok(k) => saved.known = Some(k),
                            Err(e) => saved.failed = Some(e),
                        }
                        saved.asking = None;
                    }
                    inner.answered.notify_all();
                });
                began
            }
        };
        // One wait, counted from when the storage was first asked.
        let end = began + self.0.wait;
        while saved.asking == Some(began) {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(STORE_SLOW.into());
            }
            saved = self.0.answered.wait_timeout(saved, left).unwrap().0;
        }
        match (saved.known.clone(), saved.failed.clone()) {
            (Some(k), _) => Ok(k),
            (None, Some(e)) => Err(e),
            // Signed in or out meanwhile, without the storage.
            (None, None) => {
                drop(saved);
                Ok(self.0.session.lock().unwrap().clone())
            }
        }
    }

    /// Whether the user is signed in, and as what. Asks Nexus.
    /// `again`: the user clicked Try again.
    pub fn status(&self, again: bool) -> Status {
        match self.read_key(again) {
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
        self.0.saved.lock().unwrap().set(remembered.then(|| Some(key.clone())));
        self.0.answered.notify_all();
        *session = if remembered { None } else { Some(key) };
        Status { signed_in: true, remembered, account, problem, api_keys_page: API_KEYS_PAGE }
    }

    /// Forget the key on this computer. It stays valid on the Nexus website.
    pub fn sign_out(&self) -> Result<Status, String> {
        let _busy = self.start()?;
        let mut session = self.0.session.lock().unwrap();
        let only_in_memory = session.take().is_some();
        let done = self.0.store.delete();
        self.0.saved.lock().unwrap().set(done.is_ok().then_some(None));
        self.0.answered.notify_all();
        match done {
            Ok(()) => Ok(signed_out(None)),
            Err(_) if only_in_memory => Ok(signed_out(None)),
            Err(e) => Err(e),
        }
    }
}

fn signed_out(problem: Option<String>) -> Status {
    Status { signed_in: false, remembered: false, account: None, problem, api_keys_page: API_KEYS_PAGE }
}
