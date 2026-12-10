//! Running `agy usage --json`.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use tokenmon_core::provider::BoxFuture;

/// Longest `agy usage` may run before it is killed.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(25);

/// Why `agy usage` produced no output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunError {
    /// No `agy` executable was found.
    NotInstalled,
    /// `agy` did not finish in time and was killed.
    TimedOut,
    /// `agy` could not start, or exited with an error; the text is its own
    /// message (or the OS error).
    Failed(String),
}

/// Where the usage text comes from (live: `agy`; tests: fixtures).
pub trait UsageSource: Send + Sync {
    /// The raw `agy usage --json` output.
    fn fetch(&self) -> BoxFuture<'_, Result<String, RunError>>;
}

/// Looks for `agy` again on every run, so installing it needs no restart.
pub struct AgyRunner {
    locate: Box<dyn Fn() -> Option<PathBuf> + Send + Sync>,
    timeout: Duration,
}

impl AgyRunner {
    /// A runner that finds `agy` with `locate` and kills it after `timeout`.
    pub fn new(
        locate: impl Fn() -> Option<PathBuf> + Send + Sync + 'static,
        timeout: Duration,
    ) -> Self {
        Self {
            locate: Box::new(locate),
            timeout,
        }
    }

    /// The live runner: [`locate_agy`] over this process's `PATH` and home.
    pub fn live() -> Self {
        Self::new(
            || {
                let path = std::env::var_os("PATH");
                let home = home_dir();
                let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
                locate_agy(path.as_deref(), home.as_deref(), local.as_deref())
            },
            DEFAULT_TIMEOUT,
        )
    }
}

impl UsageSource for AgyRunner {
    fn fetch(&self) -> BoxFuture<'_, Result<String, RunError>> {
        Box::pin(async move {
            let program = (self.locate)().ok_or(RunError::NotInstalled)?;
            let timeout = self.timeout;
            tokio::task::spawn_blocking(move || run_blocking(&program, timeout))
                .await
                .map_err(|e| RunError::Failed(e.to_string()))?
        })
    }
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

fn run_blocking(program: &Path, timeout: Duration) -> Result<String, RunError> {
    let mut command = Command::new(program);
    command
        .args(["usage", "--json"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: no console flashes when the app polls.
        command.creation_flags(0x0800_0000);
    }
    let mut child = command
        .spawn()
        .map_err(|e| RunError::Failed(e.to_string()))?;
    let out = child.stdout.take().map(drain);
    let err = child.stderr.take().map(drain);
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() >= deadline => {
                // Best effort: the process may have just exited.
                let _ = child.kill();
                let _ = child.wait();
                return Err(RunError::TimedOut);
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(40)),
            Err(e) => return Err(RunError::Failed(e.to_string())),
        }
    };
    let stdout = out.map(join).unwrap_or_default();
    let stderr = err.map(join).unwrap_or_default();
    if status.success() {
        Ok(stdout)
    } else {
        let text = if stderr.trim().is_empty() {
            stdout
        } else {
            stderr
        };
        Err(RunError::Failed(first_line(&text)))
    }
}

/// Reads a pipe to the end on its own thread, so a full pipe never stalls
/// `agy`.
fn drain(mut pipe: impl Read + Send + 'static) -> std::thread::JoinHandle<String> {
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        // A read error ends the text early; the exit status decides success.
        let _ = pipe.read_to_end(&mut bytes);
        String::from_utf8_lossy(&bytes).into_owned()
    })
}

fn join(handle: std::thread::JoinHandle<String>) -> String {
    handle.join().unwrap_or_default()
}

fn first_line(text: &str) -> String {
    let line = text
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("agy failed");
    line.chars().take(200).collect()
}

/// Every place `agy` is looked for, most specific first: each `PATH` entry,
/// then the usual install directories (a GUI app often starts without the
/// shell's `PATH`).
pub fn agy_candidates(
    path: Option<&std::ffi::OsStr>,
    home: Option<&Path>,
    local_app_data: Option<&Path>,
) -> Vec<PathBuf> {
    let names: &[&str] = if cfg!(windows) {
        &["agy.exe", "agy.cmd", "agy"]
    } else {
        &["agy"]
    };
    let mut dirs: Vec<PathBuf> = path
        .map(|p| std::env::split_paths(p).collect())
        .unwrap_or_default();
    if let Some(home) = home {
        dirs.push(home.join(".local").join("bin"));
        dirs.push(home.join(".antigravity").join("bin"));
        dirs.push(home.join("bin"));
    }
    if let Some(local) = local_app_data {
        dirs.push(local.join("Programs").join("agy"));
        dirs.push(local.join("Programs").join("Antigravity").join("bin"));
    }
    if !cfg!(windows) {
        dirs.push(PathBuf::from("/opt/homebrew/bin"));
        dirs.push(PathBuf::from("/usr/local/bin"));
        dirs.push(PathBuf::from("/usr/bin"));
    }
    dirs.iter()
        .flat_map(|d| names.iter().map(move |n| d.join(n)))
        .collect()
}

/// The first candidate that is an executable file.
pub fn locate_agy(
    path: Option<&std::ffi::OsStr>,
    home: Option<&Path>,
    local_app_data: Option<&Path>,
) -> Option<PathBuf> {
    agy_candidates(path, home, local_app_data)
        .into_iter()
        .find(|c| is_executable(c))
}

fn is_executable(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}
