//! Keeps a mod list's settings as they were for the installed version.
//!
//! Modding-OpenMW.com only has the newest version, and MOMW Configurator always
//! asks for that one. After an update on the site it may want files the user
//! doesn't have. So the app keeps its own copy with the mod list, and hands it
//! to the configurator, which can be told to ask another address.

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::instance::{update, write_atomic, Instance};
use crate::lists::{self, ListMod};

/// From the latest details, not installed yet.
const DETAILS: &str = "list-details.json";
const INSTALLED: &str = "list-installed.json";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Saved {
    pub mod_list: String,
    pub version: String,
    /// The site's answers, unchanged: the load order and settings, and the mods.
    pub configs: String,
    pub mods: String,
}

impl Saved {
    pub fn mods(&self) -> Result<Vec<ListMod>, String> {
        lists::parse_mods(&self.mods)
    }
}

/// Lists that use the site's test version aren't kept: it has no version that
/// can be compared.
pub fn can_save(inst: &Instance) -> bool {
    !inst.record.beta && !inst.record.dev
}

fn file(inst: &Instance, name: &str) -> PathBuf {
    inst.paths().state.join(name)
}

/// `None` unless it is for this list and this version.
fn load(inst: &Instance, name: &str, version: Option<String>) -> Option<Saved> {
    if !can_save(inst) {
        return None;
    }
    let version = version?;
    let s: Saved = serde_json::from_slice(&fs::read(file(inst, name)).ok()?).ok()?;
    let right = s.mod_list == inst.record.mod_list && update::same(&s.version, &version);
    (right && s.mods().is_ok_and(|m| !m.is_empty()) && lists::is_configs(&s.configs)).then_some(s)
}

fn save(inst: &Instance, name: &str, s: &Saved) -> Result<(), String> {
    write_atomic(&file(inst, name), &serde_json::to_vec(s).map_err(|e| e.to_string())?)
}

/// Goes with details that were just fetched. Used once they are installed.
pub fn keep_details(inst: &Instance, s: &Saved) -> Result<(), String> {
    save(inst, DETAILS, s)
}

/// The details with this version are installed now.
pub fn installed(inst: &Instance, version: &str) {
    if load(inst, DETAILS, Some(version.into())).is_some() {
        let _ = fs::rename(file(inst, DETAILS), file(inst, INSTALLED));
    }
    // One that is for another version is never used, so nothing else to do.
}

/// What the next Install works with.
pub fn for_install(inst: &Instance) -> Option<Saved> {
    load(inst, DETAILS, update::details(inst)).or_else(|| load(inst, INSTALLED, update::base(inst)))
}

/// What fits the mods that are there now.
pub fn for_configure(inst: &Instance) -> Option<Saved> {
    if update::is_changing(inst) {
        return for_install(inst);
    }
    load(inst, INSTALLED, update::base(inst))
}

/// Make a copy for a list that has none, if the site still has its version.
pub fn catch_up(inst: &Instance) -> Option<Saved> {
    if !can_save(inst) || update::is_changing(inst) {
        return None;
    }
    let have = update::base(inst)?;
    let s = lists::fetch(&inst.record.mod_list).ok()?;
    if !update::same(&s.version, &have) {
        return None;
    }
    save(inst, INSTALLED, &s).ok()?;
    Some(s)
}

/// The list's mods, in the version Install works with. The newest if there is no copy.
pub fn mods(inst: &Instance) -> Result<Vec<ListMod>, String> {
    match for_install(inst) {
        Some(s) => s.mods(),
        None => lists::mods(&inst.record.mod_list),
    }
}

/// Answers MOMW Configurator with a saved copy, until dropped. Only programs on
/// this computer can reach it, and it only holds what the site shows everyone.
pub struct Server {
    at: SocketAddr,
    stop: Arc<AtomicBool>,
}

impl Server {
    pub fn start(s: &Saved) -> Result<Server, String> {
        let err = |e: std::io::Error| format!("Couldn't hand the saved mod list to MOMW Configurator: {e}.");
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(err)?;
        let at = listener.local_addr().map_err(err)?;
        let stop = Arc::new(AtomicBool::new(false));
        let (s, stopped) = (s.clone(), stop.clone());
        std::thread::spawn(move || {
            for c in listener.incoming() {
                if stopped.load(Ordering::SeqCst) {
                    return;
                }
                if let Ok(c) = c {
                    let _ = answer(c, &s);
                }
            }
        });
        Ok(Server { at, stop })
    }

    pub fn url(&self) -> String {
        format!("http://{}", self.at)
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // Wakes it up, so it sees that.
        let _ = TcpStream::connect_timeout(&self.at, Duration::from_secs(1));
    }
}

