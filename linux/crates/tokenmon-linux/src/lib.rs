//! TokenMon for Linux: the tray application built on the shared crates in
//! `common/`. Decisions live in this library's portable modules; the
//! desktop glue (tray, panel window) is kept thin.

pub mod anchor;
pub mod services;
pub mod startup;
pub mod tray_model;
pub mod updater;
