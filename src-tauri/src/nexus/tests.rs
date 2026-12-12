//! Fake keys and local servers only. Nothing here talks to Nexus.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use super::key::OsKeyStore;
use super::*;

const FAKE: &str = "FAKE-key-for-tests-0123456789+/==";

#[derive(Clone, Default)]
struct Memory {
    key: Arc<Mutex<Option<ApiKey>>>,
    broken: bool,
}

impl KeyStore for Memory {
    fn get(&self) -> Result<Option<ApiKey>, String> {
        Ok(self.key.lock().unwrap().clone())
    }
    fn set(&self, key: &ApiKey) -> Result<(), String> {
        if self.broken {
            return Err("no storage".into());
        }
        *self.key.lock().unwrap() = Some(key.clone());
        Ok(())
    }
    fn delete(&self) -> Result<(), String> {
        *self.key.lock().unwrap() = None;
        Ok(())
    }
}

/// Answers every request the same way, and reports what it was sent.
fn http(status: &'static str, body: String) -> (String, mpsc::Receiver<String>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/validate.json", l.local_addr().unwrap());
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        for s in l.incoming() {
            let mut s = s.unwrap();
            let mut buf = [0u8; 4096];
            let n = s.read(&mut buf).unwrap_or(0);
            let _ = tx.send(String::from_utf8_lossy(&buf[..n]).into_owned());
            let _ = write!(
                s,
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    (url, rx)
}

fn user(premium: bool) -> String {
    format!(
        r#"{{"user_id":1,"key":"{FAKE}","name":"Tester","email":"x@example.com","is_premium":{premium}}}"#
    )
}

/// A sign-in server: gets the hello, waits, then sends `reply` (or nothing).
fn ws(reply: Option<&'static str>, delay: Duration) -> (String, mpsc::Receiver<String>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("ws://{}", l.local_addr().unwrap());
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut s = tungstenite::accept(l.accept().unwrap().0).unwrap();
        tx.send(s.read().unwrap().into_text().unwrap().to_string()).unwrap();
        thread::sleep(delay);
        if let Some(r) = reply {
            let _ = s.send(tungstenite::Message::text(r));
        }
        let _ = s.read();
    });
    (url, rx)
}

fn nexus(store: &Memory, sso: &str, validate: &str) -> Nexus {
    Nexus::new(Box::new(store.clone()), Servers { sso: sso.into(), validate: validate.into() })
}

#[test]
fn keys_are_recognised_and_hidden() {
    assert!(ApiKey::parse(&format!("  {FAKE}\r\n")).is_some());
    for bad in
        ["", "short", "{\"error\":\"nope nope nope\"}", "has spaces in the middle", "line\nbreak0123456789"]
    {
        assert!(ApiKey::parse(bad).is_none(), "{bad}");
    }
    assert!(!format!("{:?}", ApiKey::parse(FAKE)).contains("FAKE"));
}

#[test]
fn signs_in_through_the_website() {
    let (sso, hello) = ws(Some(FAKE), Duration::from_secs(1));
    let (api, request) = http("200 OK", user(true));
    let store = Memory::default();
    let n = nexus(&store, &sso, &api);
    let mut page = String::new();
    let st = n.sign_in(&mut |u| page = u.into()).unwrap();

    assert_eq!(st.account, Some(Account { name: "Tester".into(), premium: true }));
    assert!(st.signed_in && st.remembered);
    let hello: serde_json::Value = serde_json::from_str(&hello.recv().unwrap()).unwrap();
    assert_eq!(hello["appid"], "umo");
    let id = hello["id"].as_str().unwrap();
    assert_eq!(page, format!("https://www.nexusmods.com/sso?id={id}&application=umo"));
    assert!(request.recv().unwrap().to_lowercase().contains(&format!("apikey: {}", FAKE.to_lowercase())));
    assert_eq!(n.key().unwrap().unwrap().secret(), FAKE);
    // What the UI gets never holds the key.
    assert!(!serde_json::to_string(&st).unwrap().contains(FAKE));
}

#[test]
fn free_accounts_and_sign_out() {
    let (api, _r) = http("200 OK", user(false));
    let store = Memory::default();
    let n = nexus(&store, "ws://127.0.0.1:9", &api);
    assert!(!n.use_key(FAKE).unwrap().account.unwrap().premium);
    assert!(!n.status(false).account.unwrap().premium);
    assert!(!n.sign_out().unwrap().signed_in);
    assert!(store.get().unwrap().is_none() && !n.status(false).signed_in);
}

