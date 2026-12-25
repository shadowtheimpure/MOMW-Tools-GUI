//! Runs MOMW Configurator for an installed mod list, then fixes and checks
//! the result (docs/PLAN.md §4.3).

pub mod backup;
pub mod custom;

#[cfg(test)]
mod tests;

use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use crate::domain::openmw_cfg::{comment_out, entries};
use crate::domain::platform::{Platform, ToolRole};
use crate::install::{Jobs, Outcome, Report, Snapshot};
use crate::instance::check::{check_any, fix_paths, CheckReport};
use crate::instance::{write_atomic, Instance, CONFIGURED_FILE};
use crate::own;
use crate::process::{self, Tree};
use crate::saved::{Saved, Server};
use crate::skip::Plan;

const LOG_LINES: usize = 400;
/// Lumenaire's, while it writes. A stopped run leaves it behind.
const LUMENAIRE_LOCK: &str = ".luminaire.lock";
/// The configurator has Lumenaire convert candle flames when the list has a
/// mod of exactly this name, whether or not it is turned off.
const ENLIGHTENED_FLAMES: &str = "Enlightened Flames";

pub struct Request<'a> {
    pub inst: &'a Instance,
    pub platform: &'a Platform,
    /// The app's Tools Pack, for instances without their own.
    pub pack_dir: &'a Path,
    /// Also prepare walking paths for characters. Slow.
    pub navmesh: bool,
    /// Mods to leave out and to add.
    pub skip: Option<&'a Plan>,
    /// The list as it was for the installed version. `None`: the newest one.
    pub saved: Option<&'a Saved>,
}

pub fn run(jobs: &Jobs, req: &Request<'_>, changed: &mut dyn FnMut(Snapshot)) -> Result<Outcome, String> {
    let p = req.inst.paths();
    preflight(req)?;
    let temp = p.state.join("tmp");
    for d in [&p.config, &p.user_data, &p.state, &temp] {
        fs::create_dir_all(d).map_err(|e| format!("Couldn't create {}: {e}", d.display()))?;
    }
    let toml = req.inst.write_configurator_toml(req.platform, req.pack_dir)?;
    let kept = backup::make(req.inst)?;
    // Lumenaire runs for seconds, so an older lock is left from a run that was stopped.
    clear_locks(req.inst, Duration::from_secs(60));
    // Until it has worked again, it isn't configured.
    let _ = fs::remove_file(p.state.join(CONFIGURED_FILE));

    let cfg = p.config.join("openmw.cfg");
    let stamp = || fs::metadata(&cfg).and_then(|m| m.modified()).ok();
    let before = stamp();
    let portable = req.inst.root.is_some();
    // Portable runs GoCoverify itself, below.
    // The mods must be right before any tool runs.
    let args: &[&str] = match (req.skip.is_some(), portable) {
        (true, _) => &["--no-delta-plugin", "--no-gocoverify", "--no-lightfixes"],
        (false, true) => &["--no-gocoverify", "--no-lightfixes"],
        (false, false) => &[],
    };
    // Every run asks for the list, also with `--only-tools`.
    let server = req.saved.map(Server::start).transpose()?;
    let command = |extra: &[&str]| {
        let mut cmd = command(req, &toml, &temp, extra);
        if let Some(s) = &server {
            cmd.arg("--momw-url").arg(s.url());
        }
        cmd
    };
    let mut first = follow(jobs, command(args), changed);
    if let Ok(d) = &first {
        custom::note_log(req.inst, &d.log);
    }
    let fine = |d: &Result<Done, String>| d.as_ref().is_ok_and(|d| !d.stopped && d.code == Some(0));
    if let (Some(plan), true) = (req.skip, fine(&first) && stamp().is_some() && stamp() != before) {
        let rest: &[&str] = if portable {
            &["--only-tools", "--no-gocoverify", "--no-lightfixes"]
        } else {
            &["--only-tools"]
        };
        first = change_mods(req.inst, plan).and_then(|()| follow(jobs, command(rest), changed));
    }
    if portable && fine(&first) {
        first = portable_tools(jobs, req, &temp, &command, changed);
    }
    if first.as_ref().is_ok_and(|d| d.stopped) {
        clear_locks(req.inst, Duration::ZERO);
    }
    let problem = match &first {
        Ok(d) if d.stopped => Some("Stopped.".to_string()),
        Ok(d) if d.code != Some(0) => Some(explain(d)),
        Ok(_) if stamp().is_none() || stamp() == before => {
            Some("MOMW Configurator finished, but didn't write new settings.".into())
        }
        Ok(_) => None,
        Err(e) => Some(e.clone()),
    };
    if let Some(problem) = problem {
        backup::put_back(req.inst, &kept)?;
        let _ = finish(req.inst);
        return Ok(failed(format!("{problem} Your earlier settings were put back.")));
    }

    crate::skip::applied(req.inst);
    let mut mesh = None;
    if req.navmesh {
        // Before the paths are fixed: the tool needs full ones.
        let args =
            ["--only-tools", "--no-delta-plugin", "--no-gocoverify", "--no-lightfixes", "--run-navmeshtool"];
        mesh = match follow(jobs, command(&args), changed) {
            Ok(d) if d.stopped => Some("You stopped the walking paths."),
            Ok(d) if d.code == Some(0) && move_navmesh(req.inst).is_ok() => None,
            _ => Some("The walking paths couldn't be prepared."),
        };
    }

    let report = finish(req.inst)?;
    let ok = report.ok();
    jobs.update(|s| s.report = Some(report));
    let outcome = match (ok, mesh) {
        (true, None) => Outcome { ok: true, message: "Configured.".into(), details: String::new() },
        (true, Some(m)) => Outcome {
            ok: true,
            message: format!("Configured. {m} The game still works; it prepares them as you play."),
            details: String::new(),
        },
        (false, _) => failed("Configured, but something needs fixing. See below.".into()),
    };
    let mut lines = vec![outcome.message.clone()];
    lines.extend(req.skip.map(Plan::outdated).unwrap_or_default());
    if let Some(plan) = req.skip {
        // Said once is enough.
        crate::skip::forget_gone(req.inst, &plan.mods)?;
    }
    Ok(Outcome { message: lines.join("\n"), ..outcome })
}

