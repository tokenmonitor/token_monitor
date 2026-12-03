#![cfg_attr(not(unix), allow(missing_docs))]
#![cfg(unix)]
//! In-place executable replacement.

use std::os::unix::fs::PermissionsExt;

use tokenmon_platform_linux::install::{
    can_replace_running_exe, cleanup_leftovers, replace_running_exe,
};

fn write_exe(path: &std::path::Path, body: &str) {
    std::fs::write(path, body).expect("write");
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).expect("chmod");
}

/// The new contents replace the old ones, with mode 0755, and no staged file remains.
#[test]
fn replace_swaps_contents_and_leaves_no_stage() {
    let dir = tempfile::tempdir().expect("tempdir");
    let running = dir.path().join("tokenmon");
    let new = dir.path().join("new-build");
    write_exe(&running, "old");
    std::fs::write(&new, "new").expect("write new");
    replace_running_exe(&new, &running).expect("replace");
    assert_eq!(std::fs::read_to_string(&running).expect("read"), "new");
    let mode = std::fs::metadata(&running)
        .expect("meta")
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o755);
    let names: Vec<_> = std::fs::read_dir(dir.path())
        .expect("dir")
        .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
        .collect();
    assert!(
        names.iter().all(|n| !n.starts_with(".tokenmon-update-")),
        "{names:?}"
    );
}

/// A missing source leaves the installed executable untouched and reports an install error.
#[test]
fn failed_replace_keeps_the_original() {
    let dir = tempfile::tempdir().expect("tempdir");
    let running = dir.path().join("tokenmon");
    write_exe(&running, "old");
    let err = replace_running_exe(&dir.path().join("missing"), &running).expect_err("must fail");
    assert!(matches!(
        err,
        tokenmon_core::update::InstallError::Install(_)
    ));
    assert_eq!(std::fs::read_to_string(&running).expect("read"), "old");
    let leftovers = std::fs::read_dir(dir.path()).expect("dir").count();
    assert_eq!(leftovers, 1);
}

/// A regular file in a writable folder can be replaced; a symlink, a missing file or
/// a read-only folder cannot.
#[test]
fn replaceability_checks() {
    let dir = tempfile::tempdir().expect("tempdir");
    let exe = dir.path().join("tokenmon");
    assert!(!can_replace_running_exe(&exe));
    write_exe(&exe, "x");
    assert!(can_replace_running_exe(&exe));
    let link = dir.path().join("link");
    std::os::unix::fs::symlink(&exe, &link).expect("symlink");
    assert!(!can_replace_running_exe(&link));
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o555)).expect("chmod");
    let writable = can_replace_running_exe(&exe);
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o755)).expect("restore");
    // Root ignores directory modes; everyone else is refused.
    assert!(!writable || rustix::process::getuid().is_root());
}

/// Startup cleanup removes abandoned staged copies and nothing else.
#[test]
fn cleanup_removes_only_staged_copies() {
    let dir = tempfile::tempdir().expect("tempdir");
    let running = dir.path().join("tokenmon");
    write_exe(&running, "x");
    std::fs::write(dir.path().join(".tokenmon-update-abc"), "partial").expect("stage");
    std::fs::write(dir.path().join("keep.txt"), "keep").expect("keep");
    cleanup_leftovers(&running);
    assert!(!dir.path().join(".tokenmon-update-abc").exists());
    assert!(dir.path().join("keep.txt").exists());
    assert!(running.exists());
}
