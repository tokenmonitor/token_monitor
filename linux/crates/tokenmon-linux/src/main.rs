//! TokenMon for Linux: the `tokenmon` executable. Thin by design: everything
//! testable lives in the `tokenmon_linux` library; `shell` is the desktop glue.

use std::process::ExitCode;

/// The crate is Unix-only; this stub lets the root workspace build on Windows.
#[cfg(not(unix))]
fn main() -> ExitCode {
    eprintln!("tokenmon is a Linux application");
    ExitCode::FAILURE
}

#[cfg(unix)]
fn main() -> ExitCode {
    use tokenmon_linux::startup::{Collaborators, process_env, start};

    let args: Vec<String> = std::env::args().collect();
    // `--dialog ...` makes this executable a one-window message box.
    if let Some(spec) = tokenmon_linux::dialog::parse_dialog_args(&args) {
        return ExitCode::from(tokenmon_linux::dialog::run_dialog_mode(&spec));
    }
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

#[cfg(target_os = "linux")]
fn run_app(args: &[String], version: &str) -> ExitCode {
    tokenmon_linux::shell::run(args, version)
}

#[cfg(all(unix, not(target_os = "linux")))]
fn run_app(_args: &[String], version: &str) -> ExitCode {
    tracing::error!("TokenMon {version} is a Linux application; use --smoke to self-test");
    ExitCode::FAILURE
}
