//! Tests for Configure, its backups and its checks.

use super::*;
use crate::instance::{new_id, InstanceStore, Next};

struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn put(p: PathBuf, text: &str) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, text).unwrap();
}

struct T {
    t: Temp,
    store: InstanceStore,
    inst: Instance,
    platform: Platform,
    jobs: Jobs,
}

/// A small portable instance, with a pretend configurator if `script` is set.
#[cfg_attr(not(windows), allow(dead_code))]
fn new(script: &str) -> T {
    let t = Temp(std::env::temp_dir().join(format!("momw-conf-{}", new_id())));
    let root = t.0.join("pb");
    let store = InstanceStore::load(t.0.join("app")).unwrap();
    let inst = store.create_portable(&root, "T", "starter").unwrap();
    put(
        root.join("OpenMW/openmw.cfg"),
        "data-local=../userdata/data\nuser-data=../userdata\nconfig=../config\nresources=./resources\n",
    );
    for f in ["OpenMW/resources/vfs/builtin.omwscripts", "Morrowind/Data Files/Morrowind.esm"] {
        put(root.join(f), "");
    }
    put(root.join("Morrowind/Morrowind.ini"), "x");
    put(root.join("mods/starter/version.txt"), "1");
    put(root.join("config/openmw.cfg"), "data=../Morrowind/Data Files\n");
    put(root.join("config/settings.cfg"), "mine");
    fs::create_dir_all(root.join("userdata")).unwrap();
    let platform = crate::pack::current_platform().unwrap();
    let pack = t.0.join("pack");
    for (_, p) in inst.configurator_paths(&platform, &pack) {
        if !p.exists() {
            put(p, "x");
        }
    }
    let exe = inst.tool(&platform, &pack, ToolRole::Configurator);
    put(exe, script);
    let jobs = Jobs::load(t.0.join("app"));
    T { t, store, inst, platform, jobs }
}

#[test]
fn settings_can_be_put_back() {
    let t = new("");
    let cfg = t.t.0.join("pb/config");
    let b = backup::make(&t.inst).unwrap();
    assert_eq!(b.files, ["openmw.cfg", "settings.cfg"]);
    fs::write(cfg.join("settings.cfg"), "changed").unwrap();
    fs::write(cfg.join("shaders.yaml"), "new").unwrap();
    backup::restore(&t.inst, &b.id).unwrap();
    assert_eq!(fs::read_to_string(cfg.join("settings.cfg")).unwrap(), "mine");
    assert!(!cfg.join("shaders.yaml").exists());
    // What was replaced can be brought back too.
    let all = backup::list(&t.inst);
    assert_eq!(all.len(), 2);
    backup::restore(&t.inst, &all[0].id).unwrap();
    assert_eq!(fs::read_to_string(cfg.join("settings.cfg")).unwrap(), "changed");
    assert!(backup::restore(&t.inst, "../../x").is_err());
}

#[test]
fn missing_files_are_reported_and_can_be_left_out() {
    let t = new("");
    let file = t.t.0.join("pb/config/openmw.cfg");
    let text = "data=../Morrowind/Data Files\ncontent=Morrowind.esm\ncontent=gone.omwscripts\n";
    fs::write(&file, text).unwrap();
    assert_eq!(finish(&t.inst).unwrap().missing_files, ["content=gone.omwscripts"]);
    assert_eq!(t.store.list()[0].next, Next::Configure);
    assert!(leave_out_missing(&t.inst).unwrap().ok());
    assert_eq!(t.store.list()[0].next, Next::Play);
    let text = fs::read_to_string(&file).unwrap();
    assert!(text.contains("\n#content=gone.omwscripts") && text.contains("\ncontent=Morrowind.esm"));
    assert_eq!(backup::list(&t.inst).len(), 1);
}

#[test]
fn nothing_runs_if_a_file_is_missing() {
    let t = new("");
    fs::remove_file(t.t.0.join("pb/Morrowind/Morrowind.ini")).unwrap();
    let pack = t.t.0.join("pack");
    let req = Request {
        inst: &t.inst,
        platform: &t.platform,
        pack_dir: &pack,
        navmesh: false,
        skip: None,
        saved: None,
    };
    let e = run(&t.jobs, &req, &mut |_| {}).unwrap_err();
    assert!(e.contains("Morrowind.ini"), "{e}");
    assert!(backup::list(&t.inst).is_empty());
}