fn change_mods(inst: &Instance, plan: &Plan) -> Result<(), String> {
    let p = inst.paths();
    let cfg = p.config.join("openmw.cfg");
    let text = fs::read_to_string(&cfg).map_err(|e| format!("Couldn't read {}: {e}.", cfg.display()))?;
    let list = p.mods.join(&inst.record.mod_list);
    let text = plan.apply(&text, &p.config, &list)?;
    let text = own::apply(&plan.own, &plan.mods, &text, &p.config, &list, &own::home(inst))?;
    write_atomic(&cfg, text.as_bytes())?;
    // Delta Plugin and the game both stop at these.
    let needs = crate::skip::needs(inst, false);
    if needs.is_empty() {
        return Ok(());
    }
    Err(format!(
        "Some plugins need another plugin that isn't there, or that loads too late. On My mod lists, use Choose mods or My own mods to add, turn on or move the needed mod, or turn off the mod or plugin that needs it.\n{}\n",
        needs.join("\n")
    ))
}

fn failed(message: String) -> Outcome {
    Outcome { ok: false, message, details: String::new() }
}

/// Fix the paths, check, and remember whether it is ready to play.
pub fn finish(inst: &Instance) -> Result<CheckReport, String> {
    if inst.root.is_some() {
        fix_paths(inst)?;
    }
    let report = check_any(inst)?;
    let mark = inst.paths().state.join(CONFIGURED_FILE);
    if report.ok() {
        let json = serde_json::json!({ "modList": inst.record.mod_list });
        write_atomic(&mark, json.to_string().as_bytes())?;
        // Not needed for playing from the app.
        let _ = crate::play::launcher::write(inst);
    } else {
        let _ = fs::remove_file(mark);
    }
    Ok(report)
}

/// Take missing files out of the load order, keeping the lines as comments.
pub fn leave_out_missing(inst: &Instance) -> Result<CheckReport, String> {
    let report = check_any(inst)?;
    if report.inactive {
        return Err("OpenMW isn't set up for this mod list now. Run Configure first.".into());
    }
    let file = inst.paths().config.join("openmw.cfg");
    let text = fs::read_to_string(&file).map_err(|e| format!("Couldn't read {}: {e}", file.display()))?;
    let (text, n) = comment_out(&text, &report.missing_files);
    if n > 0 {
        backup::make(inst)?;
        write_atomic(&file, text.as_bytes())?;
    }
    finish(inst)
}

