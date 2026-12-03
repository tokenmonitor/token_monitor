//! Relaunching the freshly installed executable.
//!
//! The child is started in its own process group with null standard streams,
//! so it outlives the quitting app and is not touched by signals sent to the
//! old process group. That is plain `std::process` (`process_group(0)`), no
//! `unsafe` and no helper binary; a desktop launch has no controlling
//! terminal, so a new session (`setsid`) would add nothing.

use std::ffi::OsString;
use std::io;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use rustix::io::Errno;
use rustix::process::{Pid, test_kill_process};

/// A program plus arguments, decoupled from `std::process` so it is testable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandSpec {
    /// Executable to run.
    pub program: OsString,
    /// Arguments, passed without shell interpretation.
    pub args: Vec<OsString>,
}

/// Launches a detached process.
pub trait ProcessLauncher: Send + Sync {
    /// Starts `spec` without waiting for it.
    ///
    /// # Errors
    /// The program could not be started.
    fn spawn_detached(&self, spec: &CommandSpec) -> io::Result<()>;
}

/// Argument the relaunched build receives so it waits for the old process to
/// exit before it takes the single-instance lock.
pub const RELAUNCH_WAIT_ARG: &str = "--wait-for-pid";

/// Longest the new process waits for the old one to exit.
pub const WAIT_FOR_PID_TIMEOUT: Duration = Duration::from_secs(30);

const POLL_INTERVAL: Duration = Duration::from_millis(100);

/// The command that starts the installed `exe` once process `pid` is gone.
///
/// ```
/// use std::path::Path;
/// use tokenmon_platform_linux::install::relaunch_spec;
/// let spec = relaunch_spec(Path::new("/home/a/.local/bin/tokenmon"), 42);
/// assert_eq!(spec.args, ["--wait-for-pid", "42"]);
/// ```
#[must_use]
pub fn relaunch_spec(exe: &Path, pid: u32) -> CommandSpec {
    CommandSpec {
        program: exe.as_os_str().to_owned(),
        args: vec![RELAUNCH_WAIT_ARG.into(), pid.to_string().into()],
    }
}

/// The real launcher: a detached child in its own process group.
#[derive(Debug, Clone, Copy, Default)]
pub struct StdLauncher;

impl ProcessLauncher for StdLauncher {
    fn spawn_detached(&self, spec: &CommandSpec) -> io::Result<()> {
        Command::new(&spec.program)
            .args(&spec.args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn()
            .map(drop)
    }
}

/// The pid from `--wait-for-pid <pid>` or `--wait-for-pid=<pid>`; `None` when
/// absent, not a number, or zero.
///
/// ```
/// use tokenmon_platform_linux::install::parse_wait_for_pid;
/// assert_eq!(parse_wait_for_pid(["tokenmon", "--wait-for-pid", "42"]), Some(42));
/// assert_eq!(parse_wait_for_pid(["x", "--wait-for-pid=7"]), Some(7));
/// assert_eq!(parse_wait_for_pid(["x", "--wait-for-pid", "0"]), None);
/// ```
pub fn parse_wait_for_pid<I, S>(args: I) -> Option<u32>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut it = args.into_iter();
    while let Some(arg) = it.next() {
        let arg = arg.as_ref();
        let value = if arg == RELAUNCH_WAIT_ARG {
            it.next().map(|v| v.as_ref().to_owned())
        } else {
            arg.strip_prefix("--wait-for-pid=").map(str::to_owned)
        };
        if let Some(v) = value {
            return v.trim().parse::<u32>().ok().filter(|p| *p != 0);
        }
    }
    None
}

/// Whether process `pid` exists (signal 0). A process owned by someone else
/// still counts as existing.
#[must_use]
pub fn process_exists(pid: u32) -> bool {
    let Some(pid) = i32::try_from(pid).ok().and_then(Pid::from_raw) else {
        return false;
    };
    match test_kill_process(pid) {
        Ok(()) => true,
        Err(e) => e != Errno::SRCH,
    }
}

/// Waits until process `pid` has exited or `timeout` passes; `true` when it is
/// gone.
#[must_use]
pub fn wait_for_pid_exit(pid: u32, timeout: Duration) -> bool {
    wait_for_pid_exit_with(pid, timeout, POLL_INTERVAL, &process_exists)
}

/// [`wait_for_pid_exit`] with the existence check and poll interval supplied.
#[must_use]
pub fn wait_for_pid_exit_with(
    pid: u32,
    timeout: Duration,
    interval: Duration,
    exists: &dyn Fn(u32) -> bool,
) -> bool {
    let start = Instant::now();
    loop {
        if !exists(pid) {
            return true;
        }
        if start.elapsed() >= timeout {
            return false;
        }
        std::thread::sleep(interval);
    }
}
