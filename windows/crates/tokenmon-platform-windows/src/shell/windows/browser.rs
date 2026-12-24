//! Opens a page in the default browser. The URL goes to the shell's `open`
//! verb, which passes it on whole; `explorer.exe` reads an argument with an
//! `=` in it as a folder to show.

use std::io::{Error, ErrorKind};

use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{PCWSTR, w};

use super::wide;
use crate::shell::is_browser_url;

/// Opens `url` in the default browser.
///
/// # Errors
/// `InvalidInput` when `url` fails [`is_browser_url`]; otherwise the code
/// `ShellExecuteW` refused it with.
pub fn open_url(url: &str) -> std::io::Result<()> {
    if !is_browser_url(url) {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            "only https URLs are opened",
        ));
    }
    let target = wide(url);
    // SAFETY: the verb is a static wide string and `target` is a
    // NUL-terminated buffer that outlives the call; the other pointers are
    // null, which the function accepts.
    let code = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(target.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    // Values above 32 mean the shell accepted the request.
    match code.0 as isize {
        33.. => Ok(()),
        refused => Err(Error::other(format!(
            "ShellExecuteW failed with code {refused}"
        ))),
    }
}