/// The configurator asks questions when a file is missing, and may pick tools
/// from somewhere else. So everything must be there first.
fn preflight(req: &Request<'_>) -> Result<(), String> {
    let mut missing: Vec<String> = vec![];
    for (key, path) in req.inst.configurator_paths(req.platform, req.pack_dir) {
        if !path.exists() && key != "ModBaseDir" {
            missing.push(path.to_string_lossy().into_owned());
        }
    }
    let exe = req.inst.tool(req.platform, req.pack_dir, ToolRole::Configurator);
    if !exe.is_file() {
        missing.push(exe.to_string_lossy().into_owned());
    }
    if !req.inst.paths().mods.join(&req.inst.record.mod_list).is_dir() {
        return Err("Install the mods first.".into());
    }
    if missing.is_empty() {
        Ok(())
    } else {
        Err(format!("These files are needed but missing:\n{}", missing.join("\n")))
    }
}

fn command(req: &Request<'_>, toml: &Path, temp: &Path, extra: &[&str]) -> Command {
    let p = req.inst.paths();
    let mut cmd = process::command(req.inst.tool(req.platform, req.pack_dir, ToolRole::Configurator));
    cmd.current_dir(&p.state).env_remove("MOMW_CONFIGURATOR_CFG");
    // It starts these, and they get its settings.
    #[cfg(target_os = "linux")]
    process::find_own_libraries(
        &mut cmd,
        &p.openmw,
        &["openmw-iniimporter", "openmw-navmeshtool"].map(|n| p.openmw.join(n)),
    );
    for name in ["TEMP", "TMP", "TMPDIR"] {
        cmd.env(name, temp);
    }
    cmd.arg("--cfg").arg(toml).arg("config").arg(&req.inst.record.mod_list);
    // Without it, a failing tool's own message isn't shown.
    cmd.arg("--verbose");
    cmd.arg("--mod-basedir").arg(&p.mods);
    cmd.arg("--morrowind-ini").arg(&p.morrowind_ini);
    cmd.arg("--morrowind-datafiles").arg(&p.data_files);
    if req.inst.root.is_some() {
        if cfg!(target_os = "linux") {
            // Lumenaire would keep its settings in the user's folders.
            let home = p.state.join("home");
            for (name, dir) in
                [("XDG_CONFIG_HOME", "config"), ("XDG_DATA_HOME", "data"), ("XDG_CACHE_HOME", "cache")]
            {
                cmd.env(name, home.join(dir));
            }
        }
        cmd.arg("--portable-dir").arg(&p.config);
    } else {
        cmd.arg("--openmw-cfg-out").arg(p.config.join("openmw.cfg"));
        cmd.arg("--settings-cfg-out").arg(p.config.join("settings.cfg"));
        cmd.arg("--shaders-yaml-out").arg(p.config.join("shaders.yaml"));
        // Normally found next to the configurator's own settings.
        let custom = p.config.join("momw-customizations.toml");
        if custom.is_file() {
            cmd.arg("--customization-files").arg(custom);
        }
    }
    if req.skip.is_some_and(|p| p.turned_off(ENLIGHTENED_FLAMES)) {
        // Without its textures, Lumenaire would stop.
        cmd.arg("--skip-enlightened-flames");
    }
    if req.inst.record.beta {
        cmd.arg("--beta");
    }
    if req.inst.record.dev {
        cmd.arg("--dev");
    }
    cmd.args(extra);
    cmd
}

/// Left to the configurator, GoCoverify uses a settings file in the user's
/// profile. Here it gets one inside the portable folder. The order of the tools
/// is the configurator's own.
fn portable_tools(
    jobs: &Jobs,
    req: &Request<'_>,
    temp: &Path,
    command: &dyn Fn(&[&str]) -> Command,
    changed: &mut dyn FnMut(Snapshot),
) -> Result<Done, String> {
    let p = req.inst.paths();
    let cfg = p.config.join("openmw.cfg");
    let text = fs::read_to_string(&cfg).map_err(|e| format!("Couldn't read {}: {e}.", cfg.display()))?;
    // Where this list keeps the tools' results, if it does.
    let out = entries(&text).into_iter().filter(|(k, _)| k == "data").map(|(_, v)| p.config.join(v));
    let out = out.into_iter().find(|d| crate::own::is_tools_folder(d));
    if let Some(out) = out {
        let settings = p.state.join("groundcoverify.toml");
        // Kept if it is there: the user may have changed it.
        if !settings.exists() {
            write_atomic(&settings, include_bytes!("groundcoverify.toml"))?;
        }
        fs::create_dir_all(&out).map_err(|e| format!("Couldn't create {}: {e}.", out.display()))?;
        let mut cmd = process::command(req.inst.tool(req.platform, req.pack_dir, ToolRole::GoCoverify));
        cmd.current_dir(&p.state).arg("--config").arg(&settings).arg("--verbose");
        cmd.arg("--openmw-config").arg(&cfg).arg("--output-dir").arg(&out);
        // The same ones the configurator leaves out.
        for name in [
            "LuaMultiMark.omwaddon",
            "deleted_groundcover.omwaddon",
            "S3LightFixes.omwaddon",
            "Lumenaire.omwaddon",
        ] {
            cmd.args(["--ignore", name]);
        }
        for name in ["TEMP", "TMP", "TMPDIR"] {
            cmd.env(name, temp);
        }
        jobs.update(|s| s.log.push("Running: GoCoverify (with settings from the portable folder)".into()));
        let done = follow(jobs, cmd, changed)?;
        if done.stopped {
            return Ok(done);
        }
        // The configurator didn't start this one, so it can't say which tool it was.
        if done.code != Some(0) {
            return Err(tool_failed("GoCoverify", tool_said("GoCoverify", &done.log)));
        }
    }
    follow(jobs, command(&["--only-tools", "--no-delta-plugin", "--no-gocoverify"]), changed)
}

