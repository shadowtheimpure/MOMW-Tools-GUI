use super::*;
use crate::domain::platform::Os;
use crate::instance::{InstancePaths, InstanceStore};
use serde_json::json;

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

fn file(to: &str, done: bool) -> Value {
    json!({"downloaded": true, "extracted": true, "actions_done": done,
        "generic_data": {"version": "1"}, "mod_data": {"extract_to": to}, "wrapper": {"path": "C:/old/x"}})
}

/// A partial setup of `starter`, next to another list, and a new list.
struct Setup {
    _t: Temp,
    mods: PathBuf,
    cache: PathBuf,
    inst: Instance,
    umo: Umo,
}

fn set_up(portable: bool) -> Setup {
    let t = Temp(std::env::temp_dir().join(format!("momw-gui-import-{}", new_id())));
    let (mods, cache) = (t.0.join("old mods"), t.0.join("old cache"));
    put(mods.join("starter/Gfx/One/main/a.dds"), "one");
    put(mods.join("starter/Gfx/One/extra/b.dds"), "extra");
    put(mods.join("starter/Gfx/Two/half.dds"), "half");
    put(mods.join("starter/Gfx/Stray/x.dds"), "stray");
    put(mods.join("starter/version.txt"), "9.9");
    put(mods.join("other/Gfx/Else/e.dds"), "e");
    for (f, text) in [("One/One_1", "zip1"), ("Two/Two_1", "zip2"), ("Else/Else_1", "zip3")] {
        put(cache.join(format!("archive-cache/{f}.archive")), text);
    }
    put(cache.join("archive-cache/Two/Next_1.archive.part"), "part");
    let starter = json!({
        "One": {"One": file("One/main", true), "Extra": file("One/extra", true)},
        "Two": {"Two": file("Two", false)},
        "Gone": {"Gone": file("Gone", true)},
        "Bad": {"Bad": file("../../other", true)},
    });
    write_records(&cache, "starter", starter.as_object().unwrap()).unwrap();
    write_records(&cache, "other", json!({"Else": {"Else": file("Else", true)}}).as_object().unwrap())
        .unwrap();
    let c = Connection::open(cache.join(DB)).unwrap();
    c.execute("INSERT INTO cache (id, data) VALUES (7, 'https://secret.link')", []).unwrap();

    let store = InstanceStore::load(t.0.join("app")).unwrap();
    let root = t.0.join("new");
    let inst = if portable {
        store.create_portable(&root, "New", "starter").unwrap()
    } else {
        let paths = InstancePaths::portable_default().under(&root);
        store.add_standard("New", "starter", paths).unwrap()
    };
    let platform = crate::pack::current_platform().unwrap();
    let umo = Umo::for_instance(&inst, &platform, &t.0.join("pack"));
    fs::create_dir_all(umo.cache_dir()).unwrap();
    Setup { _t: t, mods, cache, inst, umo }
}

/// Every file with its content and date.
fn all(dir: &Path) -> Vec<(PathBuf, Vec<u8>, std::time::SystemTime)> {
    let mut items = vec![];
    walk(dir, Path::new(""), None, false, &mut items, &mut 0).unwrap();
    let mut out: Vec<_> = items
        .into_iter()
        .map(|i| (i.to, fs::read(&i.from).unwrap(), fs::metadata(&i.from).unwrap().modified().unwrap()))
        .collect();
    out.sort();
    out
}

fn go(s: &Setup, stop: &AtomicBool, f: &mut dyn FnMut(CopyProgress)) -> Result<Found, String> {
    run(&s.inst, &s.umo, Some(&s.mods), Some(&s.cache), stop, f)
}

fn list_dir(s: &Setup) -> PathBuf {
    s.inst.paths().mods.join("starter")
}

static NO: AtomicBool = AtomicBool::new(false);

