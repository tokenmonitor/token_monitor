#![cfg_attr(not(unix), allow(missing_docs))]
#![cfg(unix)]
//! XDG path resolution, runtime-directory privacy and owner-only creation.

use std::collections::HashMap;
use std::ffi::OsString;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use tokenmon_platform_linux::paths::{
    LinuxPaths, LinuxPathsError, create_new_owner_only, ensure_private_dir,
};

fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> {
    let map: HashMap<String, String> = pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect();
    move |k| map.get(k).map(OsString::from)
}

fn resolve(pairs: &[(&str, &str)]) -> LinuxPaths {
    LinuxPaths::from_env(env(pairs), 1000, Path::new("/tmp")).expect("home is set")
}

/// With only HOME set, every location uses the XDG defaults under it.
#[test]
fn defaults_come_from_home() {
    let p = resolve(&[("HOME", "/home/ada")]);
    assert_eq!(p.data_dir(), Path::new("/home/ada/.local/share/TokenMon"));
    assert_eq!(
        p.logs_dir(),
        Path::new("/home/ada/.local/state/TokenMon/logs")
    );
    assert_eq!(
        p.autostart_file(),
        Path::new("/home/ada/.config/autostart/tokenmon.desktop")
    );
    assert_eq!(p.runtime_dir(), Path::new("/tmp/tokenmon-1000"));
}

/// Explicit XDG variables win over HOME defaults, and the runtime dir gets a
/// `tokenmon` subfolder.
#[test]
fn xdg_variables_override_defaults() {
    let p = resolve(&[
        ("HOME", "/home/ada"),
        ("XDG_DATA_HOME", "/d"),
        ("XDG_STATE_HOME", "/s"),
        ("XDG_CONFIG_HOME", "/c"),
        ("XDG_RUNTIME_DIR", "/run/user/1000"),
    ]);
    assert_eq!(p.data_dir(), Path::new("/d/TokenMon"));
    assert_eq!(p.logs_dir(), Path::new("/s/TokenMon/logs"));
    assert_eq!(p.autostart_dir(), Path::new("/c/autostart"));
    assert_eq!(
        p.socket_path(),
        Path::new("/run/user/1000/tokenmon/ipc.sock")
    );
    assert_eq!(p.lock_path(), Path::new("/run/user/1000/tokenmon/lock"));
}

/// Relative or empty XDG values are ignored, as the spec requires.
#[test]
fn relative_and_empty_xdg_values_are_ignored() {
    let p = resolve(&[
        ("HOME", "/home/ada"),
        ("XDG_DATA_HOME", "relative/data"),
        ("XDG_STATE_HOME", ""),
        ("XDG_CONFIG_HOME", "rel"),
        ("XDG_RUNTIME_DIR", "run"),
    ]);
    assert_eq!(p.data_dir(), Path::new("/home/ada/.local/share/TokenMon"));
    assert_eq!(
        p.logs_dir(),
        Path::new("/home/ada/.local/state/TokenMon/logs")
    );
    assert_eq!(p.autostart_dir(), Path::new("/home/ada/.config/autostart"));
    assert_eq!(p.runtime_dir(), Path::new("/tmp/tokenmon-1000"));
}

/// Without HOME and without XDG bases there is nothing to resolve.
#[test]
fn missing_home_is_an_error() {
    let r = LinuxPaths::from_env(env(&[]), 1, Path::new("/tmp"));
    assert!(matches!(r, Err(LinuxPathsError::NoHome)));
}

/// Created data and log directories are mode 0700.
#[test]
fn ensure_creates_owner_only_directories() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let home = tmp.path().to_str().expect("utf8 path");
    let p = resolve(&[("HOME", home)]);
    let data = p.ensure_data_dir().expect("data dir");
    let logs = p.ensure_logs_dir().expect("logs dir");
    for dir in [data, logs] {
        let mode = std::fs::metadata(&dir).expect("meta").permissions().mode();
        assert_eq!(mode & 0o777, 0o700, "{}", dir.display());
    }
}

/// A fresh runtime directory is created 0700 and an existing private one is accepted again.
#[test]
fn runtime_dir_is_created_private_and_reusable() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let rt = tmp.path().join("rt");
    let uid = rustix::process::getuid().as_raw();
    ensure_private_dir(&rt, uid).expect("create");
    ensure_private_dir(&rt, uid).expect("accept existing");
    let mode = std::fs::metadata(&rt).expect("meta").permissions().mode();
    assert_eq!(mode & 0o777, 0o700);
}

/// A runtime directory open to group or others is refused rather than trusted.
#[test]
fn permissive_runtime_dir_is_refused() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let rt = tmp.path().join("rt");
    std::fs::create_dir(&rt).expect("mkdir");
    std::fs::set_permissions(&rt, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    let uid = rustix::process::getuid().as_raw();
    let r = ensure_private_dir(&rt, uid);
    assert!(matches!(r, Err(LinuxPathsError::NotPrivate(_))));
}

/// A runtime directory owned by another uid is refused.
#[test]
fn foreign_owned_runtime_dir_is_refused() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let rt = tmp.path().join("rt");
    let other = rustix::process::getuid().as_raw().wrapping_add(1);
    ensure_private_dir(&rt, other).expect_err("owner differs");
}

/// A symlink in place of the runtime directory is refused.
#[test]
fn symlinked_runtime_dir_is_refused() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let real = tmp.path().join("real");
    std::fs::create_dir(&real).expect("mkdir");
    std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o700)).expect("chmod");
    let link = tmp.path().join("link");
    std::os::unix::fs::symlink(&real, &link).expect("symlink");
    let uid = rustix::process::getuid().as_raw();
    assert!(matches!(
        ensure_private_dir(&link, uid),
        Err(LinuxPathsError::NotPrivate(_))
    ));
}

/// Secret files are created 0600 and never overwrite an existing file.
#[test]
fn owner_only_files_are_0600_and_exclusive() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let f = tmp.path().join("vault.bin");
    drop(create_new_owner_only(&f).expect("create"));
    let mode = std::fs::metadata(&f).expect("meta").permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    assert!(create_new_owner_only(&f).is_err());
}

/// The app paths use the XDG data base so core's migration and 0700 rules apply.
#[test]
fn app_paths_directory_matches_data_dir() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let base = tmp.path().to_str().expect("utf8 path");
    let p = resolve(&[("HOME", "/nonexistent"), ("XDG_DATA_HOME", base)]);
    assert_eq!(p.app_paths().directory().expect("dir"), p.data_dir());
}