#[test]
fn a_failed_run_keeps_the_old_settings() {
    // Not a real program, so it can't start.
    let t = new("not a program");
    let pack = t.t.0.join("pack");
    let req = Request {
        inst: &t.inst,
        platform: &t.platform,
        pack_dir: &pack,
        navmesh: false,
        skip: None,
        saved: None,
    };
    let o = run(&t.jobs, &req, &mut |_| {}).unwrap();
    assert!(!o.ok && o.message.contains("put back"), "{o:?}");
    assert_eq!(fs::read_to_string(t.t.0.join("pb/config/settings.cfg")).unwrap(), "mine");
}

#[test]
fn only_one_standard_list_is_active() {
    let t = new("");
    let base = t.t.0.join("std list & more");
    let make = |name: &str| {
        let mut paths = t.inst.paths();
        paths.config = base.join("cfg");
        paths.user_data = base.join("cfg");
        paths.mods = base.join(name).join("mods");
        paths.state = base.join(name).join("state");
        put(paths.mods.join("starter/version.txt"), "1");
        put(paths.mods.join("starter/Mod/a.esp"), "");
        t.store.add_standard(name, "starter", paths).unwrap()
    };
    let (a, b) = (make("a"), make("ab"));
    let cfg = base.join("cfg/openmw.cfg");
    let set = |i: &Instance| {
        let dir = i.paths().mods.join("starter").join("Mod").to_string_lossy().replace('&', "&&");
        put(cfg.clone(), &format!("data=\"{dir}\"\ncontent=a.esp\n"));
    };
    let next = || -> Vec<(Next, bool)> {
        let l = t.store.list();
        l.iter().filter(|l| l.root.is_none()).map(|l| (l.next, l.active)).collect()
    };
    let (ready, not) = ((Next::Play, true), (Next::Configure, false));

    assert_eq!(next(), [not, not]);
    set(&a);
    let copy = backup::make(&a).unwrap();
    assert!(finish(&a).unwrap().ok());
    assert_eq!(next(), [ready, not]);
    // The other list takes over the settings.
    set(&b);
    assert!(finish(&b).unwrap().ok());
    assert_eq!(next(), [not, ready]);
    assert!(check_any(&a).unwrap().inactive && !check_any(&a).unwrap().ok());
    let before = fs::read(&cfg).unwrap();
    assert!(leave_out_missing(&a).is_err());
    assert_eq!(fs::read(&cfg).unwrap(), before);
    // Going back makes the first one active again.
    backup::restore(&a, &copy.id).unwrap();
    finish(&a).unwrap();
    assert_eq!(next(), [ready, not]);
    // The user's own settings, from before any list.
    put(cfg.clone(), "data=x\n");
    finish(&a).unwrap();
    assert_eq!(next(), [not, not]);
}