#[test]
fn brings_finished_mods_records_and_downloads() {
    for portable in [true, false] {
        let s = set_up(portable);
        let before = (all(&s.mods), all(&s.cache));
        let plan = inspect(&s.inst, &s.umo, Some(&s.mods), Some(&s.cache), &|_, _| true).unwrap();
        assert_eq!((plan.mods, plan.unfinished, plan.downloads, plan.has_records), (1, 3, 2, true));
        assert_eq!((plan.need_bytes, plan.problem), (8, None));
        assert!(!list_dir(&s).exists(), "looking changes nothing");

        let done = go(&s, &NO, &mut |_| {}).unwrap();
        assert_eq!((done.mods, done.downloads), (1, 2));
        let got: Vec<PathBuf> = all(&list_dir(&s)).into_iter().map(|f| f.0).collect();
        // No version.txt: umo writes it even if mods are missing.
        assert_eq!(got, [PathBuf::from("Gfx/One/extra/b.dds"), "Gfx/One/main/a.dds".into()]);
        assert!(!update::is_complete(&s.inst));

        let cache = s.umo.cache_dir();
        let recs = read_records(&cache, "starter").unwrap().unwrap();
        assert_eq!(recs.keys().collect::<Vec<_>>(), ["One"]);
        assert!(recs["One"]["One"]["mod_data"].is_object() && recs["One"]["One"].get("wrapper").is_none());
        assert!(read_records(&cache, "other").unwrap().is_none());
        let db = fs::read(cache.join(DB)).unwrap();
        assert!(!db.windows(11).any(|w| w == b"secret.link"), "temporary links stay behind");
        let archives: Vec<String> = archives_in(&cache).into_iter().map(|a| a.folder).collect();
        assert_eq!(archives.iter().collect::<BTreeSet<_>>(), ["One".into(), "Two".into()].iter().collect());
        assert!(!s.inst.paths().mods.join(STAGING).exists());

        assert_eq!((all(&s.mods), all(&s.cache)), before, "the originals are the same");
        // The copy is separate: umo changes mods in place.
        fs::write(list_dir(&s).join("Gfx/One/main/a.dds"), "changed").unwrap();
        assert_eq!(all(&s.mods), before.0);
        assert!(go(&s, &NO, &mut |_| {}).unwrap_err().contains("already has mods"));
    }
}

#[test]
fn a_stopped_import_continues() {
    let s = set_up(true);
    let stop = AtomicBool::new(false);
    let e = go(&s, &stop, &mut |_| stop.store(true, Ordering::SeqCst)).unwrap_err();
    assert_eq!(e, STOPPED);
    assert!(!list_dir(&s).exists() && read_records(&s.umo.cache_dir(), "starter").unwrap().is_none());
    // A file that was complete when it stopped.
    let old = s.mods.join("starter/Gfx/One/main/a.dds");
    let copy = s.inst.paths().mods.join(".import/Gfx/One/main/a.dds");
    put(copy.clone(), "one");
    let date = fs::metadata(old).unwrap().modified().unwrap();
    fs::File::options().write(true).open(copy).unwrap().set_modified(date).unwrap();
    // Left by an import from somewhere else.
    put(s.inst.paths().mods.join(".import/Gfx/Old/o.dds"), "old");
    let plan = inspect(&s.inst, &s.umo, Some(&s.mods), Some(&s.cache), &|_, _| true).unwrap();
    assert!(plan.done_bytes >= 3 && plan.problem.is_none());
    go(&s, &NO, &mut |_| {}).unwrap();
    assert!(!list_dir(&s).join("Gfx/Old/o.dds").exists());
    assert_eq!(all(&list_dir(&s)).len(), 2);

    let s = set_up(true);
    let stop = AtomicBool::new(false);
    go(&s, &stop, &mut |_| stop.store(true, Ordering::SeqCst)).unwrap_err();
    clear_unfinished(&s.inst, &s.umo);
    assert!(!s.inst.paths().mods.join(STAGING).exists());
}

#[test]
fn without_records_only_downloads_come() {
    let s = set_up(true);
    fs::remove_file(s.cache.join(DB)).unwrap();
    let f = go(&s, &NO, &mut |_| {}).unwrap();
    // It can't be told whose they are, so all of them.
    assert_eq!((f.mods, f.downloads), (0, 3));
    assert!(!list_dir(&s).exists());
    let s = set_up(true);
    let plan = inspect(&s.inst, &s.umo, Some(&s.mods), None, &|_, _| true).unwrap();
    assert!(!plan.has_records && plan.problem.unwrap().contains("nothing to import"));
}

