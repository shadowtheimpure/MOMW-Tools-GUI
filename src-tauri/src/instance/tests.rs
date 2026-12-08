//! Tests for mod lists: their records, paths, moves, copies and checks.

use super::check::{check, fix_paths};
use super::*;
use crate::domain::platform::Arch;

/// A folder that is deleted when the test ends.
struct Temp(PathBuf);
impl Temp {
    fn new() -> Temp {
        let p = std::env::temp_dir().join(format!("momw-gui-test-{}", new_id()));
        fs::create_dir_all(&p).unwrap();
        Temp(p)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn store(t: &Temp) -> InstanceStore {
    InstanceStore::load(t.0.join("app")).unwrap()
}

fn put(p: PathBuf, text: &str) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, text).unwrap();
}

/// A small instance whose settings look like the configurator's output.
fn build(s: &InstanceStore, root: &Path) -> Instance {
    let inst = s.create_portable(root, "Test", "starter").unwrap();
    for d in ["OpenMW/resources/vfs", "Morrowind/Data Files", "mods/starter/A & B", "userdata", "config"] {
        fs::create_dir_all(root.join(d)).unwrap();
    }
    put(root.join("Morrowind/Data Files/Morrowind.esm"), "");
    put(root.join("mods/starter/A & B/a.omwaddon"), "");
    put(root.join("OpenMW/resources/vfs/builtin.omwscripts"), "");
    put(
        root.join("OpenMW/openmw.cfg"),
        "config=../config\nuser-data=../userdata\ndata-local=../userdata/data\nresources=./resources\ncontent=builtin.omwscripts\n",
    );
    let p = inst.paths();
    put(
        root.join("config/openmw.cfg"),
        &format!(
            "data={}\ndata={}\ncontent=Morrowind.esm\ncontent=A.omwaddon\n",
            p.data_files.display(),
            p.mods.join("starter").join("A & B").display()
        ),
    );
    inst
}

#[test]
fn fixes_paths_and_survives_a_move() {
    let t = Temp::new();
    let s = store(&t);
    let inst = build(&s, &t.0.join("one"));
    assert_eq!(check(&inst).unwrap().leaks.len(), 2);
    assert_eq!(fix_paths(&inst).unwrap(), 2);
    assert_eq!(fix_paths(&inst).unwrap(), 0);
    let r = check(&inst).unwrap();
    assert!(r.ok(), "{r:?}");

    let moved = t.0.join("deeper").join("two");
    fs::create_dir_all(t.0.join("deeper")).unwrap();
    fs::rename(t.0.join("one"), &moved).unwrap();
    assert!(s.list()[0].problem.is_some());

    let again = s.open_portable(&moved).unwrap();
    assert_eq!(again.record.id, inst.record.id);
    assert_eq!(s.list().len(), 1);
    assert!(s.list()[0].problem.is_none());
    let r = check(&again).unwrap();
    assert!(r.ok(), "{r:?}");
}

#[test]
fn reports_missing_files_and_folders() {
    let t = Temp::new();
    let inst = build(&store(&t), &t.0.join("one"));
    fix_paths(&inst).unwrap();
    let cfg = t.0.join("one/config/openmw.cfg");
    let text = fs::read_to_string(&cfg).unwrap();
    fs::write(&cfg, text + "content=plaguebearers.omwscripts\ndata=../mods/gone\n").unwrap();
    let r = check(&inst).unwrap();
    assert_eq!(r.missing_files, ["content=plaguebearers.omwscripts"]);
    assert_eq!(r.missing_folders, ["data=../mods/gone"]);
    assert!(!r.ok());
}

#[test]
fn saves_and_settings_must_stay_inside() {
    let t = Temp::new();
    let inst = build(&store(&t), &t.0.join("one"));
    fix_paths(&inst).unwrap();
    let cfg = t.0.join("one/OpenMW/openmw.cfg");
    let good = fs::read_to_string(&cfg).unwrap();
    for (line, word) in [("user-data=../userdata\n", "Saves"), ("config=../config\n", "Settings")] {
        fs::write(&cfg, good.replace(line, "")).unwrap();
        let leaks = check(&inst).unwrap().leaks;
        assert!(leaks.len() == 1 && leaks[0].contains(word), "{leaks:?}");
    }
}

#[test]
fn folders_from_another_system_are_refused() {
    let (flat, mac) = (Path::new("OpenMW"), Path::new("OpenMW/OpenMW.app/Contents/MacOS"));
    assert!(wrong_system("openmw.exe", flat, Os::Windows).is_ok());
    assert!(wrong_system("openmw", flat, Os::Linux).is_ok());
    assert!(wrong_system("openmw", mac, Os::MacOs).is_ok());
    assert!(wrong_system("Fork.EXE", flat, Os::Linux).is_err());
    assert!(wrong_system("openmw", flat, Os::Windows).is_err());
    assert!(wrong_system("openmw", flat, Os::MacOs).unwrap_err().contains("Linux"));
    assert!(wrong_system("openmw", mac, Os::Linux).unwrap_err().contains("macOS"));
    assert_eq!(engine_data_dir(mac), Path::new("OpenMW/OpenMW.app/Contents/Resources"));
    assert_eq!(engine_data_dir(flat), flat);
}

