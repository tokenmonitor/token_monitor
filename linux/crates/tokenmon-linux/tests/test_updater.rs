#![cfg_attr(not(unix), allow(missing_docs))]
#![cfg(unix)]
#![allow(missing_docs)]

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use tokenmon_core::provider::BoxFuture;
use tokenmon_core::update::{
    AppVersion, AssetKind, InstallError, InstallOutcome, InstallRequest, ReleaseAsset,
    UpdateInstaller,
};
use tokenmon_linux::updater::{
    LinuxUpdateInstaller, Relauncher, ScriptOutcome, ScriptRunner, installer_script_for,
    linux_release_source, parse_result,
};

#[derive(Default)]
struct FakeRunner {
    outcome: Mutex<Option<Result<ScriptOutcome, String>>>,
    calls: Mutex<Vec<(PathBuf, Vec<String>)>>,
}

impl ScriptRunner for FakeRunner {
    fn run(&self, script: &Path, args: &[&str]) -> BoxFuture<'_, Result<ScriptOutcome, String>> {
        self.calls.lock().expect("lock").push((
            script.to_path_buf(),
            args.iter().map(|a| (*a).to_owned()).collect(),
        ));
        let out = self
            .outcome
            .lock()
            .expect("lock")
            .clone()
            .expect("an outcome");
        Box::pin(async move { out })
    }
}

#[derive(Default)]
struct FakeRelauncher {
    fail: bool,
    launched: Mutex<Vec<PathBuf>>,
}

impl Relauncher for FakeRelauncher {
    fn relaunch(&self, exe: &Path) -> Result<(), String> {
        self.launched.lock().expect("lock").push(exe.to_path_buf());
        if self.fail {
            Err("no".to_owned())
        } else {
            Ok(())
        }
    }
}

fn request() -> InstallRequest {
    InstallRequest {
        asset: ReleaseAsset {
            name: "tokenmon-linux-1.17.0-x86_64.tar.gz".into(),
            url: "https://github.com/x/y/releases/download/linux-v1.17.0/a.tar.gz".into(),
            sha256: None,
        },
        kind: AssetKind::Zip,
        expected_sha256: "0".repeat(64),
        current: AppVersion::parse("1.16.0").expect("version"),
        target: AppVersion::parse("1.17.0").expect("version"),
    }
}

/// A tree shaped like an installation: `<prefix>/bin/tokenmon` and
/// `<prefix>/lib/tokenmon/install.sh`.
fn install_tree(with_script: bool) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().expect("tempdir");
    let bin = dir.path().join("bin");
    std::fs::create_dir_all(&bin).expect("bin");
    let exe = bin.join("tokenmon");
    std::fs::write(&exe, b"").expect("exe");
    if with_script {
        let lib = dir.path().join("lib/tokenmon");
        std::fs::create_dir_all(&lib).expect("lib");
        std::fs::write(lib.join("install.sh"), b"#!/bin/sh\n").expect("script");
    }
    (dir, exe)
}

fn installer(
    exe: PathBuf,
    outcome: Result<ScriptOutcome, String>,
    relaunch_fails: bool,
) -> (LinuxUpdateInstaller, Arc<FakeRunner>, Arc<FakeRelauncher>) {
    let runner = Arc::new(FakeRunner {
        outcome: Mutex::new(Some(outcome)),
        ..FakeRunner::default()
    });
    let relauncher = Arc::new(FakeRelauncher {
        fail: relaunch_fails,
        ..FakeRelauncher::default()
    });
    (
        LinuxUpdateInstaller::new(exe, runner.clone(), relauncher.clone()),
        runner,
        relauncher,
    )
}

#[allow(clippy::unnecessary_wraps)]
fn ok(lines: &[&str]) -> Result<ScriptOutcome, String> {
    Ok(ScriptOutcome {
        success: true,
        lines: lines.iter().map(|l| (*l).to_owned()).collect(),
    })
}

/// A tarball install can replace itself; one with no script next to it (a
/// distro package, a dev build) cannot.
#[test]
fn test_replacing_needs_the_installers_script() {
    let (_dir, exe) = install_tree(true);
    assert!(installer(exe, ok(&[]), false).0.can_replace_running_app());
    let (_dir2, exe2) = install_tree(false);
    assert!(!installer(exe2, ok(&[]), false).0.can_replace_running_app());
}

/// A good update runs the script pinned to the offered version and relaunches.
#[tokio::test]
async fn test_successful_update_runs_the_script_and_relaunches() {
    let (_dir, exe) = install_tree(true);
    let (inst, runner, relauncher) =
        installer(exe.clone(), ok(&["fetching", "RESULT: ok 1.17.0"]), false);
    let outcome = inst.install(request()).await.expect("installs");
    assert_eq!(outcome, InstallOutcome::Relaunching);
    let calls = runner.calls.lock().expect("lock");
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].1, ["--update", "--yes", "--to", "1.17.0"]);
    assert_eq!(*relauncher.launched.lock().expect("lock"), vec![exe]);
}