/// The tool leaves this with the settings, but the game looks with the saves.
fn move_navmesh(inst: &Instance) -> Result<(), String> {
    let p = inst.paths();
    let from = p.config.join("navmesh.db");
    if inst.root.is_none() || !from.is_file() {
        return Ok(());
    }
    let to = p.user_data.join("navmesh.db");
    let err = |e: std::io::Error| format!("Couldn't move {}: {e}", from.display());
    for left in ["navmesh.db-journal", "navmesh.db-wal", "navmesh.db-shm"] {
        let _ = fs::remove_file(p.user_data.join(left));
    }
    fs::rename(&from, &to).map_err(err)
}

struct Done {
    code: Option<i32>,
    stopped: bool,
    log: Vec<String>,
}

fn explain(d: &Done) -> String {
    if d.log.iter().any(|l| l.contains("elevated privileges")) {
        return "MOMW Configurator refuses to run with administrator rights. Start this app normally.".into();
    }
    if d.log.iter().any(|l| l.contains("There was a problem getting mod list data")) {
        return "The mod list couldn't be fetched from Modding-OpenMW.com. Check your internet connection and try again. The messages are below.".into();
    }
    if let Some((tool, why)) = tool_error(&d.log) {
        return tool_failed(&tool, why);
    }
    let code = d.code.map_or("unknown".into(), |c| c.to_string());
    format!("MOMW Configurator or one of its tools failed (code {code}). The messages are below.")
}

fn tool_failed(tool: &str, why: Option<String>) -> String {
    match why {
        Some(why) if why.contains("error while loading shared libraries") => format!(
            "{tool} failed: {why} This copy of OpenMW needs a library that isn't in its folder or on this \
             computer. Use the Linux download from openmw.org, which brings its own. The messages are below."
        ),
        Some(why) => match missing_plugin(&why) {
            Some(plugin) => format!(
                "{tool} stopped because {plugin} isn't installed, although the mod list uses it. The messages are below."
            ),
            None => format!("{tool} failed: {why} The messages are below."),
        },
        None => format!("{tool} failed. The messages are below."),
    }
}

/// From GoCoverify's "content plugin A.esp: A.esp: file does not exist".
fn missing_plugin(why: &str) -> Option<&str> {
    let (name, rest) = why.split_once("content plugin ")?.1.split_once(": ")?;
    rest.contains("file does not exist").then_some(name)
}

const TOOL_FAILED: &str = "There was an error running ";

/// The tool that failed, and what it said. The configurator's own lines
/// start with the date; the tool's don't.
fn tool_error(log: &[String]) -> Option<(String, Option<String>)> {
    let at = log.iter().rposition(|l| l.contains(TOOL_FAILED))?;
    let tool = log[at].split_once(TOOL_FAILED)?.1.trim().trim_end_matches('!').to_string();
    let dated =
        |l: &str| l.len() > 4 && l.as_bytes()[..4].iter().all(u8::is_ascii_digit) && l.as_bytes()[4] == b'/';
    let from = log[..at].iter().rposition(|l| dated(l)).map_or(0, |i| i + 1);
    let why = tool_said(&tool, &log[from..at]);
    Some((tool, why))
}

