//! In-app updates on Linux. The tarball's `install.sh` is the one thing that
//! knows how to replace an installation (atomically, with a manifest), so the
//! app only finds it, runs `install.sh --update --yes`, reads its
//! `RESULT:` line and relaunches. Installs made by a distro package have no
//! script next to them and are never replaced by the app (they only show
//! "update available" with a link).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use tokenmon_core::provider::BoxFuture;
use tokenmon_core::update::{
    InstallError, InstallOutcome, InstallRequest, ReleaseSource, UpdateInstaller,
};

/// The release channel of this build: tag `linux-v<version>`, one
/// `tokenmon-linux-<version>-<arch>.tar.gz` per CPU architecture.
#[must_use]
pub fn linux_release_source() -> ReleaseSource {
    ReleaseSource::new("linux-v", "tokenmon-linux-")
        .with_archive("tar.gz", Some(std::env::consts::ARCH))
        .with_download_page("https://tokenmon.xyz/download.html?platform=linux")
}

/// Where `install.sh` lives for an executable at `<prefix>/bin/tokenmon`:
/// `<prefix>/lib/tokenmon/install.sh`.
///
/// ```
/// use std::path::{Path, PathBuf};
/// use tokenmon_linux::updater::installer_script_for;
/// assert_eq!(
///     installer_script_for(Path::new("/home/a/.local/bin/tokenmon")),
///     Some(PathBuf::from("/home/a/.local/lib/tokenmon/install.sh")),
/// );
/// assert_eq!(installer_script_for(Path::new("tokenmon")), None);
/// ```
#[must_use]
pub fn installer_script_for(exe: &Path) -> Option<PathBuf> {
    let bin = exe.parent()?;
    let prefix = bin.parent()?;
    Some(prefix.join("lib").join("tokenmon").join("install.sh"))
}

/// What running the installer script produced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptOutcome {
    /// The process exited with status 0.
    pub success: bool,
    /// Everything it printed (standard output and error), line by line.
    pub lines: Vec<String>,
}

/// Runs `install.sh`; a fake in tests, the real process in production.
pub trait ScriptRunner: Send + Sync {
    /// Runs `script` with `args` and waits for it.
    fn run(&self, script: &Path, args: &[&str]) -> BoxFuture<'_, Result<ScriptOutcome, String>>;
}

/// Starts the freshly installed executable detached from this process.
pub trait Relauncher: Send + Sync {
    /// Launches `exe`; `Err` carries a reason for the log.
    fn relaunch(&self, exe: &Path) -> Result<(), String>;
}

/// The version `install.sh` reports on success, from its `RESULT: ok <v>` line.
///
/// ```
/// use tokenmon_linux::updater::parse_result;
/// let lines = vec!["downloading".to_owned(), "RESULT: ok 1.17.0".to_owned()];
/// assert_eq!(parse_result(&lines), Some(Ok("1.17.0".to_owned())));
/// let bad = vec!["RESULT: error checksum mismatch".to_owned()];
/// assert_eq!(parse_result(&bad), Some(Err("checksum mismatch".to_owned())));
/// assert_eq!(parse_result(&[]), None);
/// ```
#[must_use]
pub fn parse_result(lines: &[String]) -> Option<Result<String, String>> {
    lines.iter().rev().find_map(|line| {
        let rest = line.trim().strip_prefix("RESULT:")?.trim();
        if let Some(version) = rest.strip_prefix("ok") {
            return Some(Ok(version.trim().to_owned()));
        }
        let reason = rest.strip_prefix("error").unwrap_or(rest).trim();
        Some(Err(reason.to_owned()))
    })
}

/// Replaces the installation through its own `install.sh`.
pub struct LinuxUpdateInstaller {
    exe: PathBuf,
    runner: Arc<dyn ScriptRunner>,
    relauncher: Arc<dyn Relauncher>,
}

impl LinuxUpdateInstaller {
    /// An installer for the running executable `exe`.
    pub fn new(
        exe: PathBuf,
        runner: Arc<dyn ScriptRunner>,
        relauncher: Arc<dyn Relauncher>,
    ) -> Self {
        Self {
            exe,
            runner,
            relauncher,
        }
    }

    fn script(&self) -> Option<PathBuf> {
        installer_script_for(&self.exe).filter(|p| p.is_file())
    }
}

impl UpdateInstaller for LinuxUpdateInstaller {
    fn can_replace_running_app(&self) -> bool {
        self.script().is_some()
    }

    fn install(
        &self,
        request: InstallRequest,
    ) -> BoxFuture<'_, Result<InstallOutcome, InstallError>> {
        Box::pin(async move {
            let script = self.script().ok_or(InstallError::NotWritable)?;
            // The script downloads and verifies the release itself; the version
            // pins it to the release the user was offered.
            let target = request.target.to_string();
            let outcome = self
                .runner
                .run(&script, &["--update", "--yes", "--to", &target])
                .await
                .map_err(InstallError::Install)?;
            match parse_result(&outcome.lines) {
                Some(Ok(_)) if outcome.success => {}
                Some(Err(reason)) => return Err(InstallError::Install(reason)),
                _ => {
                    let tail = outcome.lines.last().cloned().unwrap_or_default();
                    return Err(InstallError::Install(tail));
                }
            }
            match self.relauncher.relaunch(&self.exe) {
                Ok(()) => Ok(InstallOutcome::Relaunching),
                Err(e) => {
                    tracing::warn!(error = %e, "relaunch after update failed");
                    Ok(InstallOutcome::InstalledNeedsManualRestart)
                }
            }
        })
    }
}

/// Runs the script as a child process and collects its output.
#[derive(Debug, Default)]
pub struct ProcessScriptRunner;

impl ScriptRunner for ProcessScriptRunner {
    fn run(&self, script: &Path, args: &[&str]) -> BoxFuture<'_, Result<ScriptOutcome, String>> {
        let script = script.to_path_buf();
        let args: Vec<String> = args.iter().map(|a| (*a).to_owned()).collect();
        Box::pin(async move {
            let output = tokio::process::Command::new("sh")
                .arg(&script)
                .args(&args)
                .stdin(std::process::Stdio::null())
                .output()
                .await
                .map_err(|e| e.to_string())?;
            let mut lines: Vec<String> = String::from_utf8_lossy(&output.stdout)
                .lines()
                .map(str::to_owned)
                .collect();
            lines.extend(
                String::from_utf8_lossy(&output.stderr)
                    .lines()
                    .map(str::to_owned),
            );
            Ok(ScriptOutcome {
                success: output.status.success(),
                lines,
            })
        })
    }
}

/// Starts the new executable in its own process group, so it outlives this
/// process and does not get its terminal signals.
#[derive(Debug, Default)]
pub struct DetachedRelauncher;

impl Relauncher for DetachedRelauncher {
    fn relaunch(&self, exe: &Path) -> Result<(), String> {
        use std::os::unix::process::CommandExt;
        std::process::Command::new(exe)
            .arg("--background")
            .process_group(0)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
}
