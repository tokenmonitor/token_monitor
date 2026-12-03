#![cfg_attr(not(unix), allow(missing_docs))]
#![cfg(unix)]
#![allow(missing_docs)]

use std::sync::{Arc, Mutex};

use tokenmon_core::update::UrlOpener;
use tokenmon_linux::services::{HttpsOpener, NoDesktopVerb};
use tokenmon_platform::shell::ShellVerbService;

/// Only https URLs reach the launcher.
#[test]
fn test_opener_passes_only_https() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&seen);
    let opener = HttpsOpener::new(Arc::new(move |u: &str| {
        sink.lock().expect("lock").push(u.to_owned());
    }));
    opener.open("https://github.com/tokenmonitor/token_monitor/releases");
    opener.open("http://example.com");
    opener.open("file:///etc/passwd");
    opener.open("javascript:alert(1)");
    assert_eq!(
        *seen.lock().expect("lock"),
        vec!["https://github.com/tokenmonitor/token_monitor/releases".to_owned()]
    );
}

/// The desktop verb is never installed and cannot be turned on.
#[test]
fn test_desktop_verb_is_unavailable() {
    let verb = NoDesktopVerb;
    assert!(!verb.is_installed().expect("state"));
    assert!(verb.install().is_err());
    assert!(verb.uninstall().is_ok());
}
