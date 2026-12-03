//! Where the `tokenmon-signin` helper lives.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use tokenmon_signin_protocol::{HELPER_BINARY, HELPER_ENV};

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

/// Finds the helper: the override (`TOKENMON_SIGNIN_HELPER`) when set, else
/// next to the running executable, else on `PATH`.
///
/// A set override is authoritative: if it does not point at a runnable file
/// the result is `None` rather than a silent fallback to another binary.
pub fn find_helper(
    env_override: Option<&OsStr>,
    exe_dir: Option<&Path>,
    path_var: Option<&OsStr>,
) -> Option<PathBuf> {
    if let Some(over) = env_override.filter(|v| !v.is_empty()) {
        let p = PathBuf::from(over);
        return is_runnable(&p).then_some(p);
    }
    if let Some(dir) = exe_dir {
        let p = dir.join(HELPER_BINARY);
        if is_runnable(&p) {
            return Some(p);
        }
    }
    let path_var = path_var?;
    std::env::split_paths(path_var)
        .filter(|d| !d.as_os_str().is_empty())
        .map(|d| d.join(HELPER_BINARY))
        .find(|p| is_runnable(p))
}

/// [`find_helper`] with the real environment and executable path.
pub fn find_helper_in_environment() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok();
    find_helper(
        std::env::var_os(HELPER_ENV).as_deref(),
        exe.as_deref().and_then(Path::parent),
        std::env::var_os("PATH").as_deref(),
    )
}
