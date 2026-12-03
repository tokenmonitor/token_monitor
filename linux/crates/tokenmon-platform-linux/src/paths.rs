//! XDG directory resolution for TokenMon on Linux.
//!
//! Resolution is pure: [`LinuxPaths::from_env`] takes an environment lookup,
//! the user id and the temp directory, and does no I/O. The `ensure_*`
//! methods create directories owner-only (0700). Following the XDG Base
//! Directory spec, a variable holding a relative path is ignored.
//!
//! | What | Location |
//! |------|----------|
//! | data (`vault.bin`, settings) | `$XDG_DATA_HOME/TokenMon`, default `~/.local/share/TokenMon` |
//! | logs | `$XDG_STATE_HOME/TokenMon/logs`, default `~/.local/state/TokenMon/logs` |
//! | runtime (IPC socket, lock) | `$XDG_RUNTIME_DIR/tokenmon`, else `<tmp>/tokenmon-<uid>` |
//! | autostart entries | `$XDG_CONFIG_HOME/autostart`, default `~/.config/autostart` |

use std::ffi::OsString;
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use thiserror::Error;
use tokenmon_core::storage::{AppPaths, DIRECTORY_NAME, HostOs, PathsError};

/// Permission bits that grant group or world access.
const GROUP_AND_OTHER: u32 = 0o077;

/// Directory name under the runtime dir that holds the socket and the lock.
pub const RUNTIME_SUBDIRECTORY: &str = "tokenmon";
/// File name of the single-instance lock inside the runtime directory.
pub const LOCK_FILE_NAME: &str = "lock";
/// File name of the "show" IPC socket inside the runtime directory.
pub const SOCKET_FILE_NAME: &str = "ipc.sock";
/// File name of the autostart entry inside the autostart directory.
pub const AUTOSTART_FILE_NAME: &str = "tokenmon.desktop";

/// Why a path could not be resolved or prepared.
#[derive(Debug, Error)]
pub enum LinuxPathsError {
    /// Neither `XDG_*` variables nor `HOME` give a usable base directory.
    #[error("no home directory could be determined")]
    NoHome,
    /// A directory exists but is not private to this user (wrong owner, group
    /// or world access, or a symlink), so it must not hold the socket or lock.
    #[error("{0} is not a private directory owned by the current user")]
    NotPrivate(PathBuf),
    /// Creating or checking a directory failed.
    #[error("{path}: {source}")]
    Io {
        /// The path being prepared.
        path: PathBuf,
        /// The underlying error.
        source: io::Error,
    },
}

impl From<PathsError> for LinuxPathsError {
    fn from(_: PathsError) -> Self {
        Self::NoHome
    }
}

/// Resolved TokenMon locations for one user. Cheap to clone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinuxPaths {
    data_base: PathBuf,
    state_base: PathBuf,
    config_base: PathBuf,
    runtime_dir: PathBuf,
}

/// The value of `name` when set to a non-empty absolute path.
fn absolute_var(get: &dyn Fn(&str) -> Option<OsString>, name: &str) -> Option<PathBuf> {
    get(name)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
}

impl LinuxPaths {
    /// Resolves every location from `get` (environment lookup), the numeric
    /// `uid` and `temp_dir` (used only when `XDG_RUNTIME_DIR` is unusable).
    ///
    /// # Errors
    ///
    /// [`LinuxPathsError::NoHome`] when `HOME` is needed and unset.
    ///
    /// # Examples
    ///
    /// ```
    /// use std::path::Path;
    /// use tokenmon_platform_linux::paths::LinuxPaths;
    ///
    /// let env = |k: &str| (k == "HOME").then(|| "/home/ada".into());
    /// let p = LinuxPaths::from_env(env, 1000, Path::new("/tmp")).unwrap();
    /// assert_eq!(p.logs_dir(), Path::new("/home/ada/.local/state/TokenMon/logs"));
    /// ```
    pub fn from_env(
        get: impl Fn(&str) -> Option<OsString>,
        uid: u32,
        temp_dir: &Path,
    ) -> Result<Self, LinuxPathsError> {
        let get: &dyn Fn(&str) -> Option<OsString> = &get;
        let home = absolute_var(get, "HOME");
        let under_home = |rel: &[&str]| {
            home.as_ref()
                .map(|h| rel.iter().fold(h.clone(), |acc, part| acc.join(part)))
        };
        // Relative XDG values count as unset (the spec says to ignore them).
        let filtered = |name: &str| {
            if name == "XDG_DATA_HOME" {
                absolute_var(get, name).map(OsString::from)
            } else {
                get(name)
            }
        };
        let data_base = AppPaths::from_env_for(HostOs::Unix, filtered)?
            .base_directory()
            .to_path_buf();
        let state_base = absolute_var(get, "XDG_STATE_HOME")
            .or_else(|| under_home(&[".local", "state"]))
            .ok_or(LinuxPathsError::NoHome)?;
        let config_base = absolute_var(get, "XDG_CONFIG_HOME")
            .or_else(|| under_home(&[".config"]))
            .ok_or(LinuxPathsError::NoHome)?;
        let runtime_dir = absolute_var(get, "XDG_RUNTIME_DIR").map_or_else(
            || temp_dir.join(format!("{RUNTIME_SUBDIRECTORY}-{uid}")),
            |r| r.join(RUNTIME_SUBDIRECTORY),
        );
        Ok(Self {
            data_base,
            state_base,
            config_base,
            runtime_dir,
        })
    }

