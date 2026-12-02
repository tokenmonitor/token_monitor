//! TokenMon for macOS, built on the shared crates in `common/`.
//!
//! Everything that can be decided without AppKit lives in the safe modules of
//! this library so it is tested on every host: the bundle identity
//! ([`bundle`]), credentials entered by hand ([`credentials`]), the vault's
//! Keychain item ([`keychain`]), the per-process key of isolated runs
//! ([`secrets`]), the status-item layout and the tiny-skia status
//! renderer ([`status_layout`], [`skia_status`]) and the panel placement math
//! ([`placement`]). The AppKit, Slint and WebKit glue is in `shell`, compiled
//! on macOS only.

pub mod bundle;
pub mod compare;
pub mod credentials;
pub mod history_import;
pub mod keychain;
pub mod keychain_notice;
pub mod login_item;
pub mod logos;
pub mod mock;
pub mod options;
pub mod panel_style;
pub mod placement;
pub mod prefs;
pub mod secrets;
pub mod services;
pub mod skia_status;
pub mod status_layout;
pub mod update;

#[cfg(target_os = "macos")]
pub mod shell;
