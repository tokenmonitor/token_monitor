#![cfg_attr(not(unix), allow(missing_docs))]
#![cfg(unix)]
//! Cancel from the window.

mod webauth_fake;

use tokenmon_platform::webauth::WebAuthHost;
use tokenmon_signin_protocol::{Button, HelperMsg, HostMsg};
use webauth_fake::*;

/// Cancel closes the window, tells the helper to close, kills it and never
/// adopts a session.
#[test]
fn cancel_closes_without_adopting() {
    let (launcher, probe) = FakeLauncher::new(|h| {
        h.handshake();
        h.tx.send(HelperMsg::Click {
            button: Button::Cancel,
        })
        .expect("send");
        h.expect("close", |m| matches!(m, HostMsg::Close));
        h.tx.send(HelperMsg::Closed).expect("send");
    });
    let (delegate, events) = Recorder::new();
    let host = host(launcher, timeouts());
    host.open(config(), delegate).expect("opens");
    assert_eq!(events_until_closed(&events), ["closed"]);
    assert!(probe.was_killed());
}
