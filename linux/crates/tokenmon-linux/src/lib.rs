//! TokenMon for Linux: the tray application built on the shared crates in
//! `common/`. Decisions live in this library's portable modules; the
//! desktop glue (tray, panel window) is kept thin.

#![cfg(unix)]

pub mod anchor;
pub mod dialog;
pub mod services;
pub mod startup;
pub mod theme;
pub mod tray_model;
pub mod updater;

/// The desktop glue; compiled on Linux only (the portable modules above build
/// and test everywhere).
#[cfg(target_os = "linux")]
pub mod shell;
