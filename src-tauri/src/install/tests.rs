//! A pretend umo (a small script) and a fake key. Nothing here uses Nexus.
#![cfg(windows)]

use super::*;
use crate::domain::platform::Os;
use crate::downloads::{self, Records, Which};
use crate::instance::{InstanceStore, Next};
use crate::lists::ListMod;
use crate::process::capture;
use crate::skip;

const FAKE: &str = "FAKE-key-for-tests-0123456789+/==";
const PAGE: &str = "https://www.nexusmods.com/morrowind/mods/12?tab=files&file_id=34&nmm=1";

struct T {
    dir: PathBuf,
    umo: Umo,
    jobs: Jobs,
}

impl Drop for T {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn new(script: &str) -> T {
    let dir = std::env::temp_dir().join(format!("momw-inst-{}", crate::instance::new_id()));
    fs::create_dir_all(&dir).unwrap();
    let exe = dir.join("umo.cmd");
    fs::write(&exe, format!("@echo off\r\n{}\r\n", script.trim().replace('\n', "\r\n"))).unwrap();
    let umo = Umo::in_folder(Os::Windows, exe.clone(), exe, &dir.join("s"));
    let jobs = Jobs::load(dir.join("app"));
    T { dir, umo, jobs }
}

fn go(t: &T, kind: Kind, pages: &mut Vec<String>) -> Result<Outcome, String> {
    let key = ApiKey::parse(FAKE).unwrap();
    let names = [(("morrowind".to_string(), "12".to_string()), "Nice Mod".to_string())].into();
    // Premium, so the real Nexus link setting is never touched by tests.
    let req = Request {
        kind,
        umo: &t.umo,
        key: &key,
        mod_list: "my-list",
        beta: false,
        premium: true,
        names,
        track: false,
        mod_names: HashMap::new(),
        skip: None,
    };
    let _running = t.jobs.start("i", kind)?;
    run(&t.jobs, &req, &mut |_| {}, &mut |u| pages.push(u.into()))
}

/// Installs share umo's port, so they can't overlap.
static PORT: Mutex<()> = Mutex::new(());

#[test]
fn reports_progress_failures_and_hides_the_key() {
    let _p = PORT.lock().unwrap_or_else(|e| e.into_inner());
    let t = new(r#"
echo {"action":"downloading","state":"init","mod":"A"}
echo {"action":"downloading","state":"done","mod":"A"}
echo {"action":"downloading","state":"error","payload":"gone","mod":"B"}
echo {"action":"run_actions","state":"done","n":1,"total":1,"mod":"A"}
echo problem with %UMO_NEXUS_API_KEY% 1>&2
echo args %* temp %TEMP% 1>&2
"#);
    let o = go(&t, Kind::Install, &mut vec![]).unwrap();
    assert!(!o.ok && o.message.starts_with("1 mod failed"), "{o:?}");
    assert!(o.details.contains("(hidden)") && !o.details.contains(FAKE), "{o:?}");
    assert!(o.details.contains("install my-list --no-gui"), "{o:?}");
    // Temporary files stay inside too.
    assert!(o.details.contains(&*t.dir.join("s").join("tmp").to_string_lossy()), "{o:?}");
    let s = t.jobs.snapshot();
    assert!(!s.running && s.mods.len() == 2 && s.mods[1].error.is_some());
}

#[test]
fn success_needs_umos_own_mark() {
    let _p = PORT.lock().unwrap_or_else(|e| e.into_inner());
    let line = r#"echo {"action":"extracting","state":"done","n":0,"total":1,"mod":"A"}"#;
    let t = new(line);
    let o = go(&t, Kind::Install, &mut vec![]).unwrap();
    assert!(!o.ok && o.message.contains("aren't finished"), "{o:?}");
    let t = new(&format!(
        "{line}\nmkdir \"%UMO_BASEPATH%\\my-list\"\necho 1 > \"%UMO_BASEPATH%\\my-list\\version.txt\""
    ));
    assert!(go(&t, Kind::Install, &mut vec![]).unwrap().ok);
    // Run again with nothing left to do.
    fs::write(t.dir.join("umo.cmd"), "@exit /b 0").unwrap();
    assert!(go(&t, Kind::Install, &mut vec![]).unwrap().ok);
    let t = new("exit /b 2");
    assert!(go(&t, Kind::Install, &mut vec![]).unwrap().message.contains("details first"));
}

#[test]
fn shows_the_page_to_click() {
    let _p = PORT.lock().unwrap_or_else(|e| e.into_inner());
    let t = new(&format!("<nul set /p =\"{PAGE}\"> .umo-url\nping -n 3 127.0.0.1 >nul"));
    let mut pages = vec![];
    let key = ApiKey::parse(FAKE).unwrap();
    let names = [(("morrowind".to_string(), "12".to_string()), "Nice Mod".to_string())].into();
    let req = Request {
        kind: Kind::Install,
        umo: &t.umo,
        key: &key,
        mod_list: "l",
        beta: false,
        premium: true,
        names,
        track: false,
        mod_names: HashMap::new(),
        skip: None,
    };
    let running = t.jobs.start("i", Kind::Install).unwrap();
    let mut seen = None;
    run(&t.jobs, &req, &mut |s| seen = s.page.or(seen.take()), &mut |u| pages.push(u.to_string())).unwrap();
    assert_eq!(pages, [PAGE]);
    assert_eq!(seen.unwrap().name.as_deref(), Some("Nice Mod"));
    assert!(t.jobs.start("i", Kind::Install).is_err(), "two runs at once");
    drop(running);
    assert!(t.jobs.start("i", Kind::Install).is_ok() && t.jobs.snapshot().page.is_none());
}

#[test]
fn stop_ends_everything_umo_started() {
    let _p = PORT.lock().unwrap_or_else(|e| e.into_inner());
    // The inner command keeps writing as long as it lives.
    let t = new("cmd /c \"for /l %%i in (1,1,60) do (echo x>> beat.txt & ping -n 2 127.0.0.1 >nul)\"");
    let jobs = t.jobs.clone();
    let beat = t.umo.dir().join("beat.txt");
    let beat2 = beat.clone();
    let stopper = std::thread::spawn(move || {
        let until = Instant::now() + Duration::from_secs(10);
        while !beat2.exists() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(50));
        }
        jobs.stop();
    });
    let start = Instant::now();
    let o = go(&t, Kind::Install, &mut vec![]).unwrap();
    stopper.join().unwrap();
    assert!(!o.ok && o.message.starts_with("Stopped"), "{o:?}");
    assert!(start.elapsed() < Duration::from_secs(9), "{:?}", start.elapsed());
    let size = || fs::metadata(&beat).unwrap().len();
    let a = size();
    std::thread::sleep(Duration::from_millis(2500));
    assert_eq!(a, size(), "a program started by umo is still running");
}

