//! TokenMon for Linux: the `tokenmon` executable.

use std::process::ExitCode;

fn main() -> ExitCode {
    eprintln!(
        "tokenmon {}: the Linux client is under construction",
        env!("CARGO_PKG_VERSION")
    );
    ExitCode::FAILURE
}
