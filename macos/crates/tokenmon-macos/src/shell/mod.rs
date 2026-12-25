//! AppKit, Slint and WebKit glue (macOS only). Decisions are in the safe
//! modules of the library; this wires them to the OS.

pub mod appkit_status;
pub mod bitmap;
pub mod confirm_mac;
pub mod dock;
pub mod keychain_mac;
pub mod locale_mac;
pub mod login_item_mac;
pub mod notify_mac;
pub mod panel;
pub mod power_mac;
pub mod reopen;
pub mod status_item;
mod ui;
pub mod webauth_mac;

use std::process::ExitCode;

use objc2::MainThreadMarker;

use crate::bundle;
use crate::options::Options;

/// Entry point of the macOS build.
pub fn run(args: &[String]) -> ExitCode {
    let options = match Options::parse(args) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("tokenmon-macos: {e}");
            return ExitCode::from(2);
        }
    };
    if options.print_info_plist {
        print!("{}", bundle::info_plist(env!("CARGO_PKG_VERSION")));
        return ExitCode::SUCCESS;
    }
    let Some(mtm) = MainThreadMarker::new() else {
        eprintln!("tokenmon-macos must run on the main thread");
        return ExitCode::FAILURE;
    };
    ui::run(mtm, &options)
}