#[test]
fn a_busy_port_is_explained() {
    let _p = PORT.lock().unwrap_or_else(|e| e.into_inner());
    let l = TcpListener::bind(nxm::UMO);
    let t = new("exit /b 0");
    let e = go(&t, Kind::Install, &mut vec![]).unwrap_err();
    assert!(e.contains("6666"), "{e}");
    drop(l);
}

#[test]
fn a_second_copy_of_the_app_waits() {
    let t = new("exit /b 0");
    let other = Jobs::load(t.dir.join("app"));
    let running = t.jobs.start("i", Kind::Details).unwrap();
    assert!(other.start("i", Kind::Details).is_err());
    drop(running);
    assert!(other.start("i", Kind::Details).is_ok());
}

/// Real umo, no network: put sizes in, read them back. Set MOMW_TEST_PACK.
#[test]
#[ignore]
fn real_umo_sizes() {
    let pack = PathBuf::from(std::env::var("MOMW_TEST_PACK").expect("set MOMW_TEST_PACK"));
    let mut t = new("exit /b 0");
    t.umo = Umo::in_folder(Os::Windows, pack.join("umo.exe"), pack.join("tes3cmd.exe"), &t.dir.join("s"));
    let key = ApiKey::parse(FAKE).unwrap();
    let mut cmd = t.umo.command(None).unwrap();
    cmd.args([
        "cache",
        "patch",
        "synced",
        "my-list",
        r#"{"M":{"a":{"generic_data":{"size_in_bytes":1000}}}}"#,
    ]);
    let out = capture(cmd, Duration::from_secs(60)).unwrap();
    println!("{:?} {} {}", out.code(), out.stdout, out.stderr);
    let req = Request {
        kind: Kind::Details,
        umo: &t.umo,
        key: &key,
        mod_list: "my-list",
        beta: false,
        premium: true,
        names: HashMap::new(),
        track: false,
        mod_names: HashMap::new(),
        skip: None,
    };
    let s = read_sizes(&req).unwrap();
    assert_eq!((s.download_bytes, s.mods_bytes), (1200, 2220));
}

