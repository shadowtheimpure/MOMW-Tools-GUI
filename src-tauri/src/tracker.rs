//! Which downloads of a mod list are finished, told by the files on disk and
//! not by what umo says. Only reads.
//!
//! umo writes `archive-cache/<mod>/<file>_<version>.archive.part` and renames
//! it when the file is complete.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::Value;

use crate::process::capture;
use crate::umo::Umo;

/// Speed of one file is measured over this time.
const FILE_WINDOW: Duration = Duration::from_secs(8);
/// The same for all together. A file that didn't grow for this long isn't
/// downloading.
const WINDOW: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    Waiting,
    /// Part of it is here, but it isn't growing now.
    Started,
    Downloading,
    Done,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub name: String,
    pub state: State,
    pub done_bytes: u64,
    /// 0 if not known.
    pub total_bytes: u64,
    /// Was finished before this run.
    pub before: bool,
}

/// A file that is downloading now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Active {
    pub name: String,
    /// Only if the mod has several.
    pub file: Option<String>,
    pub done_bytes: u64,
    /// 0 if not known.
    pub total_bytes: u64,
    pub bytes_per_second: Option<u64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub mods_done: usize,
    pub mods_total: usize,
    pub done_bytes: u64,
    pub total_bytes: u64,
    /// Kept from before this run.
    pub mods_before: usize,
    pub parts_before: usize,
    pub bytes_before: u64,
    pub bytes_per_second: Option<u64>,
    /// Mods with a file that really went back to the start during this run.
    pub restarted: Vec<String>,
    pub rows: Vec<Row>,
    pub active: Vec<Active>,
}

/// Sizes at different times.
type Samples = VecDeque<(Instant, u64)>;

struct Want {
    name: String,
    file: String,
    archive: PathBuf,
    size: u64,
    /// The size must match exactly: there is nothing else to tell by.
    strict: bool,
    /// Unpacked and set up already, so umo doesn't need the download.
    installed: bool,
    before: bool,
    here: u64,
    done: bool,
    grew: Option<Instant>,
    speed: Samples,
}

pub struct Tracker {
    wants: Vec<Want>,
    names: HashMap<String, String>,
    parts_before: usize,
    bytes_before: u64,
    restarted: Vec<String>,
    speed: Samples,
}

fn note(s: &mut Samples, at: Instant, size: u64, window: Duration) {
    s.push_back((at, size));
    while s.len() > 2 && s[1].0 + window < at {
        s.pop_front();
    }
}

fn per_second(s: &Samples) -> Option<u64> {
    let (a, b) = (s.front()?, s.back()?);
    let secs = (b.0 - a.0).as_secs_f64();
    // Shorter would jump about too much.
    (secs >= 1.5).then(|| (b.1.saturating_sub(a.1) as f64 / secs) as u64)
}

/// Readable, if the real name isn't known: `MyMod` is `My Mod`.
fn spaced(s: &str) -> String {
    let mut out = String::new();
    let mut small = false;
    for c in s.chars() {
        if c.is_uppercase() && small {
            out.push(' ');
        }
        small = c.is_lowercase();
        out.push(c);
    }
    out
}

impl Tracker {
    /// `names`: real mod names by umo's, as far as known. Some differ (Tamriel
    /// Data HD), so they are labels only and don't tell what is on the list.
    /// `off`: mods umo skips.
    pub fn ask(
        umo: &Umo,
        mod_list: &str,
        names: HashMap<String, String>,
        off: &std::collections::HashSet<String>,
    ) -> Option<Tracker> {
        let query = |kind: &str| -> Option<Value> {
            let mut cmd = umo.command(None).ok()?;
            cmd.args(["cache", "query", kind, mod_list]);
            let out = capture(cmd, Duration::from_secs(20)).ok()?;
            // `null` if there are no records yet.
            serde_json::from_str(out.stdout[out.stdout.find('{')?..].trim()).ok()
        };
        let installed = query("installed").unwrap_or_default();
        Tracker::new(&query("synced")?, &installed, &umo.cache_dir().join("archive-cache"), names, off)
    }

