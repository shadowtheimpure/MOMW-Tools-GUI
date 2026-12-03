//! A pretend game: a small script.
#![cfg(windows)]

use super::*;
use crate::instance::{new_id, InstanceStore};

struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn play(script: &str) -> (Temp, Played) {
    let t = Temp(std::env::temp_dir().join(format!("momw-play-{}", new_id())));
    let root = t.0.join("pb");
    let store = InstanceStore::load(t.0.join("app")).unwrap();
    let mut inst = store.create_portable(&root, "T", "starter").unwrap();
    inst.record.program = Some("game.cmd".into());
    for d in ["OpenMW", "config", "userdata/saves/x"] {
        fs::create_dir_all(root.join(d)).unwrap();
    }
    let normal = t.0.join("normal");
    fs::create_dir_all(&normal).unwrap();
    fs::write(
        root.join("OpenMW/game.cmd"),
        format!("@echo off\r\n{}\r\n", script.trim().replace('\n', "\r\n")),
    )
    .unwrap();
    let s = start(&inst, &[normal]).unwrap();
    let r = s.finish(&inst).unwrap();
    (t, r)
}

#[test]
fn a_good_session() {
    let (_t, r) = play(
        "echo [07:00:00.000 *] User data dir: %CD%\\../userdata> ..\\config\\openmw.log\necho x> ..\\userdata\\saves\\x\\1.omwsave",
    );
    assert!(r.ok && r.checked && r.outside.is_empty() && r.saves == 1 && r.log.is_some(), "{r:?}");
}

#[test]
fn says_what_is_wrong_and_what_left_the_folder() {
    let (_t, r) = play(
        "echo [07:00:00.000 *] User data dir: C:\\Windows> ..\\config\\openmw.log\necho [07:00:01.000 E] Fatal error: Failed loading a.esp>> ..\\config\\openmw.log\necho x> ..\\..\\normal\\settings.cfg\nexit /b 1",
    );
    assert!(!r.ok && r.message.contains("couldn't find a file"), "{r:?}");
    assert_eq!(r.problems, ["Failed loading a.esp"]);
    assert!(r.outside.len() == 2 && r.outside[1].contains("settings.cfg"), "{r:?}");
}

#[test]
fn no_log_means_no_promise() {
    let (_t, r) = play("exit /b 5");
    assert!(!r.ok && !r.checked && r.message.contains("code 5"), "{r:?}");
}

#[test]
fn only_one_game_at_a_time() {
    let g = Games::default();
    g.start("a").unwrap();
    assert!(g.start("b").is_err() && g.refuse_if_running("a").is_err() && g.refuse_if_running("b").is_ok());
    g.end(None);
    assert!(g.start("b").is_ok());
}

/// Starts the real game of MOMW_TEST_INSTANCE; close it yourself, or set
/// MOMW_TEST_KILL_S. MOMW_TEST_NORMAL is the normal OpenMW folder to watch.
#[test]
#[ignore]
fn real_play() {
    let root = PathBuf::from(std::env::var("MOMW_TEST_INSTANCE").unwrap());
    let t = Temp(std::env::temp_dir().join(format!("momw-play-{}", new_id())));
    let inst = InstanceStore::load(t.0.join("app")).unwrap().open_portable(&root).unwrap();
    println!("{:?}", launcher::write(&inst));
    let normal: Vec<PathBuf> = std::env::var("MOMW_TEST_NORMAL").map(PathBuf::from).into_iter().collect();
    let mut s = start(&inst, &normal).unwrap();
    if let Ok(n) = std::env::var("MOMW_TEST_KILL_S") {
        std::thread::sleep(std::time::Duration::from_secs(n.parse().unwrap()));
        println!("still running: {}", s.child.try_wait().unwrap().is_none());
        let _ = s.child.kill();
    }
    println!("{:#?}", s.finish(&inst).unwrap());
}
