//! Runs umo to fetch a mod list's details and to install it. One run at a time.

#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use serde::{Deserialize, Serialize};

use crate::domain::umo_progress::{download_bytes, is_nexus_page, parse_nexus_page, ModRow, Progress};
use crate::instance::check::CheckReport;
use crate::instance::create::CopyProgress;
use crate::instance::{update, Instance};
use crate::nexus::key::ApiKey;
use crate::nxm;
use crate::process::{interrupt, Tree};
use crate::skip::Plan;
use crate::tracker::{Summary, Tracker};
use crate::umo::{is_finished, Umo};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    /// Fetch the list's details: versions, sizes and files.
    Details,
    Install,
    /// Run MOMW Configurator (see `configure`).
    Configure,
    /// Delete downloads (see `downloads`).
    Cleanup,
    /// Copy a setup made with umo (see `import`).
    Import,
}

/// umo's own estimate.
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sizes {
    pub download_bytes: u64,
    pub mods_bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    pub url: String,
    pub name: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    pub ok: bool,
    pub message: String,
    /// Last lines of umo's error output.
    pub details: String,
}

/// Emitted as `install-progress`.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub running: bool,
    pub stopping: bool,
    pub instance: String,
    pub kind: Option<Kind>,
    /// What is happening before umo starts, if anything.
    pub preparing: Option<String>,
    pub progress: Progress,
    pub mods: Vec<ModRow>,
    /// Waiting for the user to click "Slow download" here.
    pub page: Option<Page>,
    pub sizes: Option<Sizes>,
    /// Which downloads are finished.
    pub downloads: Option<Summary>,
    /// Configure only: what the configurator said, and how the check went.
    pub log: Vec<String>,
    pub report: Option<CheckReport>,
    /// Import only.
    pub copy: Option<CopyProgress>,
    pub outcome: Option<Outcome>,
}

pub struct Inner {
    data_dir: PathBuf,
    state: Mutex<Snapshot>,
    running: AtomicBool,
    stop: AtomicBool,
}

#[derive(Clone)]
pub struct Jobs(Arc<Inner>);

/// Held while a run is going. The file lock also covers a second copy of the
/// app, and is released by the system if the app crashes.
pub struct Running {
    jobs: Jobs,
    _lock: File,
}

impl Drop for Running {
    fn drop(&mut self) {
        let mut s = self.jobs.0.state.lock().unwrap();
        s.running = false;
        s.stopping = false;
        s.preparing = None;
        s.page = None;
        drop(s);
        self.jobs.0.running.store(false, Ordering::SeqCst);
    }
}

fn take_lock(data_dir: &Path) -> Result<File, String> {
    let file = data_dir.join("install.lock");
    let open = || {
        fs::create_dir_all(data_dir)?;
        File::options().create(true).truncate(false).write(true).open(&file)
    };
    let f = open().map_err(|e| format!("Couldn't open {}: {e}", file.display()))?;
    f.try_lock().map_err(|_| "Another copy of this app is busy with mods. Wait for it to finish.")?;
    Ok(f)
}

impl Jobs {
    /// Also puts back a Nexus link setting left over from a crash.
    pub fn load(data_dir: PathBuf) -> Jobs {
        if let Ok(_lock) = take_lock(&data_dir) {
            let _ = nxm::restore(&data_dir);
        }
        Jobs(Arc::new(Inner {
            data_dir,
            state: Mutex::default(),
            running: AtomicBool::new(false),
            stop: AtomicBool::new(false),
        }))
    }

    pub fn snapshot(&self) -> Snapshot {
        self.0.state.lock().unwrap().clone()
    }

    pub fn is_running(&self) -> bool {
        self.0.running.load(Ordering::SeqCst)
    }

    pub fn stop_flag(&self) -> &AtomicBool {
        &self.0.stop
    }

    pub fn data_dir(&self) -> &Path {
        &self.0.data_dir
    }

