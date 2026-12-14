#![cfg_attr(not(unix), allow(missing_docs))]
#![cfg(unix)]
//! The 4.1 helper is tried first; the 4.0 helper takes over only when
//! WebKitGTK 4.1 is missing.

mod webauth_fake;

use std::sync::Arc;

use tokenmon_platform::webauth::{WebAuthError, WebAuthHost};
use tokenmon_signin_protocol::{ErrorCode, HelperMsg, HostMsg};
use webauth_fake::*;

fn script(f: impl FnOnce(HelperEnd) + Send + 'static) -> Script {
    Box::new(f)
}

/// A helper that reports `ready` after `open`.
fn ready() -> Script {
    script(|h| h.handshake())
}

/// A helper whose link closes after `open`, as when the loader fails.
fn crashes() -> Script {
    script(|h| {
        h.expect("open", |m| matches!(m, HostMsg::Open(_)));
    })
}

/// With a working 4.1 helper the 4.0 helper is never started.
#[test]
fn first_helper_is_used_when_it_starts() {
    let (launcher, probe) = SequenceLauncher::new(vec![ready(), ready()]);
    let (delegate, _e) = Recorder::new();
    host(launcher, timeouts())
        .open(config(), delegate)
        .expect("opens");
    assert_eq!(*probe.launches.lock().expect("lock"), 1);
}

/// A 4.1 helper that dies at start-up (the default fake link reports a plain
/// exit, which is not "WebKitGTK missing") does not trigger the fallback.
#[test]
fn a_plain_start_failure_does_not_fall_back() {
    let (launcher, probe) = SequenceLauncher::new(vec![crashes(), ready()]);
    let (delegate, _e) = Recorder::new();
    let err = host(launcher, timeouts())
        .open(config(), delegate)
        .expect_err("fails");
    assert!(matches!(err, WebAuthError::BrowserUnavailable(_)));
    assert_eq!(*probe.launches.lock().expect("lock"), 1);
}

/// A helper that reports no display is not replaced by the other helper
/// (the display, not WebKitGTK, is the problem).
#[test]
fn no_display_does_not_fall_back() {
    let (launcher, probe) = SequenceLauncher::new(vec![
        script(|h| {
            h.expect("open", |m| matches!(m, HostMsg::Open(_)));
            h.tx.send(HelperMsg::Error {
                code: ErrorCode::NoDisplay,
                message: "no display".into(),
            })
            .expect("send");
        }),
        ready(),
    ]);
    let (delegate, _e) = Recorder::new();
    let err = host(launcher, timeouts())
        .open(config(), delegate)
        .expect_err("fails");
    assert!(matches!(err, WebAuthError::BrowserUnavailable(_)));
    assert_eq!(*probe.launches.lock().expect("lock"), 1);
}

/// A helper that reports a missing WebKitGTK library is replaced by the next
/// helper, and the window opens with it.
#[test]
fn missing_webkit_falls_back_to_the_next_helper() {
    let (launcher, probe) = SequenceLauncher::new(vec![
        script(|h| {
            h.expect("open", |m| matches!(m, HostMsg::Open(_)));
            h.tx.send(HelperMsg::Error {
                code: ErrorCode::WebView,
                message: "error while loading shared libraries: libwebkit2gtk-4.1.so.0".into(),
            })
            .expect("send");
        }),
        // Stays up until the host closes it: a helper that returned right
        // after `ready` would drop its link, and the host could see it exit
        // before `is_open` is checked (flaked on CI).
        script(|h| {
            h.handshake();
            h.expect("close", |m| matches!(m, HostMsg::Close));
            h.tx.send(HelperMsg::Closed).expect("send");
        }),
    ]);
    let (delegate, events) = Recorder::new();
    let host = host(launcher, timeouts());
    host.open(config(), delegate).expect("the fallback opens");
    assert_eq!(*probe.launches.lock().expect("lock"), 2);
    assert!(host.is_open("claude"));
    host.sign_out("claude");
    wait_for(&events, "closed");
}

/// When both helpers lack WebKitGTK the error names the packages of every
/// family, and both helpers were tried and killed.
#[test]
fn both_failing_names_every_package() {
    let missing = || {
        script(|h| {
            h.expect("open", |m| matches!(m, HostMsg::Open(_)));
            h.tx.send(HelperMsg::Error {
                code: ErrorCode::WebView,
                message: "error while loading shared libraries: libwebkit2gtk".into(),
            })
            .expect("send");
        })
    };
    let (launcher, probe) = SequenceLauncher::new(vec![missing(), missing()]);
    let (delegate, _e) = Recorder::new();
    let err = host(Arc::clone(&launcher) as Arc<_>, timeouts())
        .open(config(), delegate)
        .expect_err("fails");
    let WebAuthError::BrowserUnavailable(m) = err else {
        panic!("unexpected {err:?}")
    };
    for package in [
        "webkit2gtk3",
        "libwebkit2gtk-4.0-37",
        "libwebkit2gtk-4.1-0",
        "webkit2gtk4.1",
    ] {
        assert!(m.contains(package), "{package} missing in {m}");
    }
    assert_eq!(*probe.launches.lock().expect("lock"), 2);
    assert!(probe.was_killed());
}
