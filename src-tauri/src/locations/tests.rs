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
    let first = s.import_engine(&z, Path::new(""), &mut |_| {}).unwrap();
    let e = &first.engines[0];
    assert!(e.managed && e.dir.join("openmw.exe").is_file() && !e.dir.join("outside.txt").exists());
    assert_eq!((e.name.as_str(), e.version.as_deref()), ("My Fork", Some("0.52.0")));
    let second = s.import_engine(&z, Path::new(""), &mut |_| {}).unwrap();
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
        s.import_engine(&z, Path::new(""), &mut |_| {}).unwrap_err()
    };
    assert!(try_zip(&["a/openmw", "a/openmw.cfg", "a/resources/version"]).contains("Linux version"));
    assert!(try_zip(&["openmw/CMakeLists.txt", "openmw/apps/main.cpp"]).contains("source code"));
    assert!(try_zip(&["readme.txt"]).contains("wasn't found"));
    assert!(try_zip(&["inner.zip"]).contains("another archive"));
    assert!(try_zip(&["../openmw.exe", "openmw.cfg"]).contains("unsafe"));
    let two = ["a/openmw.exe", "a/resources/version", "b/openmw.exe", "b/resources/version"];
    assert!(try_zip(&two).contains("more than one"));
    assert!(s
        .import_engine(&t.0.join("OpenMW.msi"), Path::new(""), &mut |_| {})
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
    let l = s.import_engine(&file, &tool, &mut |p| println!("{p:?}")).unwrap();
    println!("{:#?}", l.engines);
    assert!(l.engines[0].dir.join("resources/vfs").is_dir());
}
