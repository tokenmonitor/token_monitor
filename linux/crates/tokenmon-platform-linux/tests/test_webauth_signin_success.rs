#![cfg_attr(not(unix), allow(missing_docs))]
#![cfg(unix)]
//! Whole sign-in through a fake helper: gate, capture of HttpOnly cookies,
//! e-mail hand-over, confirmation and clean shutdown.

mod webauth_fake;

use tokenmon_platform::webauth::WebAuthHost;
use tokenmon_signin_protocol::{HelperMsg, HostMsg, LoadStage, View};
use webauth_fake::*;

/// Auth host, then return page, captures the cookie allowlist (HttpOnly
/// session cookie included, unrelated cookies dropped), completes, closes the
/// window and kills the helper.
#[test]
fn signs_in_captures_httponly_cookies_and_cleans_up() {
    let (launcher, probe) = FakeLauncher::new(|h| {
        h.handshake();
        let nav = |url: &str| HelperMsg::Navigated {
            view: View::Main,
            url: url.into(),
            stage: LoadStage::Finished,
        };
        h.tx.send(nav("https://auth.claude.ai/login"))
            .expect("send");
        h.tx.send(nav("https://claude.ai/new")).expect("send");
        h.expect("read_cookies", |m| matches!(m, HostMsg::ReadCookies));
        h.tx.send(HelperMsg::Cookies {
            items: vec![
                cookie("sessionkey", "sk-secret", true),
                cookie("lastactiveorg", "org-1", false),
                cookie("tracking", "x", false),
            ],
        })
        .expect("send");
        h.expect("close", |m| matches!(m, HostMsg::Close));
        h.tx.send(HelperMsg::Closed).expect("send");
    });
    let (delegate, events) = Recorder::new();
    let host = host(launcher, timeouts());
    host.open(config(), delegate).expect("opens");

    let seen = events_until_closed(&events);
    assert_eq!(
        seen,
        [
            "returned https://claude.ai/new",
            "adopt sessionkey:httponly,lastactiveorg:plain",
            "complete",
            "closed"
        ]
    );
    assert!(probe.was_killed(), "the helper must not outlive the window");
    assert!(
        probe
            .sent()
            .iter()
            .any(|m| matches!(m, HostMsg::View(v) if v.primary_title == "Finish Sign-In")),
        "the chrome got its view model"
    );
}
