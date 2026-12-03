//! Unit tests for the core logic. Fixtures are real MOMW Tools Pack 1.60
//! listings (`fixtures/pack-1.60-*.txt`: "F <size> <path>" / "D 0 <path>/").

use super::archive_rules::*;
use super::compat::*;
use super::openmw_cfg::*;
use super::platform::*;
use super::version::*;

const LINUX: &str = include_str!("fixtures/pack-1.60-linux.txt");
const MACOS: &str = include_str!("fixtures/pack-1.60-macos.txt");
const WINDOWS: &str = include_str!("fixtures/pack-1.60-windows.txt");
const VERSION_TXT: &str = include_str!("fixtures/version-1.60.txt");

fn entries(fixture: &str, prefix: &str) -> Vec<RawEntry> {
    fixture
        .lines()
        .filter(|l| !l.is_empty())
        .map(|l| {
            let mut it = l.splitn(3, ' ');
            let kind = it.next().unwrap();
            let size: u64 = it.next().unwrap().parse().unwrap();
            let path = format!("{prefix}{}", it.next().unwrap());
            RawEntry {
                path,
                kind: if kind == "D" { EntryKind::Dir } else { EntryKind::File },
                size,
                mode: None,
            }
        })
        .collect()
}

const WIN: Platform = Platform { os: Os::Windows, arch: Arch::Amd64 };
const MAC_ARM: Platform = Platform { os: Os::MacOs, arch: Arch::Arm64 };
const MAC_X64: Platform = Platform { os: Os::MacOs, arch: Arch::Amd64 };
const LIN: Platform = Platform { os: Os::Linux, arch: Arch::Amd64 };
const LIN_ARM: Platform = Platform { os: Os::Linux, arch: Arch::Arm64 };

fn pack_160() -> Version {
    Version::parse("1.60").unwrap()
}

// ---------- version ----------

#[test]
fn parses_real_version_txt() {
    let info = parse_version_txt(VERSION_TXT).expect("pack line");
    assert_eq!(info.pack, "1.60");
    assert_eq!(info.component("umo").unwrap().raw, "0.11.4");
    assert_eq!(info.component("MOMW Configurator").unwrap().raw, "1.28");
    assert_eq!(info.component("Lumenaire").unwrap().raw, "1.0-test (b8f490016195)");
    assert_eq!(info.component("7-zip").unwrap().raw, "2602");
    assert_eq!(info.components.len(), 10);
}

#[test]
fn version_txt_with_bom_and_crlf() {
    let t = "\u{feff}MOMW Tools Pack version:\t1.61\r\numo version:\t0.12\r\n";
    let info = parse_version_txt(t).unwrap();
    assert_eq!(info.pack, "1.61");
    assert_eq!(info.component("umo").unwrap().raw, "0.12");
}

#[test]
fn version_txt_without_pack_line_is_none() {
    assert!(parse_version_txt("umo version: 0.11").is_none());
    assert!(parse_version_txt("").is_none());
}

#[test]
fn version_ordering() {
    let v = |s| Version::parse(s).unwrap();
    assert!(v("1.60") > v("1.58"));
    assert!(v("1.58") > v("1.9")); // numeric, not lexical
    assert_eq!(v("1.6"), v("1.6.0"));
    assert_eq!(v("1.0-test (b8f490016195)"), v("1.0"));
    assert_eq!(v("v2.1"), v("2.1"));
    assert!(Version::parse("test").is_none());
}

// ---------- compat ----------

#[test]
fn compat_levels() {
    let v = |s| Version::parse(s).unwrap();
    assert_eq!(assess(Some(&v("1.60"))), Compatibility::Tested);
    assert_eq!(assess(Some(&v("1.58"))), Compatibility::SupportedUntested);
    assert_eq!(assess(Some(&v("1.59"))), Compatibility::SupportedUntested);
    assert_eq!(assess(Some(&v("1.61"))), Compatibility::NewerUntested);
    assert_eq!(assess(Some(&v("1.49"))), Compatibility::TooOld);
    assert_eq!(assess(None), Compatibility::Unknown);
    assert!(!Compatibility::TooOld.allowed());
    assert!(Compatibility::NewerUntested.allowed());
}

// ---------- paths ----------

#[test]
fn path_normalisation() {
    assert_eq!(normalize_entry_path("./umo/args.py").unwrap().as_deref(), Some("umo/args.py"));
    assert_eq!(normalize_entry_path("umo\\args.py").unwrap().as_deref(), Some("umo/args.py"));
    assert_eq!(normalize_entry_path("a//b/./c").unwrap().as_deref(), Some("a/b/c"));
    assert_eq!(normalize_entry_path("./").unwrap(), None);
    assert!(normalize_entry_path("../evil").is_err());
    assert!(normalize_entry_path("a/../../evil").is_err());
    assert!(normalize_entry_path("/etc/passwd").is_err());
    assert!(normalize_entry_path("C:\\Windows\\x.dll").is_err());
    assert!(normalize_entry_path("C:/x").is_err());
}

