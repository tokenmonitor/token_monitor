#![cfg_attr(not(unix), allow(missing_docs))]
#![cfg(unix)]
#![allow(missing_docs)]

use std::cell::Cell;
use std::ffi::OsString;
use std::process::ExitCode;

use tokenmon_linux::startup::{Collaborators, is_smoke, start, version_line, wants_version};

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

/// `--version` and `-V` are recognised after the program name only.
#[test]
fn test_version_flag_detection() {
    assert!(wants_version(&args(&["tokenmon", "--version"])));
    assert!(wants_version(&args(&["tokenmon", "-V"])));
    assert!(
        !wants_version(&args(&["--version"])),
        "argv[0] is not a flag"
    );
    assert!(!wants_version(&args(&["tokenmon", "--show"])));
    assert_eq!(version_line("1.2.3"), "tokenmon 1.2.3");
}

/// A normal start runs the app; `--smoke` runs only the cycle and reports its
/// outcome; `--version` runs neither.
#[test]
fn test_start_dispatch() {
    let env = |_: &str| -> Option<OsString> { None };
    let app_ran = Cell::new(0);
    let smoke_ran = Cell::new(0);
    let run = |list: &[&str], smoke_result: bool| {
        let app = |_: &[String], _: &str| {
            app_ran.set(app_ran.get() + 1);
            ExitCode::SUCCESS
        };
        let smoke = |_: &str| {
            smoke_ran.set(smoke_ran.get() + 1);
            smoke_result
        };
        start(
            &args(list),
            "1.0.0",
            &Collaborators {
                env: &env,
                smoke_ok: &smoke,
                app: &app,
            },
        )
    };
    assert_eq!(run(&["tokenmon", "--version"], true), ExitCode::SUCCESS);
    assert_eq!((app_ran.get(), smoke_ran.get()), (0, 0));
    assert_eq!(run(&["tokenmon", "--smoke"], true), ExitCode::SUCCESS);
    assert_eq!((app_ran.get(), smoke_ran.get()), (0, 1));
    assert_eq!(run(&["tokenmon", "--smoke"], false), ExitCode::FAILURE);
    assert_eq!(run(&["tokenmon"], true), ExitCode::SUCCESS);
    assert_eq!((app_ran.get(), smoke_ran.get()), (1, 2));
    assert!(is_smoke(&args(&["tokenmon", "--smoke"])));
}