#[test]
fn turned_off_mods_dont_have_to_be_there() {
    let wanted = serde_json::json!({"Good": {"a": {}, "b": {}}, "Off": {"c": {}}});
    let file = serde_json::json!({"extracted": true, "actions_done": true});
    let there = serde_json::json!({"Good": {"a": file, "b": file}});
    let off = std::collections::HashSet::from(["Off".to_string()]);
    assert!(all_finished(&wanted, &there, &off));
    assert!(!all_finished(&wanted, &there, &Default::default()));
    let half = serde_json::json!({"Good": {"a": file, "b": {"extracted": true, "actions_done": false}}});
    assert!(!all_finished(&wanted, &half, &off));
    assert!(!all_finished(&serde_json::json!({}), &there, &off));
}

/// A pretend update of a whole list: one mod changes, one is new, one is taken
/// off the list, and one stays the same.
struct Update {
    t: T,
    store: InstanceStore,
    inst: Instance,
}

const DL: &str = r#"echo {"action":"downloading","state":"init","mod":"Changed","archive":"a"}"#;

fn record(version: &str, done: bool) -> serde_json::Value {
    let mut r = serde_json::json!({"generic_data": {"version": version, "size_in_bytes": 1}});
    if done {
        r["extracted"] = true.into();
        r["actions_done"] = true.into();
    }
    r
}

impl Update {
    /// Installed at 9.4.2-1, configured, with saves and downloads.
    fn new() -> Update {
        let mut t = new("");
        let store = InstanceStore::load(t.dir.join("reg")).unwrap();
        let inst = store.create_portable(&t.dir.join("pb"), "T", "my-list").unwrap();
        let exe = t.dir.join("umo.cmd");
        // The same folders as the list.
        t.umo = Umo::in_folder(Os::Windows, exe.clone(), exe, &t.dir.join("pb"));
        let p = inst.paths();
        for (f, text) in [
            (p.mods.join("my-list/version.txt"), "9.4.2-1"),
            (p.state.join("configured.json"), "{}"),
            (p.user_data.join("saves/Hero/one.omwsave"), "save"),
        ] {
            fs::create_dir_all(f.parent().unwrap()).unwrap();
            fs::write(f, text).unwrap();
        }
        let u = Update { t, store, inst };
        for f in ["Changed/a_1", "Same/a_1", "Removed/a_1"] {
            u.archive(f);
        }
        u.installed(serde_json::json!({
            "Changed": {"a": record("1", true)}, "Same": {"a": record("1", true)}, "Removed": {"a": record("1", true)},
        }));
        u.put("momw", serde_json::json!({"mods_by_name": {"Changed": {}, "Same": {}, "Added": {}}}));
        // umo keeps "Removed" here.
        u.put(
            "synced",
            serde_json::json!({
                "Changed": {"a": record("2", false)}, "Same": {"a": record("1", false)},
                "Added": {"a": record("1", false)}, "Removed": {"a": record("1", false)},
            }),
        );
        u.umo("exit /b 0");
        u
    }

    fn put(&self, kind: &str, v: serde_json::Value) {
        fs::write(self.t.dir.join(format!("{kind}.json")), v.to_string()).unwrap();
    }

    fn installed(&self, v: serde_json::Value) {
        self.put("installed", v);
    }

    /// After the update.
    fn all_installed(&self) {
        self.installed(serde_json::json!({
            "Changed": {"a": record("2", true)}, "Same": {"a": record("1", true)},
            "Added": {"a": record("1", true)}, "Removed": {"a": record("1", true)},
        }));
    }

    fn archive(&self, name: &str) {
        let f = self.t.umo.cache_dir().join("archive-cache").join(format!("{name}.archive"));
        fs::create_dir_all(f.parent().unwrap()).unwrap();
        fs::write(f, "x").unwrap();
    }

    /// Answers questions about its records, and does this for an install.
    fn umo(&self, script: &str) {
        let text = format!(
            "@echo off\nif \"%1\"==\"cache\" (\ntype \"{}\\%3.json\"\nexit /b 0\n)\nif \"%1\"==\"sync\" exit /b 0\n{script}\n",
            self.t.dir.display()
        );
        fs::write(self.t.dir.join("umo.cmd"), text.replace('\n', "\r\n")).unwrap();
    }

