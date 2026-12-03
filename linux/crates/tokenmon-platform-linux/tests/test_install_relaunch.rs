#![cfg_attr(not(unix), allow(missing_docs))]
#![cfg(unix)]
//! Relaunch command, pid waiting and the detached launcher.

use std::cell::Cell;
use std::path::Path;
use std::time::Duration;

use tokenmon_platform_linux::install::{
    CommandSpec, ProcessLauncher, StdLauncher, parse_wait_for_pid, process_exists, relaunch_spec,
    wait_for_pid_exit, wait_for_pid_exit_with,
};

/// The relaunch command runs the installed executable with the old pid to wait for.
#[test]
fn relaunch_spec_passes_the_old_pid() {
    let spec = relaunch_spec(Path::new("/opt/tokenmon"), 4242);
    assert_eq!(spec.program, "/opt/tokenmon");
    assert_eq!(spec.args, ["--wait-for-pid", "4242"]);
}

/// Both spellings of the wait argument parse; junk, zero and a missing value do not.
#[test]
fn wait_for_pid_argument_parsing() {
    assert_eq!(parse_wait_for_pid(["tm", "--wait-for-pid", "42"]), Some(42));
    assert_eq!(parse_wait_for_pid(["tm", "--wait-for-pid=7"]), Some(7));
    assert_eq!(
        parse_wait_for_pid(["tm", "--background", "--wait-for-pid", " 9 "]),
        Some(9)
    );
    for bad in [
        vec!["tm", "--wait-for-pid", "abc"],
        vec!["tm", "--wait-for-pid", "0"],
        vec!["tm", "--wait-for-pid", "-3"],
        vec!["tm", "--wait-for-pid"],
        vec!["tm"],
    ] {
        assert_eq!(parse_wait_for_pid(bad.clone()), None, "{bad:?}");
    }
}

/// This very process exists, and a child that has been reaped does not.
#[test]
fn process_existence_checks() {
    assert!(process_exists(std::process::id()));
    let mut child = std::process::Command::new("true")
        .spawn()
        .expect("spawn true");
    let pid = child.id();
    child.wait().expect("wait");
    assert!(!process_exists(pid));
    assert!(!process_exists(u32::MAX));
}

/// Waiting returns true as soon as the existence check says the process is gone.
#[test]
fn waiting_ends_when_the_process_exits() {
    let polls = Cell::new(0);
    let gone = wait_for_pid_exit_with(5, Duration::from_secs(5), Duration::from_millis(1), &|_| {
        polls.set(polls.get() + 1);
        polls.get() < 3
    });
    assert!(gone);
    assert_eq!(polls.get(), 3);
}

/// Waiting gives up with false when the process outlives the timeout.
#[test]
fn waiting_times_out_when_the_process_lingers() {
    let gone = wait_for_pid_exit_with(
        5,
        Duration::from_millis(20),
        Duration::from_millis(5),
        &|_| true,
    );
    assert!(!gone);
}

/// The real wait returns immediately for a pid that does not exist.
#[test]
fn real_wait_for_a_missing_pid_is_immediate() {
    assert!(wait_for_pid_exit(u32::MAX, Duration::from_secs(1)));
}

/// The launcher starts the program detached with the given arguments.
#[test]
fn std_launcher_runs_the_program() {
    let dir = tempfile::tempdir().expect("tempdir");
    let out = dir.path().join("out.txt");
    let spec = CommandSpec {
        program: "/bin/sh".into(),
        args: vec![
            "-c".into(),
            format!("echo $1 > {}", out.display()).into(),
            "sh".into(),
            "hello".into(),
        ],
    };
    StdLauncher.spawn_detached(&spec).expect("spawn");
    for _ in 0..200 {
        if out.exists() && std::fs::read_to_string(&out).is_ok_and(|t| t.trim() == "hello") {
            return;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    panic!("the launched program never wrote its output");
}

/// A program that does not exist is a launch error, not a panic.
#[test]
fn std_launcher_reports_a_missing_program() {
    let spec = CommandSpec {
        program: "/nonexistent/tokenmon".into(),
        args: vec![],
    };
    assert!(StdLauncher.spawn_detached(&spec).is_err());
}