fn answer(mut c: TcpStream, s: &Saved) -> std::io::Result<()> {
    c.set_read_timeout(Some(Duration::from_secs(5)))?;
    c.set_write_timeout(Some(Duration::from_secs(5)))?;
    let mut from = BufReader::new(c.try_clone()?.take(16 * 1024));
    let mut first = String::new();
    from.read_line(&mut first)?;
    // All of it is read, or closing could cut off the answer.
    let mut line = String::new();
    while from.read_line(&mut line)? > 0 && !line.trim().is_empty() {
        line.clear();
    }
    let path = first.strip_prefix("GET ").and_then(|r| r.split([' ', '?']).next()).unwrap_or_default();
    let body = match path.trim_end_matches('/') {
        "/api/lists" => Some(serde_json::json!([s.mod_list]).to_string()),
        p if p == format!("/api/lists/{}", s.mod_list) => Some(s.mods.clone()),
        p if p == format!("/api/cfg-generator/{}", s.mod_list) => Some(s.configs.clone()),
        _ => None,
    };
    let (status, body) = body.map_or(("404 Not Found", "{}".into()), |b| ("200 OK", b));
    // It comes from a file, so nothing may end the line early.
    let version: String = s.version.chars().filter(char::is_ascii_graphic).collect();
    write!(
        c,
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nMOMW-Version: {version}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )?;
    c.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instance::{new_id, InstanceStore};

    fn sample(version: &str) -> Saved {
        Saved {
            mod_list: "starter".into(),
            version: version.into(),
            configs: format!(r#"{{"openmw_cfg":{{"content files":"content={version}.esp\n"}}}}"#),
            mods: r#"[{"category":"A","dir":"B","name":"The B","slug":"b"}]"#.into(),
        }
    }

    #[test]
    fn stays_with_the_installed_version() {
        let t = std::env::temp_dir().join(format!("momw-saved-{}", new_id()));
        let store = InstanceStore::load(t.join("app")).unwrap();
        let mut i = store.create_portable(&t.join("pb"), "T", "starter").unwrap();
        let version = |s: Option<Saved>| s.map(|s| s.version);
        let now = |i: &Instance| (version(for_configure(i)), version(for_install(i)));
        let is = |a: Option<&str>, b: Option<&str>| (a.map(String::from), b.map(String::from));
        assert_eq!(now(&i), is(None, None));

        // A first install, which is stopped and then finished.
        update::note_details(&i, Some("9.4".into())).unwrap();
        keep_details(&i, &sample("9.4")).unwrap();
        assert_eq!(now(&i), is(None, Some("9.4")));
        update::begin_changes(&i).unwrap();
        assert_eq!(now(&i), is(Some("9.4"), Some("9.4")));
        update::note_installed(&i).unwrap();
        assert_eq!(now(&i), is(Some("9.4"), Some("9.4")));

        // Newer details alone don't change what Configure uses.
        update::note_details(&i, Some("9.5".into())).unwrap();
        // The copy of the earlier details isn't taken for these.
        assert_eq!(now(&i), is(Some("9.4"), Some("9.4")));
        keep_details(&i, &sample("9.5")).unwrap();
        assert_eq!(now(&i), is(Some("9.4"), Some("9.5")));
        update::begin_changes(&i).unwrap();
        update::note_installed(&i).unwrap();
        assert_eq!(now(&i), is(Some("9.5"), Some("9.5")));

        // Installed without a copy, such as by an older version of this app.
        update::note_details(&i, Some("9.6".into())).unwrap();
        update::note_installed(&i).unwrap();
        assert_eq!(now(&i), is(None, None));

        // Damaged, or for something else.
        save(&i, INSTALLED, &sample("9.6")).unwrap();
        assert_eq!(now(&i).0.as_deref(), Some("9.6"));
        i.record.beta = true;
        assert_eq!(now(&i), is(None, None));
        i.record.beta = false;
        i.record.mod_list = "other".into();
        assert_eq!(now(&i), is(None, None));
        i.record.mod_list = "starter".into();
        save(&i, INSTALLED, &Saved { configs: "<html>".into(), ..sample("9.6") }).unwrap();
        assert_eq!(now(&i), is(None, None));
        fs::write(file(&i, INSTALLED), "{").unwrap();
        assert_eq!(now(&i), is(None, None));
        fs::remove_dir_all(t).unwrap();
    }

    #[test]
    fn answers_like_the_site() {
        let s = sample("9.4");
        let server = Server::start(&s).unwrap();
        assert!(server.url().starts_with("http://127.0.0.1:"));
        let get = |path: &str| {
            let mut c = TcpStream::connect(server.at).unwrap();
            write!(c, "GET {path} HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
            let mut out = String::new();
            c.read_to_string(&mut out).unwrap();
            out
        };
        assert!(get("/api/lists").ends_with("[\"starter\"]"));
        let a = get("/api/cfg-generator/starter");
        assert!(a.starts_with("HTTP/1.1 200") && a.contains("MOMW-Version: 9.4\r\n"), "{a}");
        assert!(a.ends_with(&s.configs));
        assert!(get("/api/cfg-generator/other").starts_with("HTTP/1.1 404"));
        let at = server.at;
        drop(server);
        std::thread::sleep(Duration::from_millis(200));
        assert!(TcpStream::connect_timeout(&at, Duration::from_millis(300)).is_err());
    }

    #[test]
    #[ignore]
    fn live_copy() {
        let s = lists::fetch("total-overhaul").unwrap();
        println!("{} {} {} {}", s.version, s.configs.len(), s.mods.len(), s.mods().unwrap().len());
    }
}