    fn version_txt(&self) -> String {
        format!("echo 9.5> \"{}\"", self.inst.paths().mods.join("my-list/version.txt").display())
    }

    fn go(&self, kind: Kind, plan: Option<&Plan>) -> Outcome {
        let key = ApiKey::parse(FAKE).unwrap();
        let req = Request {
            kind,
            umo: &self.t.umo,
            key: &key,
            mod_list: "my-list",
            beta: false,
            premium: true,
            names: HashMap::new(),
            track: true,
            mod_names: HashMap::new(),
            skip: plan,
        };
        let _running = self.t.jobs.start("i", kind).unwrap();
        let version = Some("9.5".to_string());
        run_for(&self.inst, version, &self.t.jobs, &req, &mut |_| {}, &mut |_| {}).unwrap()
    }

    fn details(&self) {
        assert!(self.go(Kind::Details, None).ok);
    }

    /// What the app shows: the next step, and whether 9.5 is an update.
    fn shows(&self) -> (Next, update::Status) {
        let have = update::installed(&self.inst).unwrap();
        (self.store.list()[0].next, update::status(&self.inst, &have, "9.5", true))
    }

    fn save_is_there(&self) -> bool {
        self.inst.paths().user_data.join("saves/Hero/one.omwsave").is_file()
    }
}

#[test]
fn an_update_from_start_to_end() {
    let _p = PORT.lock().unwrap_or_else(|e| e.into_inner());
    let u = Update::new();
    assert_eq!(u.shows(), (Next::Play, update::Status::Available));
    u.details();
    assert_eq!(u.shows(), (Next::Play, update::Status::Available), "details alone change nothing");
    // The mod that was taken off the list isn't counted.
    let s = u.t.jobs.snapshot().sizes.unwrap();
    assert_eq!(s.download_bytes, 3);

    // umo fails part-way.
    u.umo(&format!("{DL}\nexit /b 1"));
    assert!(!u.go(Kind::Install, None).ok);
    assert_eq!(u.shows(), (Next::Install, update::Status::Available));
    let d = u.t.jobs.snapshot().downloads.unwrap();
    assert_eq!((d.mods_done, d.mods_total), (1, 3), "only Same is finished");

    // It goes on and finishes.
    for f in ["Changed/a_2", "Added/a_1"] {
        u.archive(f);
    }
    u.all_installed();
    u.umo(&format!("{DL}\n{}", u.version_txt()));
    assert!(u.go(Kind::Install, None).ok);
    assert_eq!(u.shows(), (Next::Configure, update::Status::Current));
    assert_eq!(u.t.jobs.snapshot().downloads.unwrap().mods_done, 3);
    assert!(u.save_is_there());

    // Only what the list no longer uses is old.
    let r = Records::ask(&u.t.umo, "my-list").unwrap();
    assert_eq!(downloads::delete(&u.t.umo.cache_dir(), Which::Old, Some(&r)).unwrap().bytes, 2);
    let there = |f: &str| u.t.umo.cache_dir().join("archive-cache").join(format!("{f}.archive")).exists();
    assert!(there("Changed/a_2") && there("Same/a_1") && there("Added/a_1"));
    assert!(!there("Changed/a_1") && !there("Removed/a_1"));
}

#[test]
fn an_update_that_changes_no_mod_still_asks_for_configure() {
    let _p = PORT.lock().unwrap_or_else(|e| e.into_inner());
    let u = Update::new();
    u.details();
    // umo says nothing is left to do, and leaves version.txt alone.
    assert!(u.go(Kind::Install, None).ok);
    assert_eq!(u.shows(), (Next::Configure, update::Status::Current));
    // Installing again without an update changes nothing.
    fs::write(u.inst.paths().state.join("configured.json"), "{}").unwrap();
    assert!(u.go(Kind::Install, None).ok);
    assert_eq!(u.shows(), (Next::Play, update::Status::Current));
    u.details();
    assert!(u.go(Kind::Install, None).ok);
    assert_eq!(u.shows(), (Next::Play, update::Status::Current));
}