#[test]
fn symlink_safety() {
    assert!(symlink_target_is_safe("a/b/link", "../c"));
    assert!(symlink_target_is_safe("a/link", "b/c"));
    assert!(symlink_target_is_safe("Frameworks/Current", "A"));
    assert!(!symlink_target_is_safe("link", "../outside"));
    assert!(!symlink_target_is_safe("a/link", "../../outside"));
    assert!(!symlink_target_is_safe("a/link", "/usr/bin/sh"));
}

#[test]
fn archive_name_matching() {
    assert!(is_pack_archive_name("momw-tools-pack-linux.tar.gz", Os::Linux));
    assert!(is_pack_archive_name("momw-tools-pack-linux (1).tar.gz", Os::Linux));
    assert!(is_pack_archive_name("MOMW-Tools-Pack-Windows.ZIP", Os::Windows));
    assert!(!is_pack_archive_name("momw-tools-pack-windows.zip", Os::Linux));
    assert!(!is_pack_archive_name("momw-tools-pack-linux.tar.gz.part", Os::Linux));
}

// ---------- inspection on real layouts ----------

fn check_ok(fixture: &str, platform: Platform) {
    let es = entries(fixture, "");
    let ins = inspect(&es, &platform);
    assert_eq!(ins.root_prefix, "");
    assert!(ins.has_version_txt);
    assert_eq!(ins.detected_os, Some(platform.os));
    assert!(ins.unsafe_entries.is_empty());
    assert!(ins.missing_required.is_empty(), "missing: {:?}", ins.missing_required);
    let v = verdict(&ins, &platform, assess(Some(&pack_160())), Some("1.60"));
    assert!(v.ok(), "errors: {:?}", v.errors);
}

#[test]
fn real_windows_pack_passes() {
    check_ok(WINDOWS, WIN);
}

#[test]
fn real_macos_pack_passes_both_arches() {
    check_ok(MACOS, MAC_ARM);
    check_ok(MACOS, MAC_X64);
    let ins = inspect(&entries(MACOS, ""), &MAC_ARM);
    let v = verdict(&ins, &MAC_ARM, Compatibility::Tested, Some("1.60"));
    assert!(v.warnings.iter().any(|w| w.contains("Rosetta")));
}

#[test]
fn real_linux_pack_passes_amd64() {
    check_ok(LINUX, LIN);
}

#[test]
fn linux_arm64_is_blocked() {
    let ins = inspect(&entries(LINUX, ""), &LIN_ARM);
    let v = verdict(&ins, &LIN_ARM, Compatibility::Tested, Some("1.60"));
    assert!(!v.ok());
    assert!(v.errors.iter().any(|e| e.contains("ARM64")));
}

#[test]
fn wrapped_in_single_folder() {
    let es = entries(LINUX, "momw-tools-pack-linux/");
    let ins = inspect(&es, &LIN);
    assert_eq!(ins.root_prefix, "momw-tools-pack-linux/");
    assert!(ins.has_version_txt);
    assert!(ins.missing_required.is_empty());
    assert_eq!(ins.pack_relative("momw-tools-pack-linux/umo"), Some("umo"));
    assert_eq!(ins.pack_relative("momw-tools-pack-linux/"), None);
}

#[test]
fn wrong_os_pack_gets_clear_message() {
    let ins = inspect(&entries(WINDOWS, ""), &LIN);
    assert_eq!(ins.detected_os, Some(Os::Windows));
    let v = verdict(&ins, &LIN, Compatibility::Tested, Some("1.60"));
    assert_eq!(v.errors.len(), 1);
    assert!(v.errors[0].contains("Windows version"));
    assert!(v.errors[0].contains("momw-tools-pack-linux.tar.gz"));
}

#[test]
fn random_archive_is_rejected() {
    let es = vec![RawEntry { path: "photos/cat.jpg".into(), kind: EntryKind::File, size: 10, mode: None }];
    let ins = inspect(&es, &WIN);
    let v = verdict(&ins, &WIN, Compatibility::Unknown, None);
    assert!(v.errors[0].contains("doesn't look like a MOMW Tools Pack"));
}

#[test]
fn empty_archive_is_rejected() {
    let ins = inspect(&[], &WIN);
    let v = verdict(&ins, &WIN, Compatibility::Unknown, None);
    assert!(v.errors.iter().any(|e| e.contains("empty")));
}

#[test]
fn zip_slip_is_rejected() {
    let mut es = entries(WINDOWS, "");
    es.push(RawEntry { path: "../../AppData/evil.exe".into(), kind: EntryKind::File, size: 1, mode: None });
    let ins = inspect(&es, &WIN);
    assert_eq!(ins.unsafe_entries.len(), 1);
    let v = verdict(&ins, &WIN, Compatibility::Tested, Some("1.60"));
    assert!(!v.ok());
}

#[test]
fn escaping_symlink_is_rejected() {
    let mut es = entries(LINUX, "");
    es.push(RawEntry {
        path: "evil".into(),
        kind: EntryKind::Symlink { target: "../../.bashrc".into() },
        size: 0,
        mode: None,
    });
    let ins = inspect(&es, &LIN);
    assert_eq!(ins.unsafe_entries.len(), 1);
}