    fn new(
        synced: &Value,
        installed: &Value,
        cache: &Path,
        names: HashMap<String, String>,
        off: &std::collections::HashSet<String>,
    ) -> Option<Tracker> {
        let mut wants = vec![];
        for (name, files) in synced.as_object()? {
            if off.contains(name) {
                continue;
            }
            for (file, data) in files.as_object().into_iter().flatten() {
                let g = data.get("generic_data").unwrap_or(&Value::Null);
                let num = |k: &str| g.get(k).and_then(Value::as_f64).unwrap_or(0.0) as u64;
                let version = g.get("version").and_then(Value::as_str).filter(|v| !v.is_empty());
                let file_name = match version {
                    Some(v) => format!("{file}_{v}.archive"),
                    None => format!("{file}.archive"),
                };
                let hash = g["hash"]["value"].as_str().is_some_and(|h| !h.is_empty());
                let exact = num("size_in_bytes");
                let is = |k: &str| installed[name][file][k].as_bool() == Some(true);
                wants.push(Want {
                    name: name.clone(),
                    file: file.clone(),
                    archive: cache.join(name).join(file_name),
                    size: if exact > 0 { exact } else { num("size_kb") * 1024 },
                    // umo goes by the checksum if there is one.
                    strict: exact > 0 && !hash,
                    installed: is("extracted") && is("actions_done"),
                    before: false,
                    here: 0,
                    done: false,
                    grew: None,
                    speed: Samples::new(),
                });
            }
        }
        if wants.is_empty() {
            return None;
        }
        let mut t = Tracker {
            wants,
            names,
            parts_before: 0,
            bytes_before: 0,
            restarted: vec![],
            speed: Samples::new(),
        };
        t.scan();
        for w in &mut t.wants {
            w.before = w.done;
            w.grew = None;
            // Where the first speed is measured from.
            w.speed.clear();
            w.speed.push_back((Instant::now(), w.here));
            t.bytes_before += w.here;
            t.parts_before += usize::from(!w.done && w.here > 0);
        }
        t.restarted.clear();
        t.speed.clear();
        Some(t)
    }

    /// Look at the files again.
    pub fn scan(&mut self) {
        let now = Instant::now();
        let mut total = 0;
        for w in &mut self.wants {
            // By path: a folder's listing can be out of date for open files.
            let size = |p: &Path| fs::symlink_metadata(p).ok().filter(|m| m.is_file()).map(|m| m.len());
            let whole = size(&w.archive).filter(|n| *n > 0 && (!w.strict || *n == w.size));
            let (done, here) = match whole {
                Some(n) => (true, n),
                None if w.installed => (true, w.size),
                None => {
                    let mut part = w.archive.clone().into_os_string();
                    part.push(".part");
                    (false, size(Path::new(&part)).unwrap_or(0))
                }
            };
            if here < w.here {
                // Very small parts are always begun again.
                let lost = w.done || w.here > 64 * 1024;
                if lost && !self.restarted.contains(&w.name) {
                    self.restarted.push(w.name.clone());
                }
            }
            if here != w.here {
                w.grew = Some(now);
            }
            if done {
                w.speed.clear();
            } else {
                if here < w.here {
                    w.speed.clear();
                }
                note(&mut w.speed, now, here, FILE_WINDOW);
            }
            (w.here, w.done) = (here, done);
            total += here;
        }
        note(&mut self.speed, now, total, WINDOW);
    }

    fn label(&self, name: &str) -> String {
        self.names.get(name).cloned().unwrap_or_else(|| spaced(name))
    }

