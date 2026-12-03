//! `tokenmon-signin`: the WebKitGTK sign-in window helper.
//!
//! This library holds the parts of the helper that need no GTK, so they build
//! and are tested on every OS: command-line parsing, the handshake that
//! pairs a blocking navigation question with the parent's answer, the
//! de-duplication of navigation snapshots, the places visited (for the 4.0
//! cookie lookups) and the merging of cookie answers. The window itself is
//! Linux-only: `src/ui.rs` is shared by the WebKitGTK 4.1 binary (this
//! package, `src/main.rs`, engine `src/engine_wry.rs`) and the 4.0 binary
//! (`webkit40/`, its own engine).

pub mod args;
pub mod collector;
pub mod handshake;
pub mod snapshot;
pub mod visited;