#[test]
fn stopping_an_update_and_going_on() {
    let _p = PORT.lock().unwrap_or_else(|e| e.into_inner());
    let u = Update::new();
    u.details();
    u.umo(&format!("{DL}\nping -n 30 127.0.0.1 >nul"));
    let jobs = u.t.jobs.clone();
    let stopper = std::thread::spawn(move || {
        let until = Instant::now() + Duration::from_secs(15);
        while !jobs.snapshot().progress.worked && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(50));
        }
        jobs.stop();
    });
    let o = u.go(Kind::Install, None);
    stopper.join().unwrap();
    assert!(!o.ok && o.message.starts_with("Stopped"), "{o:?}");
    assert_eq!(u.shows(), (Next::Install, update::Status::Available));
    // The app was closed and opened again in between.
    let store = InstanceStore::load(u.t.dir.join("reg")).unwrap();
    assert_eq!(store.list()[0].next, Next::Install);
    u.all_installed();
    u.umo(&format!("{DL}\n{}", u.version_txt()));
    assert!(u.go(Kind::Install, None).ok);
    assert_eq!(u.shows(), (Next::Configure, update::Status::Current));
    assert!(u.save_is_there());
}

#[test]
fn an_update_keeps_mods_off_and_own_mods() {
    let _p = PORT.lock().unwrap_or_else(|e| e.into_inner());
    let u = Update::new();
    let m = |dir: &str| ListMod {
        category: "C".into(),
        dir: dir.into(),
        name: dir.into(),
        slug: "x".into(),
        folders: vec![],
        plugins: vec![],
    };
    let mine = u.t.dir.join("My Mod/textures");
    fs::create_dir_all(&mine).unwrap();
    fs::write(mine.join("x.dds"), "mine").unwrap();
    let own = crate::own::add(&u.inst, &u.t.dir.join("My Mod"), Path::new("")).unwrap();
    let mut all = vec![own.clone()];
    all[0].place = crate::own::Place { at: crate::own::At::After, key: "C/Removed".into() };
    crate::own::save(&u.inst, &all).unwrap();
    let off: skip::Off = ["C/Added".to_string(), "C/OldName".to_string()].into();
    skip::save(&u.inst, &off).unwrap();
    skip::applied(&u.inst);
    let plan = Plan {
        mods: vec![m("Changed"), m("Same"), m("Added")],
        off: skip::load(&u.inst),
        own: crate::own::load(&u.inst).unwrap(),
    };

    // umo leaves the mod that is off out, and writes version.txt.
    u.details();
    u.umo(&format!("{DL}\necho args %* 1>&2\n{}", u.version_txt()));
    let o = u.go(Kind::Install, Some(&plan));
    assert!(o.ok && o.details.contains("--skip Added"), "{o:?}");
    assert_eq!(u.shows(), (Next::Configure, update::Status::Current));
    assert_eq!(skip::load(&u.inst), off);
    assert_eq!(crate::own::load(&u.inst).unwrap(), all);
    assert!(crate::own::home(&u.inst).join(&own.dir).join("textures/x.dds").is_file());
    assert_eq!(u.t.jobs.snapshot().downloads.unwrap().mods_total, 2, "without the mod that is off");

    // Choices that no longer fit are named.
    let told = plan.outdated();
    assert!(told.len() == 2 && told[0].contains("C/OldName") && told[1].contains("C/Removed"), "{told:?}");
    skip::forget_gone(&u.inst, &[]).unwrap();
    assert_eq!(skip::load(&u.inst).len(), 2, "no list, nothing to compare with");
    skip::forget_gone(&u.inst, &plan.mods).unwrap();
    assert_eq!(skip::load(&u.inst), ["C/Added".to_string()].into());
    assert!(!skip::is_pending(&u.inst));
}

#[test]
fn an_update_umo_wrote_no_mark_for() {
    let _p = PORT.lock().unwrap_or_else(|e| e.into_inner());
    let u = Update::new();
    fs::remove_file(u.inst.paths().mods.join("my-list/version.txt")).unwrap();
    let plan = Plan { mods: vec![], off: ["C/x".to_string()].into(), own: vec![] };
    // Changed is still the old version, although it counts as installed.
    let half = serde_json::json!({
        "Changed": {"a": record("1", true)}, "Same": {"a": record("1", true)}, "Added": {"a": record("1", true)},
    });
    u.installed(half);
    assert!(!u.go(Kind::Install, Some(&plan)).ok);
    // Removed isn't there, and isn't needed.
    let whole = serde_json::json!({
        "Changed": {"a": record("2", true)}, "Same": {"a": record("1", true)}, "Added": {"a": record("1", true)},
    });
    u.installed(whole);
    assert!(u.go(Kind::Install, Some(&plan)).ok);
}
