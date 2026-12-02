//! The Keychain explainer: shown until the user opts out, and in plain words.
#![allow(missing_docs, clippy::unwrap_used)]

use tokenmon_macos::keychain_notice::{
    HIDE_MARKER, hide_from_now_on, notice, should_show, show_again,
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
