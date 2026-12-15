#![cfg_attr(not(unix), allow(missing_docs))]
#![cfg(unix)]
//! Start-up failures are typed, translated and name the package to install.

mod webauth_fake;

use std::sync::Arc;

use tokenmon_platform::webauth::{WebAuthError, WebAuthHost};
use tokenmon_platform_linux::webauth::SignInHelperError;
use tokenmon_platform_linux::webauth::error::classify_startup_failure;
use tokenmon_signin_protocol::{ErrorCode, HelperMsg, HostMsg};
use webauth_fake::*;

fn message(e: WebAuthError) -> String {
    match e {
        WebAuthError::BrowserUnavailable(m) => m,
        other => panic!("unexpected {other:?}"),
    }
}

/// No helper executable: the error names the packages of every family.
#[test]
fn missing_helper_names_the_packages() {
    let (delegate, _e) = Recorder::new();
    let err = host(Arc::new(MissingLauncher), timeouts())
        .open(config(), delegate)
        .expect_err("no helper");
    let m = message(err);
    for package in [
        "libwebkit2gtk-4.1-0",
        "webkit2gtk4.1",
        "libwebkit2gtk-4.0-37",
        "webkit2gtk3",
    ] {
        assert!(m.contains(package), "{package} missing in {m}");
    }
}

/// The dynamic linker's failure for a missing libwebkit2gtk is recognised.
#[test]
fn missing_webkit_is_classified_and_names_the_packages() {
    let e = classify_startup_failure(
        Some(127),
        "tokenmon-signin: error while loading shared libraries: libwebkit2gtk-4.1.so.0",
    );
    assert_eq!(e, SignInHelperError::WebKitMissing);
    let m = e.user_message();
    for package in [
        "libwebkit2gtk-4.1-0",
        "webkit2gtk4.1",
        "libwebkit2gtk-4.0-37",
        "webkit2gtk3",
    ] {
        assert!(m.contains(package), "{package} missing in {m}");
    }
}

/// Other exits are told apart: no display, or a generic start failure.
#[test]
fn other_startup_failures_are_classified() {
    assert_eq!(
        classify_startup_failure(Some(1), "Gtk-WARNING **: cannot open display: "),
        SignInHelperError::NoDisplay
    );
    assert!(matches!(
        classify_startup_failure(Some(3), "boom"),
        SignInHelperError::StartFailed(_)
    ));
    assert!(matches!(
        classify_startup_failure(None, ""),
        SignInHelperError::StartFailed(_)
    ));
}

/// A helper reporting `no_display` fails the open with the graphical-session
/// message and is killed.
#[test]
fn helper_reported_no_display_fails_open() {
    let (launcher, probe) = FakeLauncher::new(|h| {
        h.expect("open", |m| matches!(m, HostMsg::Open(_)));
        h.tx.send(HelperMsg::Error {
            code: ErrorCode::NoDisplay,
            message: "no display".into(),
        })
        .expect("send");
    });
    let (delegate, _e) = Recorder::new();
    let err = host(launcher, timeouts())
        .open(config(), delegate)
        .expect_err("fails");
    assert!(message(err).contains("X11"));
    assert!(probe.was_killed());
}

/// A helper that exits before `ready` fails the open instead of hanging.
#[test]
fn helper_exiting_before_ready_fails_open() {
    let (launcher, probe) = FakeLauncher::new(|h| {
        h.expect("open", |m| matches!(m, HostMsg::Open(_)));
    });
    let (delegate, _e) = Recorder::new();
    let err = host(launcher, timeouts())
        .open(config(), delegate)
        .expect_err("fails");
    assert!(matches!(err, WebAuthError::BrowserUnavailable(_)));
    assert!(probe.was_killed());
}

/// A start URL outside the provider's hosts never reaches the helper.
#[test]
fn foreign_start_url_is_rejected_before_launch() {
    let (launcher, probe) = FakeLauncher::new(|_h| {});
    let mut c = config();
    c.start_url = "https://evil.example/".into();
    let (delegate, _e) = Recorder::new();
    let err = host(launcher, timeouts())
        .open(c, delegate)
        .expect_err("rejected");
    assert!(matches!(err, WebAuthError::InvalidConfig(_)));
    assert_eq!(*probe.launches.lock().expect("lock"), 0);
}

/// Recognize alternate loader and GTK diagnostics even when the process
/// terminates before sending a typed error.
#[test]
fn alternate_startup_diagnostics() {
    for (code, detail) in [
        (None, "libjavascriptcoregtk-4.1.so"),
        (Some(1), "ERROR WHILE LOADING SHARED LIBRARIES"),
        (Some(127), ""),
    ] {
        assert_eq!(
            classify_startup_failure(code, detail),
            SignInHelperError::WebKitMissing
        );
    }
    for detail in ["Failed to open display :0", "Failed to initialize GTK"] {
        assert_eq!(
            classify_startup_failure(Some(1), detail),
            SignInHelperError::NoDisplay
        );
    }
}