#[test]
fn rejected_keys_are_not_saved() {
    let (sso, _h) = ws(Some(FAKE), Duration::ZERO);
    let (api, _r) = http("401 Unauthorized", format!("{{\"message\":\"bad {FAKE}\"}}"));
    let store = Memory::default();
    let n = nexus(&store, &sso, &api);
    for e in [n.sign_in(&mut |_| {}).unwrap_err(), n.use_key(FAKE).unwrap_err()] {
        assert!(e.contains("didn't accept") && !e.contains(FAKE), "{e}");
    }
    assert!(n.key().unwrap().is_none());
}

#[test]
fn errors_never_show_the_key() {
    let store = Memory::default();
    for (status, body) in [
        ("200 OK", format!("{{\"key\":\"{FAKE}\"}}")),
        ("200 OK", "<html>".into()),
        ("429 Too Many", String::new()),
        ("503 Down", FAKE.to_string()),
    ] {
        let (api, _r) = http(status, body);
        let e = nexus(&store, "ws://127.0.0.1:9", &api).use_key(FAKE).unwrap_err();
        assert!(!e.contains(FAKE), "{e}");
    }
    assert!(store.get().unwrap().is_none());
}

#[test]
fn the_key_does_not_follow_a_redirect() {
    let (other, other_requests) = http("200 OK", user(true));
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let api = format!("http://{}/", l.local_addr().unwrap());
    thread::spawn(move || {
        let mut s = l.accept().unwrap().0;
        let _ = s.read(&mut [0u8; 4096]);
        let _ = write!(s, "HTTP/1.1 302 Found\r\nLocation: {other}\r\nContent-Length: 0\r\n\r\n");
    });
    assert!(nexus(&Memory::default(), "ws://127.0.0.1:9", &api).use_key(FAKE).is_err());
    assert!(other_requests.recv_timeout(Duration::from_millis(300)).is_err());
}

#[test]
fn keeps_a_fresh_key_when_the_check_is_down() {
    let (sso, _h) = ws(Some(FAKE), Duration::ZERO);
    let n = nexus(&Memory::default(), &sso, "http://127.0.0.1:9/");
    let st = n.sign_in(&mut |_| {}).unwrap();
    assert!(st.signed_in && st.account.is_none() && st.problem.is_some());
}

#[test]
fn works_without_password_storage_until_closed() {
    let (api, _r) = http("200 OK", user(true));
    let store = Memory { broken: true, ..Memory::default() };
    let n = nexus(&store, "ws://127.0.0.1:9", &api);
    let st = n.use_key(FAKE).unwrap();
    assert!(st.signed_in && !st.remembered);
    assert!(n.key().unwrap().is_some() && store.get().unwrap().is_none());
    assert!(!n.sign_out().unwrap().signed_in && n.key().unwrap().is_none());
}

/// Like a password storage that shows its own password window: slow, and
/// counts how often it is asked. Its window can be refused.
#[derive(Clone, Default)]
struct Slow {
    asked: Arc<std::sync::atomic::AtomicUsize>,
    open: Arc<AtomicBool>,
    refused: Arc<AtomicBool>,
}

impl KeyStore for Slow {
    fn get(&self) -> Result<Option<ApiKey>, String> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        loop {
            if self.refused.swap(false, Ordering::SeqCst) {
                return Err("refused".into());
            }
            if self.open.load(Ordering::SeqCst) {
                return Ok(ApiKey::parse(FAKE));
            }
            thread::sleep(Duration::from_millis(20));
        }
    }
    fn set(&self, _: &ApiKey) -> Result<(), String> {
        Ok(())
    }
    fn delete(&self) -> Result<(), String> {
        Ok(())
    }
}

