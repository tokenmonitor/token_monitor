#![cfg_attr(not(unix), allow(missing_docs))]
#![cfg(unix)]
//! The helper dies mid-session.

mod webauth_fake;

use tokenmon_platform::webauth::WebAuthHost;
use webauth_fake::*;

/// A helper that exits after `ready` ends the session: the delegate sees the
/// window close, no session is adopted and nothing is left running.
#[test]
fn helper_crash_closes_the_window() {
    let (launcher, probe) = FakeLauncher::new(|h| {
        h.handshake();
        // The script returns: its channel ends drop, like a crashed process.
    });
    let (delegate, events) = Recorder::new();
    let host = host(launcher, timeouts());
    host.open(config(), delegate).expect("opens");
    assert_eq!(events_until_closed(&events), ["closed"]);
    assert!(probe.was_killed());
    // The slot is free again: the provider can sign in anew.
    for _ in 0..100 {
        if !host.is_open("claude") {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    panic!("session never released");
}
