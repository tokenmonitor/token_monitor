//! Entry point of `tokenmon-signin`.

#[cfg(target_os = "linux")]
mod ui;

#[cfg(target_os = "linux")]
fn main() {
    use tokenmon_signin::args::{Command, USAGE, parse};

    match parse(std::env::args().skip(1)) {
        Ok(Command::Run) => ui::run(),
        Ok(Command::Help) => print!("{USAGE}"),
        Ok(Command::Version) => println!("tokenmon-signin {}", env!("CARGO_PKG_VERSION")),
        Err(e) => {
            eprintln!("tokenmon-signin: unknown argument {}\n{USAGE}", e.0);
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
