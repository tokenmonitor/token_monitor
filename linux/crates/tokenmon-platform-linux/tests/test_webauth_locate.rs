//! Where the helper executable is found.
#![cfg(unix)]

use std::ffi::OsString;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use tokenmon_platform_linux::webauth::locate::find_helper;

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
