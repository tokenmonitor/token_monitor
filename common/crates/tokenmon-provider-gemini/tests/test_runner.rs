//! Finding and running `agy`.
#![allow(clippy::unwrap_used)]
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use tokenmon_provider_gemini::{AgyRunner, RunError, UsageSource, agy_candidates, locate_agy};

/// Writes an executable shell script through a child `sh`, never through a
/// file handle of this process: a handle open for writing while another test
/// thread forks is inherited by that child until it execs, and running the
/// script meanwhile fails with ETXTBSY ("Text file busy", seen on CI).
fn script(dir: &Path, name: &str, body: &str, mode: u32) -> PathBuf {
    use std::io::Write;
    use std::process::{Command, Stdio};

    let path = dir.join(name);
    let mut writer = Command::new("/bin/sh")
        .args(["-c", r#"cat > "$1""#, "sh"])
        .arg(&path)
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    writer
        .stdin
        .take()
        .unwrap()
        .write_all(format!("#!/bin/sh\n{body}\n").as_bytes())
        .unwrap();
    assert!(
        writer.wait().unwrap().success(),
        "writing {}",
        path.display()
    );
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
    path
}

/// A `PATH` entry wins over the fixed install directories.
#[test]
fn test_locate_prefers_path_entries() {
    let on_path = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(home.path().join(".local/bin")).unwrap();
    let wanted = script(on_path.path(), "agy", "true", 0o755);
    script(&home.path().join(".local/bin"), "agy", "true", 0o755);
    let found = locate_agy(Some(on_path.path().as_os_str()), Some(home.path()), None);
    assert_eq!(found, Some(wanted));
}

/// The home install directory is searched when `PATH` has nothing (a GUI app
/// starts without the shell's `PATH`).
#[test]
fn test_locate_falls_back_to_home_local_bin() {
    let home = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(home.path().join(".local/bin")).unwrap();
    let wanted = script(&home.path().join(".local/bin"), "agy", "true", 0o755);
    assert_eq!(
        locate_agy(
            Some("/definitely/not/here".as_ref()),
            Some(home.path()),
            None
        ),
        Some(wanted)
    );
}

/// A file that is not executable, a directory named `agy` and a missing file
/// are all skipped.
#[test]
fn test_locate_skips_non_executables() {
    let dir = tempfile::tempdir().unwrap();
    script(dir.path(), "agy", "true", 0o644);
    assert_eq!(locate_agy(Some(dir.path().as_os_str()), None, None), None);
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("agy")).unwrap();
    assert_eq!(locate_agy(Some(dir.path().as_os_str()), None, None), None);
}

/// The candidates list every `PATH` entry first, then the home and system
/// directories, and tolerates every input being absent.
#[test]
fn test_candidates_order() {
    let list = agy_candidates(
        Some("/a:/b".as_ref()),
        Some(Path::new("/home/u")),
        Some(Path::new("/local")),
    );
    assert_eq!(list[0], PathBuf::from("/a/agy"));
    assert_eq!(list[1], PathBuf::from("/b/agy"));
    assert!(list.contains(&PathBuf::from("/home/u/.local/bin/agy")));
    assert!(list.contains(&PathBuf::from("/usr/local/bin/agy")));
    assert!(agy_candidates(None, None, None).contains(&PathBuf::from("/usr/local/bin/agy")));
}

/// The runner returns what `agy usage --json` printed, and passes those
/// arguments.
#[tokio::test(flavor = "multi_thread")]
async fn test_runner_returns_stdout_and_passes_arguments() {
    let dir = tempfile::tempdir().unwrap();
    let exe = script(dir.path(), "agy", r#"echo "args:$*""#, 0o755);
    let runner = AgyRunner::new(move || Some(exe.clone()), Duration::from_secs(10));
    assert_eq!(runner.fetch().await.unwrap().trim(), "args:usage --json");
}

/// No executable found is `NotInstalled`, checked on every run so installing
/// `agy` needs no restart.
#[tokio::test(flavor = "multi_thread")]
async fn test_runner_without_agy_is_not_installed() {
    let runner = AgyRunner::new(|| None, Duration::from_secs(1));
    assert_eq!(runner.fetch().await, Err(RunError::NotInstalled));
}

/// A non-zero exit is `Failed` with the first line of stderr (or stdout).
#[tokio::test(flavor = "multi_thread")]
async fn test_runner_failure_carries_the_first_line() {
    let dir = tempfile::tempdir().unwrap();
    let exe = script(
        dir.path(),
        "agy",
        "echo 'please sign in' >&2; echo more >&2; exit 3",
        0o755,
    );
    let runner = AgyRunner::new(move || Some(exe.clone()), Duration::from_secs(10));
    assert_eq!(
        runner.fetch().await,
        Err(RunError::Failed("please sign in".into()))
    );
    let exe = script(dir.path(), "agy2", "echo 'only stdout'; exit 1", 0o755);
    let runner = AgyRunner::new(move || Some(exe.clone()), Duration::from_secs(10));
    assert_eq!(
        runner.fetch().await,
        Err(RunError::Failed("only stdout".into()))
    );
    let exe = script(dir.path(), "agy3", "exit 1", 0o755);
    let runner = AgyRunner::new(move || Some(exe.clone()), Duration::from_secs(10));
    assert_eq!(
        runner.fetch().await,
        Err(RunError::Failed("agy failed".into()))
    );
}

/// A command that outlives the timeout is killed and reported.
#[tokio::test(flavor = "multi_thread")]
async fn test_runner_kills_a_hung_agy() {
    let dir = tempfile::tempdir().unwrap();
    let exe = script(dir.path(), "agy", "exec sleep 30", 0o755);
    let runner = AgyRunner::new(move || Some(exe.clone()), Duration::from_millis(300));
    let started = std::time::Instant::now();
    assert_eq!(runner.fetch().await, Err(RunError::TimedOut));
    assert!(started.elapsed() < Duration::from_secs(10));
}

/// A path that cannot be executed is a `Failed` start error, not a panic.
#[tokio::test(flavor = "multi_thread")]
async fn test_runner_reports_a_start_failure() {
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join("missing");
    let runner = AgyRunner::new(move || Some(exe.clone()), Duration::from_secs(1));
    assert!(matches!(runner.fetch().await, Err(RunError::Failed(_))));
}

/// Output larger than a pipe buffer does not stall the child.
#[tokio::test(flavor = "multi_thread")]
async fn test_runner_reads_large_output() {
    let dir = tempfile::tempdir().unwrap();
    let exe = script(dir.path(), "agy", "yes 0123456789 | head -c 300000", 0o755);
    let runner = AgyRunner::new(move || Some(exe.clone()), Duration::from_secs(10));
    assert_eq!(runner.fetch().await.unwrap().len(), 300_000);
}
