//! Where the sign-in helpers live. There are two, one per WebKitGTK ABI, and
//! the 4.1 one is preferred.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use tokenmon_signin_protocol::{HELPER_BINARY, HELPER_BINARY_WEBKIT40, HELPER_ENV};

fn is_runnable(path: &Path) -> bool {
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

/// Every runnable helper, in the order to try them: the override
/// (`TOKENMON_SIGNIN_HELPER`) alone when set, else for each helper name (the
/// WebKitGTK 4.1 build first, then the 4.0 build) the folder of the running
/// executable, its sibling `../lib/tokenmon` (where the installer puts the
/// helpers), then each `PATH` folder.
///
/// A set override is authoritative: if it does not point at a runnable file
/// the result is empty rather than a silent fallback to another binary.
pub fn find_helpers(
    env_override: Option<&OsStr>,
    exe_dir: Option<&Path>,
    path_var: Option<&OsStr>,
) -> Vec<PathBuf> {
    if let Some(over) = env_override.filter(|v| !v.is_empty()) {
        let p = PathBuf::from(over);
        return if is_runnable(&p) { vec![p] } else { Vec::new() };
    }
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(dir) = exe_dir {
        dirs.push(dir.to_path_buf());
        dirs.push(dir.join("..").join("lib").join("tokenmon"));
    }
    if let Some(path_var) = path_var {
        dirs.extend(std::env::split_paths(path_var).filter(|d| !d.as_os_str().is_empty()));
    }
    [HELPER_BINARY, HELPER_BINARY_WEBKIT40]
        .iter()
        .filter_map(|name| dirs.iter().map(|d| d.join(name)).find(|p| is_runnable(p)))
        .collect()
}

/// The first of [`find_helpers`]: the helper to start first.
pub fn find_helper(
    env_override: Option<&OsStr>,
    exe_dir: Option<&Path>,
    path_var: Option<&OsStr>,
) -> Option<PathBuf> {
    find_helpers(env_override, exe_dir, path_var)
        .into_iter()
        .next()
}

/// [`find_helpers`] with the real environment and executable path.
pub fn find_helpers_in_environment() -> Vec<PathBuf> {
    let exe = std::env::current_exe().ok();
    find_helpers(
        std::env::var_os(HELPER_ENV).as_deref(),
        exe.as_deref().and_then(Path::parent),
        std::env::var_os("PATH").as_deref(),
    )
}

/// [`find_helper`] with the real environment and executable path.
pub fn find_helper_in_environment() -> Option<PathBuf> {
    find_helpers_in_environment().into_iter().next()
}
