//! The portable parts of the helper: arguments, decision handshake, snapshots.

use std::sync::mpsc;
use std::time::Duration;

use tokenmon_signin::args::{Command, UnknownArgument, parse};
use tokenmon_signin::handshake::await_decision;
use tokenmon_signin::snapshot::SnapshotTracker;

/// No arguments serves the parent; the informational flags are recognised.
#[test]
fn arguments_select_the_command() {
    assert_eq!(parse::<_, &str>([]), Ok(Command::Run));
    assert_eq!(parse(["--help"]), Ok(Command::Help));
    assert_eq!(parse(["-V"]), Ok(Command::Version));
}

/// Anything else is refused by name, so a typo cannot start a window.
#[test]
fn unknown_arguments_are_rejected() {
    assert_eq!(parse(["--bogus"]), Err(UnknownArgument("--bogus".into())));
}

/// The matching answer is returned; a stale answer for an older request is
/// skipped.
#[test]
fn decision_matches_by_id() {
    let (tx, rx) = mpsc::channel();
    tx.send((1, true)).expect("send");
    tx.send((2, false)).expect("send");
    tx.send((3, true)).expect("send");
    assert!(await_decision(&rx, 3, Duration::from_secs(1)));
}

/// A silent parent refuses the navigation instead of letting it through.
#[test]
fn missing_decision_refuses() {
    let (tx, rx) = mpsc::channel::<(u64, bool)>();
    assert!(!await_decision(&rx, 1, Duration::from_millis(50)));
    drop(tx);
    assert!(!await_decision(&rx, 1, Duration::from_millis(50)));
}

/// Identical consecutive snapshots are sent once; a change or a reset sends.
#[test]
fn snapshots_are_deduplicated() {
    let mut t = SnapshotTracker::default();
    let url = || Some("https://a.test/".to_owned());
    assert!(t.update(false, false, true, url()).is_some());
    assert!(t.update(false, false, true, url()).is_none());
    assert!(t.update(true, false, true, url()).is_some());
    t.reset();
    assert!(t.update(true, false, true, url()).is_some());
}

/// The usage text names the helper it belongs to (there are two binaries).
#[test]
fn usage_names_the_program() {
    assert!(
        tokenmon_signin::args::usage("tokenmon-signin-webkit40")
            .starts_with("tokenmon-signin-webkit40:")
    );
}
