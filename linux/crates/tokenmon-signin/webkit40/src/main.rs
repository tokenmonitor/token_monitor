//! Entry point of `tokenmon-signin-webkit40`: the sign-in helper for
//! WebKitGTK 4.0 (libsoup 2). The window code is the 4.1 helper's own
//! `ui.rs`, compiled here against gtk 0.15 and this package's engine layer.

#[cfg(target_os = "linux")]
mod compat;
#[cfg(target_os = "linux")]
mod engine;
#[cfg(target_os = "linux")]
#[path = "../../src/ui.rs"]
mod ui;

#[cfg(target_os = "linux")]
fn main() {
    use tokenmon_signin::args::{Command, parse, usage};

    const NAME: &str = "tokenmon-signin-webkit40";

    match parse(std::env::args().skip(1)) {
        Ok(Command::Run) => ui::run(),
        Ok(Command::Help) => print!("{}", usage(NAME)),
        Ok(Command::Version) => println!("{NAME} {}", env!("CARGO_PKG_VERSION")),
        Err(e) => {
            eprintln!("{NAME}: unknown argument {}\n{}", e.0, usage(NAME));
            std::process::exit(2);
        }
    }
}

/// The WebKitGTK window exists on Linux only.
#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("tokenmon-signin-webkit40 runs on Linux only");
    std::process::exit(2);
}
