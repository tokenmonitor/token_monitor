//! Web sign-in on Linux: a separate helper process hosts WebKitGTK.
//!
//! WebKitGTK needs its own GTK main loop, which cannot share a thread with the
//! app's Slint/winit loop, so the browser window lives in `tokenmon-signin`
//! (crate `linux/crates/tokenmon-signin`, its own Cargo workspace because
//! wry's gtk 0.19 cannot share a lockfile with the tray's gtk 0.18). The two
//! speak the JSON-lines protocol of `tokenmon-signin-protocol`, re-exported as
//! [`protocol`].
//!
//! # Layout
//!
//! * [`error`]: typed, translated failures (helper or WebKitGTK missing, no
//!   display) and the classifier of a helper that died while starting.
//! * [`locate`]: where the helper executable is looked up.
//! * [`link`]: the [`HelperLink`] seam (stdio of a real child, or a fake in
//!   tests) and the process implementation. The child's cache and data
//!   folders are a private temp dir removed with it, and the browser itself
//!   runs with an ephemeral (private-mode) data store, so nothing of the
//!   session survives the process.
//! * [`session`]: the driver that runs the portable `SignInMachine`, the same
//!   decisions as the Windows and macOS hosts, over a link.
//! * [`host`]: [`LinuxWebAuthHost`], the `WebAuthHost` implementation.
//!
//! The helper only draws chrome and reports events; every decision (navigation
//! allowlist, return-page detection, cookie allowlist, e-mail extraction)
//! stays in `tokenmon_platform::webauth`. Cookie values are never logged.

pub mod error;
pub mod host;
pub mod link;
pub mod locate;
pub mod session;

pub use error::SignInHelperError;
pub use host::{HostOptions, LinuxWebAuthHost};
pub use link::{HelperLauncher, HelperLink, ProcessLauncher, Recv};
pub use tokenmon_signin_protocol as protocol;