/// Why a tool failed, from its own messages.
fn tool_said(tool: &str, log: &[String]) -> Option<String> {
    let own: Vec<&str> = log.iter().map(|l| l.trim()).collect();
    // Only the last few: the error comes at the end.
    let own = &own[own.len().saturating_sub(5)..];
    let prefix = format!("{}:", tool.to_lowercase());
    // Its errors are marked with its name, if it marks them.
    let marked = own.iter().any(|l| l.starts_with(&prefix));
    let why: Vec<String> = own
        .iter()
        .filter(|l| !l.is_empty() && (!marked || l.starts_with(&prefix)))
        .map(|l| l.strip_prefix(prefix.as_str()).unwrap_or(l).trim().to_string())
        .collect();
    let why = why.join(" ");
    (!why.is_empty()).then(|| if why.ends_with(['.', ')', '!']) { why } else { format!("{why}.") })
}

/// Where the tools write their files for this list.
fn tool_folders(inst: &Instance) -> Vec<PathBuf> {
    let p = inst.paths();
    let text = fs::read_to_string(p.config.join("openmw.cfg")).unwrap_or_default();
    let mut out: Vec<PathBuf> = entries(&text)
        .into_iter()
        .filter(|(k, _)| k == "data")
        .map(|(_, v)| p.config.join(v))
        .filter(|d| own::is_tools_folder(d))
        .collect();
    let tools = p.mods.join(&inst.record.mod_list).join("Tools");
    out.extend(own::TOOLS_FOLDERS.iter().map(|n| tools.join(n)));
    out
}

/// Take away Lumenaire's lock if it is at least this old. Lumenaire takes
/// only its own, empty, folder.
fn clear_locks(inst: &Instance, older: Duration) {
    for dir in tool_folders(inst) {
        let lock = dir.join(LUMENAIRE_LOCK);
        let age = fs::metadata(&lock).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
        if lock.is_dir() && age.is_some_and(|a| a >= older) {
            let _ = fs::remove_dir(&lock);
        }
    }
}

fn read_lines(from: Option<impl Read + Send + 'static>, tx: mpsc::Sender<String>) {
    std::thread::spawn(move || {
        let Some(from) = from else { return };
        let mut r = BufReader::new(from);
        let mut buf = vec![];
        while r.read_until(b'\n', &mut buf).is_ok_and(|n| n > 0) {
            if tx.send(String::from_utf8_lossy(&buf).trim_end().to_string()).is_err() {
                return;
            }
            buf.clear();
        }
    });
}

fn follow(jobs: &Jobs, mut cmd: Command, changed: &mut dyn FnMut(Snapshot)) -> Result<Done, String> {
    if jobs.stop_flag().load(Ordering::SeqCst) {
        return Ok(Done { code: None, stopped: true, log: vec![] });
    }
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let (mut child, tree) =
        Tree::spawn(cmd).map_err(|e| format!("MOMW Configurator couldn't be started: {e}."))?;
    let (tx, lines) = mpsc::channel::<String>();
    read_lines(child.stdout.take(), tx.clone());
    read_lines(child.stderr.take(), tx);

    let mut report = Report::new(jobs, changed);
    report.send(true);
    let mut done = Done { code: None, stopped: false, log: vec![] };
    let mut asked = false;
    let mut exited: Option<Instant> = None;
    loop {
        let mut got = vec![];
        let mut ended = false;
        match lines.recv_timeout(Duration::from_millis(100)) {
            Ok(l) => {
                got.push(l);
                got.extend(lines.try_iter());
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                ended = true;
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        got.retain(|l| !l.is_empty());
        if !got.is_empty() {
            jobs.update(|s| {
                s.log.extend(got.iter().cloned());
                let extra = s.log.len().saturating_sub(LOG_LINES);
                s.log.drain(..extra);
            });
            done.log.extend(got);
            report.send(false);
        }
        report.flush(false);
        if jobs.stop_flag().load(Ordering::SeqCst) && !asked {
            asked = true;
            done.stopped = exited.is_none();
            tree.kill();
        }
        if exited.is_none() {
            let status = child.try_wait().map_err(|e| format!("Lost track of MOMW Configurator: {e}."))?;
            if let Some(s) = status {
                done.code = s.code();
                exited = Some(Instant::now());
            }
        }
        if exited.is_some_and(|t| ended || t.elapsed() > Duration::from_secs(5)) {
            break;
        }
    }
    tree.kill();
    Ok(done)
}

/// Settings files the configurator replaces.
pub(crate) fn settings_files(inst: &Instance) -> [(&'static str, PathBuf); 3] {
    let config = inst.paths().config;
    ["openmw.cfg", "settings.cfg", "shaders.yaml"].map(|n| (n, config.join(n)))
}
