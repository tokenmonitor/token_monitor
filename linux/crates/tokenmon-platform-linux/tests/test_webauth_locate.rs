//! Where the helper executable is found.
#![cfg(unix)]

use std::ffi::OsString;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use tokenmon_platform_linux::webauth::locate::{find_helper, find_helpers};

fn make(dir: &Path, name: &str, mode: u32) -> std::path::PathBuf {
    let p = dir.join(name);
    std::fs::write(&p, "#!/bin/sh\n").expect("write");
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(mode)).expect("chmod");
    p
}

/// The override wins, and a bad override is an error, not a fallback.
#[test]
fn override_is_authoritative() {
    let dir = tempfile::tempdir().expect("tmp");
    let exe_dir = dir.path().join("bin");
    std::fs::create_dir(&exe_dir).expect("mkdir");
    make(&exe_dir, "tokenmon-signin", 0o755);
    let custom = make(dir.path(), "custom", 0o755);
    assert_eq!(
        find_helper(Some(custom.as_os_str()), Some(&exe_dir), None),
        Some(custom)
    );
    assert_eq!(
        find_helper(Some("/no/such/helper".as_ref()), Some(&exe_dir), None),
        None
    );
}

/// Next to the executable beats `PATH`; `PATH` is the last resort; a file
/// without the execute bit is skipped.
#[test]
fn searches_exe_dir_then_path_and_requires_exec_bit() {
    let dir = tempfile::tempdir().expect("tmp");
    let exe_dir = dir.path().join("exe");
    let path_dir = dir.path().join("onpath");
    std::fs::create_dir(&exe_dir).expect("mkdir");
    std::fs::create_dir(&path_dir).expect("mkdir");
    let on_path = make(&path_dir, "tokenmon-signin", 0o755);
    let path_var = OsString::from(path_dir.as_os_str());
    assert_eq!(
        find_helper(None, Some(&exe_dir), Some(&path_var)),
        Some(on_path)
    );
    let beside = make(&exe_dir, "tokenmon-signin", 0o755);
    assert_eq!(
        find_helper(None, Some(&exe_dir), Some(&path_var)),
        Some(beside)
    );
    std::fs::set_permissions(
        exe_dir.join("tokenmon-signin"),
        std::fs::Permissions::from_mode(0o644),
    )
    .expect("chmod");
    assert_eq!(
        find_helper(None, Some(&exe_dir), Some(&path_var)),
        Some(path_dir.join("tokenmon-signin"))
    );
    assert_eq!(find_helper(None, None, None), None);
}

/// Both helpers are found, the 4.1 build first even when the 4.0 build sits in
/// a folder that is searched earlier.
#[test]
fn prefers_the_webkit41_helper_and_lists_the_webkit40_one() {
    let dir = tempfile::tempdir().expect("tmp");
    let exe_dir = dir.path().join("exe");
    let path_dir = dir.path().join("onpath");
    std::fs::create_dir(&exe_dir).expect("mkdir");
    std::fs::create_dir(&path_dir).expect("mkdir");
    let old = make(&exe_dir, "tokenmon-signin-webkit40", 0o755);
    let new = make(&path_dir, "tokenmon-signin", 0o755);
    let path_var = OsString::from(path_dir.as_os_str());
    assert_eq!(
        find_helpers(None, Some(&exe_dir), Some(&path_var)),
        vec![new.clone(), old.clone()]
    );
    assert_eq!(
        find_helper(None, Some(&exe_dir), Some(&path_var)),
        Some(new)
    );
    std::fs::remove_file(path_dir.join("tokenmon-signin")).expect("rm");
    assert_eq!(
        find_helpers(None, Some(&exe_dir), Some(&path_var)),
        vec![old]
    );
}

/// The installer's layout: `bin/tokenmon` with the helpers in `lib/tokenmon`.
#[test]
fn finds_helpers_in_the_sibling_lib_folder() {
    let dir = tempfile::tempdir().expect("tmp");
    let bin = dir.path().join("bin");
    let lib = dir.path().join("lib").join("tokenmon");
    std::fs::create_dir(&bin).expect("mkdir");
    std::fs::create_dir_all(&lib).expect("mkdir");
    make(&lib, "tokenmon-signin", 0o755);
    make(&lib, "tokenmon-signin-webkit40", 0o755);
    let found = find_helpers(None, Some(&bin), None);
    assert_eq!(found.len(), 2);
    assert!(found[0].ends_with("tokenmon-signin"), "{found:?}");
    assert!(found[1].ends_with("tokenmon-signin-webkit40"), "{found:?}");
}

/// A set override is the only candidate: no other helper is tried after it.
#[test]
fn override_is_the_only_candidate() {
    let dir = tempfile::tempdir().expect("tmp");
    let exe_dir = dir.path().join("bin");
    std::fs::create_dir(&exe_dir).expect("mkdir");
    make(&exe_dir, "tokenmon-signin", 0o755);
    make(&exe_dir, "tokenmon-signin-webkit40", 0o755);
    let custom = make(dir.path(), "custom", 0o755);
    assert_eq!(
        find_helpers(Some(custom.as_os_str()), Some(&exe_dir), None),
        vec![custom]
    );
}