    pub fn start(&self, instance: &str, kind: Kind) -> Result<Running, String> {
        if self.0.running.swap(true, Ordering::SeqCst) {
            return Err("Something is already running. Wait for it to finish.".into());
        }
        let lock = take_lock(&self.0.data_dir).inspect_err(|_| {
            self.0.running.store(false, Ordering::SeqCst);
        })?;
        self.0.stop.store(false, Ordering::SeqCst);
        let mut s = self.0.state.lock().unwrap();
        let sizes = s.sizes.filter(|_| s.instance == instance);
        *s = Snapshot {
            running: true,
            instance: instance.into(),
            kind: Some(kind),
            sizes,
            ..Default::default()
        };
        Ok(Running { jobs: self.clone(), _lock: lock })
    }

    pub fn update(&self, f: impl FnOnce(&mut Snapshot)) {
        f(&mut self.0.state.lock().unwrap());
    }

    pub fn stop(&self) {
        if self.is_running() {
            self.0.stop.store(true, Ordering::SeqCst);
            self.update(|s| s.stopping = true);
        }
    }

    /// For closing the app: stop, and wait until everything is put back.
    pub fn shut_down(&self) {
        self.stop();
        let until = Instant::now() + Duration::from_secs(8);
        while self.is_running() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

/// How long umo gets to save its records after Stop. Shorter than the wait in
/// `Jobs::shut_down`.
/// umo's last messages kept for the details.
const DETAIL_LINES: usize = 400;
const STOP_TIME: Duration = Duration::from_secs(4);

pub struct Request<'a> {
    pub kind: Kind,
    pub umo: &'a Umo,
    pub key: &'a ApiKey,
    pub mod_list: &'a str,
    pub beta: bool,
    pub premium: bool,
    /// Names by Nexus game and mod number, to show which page is open.
    pub names: HashMap<(String, String), String>,
    /// Follow which downloads are finished.
    pub track: bool,
    /// Real mod names by umo's names, if known.
    pub mod_names: HashMap<String, String>,
    /// Mods to leave out.
    pub skip: Option<&'a Plan>,
}

/// Tell the UI, but not too often.
pub(crate) struct Report<'a> {
    jobs: &'a Jobs,
    changed: &'a mut dyn FnMut(Snapshot),
    last: Instant,
    waiting: bool,
}

impl<'a> Report<'a> {
    pub fn new(jobs: &'a Jobs, changed: &'a mut dyn FnMut(Snapshot)) -> Report<'a> {
        Report { jobs, changed, last: Instant::now(), waiting: false }
    }

    pub fn send(&mut self, now: bool) {
        self.waiting = true;
        self.flush(now);
    }

    pub fn flush(&mut self, now: bool) {
        if self.waiting && (now || self.last.elapsed() >= Duration::from_millis(300)) {
            self.last = Instant::now();
            self.waiting = false;
            (self.changed)(self.jobs.snapshot());
        }
    }
}

/// `run`, remembering with the mod list how far it got. `version`: the site's,
/// from before the details were asked for.
pub fn run_for(
    inst: &Instance,
    version: Option<String>,
    jobs: &Jobs,
    req: &Request<'_>,
    changed: &mut dyn FnMut(Snapshot),
    open_page: &mut dyn FnMut(&str),
) -> Result<Outcome, String> {
    let mut begun = false;
    let mut begin = |s: &Snapshot| {
        if req.kind == Kind::Install && s.progress.worked && !begun {
            // If this fails, the next message tries again.
            begun = update::begin_changes(inst).is_ok();
        }
    };
    let result = run(
        jobs,
        req,
        &mut |s| {
            begin(&s);
            changed(s);
        },
        open_page,
    );
    begin(&jobs.snapshot());
    if result.as_ref().is_ok_and(|o| o.ok) {
        match req.kind {
            Kind::Details => update::note_details(inst, version)?,
            Kind::Install => update::note_installed(inst)?,
            Kind::Configure | Kind::Cleanup | Kind::Import => {}
        }
    }
    result
}

