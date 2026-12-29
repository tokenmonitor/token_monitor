#![cfg_attr(not(unix), allow(missing_docs))]
#![cfg(unix)]
//! Navigation policy answers and enforcement.

mod webauth_fake;

use tokenmon_platform::webauth::WebAuthHost;
use tokenmon_signin_protocol::{Button, HelperMsg, HostMsg, LoadStage, View};
use webauth_fake::*;

fn decision(h: &HelperEnd, id: u64, url: &str, main_frame: bool) -> bool {
    h.tx.send(HelperMsg::NavRequest {
        id,
        url: url.into(),
        main_frame,
    })
    .expect("send");
    match h.expect(
        "decision",
        |m| matches!(m, HostMsg::NavDecision { id: i, .. } if *i == id),
    ) {
        HostMsg::NavDecision { allow, .. } => allow,
        _ => unreachable!(),
    }
}

/// The window's own page obeys the host allowlist, but an embedded frame (a
/// captcha) only has to be https; plain http is refused everywhere.
#[test]
fn main_frame_is_gated_and_subframes_only_need_https() {
    let (launcher, _probe) = FakeLauncher::new(|h| {
        h.handshake();
        assert!(decision(&h, 1, "https://claude.ai/login", true));
        assert!(decision(&h, 2, "https://auth.claude.ai/x", true));
        assert!(!decision(&h, 3, "https://evil.example/", true));
        assert!(decision(&h, 4, "https://newassets.hcaptcha.com/c", false));
        assert!(!decision(&h, 5, "http://newassets.hcaptcha.com/c", false));
        assert!(!decision(&h, 6, "file:///etc/passwd", true));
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
    wait_for(&events, "closed");
}

/// A page that committed on a refused host is blanked, never reaches the
/// sign-in machine as a finished navigation, and is named in the window.
#[test]
fn page_on_a_refused_host_is_blanked() {
    let (launcher, probe) = FakeLauncher::new(|h| {
        h.handshake();
        h.tx.send(HelperMsg::Navigated {
            view: View::Main,
            url: "https://evil.example/".into(),
            stage: LoadStage::Committed,
        })
        .expect("send");
        h.expect("blank", |m| matches!(m, HostMsg::Blank));
        h.expect("status naming the host", |m| {
            format!("{m:?}").contains("evil.example")
        });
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
    wait_for(&events, "closed");
    assert!(probe.sent().contains(&HostMsg::Blank));
}
