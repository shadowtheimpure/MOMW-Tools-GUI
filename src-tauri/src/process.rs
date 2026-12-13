//! Spawning external tools.

use std::path::Path;
use std::process::{Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

/// A `Command` that never flashes a console window on Windows.
pub fn command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(target_os = "linux")]
    for (name, value) in appimage_changes(std::env::vars_os()) {
        match value {
            Some(v) => cmd.env(name, v),
            None => cmd.env_remove(name),
        };
    }
    cmd
}

/// Lets OpenMW's programs find the libraries that came with them. The official
/// Linux package has start scripts for this, but some builds only have the
/// programs. `programs` are the ones that `cmd` is or will start.
#[cfg(target_os = "linux")]
pub fn find_own_libraries(cmd: &mut Command, openmw: &Path, programs: &[std::path::PathBuf]) {
    // Scripts do it themselves, and other tools are better off without it.
    if !programs.iter().any(|p| is_linux_program(p)) {
        return;
    }
    let dirs =
        ["lib", "lib64", "usr/lib", ""].map(|d| if d.is_empty() { openmw.into() } else { openmw.join(d) });
    let has_libraries = |d: &std::path::PathBuf| {
        std::fs::read_dir(d).is_ok_and(|mut l| {
            l.any(|e| {
                e.is_ok_and(|e| {
                    let name = e.file_name().to_string_lossy().into_owned();
                    name.ends_with(".so") || name.contains(".so.")
                })
            })
        })
    };
    let mut dirs: Vec<_> = dirs.into_iter().filter(has_libraries).collect();
    if dirs.is_empty() {
        return;
    }
    const NAME: &str = "LD_LIBRARY_PATH";
    // `command` may have changed it already.
    let set = cmd.get_envs().find(|(n, _)| *n == NAME).map(|(_, v)| v.map(|v| v.to_owned()));
    let before = set.unwrap_or_else(|| std::env::var_os(NAME)).filter(|v| !v.is_empty());
    dirs.extend(before.iter().flat_map(std::env::split_paths));
    // Fails if a folder has a colon in its name, which Linux can't do here.
    if let Ok(all) = std::env::join_paths(dirs) {
        cmd.env(NAME, all);
    }
}

#[cfg(target_os = "linux")]
fn is_linux_program(file: &Path) -> bool {
    use std::io::Read;
    let mut start = [0; 4];
    std::fs::File::open(file).and_then(|mut f| f.read_exact(&mut start)).is_ok() && start == *b"\x7fELF"
}

/// An AppImage starts with settings that only suit its own libraries. Its
/// AppRun keeps the earlier values in `MOMW_WAS_...`, empty if there was none.
/// Returns what to change for other programs.
#[cfg(any(test, target_os = "linux"))]
fn appimage_changes(
    vars: impl Iterator<Item = (std::ffi::OsString, std::ffi::OsString)>,
) -> Vec<(String, Option<std::ffi::OsString>)> {
    let mut out = Vec::new();
    for (saved, value) in vars {
        let Some(name) = saved.to_str().and_then(|s| s.strip_prefix("MOMW_WAS_")) else { continue };
        out.push((name.to_string(), Some(value).filter(|v| !v.is_empty())));
        out.push((format!("MOMW_WAS_{name}"), None));
    }
    if !out.is_empty() {
        out.extend(["APPDIR", "APPIMAGE", "ARGV0", "OWD"].map(|n| (n.to_string(), None)));
    }
    out
}

/// A started program and everything it starts. All of it ends on `kill`, and
/// on Windows also if this app crashes.
pub struct Tree {
    #[cfg(windows)]
    job: windows_sys::Win32::Foundation::HANDLE,
    #[cfg(unix)]
    group: u32,
}

#[cfg(windows)]
impl Tree {
    pub fn spawn(mut cmd: Command) -> std::io::Result<(std::process::Child, Tree)> {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::System::JobObjects::*;
        // SAFETY: plain Win32 calls on a job handle this struct owns, and on
        // the child's handle, which is open for the whole call.
        unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if job.is_null() {
                return Err(std::io::Error::last_os_error());
            }
            let tree = Tree { job };
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let size = std::mem::size_of_val(&info) as u32;
            if SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                &info as *const _ as *const _,
                size,
            ) == 0
            {
                return Err(std::io::Error::last_os_error());
            }
            let mut child = cmd.spawn()?;
            if AssignProcessToJobObject(job, child.as_raw_handle() as _) == 0 {
                let e = std::io::Error::last_os_error();
                // It may simply have finished already.
                if child.try_wait()?.is_none() {
                    let _ = child.kill();
                    return Err(e);
                }
            }
            Ok((child, tree))
        }
    }

    pub fn kill(&self) {
        // SAFETY: the handle is open until `drop`.
        unsafe { windows_sys::Win32::System::JobObjects::TerminateJobObject(self.job, 1) };
    }
}

