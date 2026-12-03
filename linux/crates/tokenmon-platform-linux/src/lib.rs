//! TokenMon's Linux adapters behind the `tokenmon-platform` traits.
//!
//! Decisions (paths, desktop detection, `.desktop` files, wire formats,
//! parsers) are plain Rust that builds and tests on every host; only the thin
//! D-Bus and socket glue talks to a live session. Nothing here needs a
//! particular desktop: every service degrades to a clear, typed error when the
//! session lacks it (no Secret Service, no tray watcher, no portal).

#![cfg(unix)]

pub mod appearance;
pub mod autostart;
pub mod dbus;
pub mod desktop;
pub mod install;
pub mod instance;
pub mod locale;
pub mod notify;
pub mod paths;
pub mod power;
pub mod secrets;
pub mod webauth;
