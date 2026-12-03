#![cfg_attr(not(unix), allow(missing_docs))]
#![cfg(unix)]
//! Timeouts: a helper that never starts, and a window left open too long.

mod webauth_fake;

use std::time::Duration;

use tokenmon_platform::webauth::{WebAuthError, WebAuthHost};
use tokenmon_signin_protocol::HostMsg;
use webauth_fake::*;

/// A helper that never answers `open` fails the open with a translated error
/// and is killed.
#[test]
fn silent_helper_fails_startup_and_is_killed() {
    let (launcher, probe) = FakeLauncher::new(|h| {
        h.expect("open", |m| matches!(m, HostMsg::Open(_)));
        std::thread::sleep(Duration::from_secs(1)); // never ready
    });
    let (delegate, _events) = Recorder::new();
    let mut t = timeouts();
    t.startup = Duration::from_millis(200);
    let host = host(launcher, t);
    let err = host.open(config(), delegate).expect_err("times out");
    assert!(matches!(err, WebAuthError::BrowserUnavailable(_)));
    assert!(probe.was_killed());
}

/// A window left open past its lifetime is closed like a cancel.
#[test]
fn lifetime_expiry_closes_the_window() {
    let (launcher, probe) = FakeLauncher::new(|h| {
        h.handshake();
        h.expect("close", |m| matches!(m, HostMsg::Close));
    });
    let (delegate, events) = Recorder::new();
    let mut t = timeouts();
    t.lifetime = Duration::from_millis(200);
    let host = host(launcher, t);
    host.open(config(), delegate).expect("opens");
    assert_eq!(events_until_closed(&events), ["closed"]);
    assert!(probe.was_killed());
}
