//! The Linux half of the tar.gz update: swapping the executable in place and
//! relaunching it.
//!
//! The download, SHA-256 check (the release digest, also verified by the
//! installer script) and archive extraction are the portable steps in
//! `tokenmon_platform::install`. What differs on Linux:
//!
//! * [`swap`]: a running executable can be renamed over atomically, so the
//!   swap is one `rename` of a staged sibling copy (no renamed-aside file).
//! * [`relaunch`]: starts the new build detached, handing it the old pid to
//!   wait for.

pub mod relaunch;
pub mod swap;

pub use relaunch::{
    CommandSpec, ProcessLauncher, RELAUNCH_WAIT_ARG, StdLauncher, WAIT_FOR_PID_TIMEOUT,
    parse_wait_for_pid, process_exists, relaunch_spec, wait_for_pid_exit, wait_for_pid_exit_with,
};
pub use swap::{can_replace_running_exe, cleanup_leftovers, replace_running_exe};