#[test]
fn missing_required_tool_is_reported() {
    let es: Vec<_> = entries(WINDOWS, "").into_iter().filter(|e| e.path != "umo.exe").collect();
    let ins = inspect(&es, &WIN);
    assert_eq!(ins.missing_required.len(), 1);
    assert_eq!(ins.missing_required[0].role, ToolRole::Umo);
    // OS is still detected from the configurator.
    assert_eq!(ins.detected_os, Some(Os::Windows));
    let v = verdict(&ins, &WIN, Compatibility::Tested, Some("1.60"));
    assert!(v.errors.iter().any(|e| e.contains("umo (umo.exe)")));
}

#[test]
fn too_old_pack_is_blocked_newer_is_warned() {
    let ins = inspect(&entries(WINDOWS, ""), &WIN);
    let old = verdict(&ins, &WIN, assess(Version::parse("1.49").as_ref()), Some("1.49"));
    assert!(old.errors.iter().any(|e| e.contains("older than 1.58")));
    let newer = verdict(&ins, &WIN, assess(Version::parse("1.70").as_ref()), Some("1.70"));
    assert!(newer.ok());
    assert!(newer.warnings.iter().any(|w| w.contains("newer than")));
}

#[test]
fn oversized_archive_is_blocked() {
    let mut es = entries(WINDOWS, "");
    es.push(RawEntry { path: "huge.bin".into(), kind: EntryKind::File, size: MAX_TOTAL_BYTES, mode: None });
    let ins = inspect(&es, &WIN);
    let v = verdict(&ins, &WIN, Compatibility::Tested, Some("1.60"));
    assert!(v.errors.iter().any(|e| e.contains("far larger")));
}

// ------------------------------------------------------------ openmw.cfg

fn win(s: &str) -> AbsPath {
    AbsPath::parse(s, PathStyle::Windows).unwrap()
}

fn unix(s: &str) -> AbsPath {
    AbsPath::parse(s, PathStyle::Unix).unwrap()
}

#[test]
fn cfg_paths_become_relative() {
    let (root, dir) = (win(r"P:\pb"), win(r"P:\pb\config"));
    let text = "# data=P:\\pb\\x\r\ndata=p:\\PB\\mods\\A b\r\ndata=\"P:/pb/mods/C && D\"\r\ndata=P:\\pb2\\x\r\ndata=P:\\pb\\config\r\nfallback=a,P:\\pb\r\ncontent=x.esp";
    let (out, n) = make_relative(text, &dir, &root);
    assert_eq!(n, 3);
    assert_eq!(
        out,
        "# data=P:\\pb\\x\r\ndata=../mods/A b\r\ndata=\"../mods/C && D\"\r\ndata=P:\\pb2\\x\r\ndata=.\r\nfallback=a,P:\\pb\r\ncontent=x.esp"
    );
    assert_eq!(make_relative(&out, &dir, &root).1, 0);
}

#[test]
fn cfg_unix_paths_are_case_sensitive() {
    let (root, dir) = (unix("/games/pb"), unix("/games/pb/config"));
    let (out, n) = make_relative("data=/games/pb/mods\ndata=/games/PB/mods\n", &dir, &root);
    assert_eq!((out.as_str(), n), ("data=../mods\ndata=/games/PB/mods\n", 1));
}

#[test]
fn cfg_leaks_are_found() {
    let (root, dir) = (win(r"P:\pb"), win(r"P:\pb\config"));
    let text = "data=../mods\ndata=../../pb2\ndata=C:\\x\ndata=P:\\pb\\mods\ndata=\\x\ndata=C:x\nconfig=\"?userconfig?\"\ncontent=a.esp\n";
    let s = scan(text, &dir, &root);
    let kinds: Vec<_> = s.leaks.iter().map(|l| (l.line, l.kind)).collect();
    use LeakKind::*;
    assert_eq!(kinds, [(2, Outside), (3, Absolute), (4, Absolute), (5, Absolute), (6, Absolute), (7, Token)]);
    assert_eq!(s.folders, [("data".to_string(), "../mods".to_string())]);
    assert_eq!(s.files, [("content".to_string(), "a.esp".to_string())]);
}

#[test]
fn abs_path_handles_windows_forms() {
    assert_eq!(win(r"\\?\C:\a\b"), win("c:/a/./x/../b"));
    assert!(win(r"\\srv\share\a").is_inside(&win(r"\\?\UNC\srv\share")));
    assert!(!win(r"C:\abc").is_inside(&win(r"C:\ab")));
    assert!(!win(r"D:\a").is_inside(&win(r"C:\a")));
    assert!(AbsPath::parse("a/b", PathStyle::Windows).is_none());
}

#[test]
fn long_paths_are_spotted() {
    assert!(!path_too_long(r"C:\Games\List", 191));
    assert!(path_too_long(&format!(r"C:\{}", "x".repeat(110)), 191));
}
