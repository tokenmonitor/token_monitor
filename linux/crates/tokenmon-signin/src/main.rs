//! Entry point of `tokenmon-signin`.

#[cfg(target_os = "linux")]
mod compat;
#[cfg(target_os = "linux")]
#[path = "engine_wry.rs"]
mod engine;
#[cfg(target_os = "linux")]
mod ui;

#[cfg(target_os = "linux")]
fn main() {
    use tokenmon_signin::args::{Command, parse, usage};

    const NAME: &str = "tokenmon-signin";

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
    eprintln!("tokenmon-signin runs on Linux only");
    std::process::exit(2);
}
