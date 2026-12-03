//! Replacing the running executable in place.
//!
//! Linux lets a running binary be replaced by renaming another file over it:
//! the old inode stays alive for the running process, new launches get the new
//! file, and the rename is atomic. So the swap is: copy the new executable to
//! a hidden sibling (same filesystem), mark it executable, rename it over the
//! running path. Any failure leaves the installed file untouched.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use tempfile::Builder;
use tokenmon_core::update::InstallError;

/// Prefix of the staged copy; [`cleanup_leftovers`] removes abandoned ones.
const STAGE_PREFIX: &str = ".tokenmon-update-";

fn install_err(e: impl std::fmt::Display) -> InstallError {
    InstallError::Install(e.to_string())
}

/// Whether `exe` can be replaced where it lives: a regular file (not a symlink
/// to somewhere else) in a folder this user can create files in. A package
/// manager's `/usr/bin` fails this, which is right: that install updates
/// through the package manager.
///
/// ```
/// use std::path::Path;
/// use tokenmon_platform_linux::install::can_replace_running_exe;
/// assert!(!can_replace_running_exe(Path::new("/nonexistent/tokenmon")));
/// ```
#[must_use]
pub fn can_replace_running_exe(exe: &Path) -> bool {
    let Some(parent) = exe.parent() else {
        return false;
    };
    fs::symlink_metadata(exe).is_ok_and(|m| m.is_file())
        && Builder::new()
            .prefix(".tokenmon-write-probe-")
            .tempfile_in(parent)
            .is_ok()
}

/// Atomically replaces `running` with the contents of `new_exe` (mode 0755).
///
/// # Errors
/// [`InstallError::Install`] when staging or the rename fails; `running` is
/// unchanged and no staged file is left behind.
pub fn replace_running_exe(new_exe: &Path, running: &Path) -> Result<(), InstallError> {
    let parent = running
        .parent()
        .ok_or_else(|| install_err(tokenmon_core::tr!("The executable has no folder.")))?;
    let staged = Builder::new()
        .prefix(STAGE_PREFIX)
        .tempfile_in(parent)
        .map_err(install_err)?
        .into_temp_path();
    fs::copy(new_exe, &staged).map_err(install_err)?;
    fs::set_permissions(&staged, fs::Permissions::from_mode(0o755)).map_err(install_err)?;
    staged.persist(running).map_err(|e| install_err(e.error))
}

/// Removes staged copies an interrupted update left beside `running`. Call
/// once at startup; failures are ignored.
pub fn cleanup_leftovers(running: &Path) {
    let Some(parent) = running.parent() else {
        return;
    };
    let Ok(entries) = fs::read_dir(parent) else {
        return;
    };
    for entry in entries.flatten() {
        if entry
            .file_name()
            .to_string_lossy()
            .starts_with(STAGE_PREFIX)
        {
            let _ = fs::remove_file(entry.path());
        }
    }
}