#[test]
fn a_copy_gets_its_own_id() {
    let t = Temp::new();
    let s = store(&t);
    let a = s.create_portable(&t.0.join("a"), "A", "starter").unwrap();
    put(t.0.join("b/state/instance.json"), &fs::read_to_string(t.0.join("a/state/instance.json")).unwrap());
    let b = s.open_portable(&t.0.join("b")).unwrap();
    assert_ne!(a.record.id, b.record.id);
    assert_eq!(s.list().len(), 2);
    // Opening the same folder again changes nothing.
    assert_eq!(s.open_portable(&t.0.join("b")).unwrap().record.id, b.record.id);
    assert_eq!(s.list().len(), 2);
}

#[test]
fn rejects_records_that_point_outside() {
    let t = Temp::new();
    let s = store(&t);
    s.create_portable(&t.0.join("a"), "A", "starter").unwrap();
    let file = t.0.join("a/state/instance.json");
    let good = fs::read_to_string(&file).unwrap();
    for bad in ["../mods", "C:/mods", "/mods", ""] {
        fs::write(&file, good.replace("\"mods\": \"mods\"", &format!("\"mods\": \"{bad}\""))).unwrap();
        // On Unix "C:/mods" is just an ordinary folder name.
        if bad == "C:/mods" && !cfg!(windows) {
            continue;
        }
        assert!(s.open_portable(&t.0.join("a")).is_err(), "{bad:?} was accepted");
    }
}

#[test]
fn standard_needs_full_paths_and_is_remembered() {
    let t = Temp::new();
    let s = store(&t);
    assert!(s.add_standard("S", "starter", InstancePaths::portable_default()).is_err());
    let paths = InstancePaths::portable_default().under(&t.0);
    let inst = s.add_standard("S", "starter", paths).unwrap();
    assert_eq!(s.list()[0].folder.as_ref(), Some(&t.0));
    assert_eq!(store(&t).list()[0].instance.as_ref(), Some(&inst));
    s.forget(&inst.record.id).unwrap();
    assert!(store(&t).list().is_empty());
}

#[test]
fn forgetting_keeps_the_files() {
    let t = Temp::new();
    let s = store(&t);
    let i = s.create_portable(&t.0.join("a"), "A", "starter").unwrap();
    s.forget(&i.record.id).unwrap();
    assert!(t.0.join("a/state/instance.json").is_file());
    assert!(s.create_portable(&t.0.join("a"), "A", "starter").is_err());
}

#[test]
fn a_damaged_list_is_kept() {
    let t = Temp::new();
    put(t.0.join("app/instances.json"), "{ not json");
    assert!(store(&t).list().is_empty());
    let kept = fs::read_dir(t.0.join("app")).unwrap().flatten();
    assert_eq!(kept.filter(|e| e.file_name().to_string_lossy().contains("damaged")).count(), 1);
}

#[test]
fn configurator_settings_follow_the_folder() {
    let t = Temp::new();
    let s = store(&t);
    let root = t.0.join("a");
    let inst = s.create_portable(&root, "A", "starter").unwrap();
    let win = Platform { os: Os::Windows, arch: Arch::Amd64 };
    let file = inst.write_configurator_toml(&win, &t.0.join("pack")).unwrap();
    let text = fs::read_to_string(file).unwrap();
    assert!(text.starts_with("[FilePaths]\n"));
    assert!(text.contains(&format!("ModBaseDir = {}", toml_string(&root.join("mods").to_string_lossy()))));
    let delta = t.0.join("pack").join("delta_plugin.exe");
    assert!(text.contains(&format!("DeltaPluginExe = {}", toml_string(&delta.to_string_lossy()))));
    assert_eq!(toml_string("C:\\a\"b"), r#""C:\\a\"b""#);
}

/// Manual check against a real instance; CHANGES its openmw.cfg:
/// `MOMW_TEST_INSTANCE=<folder> cargo test real_instance -- --ignored --nocapture`
#[test]
#[ignore]
fn real_instance() {
    let root = PathBuf::from(std::env::var("MOMW_TEST_INSTANCE").expect("set MOMW_TEST_INSTANCE"));
    let t = Temp::new();
    let s = store(&t);
    let inst = match s.open_portable(&root) {
        Ok(i) => i,
        Err(_) => s.create_portable(&root, "Real", "morrowind-starter-pack").unwrap(),
    };
    println!("before: {} leaks", check(&inst).unwrap().leaks.len());
    println!("rewrote {}", fix_paths(&inst).unwrap());
    let r = check(&inst).unwrap();
    println!("after: {r:#?}");
    assert!(r.leaks.is_empty() && r.missing_folders.is_empty());
}