pub fn run(
    jobs: &Jobs,
    req: &Request<'_>,
    changed: &mut dyn FnMut(Snapshot),
    open_page: &mut dyn FnMut(&str),
) -> Result<Outcome, String> {
    let args: Vec<&str> = match req.kind {
        Kind::Configure | Kind::Cleanup | Kind::Import => return Err("umo doesn't do this.".into()),
        // Verbose goes to stderr: each mod's error, for the details.
        Kind::Details => vec!["sync", req.mod_list, "--verbose"],
        Kind::Install => {
            // umo listens here; a second one would fail part-way.
            TcpListener::bind(nxm::UMO).map_err(|_| {
                "umo is already running, or another program uses its port (6666). Close it and try again."
            })?;
            vec!["install", req.mod_list, "--no-gui", "--no-notifications", "--verbose"]
        }
    };
    let mut cmd = req.umo.command(Some(req.key))?;
    cmd.args(args).env("YAMZ", "1");
    if let (Kind::Install, Some(names)) = (req.kind, req.skip.and_then(Plan::umo_skip)) {
        cmd.arg("--skip").arg(names);
    }
    if req.kind == Kind::Details && req.beta {
        cmd.arg("--beta");
    }
    // umo writes the page it wants here instead of opening it.
    let page_file = req.umo.dir().join(".umo-url");
    let _ = fs::remove_file(&page_file);
    let _borrowed = match (req.kind, req.premium) {
        (Kind::Install, false) => Some(nxm::borrow(jobs.data_dir())?),
        _ => None,
    };

    let version = req.umo.list_dir(req.mod_list).join("version.txt");
    let stamp = || fs::metadata(&version).and_then(|m| m.modified()).ok();
    let before: Option<SystemTime> = stamp();

    let mut tracker = None;
    if req.kind == Kind::Install && req.track {
        jobs.update(|s| s.preparing = Some("Checking what is already here…".into()));
        changed(jobs.snapshot());
        let off = req.skip.map(Plan::umo_names).unwrap_or_default();
        tracker = Tracker::ask(req.umo, req.mod_list, req.mod_names.clone(), &off);
        let downloads = tracker.as_ref().map(Tracker::summary);
        jobs.update(|s| (s.preparing, s.downloads) = (None, downloads));
        if jobs.0.stop.load(Ordering::SeqCst) {
            return Ok(Outcome { ok: false, message: "Stopped.".into(), details: String::new() });
        }
    }

    let done = follow(jobs, req, cmd, &page_file, tracker.as_mut(), changed, open_page);
    if let Some(t) = &mut tracker {
        let last = t.finish();
        jobs.update(|s| s.downloads = Some(last));
    }
    let done = done?;
    if done.stopped {
        return Ok(Outcome {
            ok: false,
            message: "Stopped. Nothing is lost: start again to continue.".into(),
            details: String::new(),
        });
    }
    let p = jobs.snapshot().progress;
    let failed = jobs.snapshot().mods.iter().filter(|m| m.error.is_some()).count();
    let mods = |n: usize| if n == 1 { "1 mod".to_string() } else { format!("{n} mods") };
    let (ok, message) = match (req.kind, done.code) {
        (_, Some(3)) => {
            (false, "umo refuses to run with administrator rights. Start this app normally.".into())
        }
        (_, Some(0)) if failed > 0 => (false, format!("{} failed. Start again to retry.", mods(failed))),
        (Kind::Details, Some(0)) => (true, "The list's details are ready.".into()),
        // umo also ends with 0 if mods are missing, but writes this file only
        // when everything is there.
        (Kind::Install, Some(0)) if stamp().is_some() && (stamp() != before || !p.worked) => {
            (true, "All mods are installed.".into())
        }
        // umo doesn't write the file if nothing is left to do, for example
        // because the only missing mod was turned off.
        (Kind::Install, Some(0)) if !p.worked && req.skip.is_some_and(|s| rest_is_there(req, s)) => {
            (true, "All mods are installed.".into())
        }
        (Kind::Install, Some(0)) => {
            (false, "Some mods aren't finished. Start again to continue. What is done is kept.".into())
        }
        (Kind::Install, Some(2)) => {
            (false, "umo needs the list's details first. Get them, then try again.".into())
        }
        (_, Some(_)) if failed > 0 => (false, format!("{} failed. Start again to retry.", mods(failed))),
        (_, code) => {
            (false, format!("umo stopped early (code {}).", code.map_or("unknown".into(), |c| c.to_string())))
        }
    };
    if req.kind == Kind::Details && matches!(done.code, Some(0)) {
        let sizes = read_sizes(req);
        jobs.update(|s| s.sizes = sizes);
    }
    Ok(Outcome { ok, message, details: done.stderr })
}