    pub fn summary(&self) -> Summary {
        let mut mods: BTreeMap<&str, Vec<&Want>> = BTreeMap::new();
        for w in &self.wants {
            mods.entry(&w.name).or_default().push(w);
        }
        let now = Instant::now();
        let busy = |w: &Want| !w.done && w.grew.is_some_and(|t| now.duration_since(t) < WINDOW);
        let mut active: Vec<Active> = vec![];
        for files in mods.values() {
            for w in files.iter().filter(|w| busy(w)) {
                active.push(Active {
                    name: self.label(&w.name),
                    file: (files.len() > 1).then(|| spaced(&w.file)),
                    done_bytes: w.here,
                    total_bytes: if w.size == 0 { 0 } else { w.size.max(w.here) },
                    bytes_per_second: per_second(&w.speed),
                });
            }
        }
        active.sort_by_key(|a| a.name.to_lowercase());
        let mut rows: Vec<Row> = mods
            .into_iter()
            .map(|(name, files)| {
                let state = if files.iter().all(|w| w.done) {
                    State::Done
                } else if files.iter().any(|w| busy(w)) {
                    State::Downloading
                } else if files.iter().any(|w| w.here > 0) {
                    State::Started
                } else {
                    State::Waiting
                };
                Row {
                    name: self.label(name),
                    state,
                    done_bytes: files.iter().map(|w| w.here).sum(),
                    total_bytes: files.iter().map(|w| w.size.max(w.here)).sum(),
                    before: files.iter().all(|w| w.before),
                }
            })
            .collect();
        rows.sort_by_key(|r| r.name.to_lowercase());
        Summary {
            mods_done: rows.iter().filter(|r| r.state == State::Done).count(),
            mods_total: rows.len(),
            done_bytes: rows.iter().map(|r| r.done_bytes).sum(),
            total_bytes: rows.iter().map(|r| r.total_bytes).sum(),
            mods_before: rows.iter().filter(|r| r.before).count(),
            parts_before: self.parts_before,
            bytes_before: self.bytes_before,
            bytes_per_second: per_second(&self.speed),
            restarted: self.restarted.iter().map(|n| self.label(n)).collect(),
            rows,
            active,
        }
    }

