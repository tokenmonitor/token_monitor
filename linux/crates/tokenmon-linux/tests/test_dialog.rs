#![cfg_attr(not(unix), allow(missing_docs))]
#![cfg(unix)]
#![allow(missing_docs)]

use tokenmon_linux::dialog::{dialog_args, no_tray_message, parse_dialog_args};
use tokenmon_ui::dialog::DialogSpec;

fn spec(secondary: &str, dark: bool) -> DialogSpec {
    DialogSpec {
        heading: "TokenMon".into(),
        message: "Line one\nLine \"two\" --dark".into(),
        primary: "Yes".into(),
        secondary: secondary.into(),
        dark,
    }
}

/// Every field survives the argv round trip, including newlines, quotes and
/// text that looks like a flag.
#[test]
fn test_dialog_arguments_round_trip() {
    for s in [spec("Cancel", true), spec("", false), spec("Cancel", false)] {
        assert_eq!(parse_dialog_args(&dialog_args(&s)), Some(s));
    }
}

/// A launch without `--dialog`, or without a primary button, is not a dialog.
#[test]
fn test_non_dialog_launches_are_ignored() {
    let args = |l: &[&str]| l.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
    assert!(parse_dialog_args(&args(&["tokenmon", "--show"])).is_none());
    assert!(parse_dialog_args(&args(&["tokenmon", "--dialog", "--message", "x"])).is_none());
    assert!(
        parse_dialog_args(&args(&["tokenmon", "--dialog", "--primary"])).is_none(),
        "a flag with no value"
    );
}

/// The no-tray notice names the GNOME extension package when there is one.
#[test]
fn test_no_tray_message_names_the_package() {
    let with = no_tray_message(Some("gnome-shell-extension-appindicator"));
    assert!(with.contains("gnome-shell-extension-appindicator"));
    let without = no_tray_message(None);
    assert!(!without.contains("{}"));
    assert_ne!(with, without);
}
