//! A pretend umo (a small script) and a fake key. Nothing here uses Nexus.
#![cfg(windows)]

use super::*;
use crate::domain::platform::Os;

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