/// Real configurator on a real Portable folder; CHANGES its settings. Needs
/// MOMW_TEST_PACK and MOMW_TEST_INSTANCE. MOMW_TEST_STANDARD=<folder> sends
/// Standard settings there instead.
#[test]
#[ignore]
fn real_configure() {
    let var = |n: &str| std::env::var(n).map(PathBuf::from);
    let pack = var("MOMW_TEST_PACK").unwrap();
    let t = Temp(std::env::temp_dir().join(format!("momw-conf-{}", new_id())));
    let store = InstanceStore::load(t.0.join("app")).unwrap();
    let mut inst = store.open_portable(&var("MOMW_TEST_INSTANCE").unwrap()).unwrap();
    if let Ok(out) = var("MOMW_TEST_STANDARD") {
        let mut paths = inst.paths();
        paths.config = out.join("config");
        paths.user_data = out.join("user");
        paths.state = out.join("state");
        inst = store.add_standard("S", &inst.record.mod_list, paths).unwrap();
    }
    let jobs = Jobs::load(t.0.join("app"));
    let running = jobs.start("i", crate::install::Kind::Configure).unwrap();
    if let Ok(ms) = std::env::var("MOMW_TEST_STOP_MS") {
        let jobs = jobs.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(ms.parse().unwrap()));
            jobs.stop();
        });
    }
    let platform = crate::pack::current_platform().unwrap();
    let navmesh = std::env::var("MOMW_TEST_NAVMESH").is_ok();
    // MOMW_TEST_SKIP: mods to leave out, such as "Lighting/HarvestLights,...".
    // MOMW_TEST_ADD: files to add, with ";" between them.
    if let Ok(s) = std::env::var("MOMW_TEST_ADD") {
        for f in s.split(';') {
            println!("{:#?}", own::add(&inst, Path::new(f), Path::new("")).unwrap());
        }
    }
    let own = own::load(&inst).unwrap();
    let off = std::env::var("MOMW_TEST_SKIP").unwrap_or_default();
    let off: crate::skip::Off = off.split(',').filter(|s| !s.is_empty()).map(String::from).collect();
    let plan = (!off.is_empty() || !own.is_empty()).then(|| Plan {
        mods: crate::lists::mods(&inst.record.mod_list).unwrap(),
        off,
        own,
    });
    if let Some(p) = &plan {
        crate::skip::save(&inst, &p.off).unwrap();
    }
    // MOMW_TEST_SAVED: a saved copy of the list to use instead of the site.
    let saved = var("MOMW_TEST_SAVED").ok();
    let saved = saved.map(|f| serde_json::from_slice(&fs::read(f).unwrap()).unwrap());
    let req = Request {
        inst: &inst,
        platform: &platform,
        pack_dir: &pack,
        navmesh,
        skip: plan.as_ref(),
        saved: saved.as_ref(),
    };
    let mut events = 0;
    let o = run(&jobs, &req, &mut |_| events += 1).unwrap();
    drop(running);
    let s = jobs.snapshot();
    println!("{o:?}\nevents {events}\n{}\n{:#?}", s.log.join("\n"), s.report);
    println!("backups {}", backup::list(&inst).len());
    if std::env::var("MOMW_TEST_LEAVE_OUT").is_ok() {
        println!("after leaving out: {:#?}", leave_out_missing(&inst).unwrap());
    }
}

#[test]
fn says_what_a_tool_said() {
    let log = |lines: &[&str]| lines.iter().map(|l| l.to_string()).collect::<Vec<_>>();
    let locked = log(&[
        "2026/12/10 13:56:20 Running: GoCoverify!",
        "meshes/grass/a.nif <- /x/a.nif",
        "2026/12/10 13:56:20 Running: Lumenaire",
        "lumenaire: output directory is locked: /m/.luminaire.lock (if no Lumenaire process is running, remove this stale lock directory)",
        "2026/12/10 13:56:20 There was an error running Lumenaire",
        "2026/12/10 13:56:20 exit status 1",
    ]);
    let d = Done { code: Some(1), stopped: false, log: locked };
    assert_eq!(
        explain(&d),
        "Lumenaire failed: output directory is locked: /m/.luminaire.lock (if no Lumenaire process is running, \
         remove this stale lock directory) The messages are below."
    );
    // Without --verbose, or a tool that said nothing.
    let quiet = log(&[
        "2026/12/10 11:27:49 Running: Lumenaire",
        "2026/12/10 11:27:49 There was an error running Lumenaire",
        "2026/12/10 11:27:49 Re-run with `--verbose` for more detailed output",
    ]);
    let d = Done { code: Some(1), stopped: false, log: quiet };
    assert_eq!(explain(&d), "Lumenaire failed. The messages are below.");
    let library = log(&[
        "2026/12/13 10:00:00 Running: OpenMW INI Importer",
        "/g/OpenMW/openmw-iniimporter: error while loading shared libraries: libboost_program_options.so.1.83.0: cannot open shared object file: No such file or directory",
        "2026/12/13 10:00:00 There was an error running OpenMW INI Importer",
    ]);
    let e = explain(&Done { code: Some(1), stopped: false, log: library });
    assert!(e.contains("libboost_program_options.so.1.83.0") && e.contains("openmw.org"), "{e}");
    let missing = log(&[
        "x",
        "lumenaire: active plugin \"Gone.esp\" was not found in OpenMW data directories",
        "2026/12/10 1 There was an error running Lumenaire",
    ]);
    let (tool, why) = tool_error(&missing).unwrap();
    assert_eq!(
        (tool.as_str(), why.unwrap().as_str()),
        ("Lumenaire", "active plugin \"Gone.esp\" was not found in OpenMW data directories.")
    );
    assert!(tool_error(&log(&["2026/12/10 Fetching mod list configs"])).is_none());
    // As the real one writes it, for Standard lists.
    let real = log(&[
        "2026/12/25 12:03:57 Running: GoCoverify!",
        "gocoverify: content plugin A.esp: A.esp: file does not exist",
        "2026/12/25 12:03:57 There was an error running GoCoverify!",
    ]);
    let e = explain(&Done { code: Some(1), stopped: false, log: real });
    assert!(e.starts_with("GoCoverify stopped because A.esp isn't installed"), "{e}");
    let offline =
        log(&["2026/12/25 12:04:10 There was a problem getting mod list data", "2026/12/25 12:04:10 Get"]);
    let e = explain(&Done { code: Some(1), stopped: false, log: offline });
    assert!(e.contains("internet connection"), "{e}");
    // Started by the app itself, from a user's report. The mods were older than the list.
    let plugin = log(&[
        "Using groundcoverify config /g/state/groundcoverify.toml",
        "gocoverify: content plugin S3maphore.esp: S3maphore.esp: file does not exist",
    ]);
    let e = tool_failed("GoCoverify", tool_said("GoCoverify", &plugin));
    assert_eq!(
        e,
        "GoCoverify stopped because S3maphore.esp isn't installed, although the mod list uses it. The messages are below."
    );
}