#[test]
fn the_password_storage_is_asked_once_and_not_waited_for_forever() {
    let store = Slow::default();
    let n = Nexus::waiting(Box::new(store.clone()), Servers::default(), Duration::from_millis(300));
    // Nobody has entered the storage's password yet. Screens that ask later
    // share the first wait instead of starting their own.
    let start = Instant::now();
    let both: Vec<_> = (0..2)
        .map(|i| {
            let n = n.clone();
            thread::sleep(Duration::from_millis(150 * i));
            thread::spawn(move || n.key())
        })
        .collect();
    for t in both {
        assert_eq!(t.join().unwrap().unwrap_err(), STORE_SLOW);
    }
    assert!(start.elapsed() < Duration::from_millis(450), "{:?}", start.elapsed());
    // Once the wait is over, nobody waits again, Try again included.
    let start = Instant::now();
    assert!(!n.status(false).signed_in && n.status(true).problem.as_deref() == Some(STORE_SLOW));
    assert!(start.elapsed() < Duration::from_millis(100), "{:?}", start.elapsed());
    store.open.store(true, Ordering::SeqCst);
    thread::sleep(Duration::from_millis(100));
    assert!(n.key().unwrap().is_some());
    assert!(n.key().unwrap().is_some());
    // Still the first window, answered once.
    assert_eq!(store.asked.load(Ordering::SeqCst), 1);
    n.sign_out().unwrap();
    assert!(n.key().unwrap().is_none());
}

#[test]
fn a_refused_password_window_is_shown_again_only_on_try_again() {
    let store = Slow::default();
    let n = Nexus::waiting(Box::new(store.clone()), Servers::default(), Duration::from_secs(5));
    store.refused.store(true, Ordering::SeqCst);
    assert_eq!(n.key().unwrap_err(), "refused");
    assert_eq!(n.status(false).problem.as_deref(), Some("refused"));
    assert_eq!(store.asked.load(Ordering::SeqCst), 1);
    store.open.store(true, Ordering::SeqCst);
    assert!(n.status(true).signed_in);
    assert_eq!(store.asked.load(Ordering::SeqCst), 2);
}

#[test]
fn cancel_is_quick_and_allows_another_try() {
    let (sso, _h) = ws(None, Duration::from_secs(30));
    let n = nexus(&Memory::default(), &sso, "http://127.0.0.1:9/");
    let other = n.clone();
    let start = Instant::now();
    let e = n
        .sign_in(&mut |_| {
            assert!(other.sign_in(&mut |_| {}).unwrap_err().contains("already running"));
            other.cancel();
        })
        .unwrap_err();
    assert!(e.contains("cancelled") && start.elapsed() < Duration::from_secs(3));
    assert!(n.start().is_ok());
}

#[test]
fn waiting_ends() {
    let (sso, _h) = ws(None, Duration::from_secs(30));
    let e = sso::get_key(&sso, &AtomicBool::new(false), Duration::from_secs(1), &mut |_| {}).unwrap_err();
    assert!(e.contains("in time"), "{e}");
    let (sso, _h) = ws(Some("not a key, sorry"), Duration::ZERO);
    let e = sso::get_key(&sso, &AtomicBool::new(false), WAIT_TEST, &mut |_| {}).unwrap_err();
    assert!(e.contains("isn't a key"), "{e}");
    let e = sso::get_key("ws://127.0.0.1:9", &AtomicBool::new(false), WAIT_TEST, &mut |_| {}).unwrap_err();
    assert!(e.contains("connect"), "{e}");
}

const WAIT_TEST: Duration = Duration::from_secs(10);

/// Uses this computer's password storage, under a test name, with a fake key.
#[test]
#[ignore]
fn os_password_storage_round_trip() {
    let s = OsKeyStore::new("com.momwtoolsgui.app.test");
    s.delete().unwrap();
    assert!(s.get().unwrap().is_none());
    s.set(&ApiKey::parse(FAKE).unwrap()).unwrap();
    assert_eq!(s.get().unwrap().unwrap().secret(), FAKE);
    s.delete().unwrap();
    assert!(s.get().unwrap().is_none());
}

/// TLS set-up only: the certificate is untrusted, so this must fail politely
/// and not crash.
#[test]
fn encrypted_connections_do_not_crash() {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    thread::spawn(move || {
        for s in l.incoming() {
            let mut s = s.unwrap();
            let _ = s.read(&mut [0u8; 4096]);
            let _ = s.write_all(b"not tls at all");
        }
    });
    let url = format!("wss://127.0.0.1:{port}");
    assert!(sso::get_key(&url, &AtomicBool::new(false), WAIT_TEST, &mut |_| {}).is_err());
    let url = format!("https://127.0.0.1:{port}/");
    assert!(account::check(&url, &ApiKey::parse(FAKE).unwrap()).is_err());
}
