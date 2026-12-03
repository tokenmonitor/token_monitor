//! Message dialogs. Linux has no message-box API, so a dialog is this same
//! executable started with `--dialog ...`: it shows a small Slint window and
//! exits with 0 for the primary button, 1 for anything else. The parent
//! waits (like a modal box) or, for a notice, does not.

use std::process::Command;

use tokenmon_core::tr;
use tokenmon_ui::dialog::DialogSpec;

/// The flag that turns the executable into a dialog.
pub const DIALOG_FLAG: &str = "--dialog";

/// The dialog's command-line arguments (after the program name).
///
/// ```
/// use tokenmon_linux::dialog::{dialog_args, parse_dialog_args};
/// use tokenmon_ui::dialog::DialogSpec;
/// let spec = DialogSpec {
///     heading: "TokenMon".into(),
///     message: "Quit?\nReally?".into(),
///     primary: "Yes".into(),
///     secondary: "Cancel".into(),
///     dark: true,
/// };
/// assert_eq!(parse_dialog_args(&dialog_args(&spec)), Some(spec));
/// ```
#[must_use]
pub fn dialog_args(spec: &DialogSpec) -> Vec<String> {
    let mut args = vec![
        DIALOG_FLAG.to_owned(),
        "--heading".to_owned(),
        spec.heading.clone(),
        "--message".to_owned(),
        spec.message.clone(),
        "--primary".to_owned(),
        spec.primary.clone(),
    ];
    if !spec.secondary.is_empty() {
        args.extend(["--secondary".to_owned(), spec.secondary.clone()]);
    }
    if spec.dark {
        args.push("--dark".to_owned());
    }
    args
}

/// The dialog described by `args` (the whole argument list, program name
/// excluded or not), or `None` when `--dialog` is absent or a value is
/// missing.
///
/// ```
/// use tokenmon_linux::dialog::parse_dialog_args;
/// assert!(parse_dialog_args(&["tokenmon".into(), "--show".into()]).is_none());
/// ```
#[must_use]
pub fn parse_dialog_args(args: &[String]) -> Option<DialogSpec> {
    let start = args.iter().position(|a| a == DIALOG_FLAG)?;
    let mut spec = DialogSpec {
        heading: String::new(),
        message: String::new(),
        primary: String::new(),
        secondary: String::new(),
        dark: false,
    };
    let mut rest = args[start + 1..].iter();
    while let Some(flag) = rest.next() {
        match flag.as_str() {
            "--heading" => spec.heading.clone_from(rest.next()?),
            "--message" => spec.message.clone_from(rest.next()?),
            "--primary" => spec.primary.clone_from(rest.next()?),
            "--secondary" => spec.secondary.clone_from(rest.next()?),
            "--dark" => spec.dark = true,
            _ => {}
        }
    }
    (!spec.primary.is_empty()).then_some(spec)
}

/// Runs a dialog in this process (the `--dialog` mode) and returns the exit
/// code: 0 for the primary button, 1 for anything else, 2 when no window
/// could be shown.
pub fn run_dialog_mode(spec: &DialogSpec) -> u8 {
    match tokenmon_ui::dialog::run(spec) {
        Ok(true) => 0,
        Ok(false) => 1,
        Err(e) => {
            eprintln!("tokenmon: cannot show a dialog: {e}");
            2
        }
    }
}

fn dialog_command(spec: &DialogSpec) -> Option<Command> {
    let exe = std::env::current_exe().ok()?;
    let mut command = Command::new(exe);
    command.args(dialog_args(spec));
    Some(command)
}

/// Asks `question` with Yes and Cancel and waits for the answer. When no
/// dialog can be shown the answer is Yes: the user already pressed Quit or
/// Sign Out, and a broken dialog must not trap them.
#[must_use]
pub fn confirm(question: &str) -> bool {
    let spec = DialogSpec {
        heading: "TokenMon".to_owned(),
        message: question.to_owned(),
        primary: tokenmon_core::confirm::yes(),
        secondary: tokenmon_core::confirm::cancel(),
        dark: false,
    };
    let Some(mut command) = dialog_command(&spec) else {
        return true;
    };
    match command.status() {
        // Exit 1 is Cancel (or the window closed); anything else, including a
        // crash, is treated as Yes so a broken dialog cannot trap the user.
        Ok(status) => status.code() != Some(1),
        Err(e) => {
            tracing::warn!(error = %e, "confirm dialog could not start");
            true
        }
    }
}

/// Shows an error with an OK button and waits for it.
pub fn error(title: &str, text: &str) {
    let spec = DialogSpec {
        heading: title.to_owned(),
        message: text.to_owned(),
        primary: tr!("OK"),
        secondary: String::new(),
        dark: false,
    };
    if let Some(mut command) = dialog_command(&spec) {
        let _ = command.status();
    }
}

/// The notice shown once when the desktop has no tray, naming the package
/// that adds one when there is such a package.
#[must_use]
pub fn no_tray_message(package: Option<&str>) -> String {
    match package {
        Some(p) => tr!(
            "This desktop is not showing tray icons, so TokenMon opened its window instead. To get the tray icon, install the GNOME Shell extension AppIndicator and KStatusNotifierItem Support ({}), enable it and log in again.",
            p
        ),
        None => tr!(
            "This desktop is not showing tray icons, so TokenMon opened its window instead. Add a system tray or notification area to your panel to get the TokenMon icon."
        ),
    }
}

/// Tells the user, without waiting, that there is no tray.
pub fn notify_no_tray(package: Option<&str>) {
    let spec = DialogSpec {
        heading: "TokenMon".to_owned(),
        message: no_tray_message(package),
        primary: tr!("OK"),
        secondary: String::new(),
        dark: false,
    };
    if let Some(mut command) = dialog_command(&spec) {
        let _ = command.spawn();
    }
}
