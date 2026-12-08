//! Tests for finding, adding, unpacking and deleting Morrowind and OpenMW.

use std::io::Write;

use super::*;
use crate::domain::engine_rules::*;

struct Temp(PathBuf);
impl Temp {
    fn new() -> Temp {
        let p = std::env::temp_dir().join(format!("momw-gui-loc-{}", new_id()));
        fs::create_dir_all(&p).unwrap();
        Temp(p)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn put(p: PathBuf, text: &str) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, text).unwrap();
}

fn engine_at(dir: &Path, program: &str) {
    for f in [program, "openmw-iniimporter.exe", "openmw-navmeshtool.exe", "openmw-launcher.exe"] {
        put(dir.join(f), "");
    }
    put(dir.join("openmw.cfg"), "");
    put(dir.join("resources/version"), "0.51.0\nabc\n");
}

fn zip_of(path: &Path, files: &[&str]) {
    let mut z = zip::ZipWriter::new(fs::File::create(path).unwrap());
    for f in files {
        z.start_file(*f, zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(if f.ends_with("version") { b"0.52.0\n" } else { b"x" }).unwrap();
    }
    z.finish().unwrap();
}

fn store(t: &Temp) -> LocationStore {
    LocationStore::load(t.0.join("app"), Os::Windows)
}

#[test]
fn finds_official_and_fork_programs() {
    let v = |n: &[&str]| n.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let names = v(&["openmw-cs.exe", "openmw_vr.exe", "OpenMW.exe", "openmw.cfg", "bsatool.exe"]);
    assert_eq!(game_programs(&names, Os::Windows), ["OpenMW.exe", "openmw_vr.exe"]);
    assert_eq!(game_programs(&v(&["tes3mp.exe", "tes3mp-server.exe"]), Os::Windows), ["tes3mp.exe"]);
    // A fork with a completely different name.
    assert_eq!(game_programs(&v(&["Vvardenfell.exe", "unins000.exe"]), Os::Windows), ["Vvardenfell.exe"]);
    let linux = v(&["openmw", "openmw.x86_64", "openmw-cs", "openmw.cfg", "openmw.png", "README"]);
    assert_eq!(game_programs(&linux, Os::Linux), ["openmw", "openmw.x86_64"]);
}

#[test]
fn accepts_engine_folder_parent_and_fork() {
    let t = Temp::new();
    engine_at(&t.0.join("a/OpenMW 0.51"), "openmw.exe");
    let direct = engine::inspect(&t.0.join("a/OpenMW 0.51"), Os::Windows).unwrap();
    assert_eq!(direct.version.as_deref(), Some("0.51.0"));
    assert!(direct.warnings.is_empty(), "{:?}", direct.warnings);
    assert_eq!(engine::inspect(&t.0.join("a"), Os::Windows).unwrap().programs, ["openmw.exe"]);

    engine_at(&t.0.join("fork"), "Vvardenfell.exe");
    fs::write(t.0.join("fork/resources/version"), "my-fork\n").unwrap();
    let fork = engine::inspect(&t.0.join("fork"), Os::Windows).unwrap();
    assert_eq!(fork.programs, ["Vvardenfell.exe"]);
    assert!(fork.warnings.iter().any(|w| w.contains("forks")));
}

#[test]
fn rejects_folders_without_one_engine() {
    let t = Temp::new();
    put(t.0.join("other/game.exe"), "");
    assert!(engine::inspect(&t.0.join("other"), Os::Windows).is_err());
    engine_at(&t.0.join("two/a"), "openmw.exe");
    engine_at(&t.0.join("two/b"), "openmw.exe");
    assert!(engine::inspect(&t.0.join("two"), Os::Windows).unwrap_err().contains("More than one"));
}

#[test]
fn imports_zip_and_never_replaces_an_earlier_import() {
    let t = Temp::new();
    let z = t.0.join("My Fork.zip");
    zip_of(&z, &["wrap/openmw.exe", "wrap/openmw.cfg", "wrap/resources/version", "outside.txt"]);
    let s = store(&t);
    let first = s.import_engine(&z, Path::new(""), "", &mut |_| {}).unwrap();
    let e = &first.engines[0];
    assert!(e.managed && e.dir.join("openmw.exe").is_file() && !e.dir.join("outside.txt").exists());
    assert_eq!((e.name.as_str(), e.version.as_deref()), ("My Fork", Some("0.52.0")));
    // A label can be given when importing, and changed later.
    let l = s.import_engine(&z, Path::new(""), "  Fork for testing ", &mut |_| {}).unwrap();
    let id = l.engines[1].id.clone();
    assert_eq!(l.engines[1].name, "Fork for testing");
    assert!(s.import_engine(&z, Path::new(""), &"x".repeat(61), &mut |_| {}).is_err());
    assert_eq!(s.rename_engine(&id, "Base 0.52").unwrap().engines[1].name, "Base 0.52");
    assert!(s.rename_engine(&id, "  ").is_err());
    s.delete_engine(&id).unwrap();
    let second = s.import_engine(&z, Path::new(""), "", &mut |_| {}).unwrap();
    assert_eq!(second.engines.len(), 2);
    assert_ne!(second.engines[0].dir, second.engines[1].dir);
    // Saved, and still there after a restart.
    assert_eq!(store(&t).snapshot().engines.len(), 2);
    let left = fs::read_dir(t.0.join("app/engines")).unwrap().flatten();
    assert!(left.into_iter().all(|f| !f.file_name().to_string_lossy().starts_with('.')));
}

#[test]
fn bad_archives_get_clear_messages() {
    let t = Temp::new();
    let s = store(&t);
    let try_zip = |files: &[&str]| {
        let z = t.0.join("x.zip");
        zip_of(&z, files);
        s.import_engine(&z, Path::new(""), "", &mut |_| {}).unwrap_err()
    };
    assert!(try_zip(&["a/openmw", "a/openmw.cfg", "a/resources/version"]).contains("Linux version"));
    assert!(try_zip(&["openmw/CMakeLists.txt", "openmw/apps/main.cpp"]).contains("source code"));
    assert!(try_zip(&["readme.txt"]).contains("wasn't found"));
    assert!(try_zip(&["inner.zip"]).contains("another archive"));
    assert!(try_zip(&["../openmw.exe", "openmw.cfg"]).contains("unsafe"));
    let two = ["a/openmw.exe", "a/resources/version", "b/openmw.exe", "b/resources/version"];
    assert!(try_zip(&two).contains("more than one"));
    assert!(s
        .import_engine(&t.0.join("OpenMW.msi"), Path::new(""), "", &mut |_| {})
        .unwrap_err()
        .contains("installer"));
    assert!(s.snapshot().engines.is_empty());
}

#[test]
fn macos_app_is_found_in_an_archive() {
    use crate::domain::archive_rules::{EntryKind, RawEntry};
    let e = |p: &str| RawEntry { path: p.into(), kind: EntryKind::File, size: 1, mode: None };
    let entries = [
        e("dl/OpenMW.app/Contents/MacOS/openmw"),
        e("dl/OpenMW.app/Contents/Resources/resources/version"),
        e("dl/OpenMW.app/Contents/Resources/openmw.cfg"),
    ];
    assert_eq!(inspect_engine_archive(&entries, Os::MacOs).unwrap().root_prefix, "dl/");
}

#[test]
fn switching_and_forgetting_engines_keeps_files() {
    let t = Temp::new();
    engine_at(&t.0.join("a"), "openmw.exe");
    engine_at(&t.0.join("b"), "openmw_vr.exe");
    let s = store(&t);
    s.add_engine(&t.0.join("a"), "openmw.exe", "Mine").unwrap();
    let l = s.add_engine(&t.0.join("b"), "openmw_vr.exe", "").unwrap();
    assert_eq!(l.engine.as_ref(), Some(&l.engines[1].id));
    assert!(s.add_engine(&t.0.join("a"), "other.exe", "").is_err());
    let l = s.use_engine(&l.engines[0].id).unwrap();
    let l = s.forget_engine(&l.engines[0].id).unwrap();
    assert_eq!(l.engine.as_ref(), Some(&l.engines[0].id));
    assert!(t.0.join("a/openmw.exe").is_file());
}

#[test]
fn checks_morrowind() {
    let t = Temp::new();
    let m = t.0.join("Morrowind");
    assert!(morrowind::inspect(&m).is_err());
    put(m.join("data files/morrowind.ESM"), "");
    put(m.join("data files/Morrowind.bsa"), "");
    assert!(morrowind::inspect(&m).unwrap_err().contains("Morrowind.ini"));
    put(m.join("morrowind.ini"), "");
    assert_eq!(morrowind::inspect(&m).unwrap().warnings.len(), 2);
    assert_eq!(morrowind::inspect(&m.join("data files")).unwrap().dir, m);
}

#[test]
fn reads_steam_and_configurator_settings() {
    let vdf = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"D:\\\\Steam Games\"\n\t}\n}";
    assert_eq!(morrowind::steam_libraries(vdf), [PathBuf::from(r"D:\Steam Games")]);
    if cfg!(windows) {
        let toml = "[FilePaths]\nIniImporterExe = 'C:\\a b\\x.exe'\nOpenmwExe = ''\nNavmeshtoolExe = \"D:\\\\n\\\\y.exe\"";
        let want = [PathBuf::from(r"C:\a b"), PathBuf::from(r"D:\n")];
        assert_eq!(engine::dirs_from_configurator(toml), want);
    }
}

/// Looks at this computer; changes nothing. `cargo test this_pc -- --ignored --nocapture`
#[test]
#[ignore]
fn this_pc() {
    let home = PathBuf::from(std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")).unwrap());
    println!("{:#?}", morrowind::find(&home));
    println!("{:#?}", engine::find(&home, &home.join("Documents/My Games/OpenMW"), Os::Windows));
}

/// Installers also need `MOMW_TEST_7Z`.
/// `MOMW_TEST_ARCHIVE=<file> cargo test real_archive -- --ignored --nocapture`
#[test]
#[ignore]
fn real_archive() {
    let t = Temp::new();
    let platform = crate::pack::current_platform().unwrap();
    let s = LocationStore::load(t.0.join("app"), platform.os);
    let file = PathBuf::from(std::env::var("MOMW_TEST_ARCHIVE").expect("set MOMW_TEST_ARCHIVE"));
    let tool = PathBuf::from(std::env::var("MOMW_TEST_7Z").unwrap_or_default());
    let l = s.import_engine(&file, &tool, "", &mut |p| println!("{p:?}")).unwrap();
    println!("{:#?}", l.engines);
    assert!(l.engines[0].dir.join("resources/vfs").is_dir());
}

/// A pretend macOS disk: "opening" an image copies the folder of the same
/// name (without .dmg) into the mount folder.
#[derive(Default)]
struct FakeDisk {
    opened: std::cell::Cell<u32>,
    closed: std::cell::Cell<u32>,
    unmarked: std::cell::Cell<u32>,
    /// Stop the import while copying.
    stop: Option<LocationStore>,
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for e in fs::read_dir(from).unwrap().flatten() {
        if e.path().is_dir() {
            copy_dir(&e.path(), &to.join(e.file_name()));
        } else {
            fs::copy(e.path(), to.join(e.file_name())).unwrap();
        }
    }
}

impl dmg::Disk for FakeDisk {
    fn attach(&self, image: &Path, mount: &Path) -> Result<(), String> {
        let src = image.with_extension("");
        if !src.is_dir() {
            return Err("image not recognized".into());
        }
        assert!(fs::read_dir(mount).unwrap().next().is_none(), "mount folder must be empty");
        copy_dir(&src, mount);
        self.opened.set(self.opened.get() + 1);
        Ok(())
    }
    fn detach(&self, mount: &Path) {
        for e in fs::read_dir(mount).unwrap().flatten() {
            let p = e.path();
            let _ = if p.is_dir() { fs::remove_dir_all(p) } else { fs::remove_file(p) };
        }
        self.closed.set(self.closed.get() + 1);
    }
    fn copy(&self, from: &Path, to: &Path, go: &mut dyn FnMut() -> bool) -> Result<(), String> {
        assert!(!to.exists());
        copy_dir(from, to);
        if let Some(s) = &self.stop {
            s.cancel_import();
        }
        if go() {
            Ok(())
        } else {
            Err(crate::pack::archive::CANCELLED.into())
        }
    }
    fn unmark(&self, _: &Path) {
        self.unmarked.set(self.unmarked.get() + 1);
    }
}

fn mac_app(dir: &Path) {
    put(dir.join("Contents/MacOS/openmw"), "x");
    put(dir.join("Contents/MacOS/openmw-iniimporter"), "x");
    put(dir.join("Contents/Resources/openmw.cfg"), "x");
    put(dir.join("Contents/Resources/resources/version"), "0.51.0\n");
}

fn nothing_left(t: &Temp) -> bool {
    let engines = t.0.join("app/engines");
    fs::read_dir(engines)
        .map_or(true, |d| d.flatten().all(|f| !f.file_name().to_string_lossy().starts_with('.')))
}

#[test]
fn copies_openmw_out_of_a_disk_image() {
    let t = Temp::new();
    let image = t.0.join("OpenMW-0.51.0-macOS-arm64.dmg");
    fs::write(&image, "").unwrap();
    mac_app(&t.0.join("OpenMW-0.51.0-macOS-arm64/OpenMW.app"));
    put(t.0.join("OpenMW-0.51.0-macOS-arm64/Applications/readme.txt"), "a link to Applications");
    let s = LocationStore::load(t.0.join("app"), Os::MacOs);
    let disk = FakeDisk::default();
    let mut last = (0, 0);
    let l = s
        .import_with(&image, Path::new(""), "", &disk, &mut |p| last = (p.done_bytes, p.total_bytes))
        .unwrap();
    let e = &l.engines[0];
    assert!(e.managed && e.dir.ends_with("OpenMW-0.51.0-macOS-arm64/OpenMW.app/Contents/MacOS"));
    assert_eq!(
        (e.name.as_str(), e.program.as_str(), e.version.as_deref()),
        ("OpenMW", "openmw", Some("0.51.0"))
    );
    assert!(!e.dir.parent().unwrap().parent().unwrap().parent().unwrap().join("Applications").exists());
    assert_eq!((disk.opened.get(), disk.closed.get(), disk.unmarked.get()), (1, 1, 1));
    assert!(last.0 == last.1 && last.1 > 0);
    assert!(nothing_left(&t));
}

#[test]
fn disk_image_problems_leave_nothing_behind() {
    let t = Temp::new();
    let s = LocationStore::load(t.0.join("app"), Os::MacOs);
    let try_image = |name: &str, disk: &FakeDisk| {
        let image = t.0.join(format!("{name}.dmg"));
        fs::write(&image, "").unwrap();
        let e = s.import_with(&image, Path::new(""), "", disk, &mut |_| {}).unwrap_err();
        assert_eq!(disk.opened.get(), disk.closed.get(), "always closed again");
        assert!(nothing_left(&t), "{name}");
        e
    };
    put(t.0.join("empty/readme.txt"), "");
    assert!(try_image("empty", &FakeDisk::default()).contains("wasn't found"));
    mac_app(&t.0.join("two/OpenMW.app"));
    mac_app(&t.0.join("two/OpenMW 2.app"));
    assert!(try_image("two", &FakeDisk::default()).contains("more than one"));
    assert!(try_image("broken", &FakeDisk::default()).contains("Couldn't open this disk image"));
    mac_app(&t.0.join("stopped/OpenMW.app"));
    let disk = FakeDisk { stop: Some(s.clone()), ..Default::default() };
    assert_eq!(try_image("stopped", &disk), crate::pack::archive::CANCELLED);
    assert_eq!(disk.unmarked.get(), 0);
    assert!(s.snapshot().engines.is_empty());

    // Only on macOS.
    let win = store(&t);
    let e = win.import_with(&t.0.join("stopped.dmg"), Path::new(""), "", &FakeDisk::default(), &mut |_| {});
    assert!(e.unwrap_err().contains("for macOS"));
}

#[test]
fn deletes_only_copies_the_app_unpacked() {
    let t = Temp::new();
    engine_at(&t.0.join("mine"), "openmw.exe");
    let z = t.0.join("OpenMW-0.52.0-Windows-x64.zip");
    zip_of(&z, &["wrap/openmw.exe", "wrap/openmw.cfg", "wrap/resources/version"]);
    let s = store(&t);
    s.add_engine(&t.0.join("mine"), "openmw.exe", "").unwrap();
    assert!(!s.has_imported("OpenMW-0.52.0-Windows-x64.zip"));
    let l = s.import_engine(&z, Path::new(""), "", &mut |_| {}).unwrap();
    assert!(s.has_imported("openmw-0.52.0-windows-x64.zip"));
    assert!(!s.has_imported("OpenMW-0.53.0-Windows-x64.zip"));
    let (own, unpacked) = (l.engines[0].clone(), l.engines[1].clone());
    assert!(!own.deletable && unpacked.deletable);

    // The user's own folder is only taken off the list.
    let p = s.delete_plan(&own.id).unwrap();
    assert!(!p.files && p.bytes == 0);
    s.delete_engine(&own.id).unwrap();
    assert!(t.0.join("mine/openmw.exe").is_file());

    let p = s.delete_plan(&unpacked.id).unwrap();
    assert!(p.files && p.bytes > 0);
    let l = s.delete_engine(&unpacked.id).unwrap();
    assert!(l.engines.is_empty() && l.engine.is_none() && !unpacked.dir.exists());
    assert!(z.is_file(), "the download stays");

    // A copy taken off the list earlier can still be deleted, but nothing else.
    let l = s.import_engine(&z, Path::new(""), "", &mut |_| {}).unwrap();
    let dir = l.engines[0].dir.clone();
    s.forget_engine(&l.engines[0].id).unwrap();
    assert_eq!(s.orphans().iter().map(|o| o.dir.clone()).collect::<Vec<_>>(), vec![dir.clone()]);
    assert!(s.delete_orphan(&t.0.join("mine")).is_err());
    assert!(t.0.join("mine/openmw.exe").is_file());
    s.delete_orphan(&dir).unwrap();
    assert!(!dir.exists() && s.orphans().is_empty());
}
