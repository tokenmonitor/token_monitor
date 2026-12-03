//! The real process link, against shell scripts standing in for the helper.
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use tokenmon_platform::webauth::{WebAuthError, WebAuthHost};
use tokenmon_platform_linux::webauth::{HostOptions, LinuxWebAuthHost, ProcessLauncher};

mod webauth_fake;
use webauth_fake::*;

fn script(dir: &Path, body: &str) -> std::path::PathBuf {
    let p = dir.join("tokenmon-signin");
    std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).expect("write");
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    p
}

fn real_host(helper: std::path::PathBuf) -> LinuxWebAuthHost {
    LinuxWebAuthHost::with_launcher(
        std::sync::Arc::new(ProcessLauncher {
            helper: Some(helper),
        }),
        HostOptions {
            timeouts: timeouts(),
        },
    )
}

/// A helper that dies like a missing libwebkit2gtk (exit 127, linker message)
/// yields the WebKitGTK install hint.
#[test]
fn missing_webkit_library_gives_the_install_hint() {
    let dir = tempfile::tempdir().expect("tmp");
    let helper = script(
        dir.path(),
        "echo 'error while loading shared libraries: libwebkit2gtk-4.1.so.0' >&2; exit 127",
    );
    let (delegate, _e) = Recorder::new();
    let err = real_host(helper)
        .open(config(), delegate)
        .expect_err("fails");
    let WebAuthError::BrowserUnavailable(m) = err else {
        panic!("{err:?}")
    };
    assert!(
        m.contains("libwebkit2gtk-4.1-0") && m.contains("webkit2gtk4.1"),
        "{m}"
    );
}

/// A helper path that does not exist is the helper-missing error.
#[test]
fn absent_helper_binary_is_reported() {
    let (delegate, _e) = Recorder::new();
    let err = real_host("/definitely/not/here/tokenmon-signin".into())
        .open(config(), delegate)
        .expect_err("fails");
    assert!(matches!(err, WebAuthError::BrowserUnavailable(_)));
}

/// Over real pipes: `ready`, then the helper exits; the session ends, the
/// garbage line in between is ignored, and the child is reaped.
#[test]
fn real_pipes_round_trip_and_crash_is_handled() {
    let dir = tempfile::tempdir().expect("tmp");
    let helper = script(
        dir.path(),
        "read -r _open; echo 'not json'; echo '{\"type\":\"ready\"}'; sleep 0.2",
    );
    let (delegate, events) = Recorder::new();
    real_host(helper).open(config(), delegate).expect("opens");
    assert_eq!(events_until_closed(&events), ["closed"]);
}
