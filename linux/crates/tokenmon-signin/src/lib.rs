//! `tokenmon-signin`: the WebKitGTK sign-in window helper.
//!
//! This library holds the parts of the helper that need no GTK, so they build
//! and are tested on every OS: command-line parsing, the handshake that
//! pairs a blocking navigation question with the parent's answer, and the
//! de-duplication of navigation snapshots. The window itself is the Linux-only
//! binary (`src/main.rs`, `src/ui.rs`).

pub mod args;
pub mod handshake;
pub mod snapshot;
