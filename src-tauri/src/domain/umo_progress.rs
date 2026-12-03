//! Reads umo's progress lines (one JSON object per line). Undocumented, so
//! anything unknown is ignored.

use std::collections::{BTreeMap, HashMap};

use serde::Serialize;
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    #[default]
    Starting,
    Details,
    Downloading,
    Extracting,
    SettingUp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Stage {
    Details,
    Downloading,
    Downloaded,
    Extracting,
    Extracted,
    SettingUp,
    Done,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModRow {
    pub name: String,
    pub stage: Stage,
    pub done_bytes: u64,
    pub total_bytes: u64,
    /// Kept even if umo goes on with the mod afterwards.
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub phase: Phase,
    pub done: u64,
    pub total: u64,
    #[serde(skip)]
    rows: BTreeMap<String, ModRow>,
    /// Half-finished downloads from before: folder, file name, size. umo counts
    /// only what is left of them, and the same after a broken connection.
    #[serde(skip)]
    pub kept: Vec<(String, String, u64)>,
    /// Whole size by mod and file.
    #[serde(skip)]
    whole: HashMap<(String, String), u64>,
    /// True once umo did anything to a mod's files.
    #[serde(skip)]
    pub worked: bool,
}

impl Progress {
    pub fn rows(&self) -> Vec<ModRow> {
        self.rows.values().cloned().collect()
    }

    pub fn failed(&self) -> usize {
        self.rows.values().filter(|r| r.error.is_some()).count()
    }

    fn row(&mut self, name: &str) -> &mut ModRow {
        self.rows.entry(name.to_string()).or_insert_with(|| ModRow {
            name: name.to_string(),
            stage: Stage::Details,
            done_bytes: 0,
            total_bytes: 0,
            error: None,
        })
    }

    /// Never less than `left`.
    fn whole_size(&mut self, name: &str, file: &str, left: u64) -> u64 {
        let (folder, start) = (plain(name), plain(file));
        let kept = self
            .kept
            .iter()
            .find(|(d, f, _)| {
                *d == folder && f.strip_prefix(&start).is_some_and(|r| r.is_empty() || r.starts_with('_'))
            })
            .map_or(0, |k| k.2);
        let whole = self.whole.entry((name.to_string(), file.to_string())).or_insert(kept + left);
        *whole = left.max(*whole);
        *whole
    }

    fn enter(&mut self, phase: Phase) {
        if self.phase != phase {
            self.phase = phase;
            self.done = 0;
            self.total = 0;
        }
    }

    fn count(&mut self, done: bool, total: Option<u64>) {
        if let Some(t) = total {
            self.total = t;
            if done {
                self.done = (self.done + 1).min(t);
            }
        }
    }

    /// Returns false if the line isn't one of umo's.
    pub fn apply(&mut self, line: &str) -> bool {
        let Ok(v) = serde_json::from_str::<Value>(line.trim()) else { return false };
        let text = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("");
        let num = |k: &str| v.get(k).and_then(Value::as_f64).map(|n| n.max(0.0) as u64);
        let (action, state, name) = (text("action"), text("state"), text("mod"));
        if action.is_empty() || state.is_empty() {
            return false;
        }
        let total = num("total");
        let done = state == "done";

        if state == "error" {
            let why = match v.get("payload") {
                Some(Value::String(s)) => s.trim().chars().take(400).collect(),
                _ => String::new(),
            };
            if !name.is_empty() {
                let why = if why.is_empty() { "umo gave no reason.".into() } else { why };
                self.row(name).error = Some(why);
            }
            return true;
        }
        match action {
            "syncing_momw_data" => {
                self.enter(Phase::Details);
                self.done = num("n").unwrap_or(self.done);
                self.total = total.unwrap_or(self.total);
            }
            "syncing_mod_data" => {
                if state == "start" && self.total == 100 && self.rows.is_empty() {
                    // The first part counted to 100; now it's mods.
                    self.done = 0;
                }
                self.enter(Phase::Details);
                self.count(done, total);
                if !name.is_empty() {
                    self.row(name);
                }
            }
            "downloading" => {
                self.enter(Phase::Downloading);
                self.worked = true;
                if !name.is_empty() {
                    let n = num("n");
                    let r = self.row(name);
                    match state {
                        "done" => r.stage = Stage::Downloaded,
                        _ => {
                            r.stage = Stage::Downloading;
                            if state == "init" {
                                (r.done_bytes, r.total_bytes) = (0, 0);
                            }
                        }
                    }
                    if let (Some(n), Some(t)) = (n, total) {
                        let whole = self.whole_size(name, text("archive"), t);
                        let r = self.row(name);
                        (r.done_bytes, r.total_bytes) = (whole - t + n, whole);
                    }
                }
            }
            "extracting" => {
                self.enter(Phase::Extracting);
                self.worked = true;
                self.count(done, total);
                if !name.is_empty() {
                    let r = self.row(name);
                    r.stage = if done { Stage::Extracted } else { Stage::Extracting };
                }
            }
            "run_actions" => {
                self.enter(Phase::SettingUp);
                self.worked = true;
                self.count(done, total);
                if !name.is_empty() {
                    let r = self.row(name);
                    r.stage = if done { Stage::Done } else { Stage::SettingUp };
                }
            }
            _ => {}
        }
        true
    }
}

/// How umo writes a name in a path.
fn plain(name: &str) -> String {
    name.chars().filter(|c| !" -_()'.:".contains(*c)).collect()
}

/// Download size in bytes, from umo's saved details of a mod list.
pub fn download_bytes(synced: &Value) -> u64 {
    match synced {
        Value::Object(m) => m
            .iter()
            .map(|(k, v)| match k.as_str() {
                "generic_data" => {
                    let n = |k: &str| v.get(k).and_then(Value::as_f64).unwrap_or(0.0) as u64;
                    match n("size_in_bytes") {
                        0 => n("size_kb") * 1024,
                        b => b,
                    }
                }
                // Holds other numbers about the same file.
                "nexus_data" => 0,
                _ => download_bytes(v),
            })
            .sum(),
        _ => 0,
    }
}

/// A Nexus page umo asks for. Nothing else is ever opened.
pub fn is_nexus_page(url: &str) -> bool {
    parse_nexus_page(url).is_some()
}

/// Game and mod number of a page.
pub fn parse_nexus_page(url: &str) -> Option<(&str, &str)> {
    let rest = url.strip_prefix("https://www.nexusmods.com/")?;
    let (game, rest) = rest.split_once("/mods/")?;
    let (id, query) = rest.split_once("?tab=files&file_id=")?;
    let file = query.strip_suffix("&nmm=1")?;
    let digits = |s: &str| !s.is_empty() && s.len() < 12 && s.bytes().all(|b| b.is_ascii_digit());
    let plain = !game.is_empty() && game.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    (plain && digits(id) && digits(file)).then_some((game, id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_a_run() {
        let mut p = Progress::default();
        assert!(!p.apply("hello") && !p.apply("{}") && !p.apply("{\"action\":1}"));
        for l in [
            r#"{"action":"syncing_momw_data","state":"done","n":100,"total":100}"#,
            r#"{"action":"syncing_mod_data","state":"start","n":1,"total":2,"mod":"A"}"#,
            r#"{"action":"syncing_mod_data","state":"done","mod":"A"}"#,
            r#"{"action":"syncing_mod_data","state":"done","n":1,"total":2,"mod":"A"}"#,
        ] {
            assert!(p.apply(l));
        }
        assert_eq!((p.phase, p.done, p.total, p.worked), (Phase::Details, 1, 2, false));
        for l in [
            r#"{"action":"downloading","state":"init","mod":"A","archive":"a.7z"}"#,
            r#"{"action":"downloading","state":"status","n":5.0,"total":10,"mod":"A"}"#,
            r#"{"action":"downloading","state":"error","payload":"no link","mod":"B"}"#,
        ] {
            p.apply(l);
        }
        assert_eq!((p.rows()[0].done_bytes, p.rows()[0].total_bytes), (5, 10));
        assert_eq!(p.rows()[1].error.as_deref(), Some("no link"));
        for l in [
            r#"{"action":"extracting","state":"start","n":0,"total":2,"mod":"A"}"#,
            r#"{"action":"extracting","state":"done","mod":"A"}"#,
            r#"{"action":"extracting","state":"done","n":0,"total":2,"mod":"A"}"#,
            r#"{"action":"extracting","state":"done","n":1,"total":2,"mod":"B"}"#,
        ] {
            p.apply(l);
        }
        assert_eq!((p.done, p.total), (2, 2));
        p.apply(r#"{"action":"run_actions","state":"done","n":1,"total":1,"mod":"A"}"#);
        p.apply(r#"{"action":"run_actions","state":"complete"}"#);
        assert_eq!(p.rows()[0].stage, Stage::Done);
        // umo carries on with a failed mod; the error must stay visible.
        assert_eq!(p.failed(), 1);
    }

    #[test]
    fn a_continued_download_goes_on_where_it_was() {
        let mut p = Progress { kept: vec![("MyMod".into(), "Main7z_1.0".into(), 600)], ..Default::default() };
        let status = |n: u64, t: u64| {
            format!(
                r#"{{"action":"downloading","state":"status","n":{n},"total":{t},"mod":"My Mod","archive":"Main.7z"}}"#
            )
        };
        let at = |p: &Progress| (p.rows()[0].done_bytes, p.rows()[0].total_bytes);
        p.apply(r#"{"action":"downloading","state":"init","mod":"My Mod","archive":"Main.7z"}"#);
        p.apply(&status(100, 400));
        assert_eq!(at(&p), (700, 1000));
        // The connection broke; umo goes on.
        p.apply(&status(10, 300));
        assert_eq!(at(&p), (710, 1000));
        // It really started over.
        p.apply(&status(10, 1000));
        assert_eq!(at(&p), (10, 1000));
    }

    #[test]
    fn adds_up_sizes() {
        let v = serde_json::json!({"ModA": {"a7z": {"generic_data": {"size_in_bytes": 1000, "size_kb": 1},
            "nexus_data": {"size_in_bytes": 9999}}}, "ModB": {"b": {"generic_data": {"size_in_bytes": null, "size_kb": 2}}}});
        assert_eq!(download_bytes(&v), 3048);
    }

    #[test]
    fn only_nexus_pages() {
        let good = "https://www.nexusmods.com/morrowind/mods/19510?tab=files&file_id=1000&nmm=1";
        assert_eq!(parse_nexus_page(good), Some(("morrowind", "19510")));
        for bad in [
            "https://www.nexusmods.com/morrowind/mods/19510?tab=files&file_id=1000&nm",
            "https://www.nexusmods.com.evil.com/morrowind/mods/1?tab=files&file_id=1&nmm=1",
            "file:///C:/x.exe",
            "https://www.nexusmods.com/a b/mods/1?tab=files&file_id=1&nmm=1",
            "https://www.nexusmods.com/m/mods/1?tab=files&file_id=1&x=2&nmm=1",
        ] {
            assert!(!is_nexus_page(bad), "{bad}");
        }
    }
}