#[test]
fn a_stale_lumenaire_lock_is_taken_away() {
    let t = new("");
    let p = t.inst.paths();
    let out = p.mods.join("starter/Tools/MOMWToolsPackCustom");
    let lock = out.join(LUMENAIRE_LOCK);
    fs::create_dir_all(&lock).unwrap();
    // A new one may belong to a running Lumenaire.
    clear_locks(&t.inst, Duration::from_secs(60));
    assert!(lock.is_dir());
    clear_locks(&t.inst, Duration::ZERO);
    assert!(!lock.exists() && out.is_dir());
    // Not one with anything in it.
    put(lock.join("x"), "x");
    clear_locks(&t.inst, Duration::ZERO);
    assert!(lock.join("x").is_file());
    // Also where the settings say the tools write.
    let elsewhere = t.t.0.join("pb/elsewhere/MOMWToolsPack");
    fs::create_dir_all(elsewhere.join(LUMENAIRE_LOCK)).unwrap();
    put(p.config.join("openmw.cfg"), "data=../elsewhere/MOMWToolsPack\n");
    clear_locks(&t.inst, Duration::ZERO);
    assert!(!elsewhere.join(LUMENAIRE_LOCK).exists());
}

#[test]
fn turned_off_flames_are_skipped() {
    let t = new("");
    let pack = t.t.0.join("pack");
    let flames = crate::lists::ListMod {
        category: "Lighting".into(),
        dir: "EnlightenedFlames".into(),
        name: ENLIGHTENED_FLAMES.into(),
        slug: "enlightened-flames".into(),
        folders: vec![],
        plugins: vec![],
    };
    let args = |off: &[String]| {
        let plan = Plan { mods: vec![flames.clone()], off: off.iter().cloned().collect(), own: vec![] };
        let req = Request {
            inst: &t.inst,
            platform: &t.platform,
            pack_dir: &pack,
            navmesh: false,
            skip: Some(&plan),
            saved: None,
        };
        let cmd = command(&req, Path::new("c.toml"), Path::new("tmp"), &[]);
        cmd.get_args().map(|a| a.to_string_lossy().into_owned()).collect::<Vec<_>>()
    };
    assert!(args(&[flames.key()]).contains(&"--skip-enlightened-flames".to_string()));
    assert!(!args(&["Other/Mod".into()]).iter().any(|a| a.contains("enlightened")));
    assert!(args(&[]).contains(&"--verbose".to_string()));
}
