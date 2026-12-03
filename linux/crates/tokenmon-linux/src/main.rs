//! TokenMon for Linux: the `tokenmon` executable. Thin by design: everything
//! testable lives in the `tokenmon_linux` library; `shell` is the desktop glue.

use std::process::ExitCode;

use tokenmon_linux::startup::{Collaborators, process_env, start};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    start(
        &args,
        env!("CARGO_PKG_VERSION"),
        &Collaborators {
            env: &process_env,
            smoke_ok: &tokenmon_app::smoke::run_headless,
            app: &run_app,
        },
    )
}

fn run_app(_args: &[String], version: &str) -> ExitCode {
    tracing::error!("TokenMon {version}: the tray shell is not wired yet; use --smoke");
    ExitCode::FAILURE
}
