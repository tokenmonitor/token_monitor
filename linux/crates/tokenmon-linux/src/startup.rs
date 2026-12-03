//! Startup decisions of the executable: the flags handled before the
//! application starts, logging set-up and the exit code of a `--smoke` run.

use std::path::PathBuf;
use std::process::ExitCode;

/// The command-line switch that runs the headless self-test (CI runs the real
/// binary with it).
pub const SMOKE_FLAG: &str = "--smoke";

/// The switch that prints the version and exits.
pub const VERSION_FLAG: &str = "--version";

/// Whether `args` ask for the headless smoke run.
///
/// ```
/// use tokenmon_linux::startup::is_smoke;
/// assert!(is_smoke(&["tokenmon".into(), "--smoke".into()]));
/// assert!(!is_smoke(&["tokenmon".into()]));
/// ```
#[must_use]
pub fn is_smoke(args: &[String]) -> bool {
    args.iter().any(|a| a == SMOKE_FLAG)
}

/// Whether `args` ask for the version (`--version`, `-V`).
///
/// ```
/// use tokenmon_linux::startup::wants_version;
/// assert!(wants_version(&["tokenmon".into(), "-V".into()]));
/// assert!(!wants_version(&["tokenmon".into(), "--show".into()]));
/// ```
#[must_use]
pub fn wants_version(args: &[String]) -> bool {
    args.iter().skip(1).any(|a| a == VERSION_FLAG || a == "-V")
}

/// The line `--version` prints.
///
/// ```
/// assert_eq!(tokenmon_linux::startup::version_line("1.2.3"), "tokenmon 1.2.3");
/// ```
#[must_use]
pub fn version_line(version: &str) -> String {
    format!("tokenmon {version}")
}

/// Logs to stdout (`--smoke` and `--debug`; CI reads it). A second
/// initialisation (tests, embedding) is ignored.
pub fn init_stdout_logging() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .try_init();
}

/// Logs to the log folder under `data_dir` and records panics. Falls back to
/// stdout when there is no data directory or the folder is unavailable.
///
/// Returns whether file logging was set up.
pub fn init_file_logging(data_dir: Option<PathBuf>) -> bool {
    let started = data_dir.is_some_and(|d| tokenmon_app::logging::init_file_logging(&d).is_ok());
    if !started {
        init_stdout_logging();
    }
    started
}

/// The data directory resolved from an environment lookup, created on first
/// use; `None` when no base directory is set or it cannot be created.
#[must_use]
pub fn data_dir_from_env(get: impl Fn(&str) -> Option<std::ffi::OsString>) -> Option<PathBuf> {
    tokenmon_core::storage::AppPaths::from_env(get)
        .ok()
        .and_then(|p| p.directory().ok())
}

/// What a run needs from the outside world; `main` passes the real ones.
pub struct Collaborators<'a> {
    /// Environment lookup the data directory is resolved from.
    pub env: &'a dyn Fn(&str) -> Option<std::ffi::OsString>,
    /// Runs the headless refresh cycle; `true` when it passed.
    pub smoke_ok: &'a dyn Fn(&str) -> bool,
    /// Starts the real application and returns its exit code.
    pub app: &'a dyn Fn(&[String], &str) -> ExitCode,
}

/// Runs the executable: `--version` prints and exits; `--smoke` logs to stdout
/// and exits with the outcome of the headless cycle; anything else logs to the
/// data directory and starts the application.
pub fn start(args: &[String], version: &str, with: &Collaborators<'_>) -> ExitCode {
    if wants_version(args) {
        println!("{}", version_line(version));
        return ExitCode::SUCCESS;
    }
    if !is_smoke(args) {
        init_file_logging(data_dir_from_env(with.env));
        return (with.app)(args, version);
    }
    init_stdout_logging();
    if (with.smoke_ok)(version) {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// The process environment as an environment lookup.
///
/// ```
/// assert!(tokenmon_linux::startup::process_env("TOKENMON_SURELY_UNSET_VAR").is_none());
/// ```
#[must_use]
pub fn process_env(name: &str) -> Option<std::ffi::OsString> {
    std::env::var_os(name)
}