    /// After a run nothing is downloading any more.
    pub fn finish(&mut self) -> Summary {
        self.scan();
        for w in &mut self.wants {
            w.grew = None;
        }
        self.speed.clear();
        self.summary()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instance::new_id;

    fn put(p: &Path, bytes: usize) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, vec![b'x'; bytes]).unwrap();
    }

    #[test]
    fn counts_what_is_on_disk() {
        let t = std::env::temp_dir().join(format!("momw-track-{}", new_id()));
        let synced = serde_json::json!({
            "GoodMod": {"a": {"generic_data": {"version": "1.0", "size_in_bytes": 100}}},
            "TwoFiles": {
                "a": {"generic_data": {"version": "1", "size_in_bytes": 50, "hash": {"value": "abc"}}},
                "b": {"generic_data": {"version": null, "size_kb": 2}},
            },
            "Half": {"a": {"generic_data": {"version": "3", "size_in_bytes": 200000}}},
            "Wrong": {"a": {"generic_data": {"version": "1", "size_in_bytes": 100}}},
            "Cleaned": {"a": {"generic_data": {"version": "1", "size_in_bytes": 10}}},
            "TurnedOff": {"a": {}},
        });
        let installed = serde_json::json!({"Cleaned": {"a": {"extracted": true, "actions_done": true}}});
        let names = ["GoodMod", "TwoFiles", "Half", "Wrong", "Cleaned", "TurnedOff"]
            .map(|n| (n.to_string(), format!("{n}!")))
            .into();
        let off = ["TurnedOff".to_string()].into();
        put(&t.join("GoodMod/a_1.0.archive"), 100);
        put(&t.join("TwoFiles/a_1.archive"), 50);
        put(&t.join("Half/a_3.archive.part"), 100_000);
        put(&t.join("Wrong/a_1.archive"), 99);
        let mut k = Tracker::new(&synced, &installed, &t, names, &off).unwrap();
        let s = k.summary();
        assert_eq!((s.mods_done, s.mods_total, s.mods_before, s.parts_before), (2, 5, 2, 1));
        assert_eq!(s.bytes_before, 100 + 50 + 100_000 + 10);
        let row = |s: &Summary, n: &str| s.rows.iter().find(|r| r.name == n).unwrap().clone();
        assert_eq!(row(&s, "Half!").state, State::Started);
        assert_eq!(row(&s, "Wrong!").state, State::Waiting);
        assert!(!row(&s, "TwoFiles!").before);

        // It goes on, and another one finishes.
        put(&t.join("Half/a_3.archive.part"), 150_000);
        put(&t.join("TwoFiles/b.archive"), 2048);
        k.scan();
        let s = k.summary();
        assert_eq!((s.mods_done, s.mods_before, row(&s, "Half!").state), (3, 2, State::Downloading));
        assert!(s.restarted.is_empty());
        fs::rename(t.join("Half/a_3.archive.part"), t.join("Half/x")).unwrap();
        put(&t.join("Half/a_3.archive.part"), 10);
        fs::remove_file(t.join("GoodMod/a_1.0.archive")).unwrap();
        k.scan();
        assert_eq!(k.summary().restarted, ["GoodMod!", "Half!"]);
        let s = k.finish();
        assert_eq!((s.mods_done, row(&s, "Half!").state), (2, State::Started));
        fs::remove_dir_all(t).unwrap();
    }

    #[test]
    fn measures_each_file() {
        let t0 = Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);
        let mut s = Samples::new();
        note(&mut s, at(0), 1000, FILE_WINDOW);
        assert_eq!(per_second(&s), None);
        note(&mut s, at(2), 5000, FILE_WINDOW);
        assert_eq!(per_second(&s), Some(2000));
        // It stops; old numbers are forgotten.
        for n in 2..10 {
            note(&mut s, at(n * 2), 5000, FILE_WINDOW);
        }
        assert_eq!(per_second(&s), Some(0));

        let t = std::env::temp_dir().join(format!("momw-track-{}", new_id()));
        let file = || serde_json::json!({"generic_data": {"version": "1", "size_in_bytes": 9_000_000}});
        let synced = serde_json::json!({"One": {"a": file()}, "Two": {"MainFile": file(), "b": file()}});
        put(&t.join("One/a_1.archive.part"), 1_000_000);
        let mut k = Tracker::new(&synced, &Value::Null, &t, HashMap::new(), &Default::default()).unwrap();
        assert!(k.summary().active.is_empty(), "not growing yet");
        std::thread::sleep(Duration::from_millis(1600));
        put(&t.join("One/a_1.archive.part"), 4_000_000);
        put(&t.join("Two/MainFile_1.archive.part"), 10);
        k.scan();
        let a = k.summary().active;
        assert_eq!(a.len(), 2);
        // What was there before doesn't count as speed.
        let speed = a[0].bytes_per_second.unwrap();
        assert!((600_000..1_900_000).contains(&speed), "{speed}");
        assert_eq!((a[0].file.as_deref(), a[1].file.as_deref()), (None, Some("Main File")));
        put(&t.join("One/a_1.archive"), 9_000_000);
        k.scan();
        assert_eq!(k.summary().active.len(), 1);
        assert!(k.finish().active.is_empty());
        fs::remove_dir_all(t).unwrap();
    }

    #[test]
    fn readable_names() {
        assert_eq!(spaced("PatchforPurists"), "Patchfor Purists");
        assert_eq!(spaced("OAABData"), "OAABData");
        assert!(Tracker::new(
            &serde_json::json!({}),
            &Value::Null,
            Path::new("x"),
            HashMap::new(),
            &Default::default()
        )
        .is_none());
    }

    /// Real records. MOMW_TEST_PACK, MOMW_TEST_INSTANCE (a copy of its
    /// `downloads` is enough) and MOMW_TEST_LIST.
    #[test]
    #[ignore]
    fn real_tracker() {
        let var = |n: &str| std::env::var(n).unwrap();
        let pack = PathBuf::from(var("MOMW_TEST_PACK"));
        let umo = Umo::in_folder(
            crate::domain::platform::Os::Windows,
            pack.join("umo.exe"),
            pack.join("tes3cmd.exe"),
            Path::new(&var("MOMW_TEST_INSTANCE")),
        );
        let t = Instant::now();
        let mut k = Tracker::ask(&umo, &var("MOMW_TEST_LIST"), HashMap::new(), &Default::default()).unwrap();
        println!("asked in {:?}", t.elapsed());
        let t = Instant::now();
        k.scan();
        println!("scanned in {:?}", t.elapsed());
        let mut s = k.summary();
        s.rows.truncate(5);
        println!("{s:#?}");
        let all = crate::lists::mods(&var("MOMW_TEST_LIST")).unwrap();
        let names: HashMap<_, _> =
            all.into_iter().map(|m| (crate::skip::sanitize(&m.name), m.name)).collect();
        for w in k.wants.iter().filter(|w| !names.contains_key(&w.name)) {
            println!("not on the list: {}", w.name);
        }
    }
}
