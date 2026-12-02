//! The Keychain explainer: shown until the user opts out, and in plain words.
#![allow(missing_docs, clippy::unwrap_used)]

use tokenmon_macos::keychain_notice::{
    HIDE_MARKER, access_known, build_id, hide_from_now_on, notice, remember_access, should_show,
    show_again,
};

#[test]
fn test_shows_until_the_user_opts_out() {
    let dir = tempfile::tempdir().unwrap();
    assert!(should_show(dir.path()));
    hide_from_now_on(dir.path()).unwrap();
    assert!(dir.path().join(HIDE_MARKER).exists());
    assert!(!should_show(dir.path()));
    // Opting out twice is fine.
    hide_from_now_on(dir.path()).unwrap();
}

#[test]
fn test_show_again_brings_it_back_and_tolerates_no_marker() {
    let dir = tempfile::tempdir().unwrap();
    show_again(dir.path()).unwrap();
    hide_from_now_on(dir.path()).unwrap();
    show_again(dir.path()).unwrap();
    assert!(should_show(dir.path()));
}

#[test]
fn test_the_wording_says_why_in_plain_english() {
    let n = notice();
    assert_eq!(n.title, "Why is TokenMon about to ask for your password?");
    assert!(n.body.contains("Keychain"));
    assert!(n.body.contains("Your logins stay on this Mac."));
    assert!(n.body.contains("Always Allow"));
    assert_eq!(n.checkbox, "Don't show this again");
    assert_eq!(n.button, "Continue");
}

#[test]
fn test_access_is_remembered_per_build() {
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join("TokenMon");
    std::fs::write(&exe, b"one").unwrap();
    let first = build_id(&exe, "1.0.0");
    assert!(!access_known(dir.path(), &first));
    remember_access(dir.path(), &first).unwrap();
    assert!(access_known(dir.path(), &first));
    // A new version, or a rebuilt executable, is a new build: macOS may ask again.
    assert!(!access_known(dir.path(), &build_id(&exe, "1.0.1")));
    std::fs::write(&exe, b"a longer rebuilt binary").unwrap();
    assert!(!access_known(dir.path(), &build_id(&exe, "1.0.0")));
}