#[cfg(windows)]
impl Drop for Tree {
    fn drop(&mut self) {
        // SAFETY: closes the handle this struct owns, once.
        unsafe { windows_sys::Win32::Foundation::CloseHandle(self.job) };
    }
}

#[cfg(unix)]
impl Tree {
    pub fn spawn(mut cmd: Command) -> std::io::Result<(std::process::Child, Tree)> {
        use std::os::unix::process::CommandExt;
        let child = cmd.process_group(0).spawn()?;
        let group = child.id();
        Ok((child, Tree { group }))
    }

    pub fn kill(&self) {
        // Ask first, so umo can close its records.
        for (signal, wait) in [("-INT", 1500), ("-KILL", 0)] {
            let sent = Command::new("kill").args([signal, "--", &format!("-{}", self.group)]).output();
            if !sent.is_ok_and(|o| o.status.success()) {
                return;
            }
            std::thread::sleep(Duration::from_millis(wait));
        }
    }
}

const INTERRUPT: &str = "--interrupt";

/// Ask a program to stop, like Ctrl+C would, so it can save its records. It
/// may not listen, so `kill` it after a while.
///
/// On Windows only a process in the same console can do this, so this app is
/// started once more, as a helper that does nothing else.
#[cfg(windows)]
pub fn interrupt(app: &Path, pid: u32) -> bool {
    run_captured(app, &[INTERRUPT, &pid.to_string()], None, Duration::from_secs(3))
        .is_ok_and(|c| c.code() == Some(0))
}

/// Elsewhere the whole group that `Tree::spawn` made is asked.
#[cfg(unix)]
pub fn interrupt(_: &Path, pid: u32) -> bool {
    Command::new("kill").args(["-INT", "--", &format!("-{pid}")]).output().is_ok_and(|o| o.status.success())
}

/// True if this is that helper. It is done then.
pub fn handle_interrupt_args() -> bool {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() != Some(INTERRUPT) {
        return false;
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Console::*;
        let pid = args.next().and_then(|p| p.parse::<u32>().ok()).filter(|p| *p != 0 && *p != u32::MAX);
        // SAFETY: plain Win32 calls that only concern this helper's console.
        let ok = pid.is_some_and(|pid| unsafe {
            FreeConsole();
            AttachConsole(pid) != 0
                && SetConsoleCtrlHandler(None, 1) != 0
                && GenerateConsoleCtrlEvent(CTRL_C_EVENT, 0) != 0
        });
        // Long enough for the event to be sent.
        std::thread::sleep(Duration::from_millis(100));
        std::process::exit(i32::from(!ok));
    }
    #[cfg(not(windows))]
    true
}

pub struct Captured {
    /// `None` if the process was killed after the timeout.
    pub status: Option<ExitStatus>,
    pub stdout: String,
    pub stderr: String,
}

impl Captured {
    pub fn code(&self) -> Option<i32> {
        self.status.and_then(|s| s.code())
    }
}

/// Run a short-lived tool, capturing output, killing it after `timeout`.
pub fn run_captured(
    program: &Path,
    args: &[&str],
    cwd: Option<&Path>,
    timeout: Duration,
) -> std::io::Result<Captured> {
    let mut cmd = command(program);
    cmd.args(args);
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    capture(cmd, timeout)
}