struct Done {
    code: Option<i32>,
    stopped: bool,
    stderr: String,
}

fn follow(
    jobs: &Jobs,
    req: &Request<'_>,
    mut cmd: Command,
    page_file: &Path,
    mut tracker: Option<&mut Tracker>,
    changed: &mut dyn FnMut(Snapshot),
    open_page: &mut dyn FnMut(&str),
) -> Result<Done, String> {
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let (mut child, tree) = Tree::spawn(cmd).map_err(|e| format!("Couldn't start umo: {e}"))?;
    let (tx, lines) = mpsc::channel::<String>();
    let out = child.stdout.take();
    std::thread::spawn(move || {
        let mut r = BufReader::new(match out {
            Some(o) => o,
            None => return,
        });
        let mut buf = vec![];
        while r.read_until(b'\n', &mut buf).is_ok_and(|n| n > 0) {
            if tx.send(String::from_utf8_lossy(&buf).into_owned()).is_err() {
                return;
            }
            buf.clear();
        }
    });
    let err = child.stderr.take();
    let tail = Arc::new(Mutex::new(std::collections::VecDeque::<String>::new()));
    let tail2 = tail.clone();
    std::thread::spawn(move || {
        let mut r = BufReader::new(match err {
            Some(e) => e,
            None => return,
        });
        let mut buf = vec![];
        while r.read_until(b'\n', &mut buf).is_ok_and(|n| n > 0) {
            let mut t = tail2.lock().unwrap();
            t.push_back(String::from_utf8_lossy(&buf).trim_end().to_string());
            if t.len() > DETAIL_LINES {
                t.pop_front();
            }
            buf.clear();
        }
    });

    let mut report = Report::new(jobs, changed);
    report.send(true);
    let mut progress = Progress::default();
    if req.kind == Kind::Install {
        progress.kept = kept_parts(&req.umo.cache_dir().join("archive-cache"));
    }
    let mut stopped = false;
    let mut exited: Option<Instant> = None;
    let mut code = None;
    let mut asked: Option<Instant> = None;
    let mut scanned = Instant::now();
    loop {
        let mut got = 0;
        let mut ended = false;
        match lines.recv_timeout(Duration::from_millis(100)) {
            Ok(l) => {
                got += usize::from(progress.apply(&l));
                while let Ok(l) = lines.try_recv() {
                    got += usize::from(progress.apply(&l));
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                ended = true;
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        if got > 0 {
            jobs.update(|s| {
                s.progress = progress.clone();
                s.mods = progress.rows();
            });
            report.send(false);
        }
        if let Some(url) = take_page(page_file) {
            let name = parse_nexus_page(&url)
                .and_then(|(g, id)| req.names.get(&(g.to_string(), id.to_string())).cloned());
            open_page(&url);
            jobs.update(|s| s.page = Some(Page { url, name }));
            report.send(true);
        }
        // Once umo has moved past downloading there is nothing left to click.
        if matches!(progress.phase, crate::domain::umo_progress::Phase::Extracting) {
            jobs.update(|s| s.page = None);
        }
        if let Some(t) = tracker.as_mut().filter(|_| scanned.elapsed() >= Duration::from_secs(2)) {
            t.scan();
            let now = t.summary();
            jobs.update(|s| s.downloads = Some(now));
            report.send(false);
            scanned = Instant::now();
        }
        report.flush(false);
        if jobs.0.stop.load(Ordering::SeqCst) && asked.is_none() {
            stopped = exited.is_none();
            let listens = std::env::current_exe().is_ok_and(|app| !cfg!(test) && interrupt(&app, child.id()));
            if !listens {
                tree.kill();
            }
            asked = Some(Instant::now());
        }
        if exited.is_none() && asked.is_some_and(|t| t.elapsed() > STOP_TIME) {
            tree.kill();
        }
        if exited.is_none() {
            if let Some(s) = child.try_wait().map_err(|e| format!("Lost track of umo: {e}"))? {
                code = s.code();
                exited = Some(Instant::now());
            }
        }
        if let Some(t) = exited {
            if ended || t.elapsed() > Duration::from_secs(5) {
                break;
            }
        }
    }
    // Nothing umo started may outlive it.
    tree.kill();
    let text = tail.lock().unwrap().iter().cloned().collect::<Vec<_>>().join("\n");
    Ok(Done { code, stopped, stderr: text.replace(req.key.secret(), "(hidden)") })
}

/// Half-finished downloads: folder and file name, and size.
fn kept_parts(dir: &Path) -> Vec<(String, String, u64)> {
    let list = |d: &Path| fs::read_dir(d).into_iter().flatten().flatten().collect::<Vec<_>>();
    let mut out = vec![];
    for d in list(dir).into_iter().filter(|d| d.file_type().is_ok_and(|t| t.is_dir())) {
        let folder = d.file_name().to_string_lossy().into_owned();
        for f in list(&d.path()) {
            let name = f.file_name().to_string_lossy().into_owned();
            if let (Some(stem), Ok(m)) = (name.strip_suffix(".archive.part"), f.metadata()) {
                if m.is_file() {
                    out.push((folder.clone(), stem.to_string(), m.len()));
                }
            }
        }
    }
    out
}

/// The page umo wants opened, if it wrote one.
fn take_page(file: &Path) -> Option<String> {
    let text = fs::read_to_string(file).ok()?;
    let url = text.trim();
    // It may be half-written; try again on the next round.
    if !is_nexus_page(url) {
        return None;
    }
    fs::remove_file(file).ok()?;
    Some(url.to_string())
}

/// umo's own records say that every mod that is on is finished.
fn rest_is_there(req: &Request<'_>, skip: &Plan) -> bool {
    match (req.umo.wanted(req.mod_list), req.umo.records("installed", req.mod_list)) {
        (Some(wanted), Some(there)) => all_finished(&wanted, &there, &skip.umo_names()),
        _ => false,
    }
}

fn all_finished(
    wanted: &serde_json::Value,
    there: &serde_json::Value,
    off: &std::collections::HashSet<String>,
) -> bool {
    let Some(wanted) = wanted.as_object().filter(|w| !w.is_empty()) else { return false };
    wanted.iter().filter(|(name, _)| !off.contains(*name)).all(|(name, files)| {
        files.as_object().is_some_and(|f| f.iter().all(|(k, w)| is_finished(w, &there[name][k])))
    })
}

pub(crate) fn read_sizes(req: &Request<'_>) -> Option<Sizes> {
    let raw = download_bytes(&req.umo.wanted(req.mod_list)?) as f64;
    // The same allowances umo uses.
    let download = raw * 1.2;
    (raw > 0.0).then_some(Sizes { download_bytes: download as u64, mods_bytes: (download * 1.85) as u64 })
}