/// The script's own error reaches the user and nothing is relaunched.
#[tokio::test]
async fn test_script_error_is_reported_and_no_relaunch() {
    let (_dir, exe) = install_tree(true);
    let (inst, _runner, relauncher) =
        installer(exe, ok(&["RESULT: error checksum mismatch"]), false);
    let err = inst.install(request()).await.expect_err("fails");
    assert_eq!(err, InstallError::Install("checksum mismatch".to_owned()));
    assert!(relauncher.launched.lock().expect("lock").is_empty());
}

/// A non-zero exit with no RESULT line reports the last thing it printed.
#[tokio::test]
async fn test_crash_without_result_reports_the_last_line() {
    let (_dir, exe) = install_tree(true);
    let outcome = Ok(ScriptOutcome {
        success: false,
        lines: vec!["working".into(), "curl: (6) Could not resolve host".into()],
    });
    let (inst, _r, _l) = installer(exe, outcome, false);
    let err = inst.install(request()).await.expect_err("fails");
    assert_eq!(
        err,
        InstallError::Install("curl: (6) Could not resolve host".to_owned())
    );
}

/// Installed but the new build would not start: ask the user to restart.
#[tokio::test]
async fn test_failed_relaunch_asks_for_a_manual_restart() {
    let (_dir, exe) = install_tree(true);
    let (inst, _r, _l) = installer(exe, ok(&["RESULT: ok 1.17.0"]), true);
    assert_eq!(
        inst.install(request()).await.expect("installed"),
        InstallOutcome::InstalledNeedsManualRestart
    );
}

/// Without the script the app refuses to touch the installation.
#[tokio::test]
async fn test_no_script_means_not_writable() {
    let (_dir, exe) = install_tree(false);
    let (inst, runner, _l) = installer(exe, ok(&[]), false);
    assert_eq!(
        inst.install(request()).await.expect_err("refused"),
        InstallError::NotWritable
    );
    assert!(runner.calls.lock().expect("lock").is_empty());
}

/// The channel and script location follow the documented layout.
#[test]
fn test_channel_and_script_location() {
    let source = linux_release_source();
    assert_eq!(
        source.releases_page_url(),
        "https://tokenmon.xyz/download.html?platform=linux"
    );
    assert_eq!(source.tag_prefix, "linux-v");
    assert_eq!(source.asset_prefix, "tokenmon-linux-");
    assert_eq!(source.archive_extension, "tar.gz");
    assert_eq!(
        installer_script_for(Path::new("/usr/local/bin/tokenmon")),
        Some(PathBuf::from("/usr/local/lib/tokenmon/install.sh"))
    );
    assert_eq!(
        parse_result(&["RESULT: ok 2.0.0".to_owned()]),
        Some(Ok("2.0.0".to_owned()))
    );
}

/// The real runner executes the script with `sh`, collects stdout and stderr
/// and reports the exit status.
#[tokio::test]
async fn test_process_runner_collects_output_and_status() {
    use tokenmon_linux::updater::ProcessScriptRunner;
    let dir = tempfile::tempdir().expect("tempdir");
    let script = dir.path().join("install.sh");
    std::fs::write(
        &script,
        "echo \"args: $*\"\necho oops >&2\necho 'RESULT: ok 9.9.9'\nexit 3\n",
    )
    .expect("script");
    let outcome = ProcessScriptRunner
        .run(&script, &["--update", "--yes"])
        .await
        .expect("runs");
    assert!(!outcome.success, "exit 3 is a failure");
    assert!(outcome.lines.iter().any(|l| l == "args: --update --yes"));
    assert!(outcome.lines.iter().any(|l| l == "oops"));
    assert_eq!(parse_result(&outcome.lines), Some(Ok("9.9.9".to_owned())));
    assert!(
        ProcessScriptRunner
            .run(&dir.path().join("missing.sh"), &[])
            .await
            .expect("sh still starts")
            .lines
            .iter()
            .any(|l| l.contains("missing.sh"))
    );
}

/// The real relauncher starts the executable detached and with
/// `--background`; a missing executable is an error.
#[test]
fn test_detached_relauncher_starts_the_exe_with_background() {
    use std::os::unix::fs::PermissionsExt;
    use tokenmon_linux::updater::DetachedRelauncher;
    let dir = tempfile::tempdir().expect("tempdir");
    let marker = dir.path().join("marker");
    let exe = dir.path().join("fake-tokenmon");
    std::fs::write(
        &exe,
        format!("#!/bin/sh\necho \"$@\" > '{}'\n", marker.display()),
    )
    .expect("exe");
    std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    DetachedRelauncher.relaunch(&exe).expect("starts");
    for _ in 0..100 {
        if marker.exists() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert_eq!(
        std::fs::read_to_string(&marker).expect("marker").trim(),
        "--background"
    );
    assert!(
        DetachedRelauncher
            .relaunch(&dir.path().join("nope"))
            .is_err()
    );
}
