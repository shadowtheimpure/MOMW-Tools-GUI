//! Tests that umo's settings and the Nexus key stay inside a mod list's folder.

use std::collections::BTreeSet;
use std::time::Duration;

use super::*;
use crate::instance::InstanceStore;

const FAKE: &str = "FAKE-key-for-tests-0123456789+/==";

fn temp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("momw-umo-{name}-{}", crate::instance::new_id()));
    fs::create_dir_all(&d).unwrap();
    d
}

fn files(dir: &Path) -> BTreeSet<PathBuf> {
    let mut out = BTreeSet::new();
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        if e.path().is_dir() {
            out.extend(files(&e.path()));
        } else {
            out.insert(e.path());
        }
    }
    out
}

fn holds_key(dir: &Path) -> bool {
    files(dir).iter().any(|f| {
        let bytes = fs::read(f).unwrap_or_default();
        bytes.windows(FAKE.len()).any(|w| w == FAKE.as_bytes())
    })
}

fn fake_tools(dir: &Path, platform: &Platform) {
    for spec in platform.tool_layout() {
        if matches!(spec.role, ToolRole::Umo | ToolRole::Tes3cmd) {
            let f = dir.join(&spec.rel_path);
            fs::create_dir_all(f.parent().unwrap()).unwrap();
            fs::write(f, b"").unwrap();
        }
    }
}

fn env(cmd: &Command, name: &str) -> Option<String> {
    cmd.get_envs()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .and_then(|(_, v)| v.map(|v| v.to_string_lossy().into_owned()))
}

#[test]
fn settings_stay_inside_and_follow_a_move() {
    let dir = temp("move");
    let platform = crate::pack::current_platform().unwrap();
    let pack = dir.join("pack");
    fake_tools(&pack, &platform);
    let store = InstanceStore::load(dir.join("app")).unwrap();
    let key = ApiKey::parse(FAKE).unwrap();

    let a = dir.join("a");
    let inst = store.create_portable(&a, "Test", "list").unwrap();
    let cmd = Umo::for_instance(&inst, &platform, &pack).command(Some(&key)).unwrap();
    for name in ["UMO_CONF_FILE", "UMO_CONF_DIR", "UMO_CACHE_DIR", "UMO_BASEPATH"] {
        assert!(Path::new(&env(&cmd, name).unwrap()).starts_with(&a), "{name}");
    }
    assert_eq!(env(&cmd, "UMO_NEXUS_API_KEY").unwrap(), FAKE);
    assert!(!holds_key(&dir), "the key was written to a file");

    let b = dir.join("b");
    fs::rename(&a, &b).unwrap();
    let inst = store.open_portable(&b).unwrap();
    let umo = Umo::for_instance(&inst, &platform, &pack);
    umo.command(Some(&key)).unwrap();
    let text = fs::read_to_string(umo.config_file()).unwrap();
    let c: serde_json::Value = serde_json::from_str(&text).unwrap();
    for name in ["BASEPATH", "CACHE_DIR"] {
        assert!(Path::new(c[name].as_str().unwrap()).starts_with(&b), "{name}");
    }
    assert!(!holds_key(&dir));
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn signed_out_still_hides_any_other_key() {
    let dir = temp("nokey");
    let exe = dir.join("umo");
    fs::write(&exe, b"").unwrap();
    let umo = Umo::in_folder(Os::Linux, exe.clone(), exe, &dir.join("s"));
    assert_eq!(env(&umo.command(None).unwrap(), "UMO_NEXUS_API_KEY").unwrap(), NO_KEY);
    let missing = Umo::in_folder(Os::Linux, dir.join("gone"), dir.join("gone"), &dir.join("s2"));
    assert!(missing.command(None).is_err() && !dir.join("s2").exists());
    let _ = fs::remove_dir_all(dir);
}

/// The real umo with a fake key. Set MOMW_TEST_PACK to an extracted pack.
/// `list local` and `check` don't contact Nexus.
#[test]
#[ignore]
fn real_umo_stays_inside() {
    let pack = PathBuf::from(std::env::var("MOMW_TEST_PACK").expect("set MOMW_TEST_PACK"));
    let platform = crate::pack::current_platform().unwrap();
    let tool = |role| {
        let spec = platform.tool_layout().into_iter().find(|s| s.role == role).unwrap();
        spec.rel_path.split('/').fold(pack.clone(), |acc, c| acc.join(c))
    };
    let dir = temp("real");
    let umo = Umo::in_folder(platform.os, tool(ToolRole::Umo), tool(ToolRole::Tes3cmd), &dir);
    let key = ApiKey::parse(FAKE).unwrap();

    // Names only: the user's own settings are never opened.
    let own = match platform.os {
        Os::Windows => PathBuf::from(std::env::var("LOCALAPPDATA").unwrap()).join("umomwd"),
        _ => PathBuf::from(std::env::var("HOME").unwrap()).join(".config"),
    };
    let stamp = |d: &Path| -> Vec<_> {
        files(d).into_iter().map(|f| (f.metadata().and_then(|m| m.modified()).ok(), f)).collect()
    };
    let before = stamp(&own);
    for args in [["check"].as_slice(), ["list", "local"].as_slice()] {
        let mut cmd = umo.command(Some(&key)).unwrap();
        cmd.args(args);
        let out = process::capture(cmd, Duration::from_secs(90)).unwrap();
        println!("{args:?} -> {:?}\n{}{}", out.code(), out.stdout, out.stderr);
        assert_eq!(out.code(), Some(0));
        assert!(!out.stdout.contains(FAKE) && !out.stderr.contains(FAKE));
    }
    for f in files(&dir) {
        println!("{}", f.strip_prefix(&dir).unwrap().display());
    }
    assert_eq!(before, stamp(&own), "the user's own umo folder changed");
    assert!(!holds_key(&dir));
    let _ = fs::remove_dir_all(dir);
}