    /// Resolves from the process environment, the real uid and the OS temp dir.
    ///
    /// # Errors
    ///
    /// As [`LinuxPaths::from_env`].
    pub fn production() -> Result<Self, LinuxPathsError> {
        Self::from_env(
            |name| std::env::var_os(name),
            rustix::process::getuid().as_raw(),
            &std::env::temp_dir(),
        )
    }

    /// The [`AppPaths`] for the data directory (settings, vault, caches).
    pub fn app_paths(&self) -> AppPaths {
        AppPaths::new(&self.data_base)
    }

    /// `$XDG_DATA_HOME/TokenMon` (not created).
    pub fn data_dir(&self) -> PathBuf {
        self.data_base.join(DIRECTORY_NAME)
    }

    /// `$XDG_STATE_HOME/TokenMon/logs` (not created).
    pub fn logs_dir(&self) -> PathBuf {
        self.state_base.join(DIRECTORY_NAME).join("logs")
    }

    /// The runtime directory holding the lock and the socket (not created).
    pub fn runtime_dir(&self) -> &Path {
        &self.runtime_dir
    }

    /// The single-instance lock file path.
    pub fn lock_path(&self) -> PathBuf {
        self.runtime_dir.join(LOCK_FILE_NAME)
    }

    /// The "show" IPC socket path.
    pub fn socket_path(&self) -> PathBuf {
        self.runtime_dir.join(SOCKET_FILE_NAME)
    }

    /// `$XDG_CONFIG_HOME/autostart`.
    pub fn autostart_dir(&self) -> PathBuf {
        self.config_base.join("autostart")
    }

    /// The autostart `.desktop` file path.
    pub fn autostart_file(&self) -> PathBuf {
        self.autostart_dir().join(AUTOSTART_FILE_NAME)
    }

    /// Creates the data directory (0700) and returns it.
    ///
    /// # Errors
    ///
    /// [`LinuxPathsError::Io`] when it cannot be created.
    pub fn ensure_data_dir(&self) -> Result<PathBuf, LinuxPathsError> {
        let path = self.data_dir();
        self.app_paths()
            .directory()
            .map_err(|source| LinuxPathsError::Io {
                path: path.clone(),
                source,
            })?;
        Ok(path)
    }

    /// Creates the logs directory (every new component 0700) and returns it.
    ///
    /// # Errors
    ///
    /// [`LinuxPathsError::Io`] when it cannot be created.
    pub fn ensure_logs_dir(&self) -> Result<PathBuf, LinuxPathsError> {
        let path = self.logs_dir();
        create_private_dir_all(&path)?;
        Ok(path)
    }

    /// Creates the runtime directory (0700) or verifies an existing one is
    /// private, and returns it.
    ///
    /// # Errors
    ///
    /// [`LinuxPathsError::NotPrivate`] when the directory exists but is a
    /// symlink, owned by someone else, or accessible to group or others.
    pub fn ensure_runtime_dir(&self) -> Result<PathBuf, LinuxPathsError> {
        let uid = rustix::process::getuid().as_raw();
        ensure_private_dir(&self.runtime_dir, uid)?;
        Ok(self.runtime_dir.clone())
    }
}

fn io_err(path: &Path) -> impl Fn(io::Error) -> LinuxPathsError + '_ {
    |source| LinuxPathsError::Io {
        path: path.to_path_buf(),
        source,
    }
}

/// Creates `path` and missing parents with mode 0700.
///
/// # Errors
///
/// [`LinuxPathsError::Io`] when creation fails.
pub fn create_private_dir_all(path: &Path) -> Result<(), LinuxPathsError> {
    DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)
        .map_err(io_err(path))
}

/// Creates `path` (0700) if missing, then requires that it is a real
/// directory (not a symlink) owned by `uid` with no group or world access.
///
/// # Errors
///
/// [`LinuxPathsError::NotPrivate`] when the check fails.
pub fn ensure_private_dir(path: &Path, uid: u32) -> Result<(), LinuxPathsError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(io_err(parent))?;
    }
    match DirBuilder::new().mode(0o700).create(path) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(io_err(path)(e)),
    }
    let meta = fs::symlink_metadata(path).map_err(io_err(path))?;
    let private =
        meta.is_dir() && meta.uid() == uid && meta.permissions().mode() & GROUP_AND_OTHER == 0;
    if private {
        Ok(())
    } else {
        Err(LinuxPathsError::NotPrivate(path.to_path_buf()))
    }
}

/// Creates `path` (it must not exist) with mode 0600 and returns it open for
/// writing. Matches core's owner-only file hook.
///
/// # Errors
///
/// The file exists already, or cannot be created.
pub fn create_new_owner_only(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
}

/// Installs [`create_new_owner_only`] as the process-wide owner-only file
/// creator. Returns `false` when one was already registered.
pub fn register_owner_only_creator() -> bool {
    tokenmon_platform::secrets::register_owner_only_file_creator(create_new_owner_only)
}
