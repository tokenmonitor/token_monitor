#![cfg_attr(not(unix), allow(missing_docs))]
#![cfg(unix)]
//! One window per provider; sign-out closes it.

mod webauth_fake;

use tokenmon_platform::webauth::WebAuthHost;
use tokenmon_signin_protocol::HostMsg;
use webauth_fake::*;

/// A second open for the same provider raises the window instead of starting
/// another helper; sign-out then closes it.
#[test]
fn second_open_focuses_and_sign_out_closes() {
    let (launcher, probe) = FakeLauncher::new(|h| {
        h.handshake();
        h.expect("focus", |m| matches!(m, HostMsg::Focus));
        h.expect("close", |m| matches!(m, HostMsg::Close));
        h.tx.send(tokenmon_signin_protocol::HelperMsg::Closed)
            .expect("send");
    });
    let (delegate, events) = Recorder::new();
    let host = host(launcher, timeouts());
    host.open(config(), delegate.clone()).expect("opens");
    host.open(config(), delegate).expect("focuses");
    assert_eq!(*probe.launches.lock().expect("lock"), 1);
    assert!(host.is_open("claude"));
    host.sign_out("claude");
    wait_for(&events, "closed");
}
