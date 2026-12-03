//! Quick "do the tools actually run here?" check after importing a pack.
//!
//! umo is only started through `Umo::command`, which writes its settings
//! first; without them it would open its own Nexus sign-in.

use std::path::Path;
use std::time::Duration;

use serde::Serialize;

use super::PackStore;
use crate::domain::platform::{Os, ToolRole};
use crate::process::{capture, run_captured, Captured};
use crate::umo::Umo;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCheck {
    pub tool: String,
    pub ok: bool,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SmokeReport {
    pub checks: Vec<ToolCheck>,
    /// The tools refuse to run with admin/root rights, so neither can we.
    pub elevated: bool,
}

const ELEVATED_MARKER: &str = "elevated privileges";

fn tail(s: &str) -> String {
    let t = s.trim();
    let lines: Vec<&str> = t.lines().rev().take(3).collect();
    lines.into_iter().rev().collect::<Vec<_>>().join("\n")
}

pub fn run(store: &PackStore) -> Result<SmokeReport, String> {
    let pack = store.current().ok_or("No Tools Pack is installed yet.")?;
    let cwd = pack.dir.as_path();
    let mut checks = Vec::new();
    let mut elevated = false;

    // MOMW Configurator: `--help` exits 0; it refuses to run elevated.
    if let Some(exe) = store.tool_path(ToolRole::Configurator) {
        let c = check(&exe, &["--help"], cwd, Duration::from_secs(30), |code, out| {
            if out.contains(ELEVATED_MARKER) {
                Err("Refused to run with administrator/root rights.".into())
            } else if code == Some(0) {
                Ok("Runs".into())
            } else {
                Err(format!("Exited with {code:?}: {}", tail(out)))
            }
        });
        elevated |= c.detail.contains("administrator/root");
        checks.push(ToolCheck { tool: ToolRole::Configurator.display_name().into(), ..c });
    }

    // TES3CMD: with no arguments it prints usage and exits 2 (what umo's
    // own `check` expects).
    if let Some(exe) = store.tool_path(ToolRole::Tes3cmd) {
        let c = check(&exe, &[], cwd, Duration::from_secs(60), |code, out| match code {
            Some(2) => Ok("Runs".into()),
            other => Err(format!("Exited with {other:?}: {}", tail(out))),
        });
        let mut c = ToolCheck { tool: ToolRole::Tes3cmd.display_name().into(), ..c };
        if !c.ok && store.platform.os == Os::MacOs {
            c.detail.push_str(" (TES3CMD in the pack needs macOS 15 or newer.)");
        }
        checks.push(c);
    }

    // OpenMW-Validator: `--help` exits 0.
    if let Some(exe) = store.tool_path(ToolRole::Validator) {
        let c = check(&exe, &["--help"], cwd, Duration::from_secs(30), |code, out| match code {
            Some(0) => Ok("Runs".into()),
            other => Err(format!("Exited with {other:?}: {}", tail(out))),
        });
        checks.push(ToolCheck { tool: ToolRole::Validator.display_name().into(), ..c });
    }

    // `umo check`: needs no Nexus key. Its settings go in the app's own folder.
    if let (Some(exe), Some(tes3cmd)) = (store.tool_path(ToolRole::Umo), store.tool_path(ToolRole::Tes3cmd)) {
        let umo = Umo::in_folder(store.platform.os, exe, tes3cmd, &store.data_dir.join("umo-check"));
        let c = match umo.command(None) {
            Err(detail) => ToolCheck { tool: String::new(), ok: false, detail },
            Ok(mut cmd) => {
                cmd.arg("check");
                result(capture(cmd, Duration::from_secs(90)), |code, out| match code {
                    Some(0) => Ok("Runs".into()),
                    Some(3) => Err("Refused to run with administrator/root rights.".into()),
                    other => Err(format!("Exited with {other:?}: {}", tail(out))),
                })
            }
        };
        elevated |= c.detail.contains("administrator/root");
        checks.push(ToolCheck { tool: ToolRole::Umo.display_name().into(), ..c });
    }

    Ok(SmokeReport { checks, elevated })
}

fn check(
    exe: &Path,
    args: &[&str],
    cwd: &Path,
    timeout: Duration,
    judge: impl Fn(Option<i32>, &str) -> Result<String, String>,
) -> ToolCheck {
    if !exe.is_file() {
        return ToolCheck { tool: String::new(), ok: false, detail: format!("Not found: {}", exe.display()) };
    }
    result(run_captured(exe, args, Some(cwd), timeout), judge)
}

fn result(
    run: std::io::Result<Captured>,
    judge: impl Fn(Option<i32>, &str) -> Result<String, String>,
) -> ToolCheck {
    match run {
        Err(e) => ToolCheck { tool: String::new(), ok: false, detail: format!("Couldn't start: {e}") },
        Ok(c) if c.status.is_none() => {
            ToolCheck { tool: String::new(), ok: false, detail: "Didn't finish in time.".into() }
        }
        Ok(c) => {
            let combined = format!("{}\n{}", c.stdout, c.stderr);
            match judge(c.code(), &combined) {
                Ok(d) => ToolCheck { tool: String::new(), ok: true, detail: d },
                Err(d) => ToolCheck { tool: String::new(), ok: false, detail: d },
            }
        }
    }
}