#[test]
fn on_another_drive_only_needed_downloads_are_copied() {
    let s = set_up(true);
    let plan = inspect(&s.inst, &s.umo, Some(&s.mods), Some(&s.cache), &|_, _| false).unwrap();
    assert_eq!((plan.downloads, plan.downloads_bytes, plan.need_bytes), (1, 4, 12));
}

#[test]
fn a_running_or_crashed_umo_is_noticed() {
    let s = set_up(true);
    let c = Connection::open(s.cache.join(DB)).unwrap();
    c.execute_batch("PRAGMA locking_mode=EXCLUSIVE; BEGIN EXCLUSIVE").unwrap();
    assert_eq!(read_records(&s.cache, "starter").unwrap_err(), UMO_RUNS);
    c.execute_batch("ROLLBACK").unwrap();
    drop(c);
    put(s.cache.join("cache.db-wal"), "");
    assert_eq!(read_records(&s.cache, "starter").unwrap().unwrap().len(), 4);
    fs::write(s.cache.join(DB), "not a database, but long enough to look like one").unwrap();
    assert!(read_records(&s.cache, "starter").unwrap_err().contains("Couldn't read umo's records"));
}

#[test]
fn folders_are_found_and_checked() {
    let s = set_up(true);
    assert_eq!(find_mods(&s.mods, "starter").unwrap(), s.mods.join("starter"));
    assert_eq!(find_mods(&s.mods.join("starter"), "starter").unwrap(), s.mods.join("starter"));
    assert!(find_mods(&s.mods, "missing").is_err());
    assert_eq!(find_cache(&s.cache.join("archive-cache")).unwrap(), s.cache);
    let own = s.inst.paths().mods;
    fs::create_dir_all(own.join("starter")).unwrap();
    let e = inspect(&s.inst, &s.umo, Some(&own), None, &|_, _| true).unwrap_err();
    assert!(e.contains("belong to this mod list"), "{e}");
    for (to, want) in [
        ("One/main", Some("One")),
        ("One", Some("One")),
        ("One\\main", Some("One")),
        ("One/../../x", None),
        ("../x", None),
        ("/etc", None),
        ("", None),
    ] {
        assert_eq!(mod_folder(to), want.map(PathBuf::from), "{to}");
    }
}

#[test]
fn usual_places() {
    let t = Temp(std::env::temp_dir().join(format!("momw-gui-import-{}", new_id())));
    assert_eq!(usual_cache(&t.0, true), None);
    put(t.0.join("umomwd/umomwd/Cache/cache.db"), "");
    assert_eq!(usual_cache(&t.0, true), Some(t.0.join("umomwd/umomwd/Cache")));
    assert_eq!(usual_cache(&t.0, false), None);
    put(t.0.join("umomwd/cache.db"), "");
    assert_eq!(usual_cache(&t.0, false), Some(t.0.join("umomwd")));
}

/// Imports the setup in `MOMW_IMPORT_FROM` (`mods`, `cache`) into a new
/// Portable folder `MOMW_IMPORT_TO`, for a check with the real umo afterwards:
/// `cargo test import_folders -- --ignored --nocapture`
#[test]
#[ignore]
fn import_folders() {
    let dir = |n: &str| PathBuf::from(std::env::var(n).unwrap());
    let (from, to) = (dir("MOMW_IMPORT_FROM"), dir("MOMW_IMPORT_TO"));
    let t = Temp(std::env::temp_dir().join(format!("momw-gui-import-{}", new_id())));
    let store = InstanceStore::load(t.0.join("app")).unwrap();
    let inst = store.create_portable(&to, "Test", "testlist").unwrap();
    let mut platform = crate::pack::current_platform().unwrap();
    platform.os = Os::Linux;
    let umo = Umo::for_instance(&inst, &platform, &t.0);
    let f = run(&inst, &umo, Some(&from.join("mods")), Some(&from.join("cache")), &NO, &mut |_| {});
    println!("{f:#?}");
    f.unwrap();
}