/// The same, for a command that is already set up.
pub fn capture(mut cmd: Command, timeout: Duration) -> std::io::Result<Captured> {
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn()?;

    // Drain pipes on threads so a chatty tool can't block on a full pipe.
    let mut out = child.stdout.take();
    let mut err = child.stderr.take();
    let out_t = std::thread::spawn(move || read_all(out.as_mut()));
    let err_t = std::thread::spawn(move || read_all(err.as_mut()));

    let deadline = Instant::now() + timeout;
    let status = loop {
        if let Some(s) = child.try_wait()? {
            break Some(s);
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    Ok(Captured {
        status,
        stdout: out_t.join().unwrap_or_default(),
        stderr: err_t.join().unwrap_or_default(),
    })
}

fn read_all<R: std::io::Read>(r: Option<&mut R>) -> String {
    let mut buf = Vec::new();
    if let Some(r) = r {
        let _ = r.read_to_end(&mut buf);
    }
    String::from_utf8_lossy(&buf).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn other_programs_dont_get_appimage_settings() {
        let v = |l: &[(&str, &str)]| {
            appimage_changes(l.iter().map(|(a, b)| (a.into(), b.into())).collect::<Vec<_>>().into_iter())
        };
        assert!(v(&[("PATH", "/bin"), ("APPIMAGE", "/x")]).is_empty(), "not started by our AppRun");
        let c = v(&[("MOMW_WAS_PATH", "/bin"), ("MOMW_WAS_GTK_PATH", "")]);
        assert!(c.contains(&("PATH".into(), Some("/bin".into()))));
        assert!(c.contains(&("GTK_PATH".into(), None)));
        assert!(c.contains(&("MOMW_WAS_PATH".into(), None)) && c.contains(&("APPIMAGE".into(), None)));
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn openmw_without_start_scripts_finds_its_libraries() {
        let dir = std::env::temp_dir().join(format!("momw lib {}", crate::instance::new_id()));
        std::fs::create_dir_all(dir.join("lib")).unwrap();
        let (elf, script) = (dir.join("elf"), dir.join("script"));
        std::fs::write(&elf, b"\x7fELF...").unwrap();
        std::fs::write(&script, "#!/bin/sh\n").unwrap();
        let path = |program: &std::path::PathBuf, before: &str| {
            let mut cmd = Command::new("x");
            cmd.env("LD_LIBRARY_PATH", before);
            find_own_libraries(&mut cmd, &dir, &[dir.join("missing"), program.clone()]);
            let v = cmd.get_envs().next().unwrap().1.unwrap().to_string_lossy().into_owned();
            v
        };
        let lib = dir.join("lib").to_string_lossy().into_owned();
        assert_eq!(path(&elf, "/a:/b"), "/a:/b", "no libraries there");
        std::fs::write(dir.join("lib/libboost_program_options.so.1.83.0"), "").unwrap();
        assert_eq!(path(&elf, "/a:/b"), format!("{lib}:/a:/b"));
        // An empty part would mean the current folder.
        assert_eq!(path(&elf, ""), lib);
        assert_eq!(path(&script, "/a"), "/a", "the script sets its own");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A Python program that saves when asked to stop, like umo, also while it
    /// waits for threads. Set MOMW_TEST_APP and MOMW_TEST_PYTHON.
    #[test]
    #[ignore]
    fn interrupt_lets_a_program_save() {
        let var = |n: &str| std::path::PathBuf::from(std::env::var(n).unwrap());
        let dir = std::env::temp_dir().join(format!("momw-int-{}", crate::instance::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = "import signal,sys,threading,time\n\
            from multiprocessing.pool import ThreadPool\n\
            def h(s,f):\n open('saved.txt','w').write('x'); sys.exit(2)\n\
            signal.signal(signal.SIGINT,h)\n\
            open('ready.txt','w').close()\n\
            with ThreadPool(10) as p:\n\
            \x20r=[p.apply_async(threading.Event().wait) for _ in range(10)]\n\
            \x20while True: time.sleep(0.1)\n";
        std::fs::write(dir.join("t.py"), script).unwrap();
        let mut cmd = command(var("MOMW_TEST_PYTHON"));
        cmd.arg("t.py").current_dir(&dir).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        let (mut child, tree) = Tree::spawn(cmd).unwrap();
        while !dir.join("ready.txt").exists() {
            std::thread::sleep(Duration::from_millis(20));
        }
        std::thread::sleep(Duration::from_millis(300));
        assert!(interrupt(&var("MOMW_TEST_APP"), child.id()));
        let t = Instant::now();
        while child.try_wait().unwrap().is_none() && t.elapsed() < Duration::from_secs(4) {
            std::thread::sleep(Duration::from_millis(20));
        }
        println!("ended after {:?}: {:?}", t.elapsed(), child.try_wait().unwrap());
        tree.kill();
        assert!(dir.join("saved.txt").exists());
        let _ = child.wait();
        std::fs::remove_dir_all(dir).unwrap();
    }
}
