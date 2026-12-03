//! Wire protocol between TokenMon and `tokenmon-signin`, the helper process
//! that hosts the WebKitGTK sign-in window on Linux.
//!
//! WebKitGTK needs its own GTK main loop, which cannot share a thread with the
//! app's Slint/winit loop, so the browser runs in a child process. The two talk
//! JSON lines over the child's stdin/stdout: one JSON object per line, UTF-8,
//! at most [`MAX_LINE_BYTES`] long.
//!
//! The helper is a dumb browser: it draws the window chrome, reports what
//! happens ([`HelperMsg`]) and does what it is told ([`HostMsg`]). Every
//! decision (navigation allowlist, return-page detection, capture rules)
//! stays in the app, in the portable sign-in state machine.
//!
//! Cookie values are credentials: [`CookieItem`] redacts them in `Debug` and
//! wipes them on drop, and nothing in this crate logs message contents.

use std::fmt;
use std::io::{self, BufRead, Read};

use serde::{Deserialize, Serialize};
use zeroize::Zeroize;

/// File name of the helper executable built for WebKitGTK 4.1 (libsoup 3):
/// Ubuntu 24.04 and newer, Debian 13, Fedora, RHEL 10.
pub const HELPER_BINARY: &str = "tokenmon-signin";

/// File name of the helper executable built for WebKitGTK 4.0 (libsoup 2):
/// RHEL, Rocky and Alma 8 and 9, Ubuntu 20.04 and 22.04, Debian 11 and 12.
/// Used when the 4.1 helper cannot start.
pub const HELPER_BINARY_WEBKIT40: &str = "tokenmon-signin-webkit40";

/// Environment variable that overrides where the app looks for the helper.
pub const HELPER_ENV: &str = "TOKENMON_SIGNIN_HELPER";

/// Longest accepted line. A cookie jar of a signed-in provider is a few KiB;
/// 4 MiB leaves ample room while bounding what a misbehaving peer can buffer.
pub const MAX_LINE_BYTES: usize = 4 * 1024 * 1024;

/// Static, already translated button labels (the helper has no catalog).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Labels {
    /// Back button tooltip when idle (the live tooltip arrives in [`ViewState`]).
    pub back: String,
    /// Forward button tooltip.
    pub forward: String,
    /// Reload button tooltip.
    pub reload: String,
    /// Stop button tooltip (the Reload button while loading).
    pub stop: String,
    /// Cancel button caption.
    pub cancel: String,
    /// Close-popup button caption.
    pub close_popup: String,
}

/// Parameters of the first message, [`HostMsg::Open`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenParams {
    /// First URL to load (https).
    pub url: String,
    /// Window title.
    pub title: String,
    /// Initial window width in pixels.
    pub width: u32,
    /// Initial window height in pixels.
    pub height: u32,
    /// User-agent override, when the provider needs one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_agent: Option<String>,
    /// Button labels.
    pub labels: Labels,
}

/// What the chrome shows; mirrors the app's sign-in view model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[allow(clippy::struct_excessive_bools)] // one flag per control state
pub struct ViewState {
    /// Header title.
    pub title: String,
    /// Header status line.
    pub status_text: String,
    /// Show the "signed in" check mark.
    pub show_check: bool,
    /// Back button enabled.
    pub back_enabled: bool,
    /// Back button tooltip.
    pub back_tooltip: String,
    /// Forward button enabled.
    pub forward_enabled: bool,
    /// Reload button acts as Stop.
    pub is_loading: bool,
    /// Short address label (host and path).
    pub address: String,
    /// Full URL (address tooltip).
    pub full_url: String,
    /// "Close popup" button visible.
    pub show_close_popup: bool,
    /// Footer spinner visible.
    pub finishing_spinner: bool,
    /// Primary button caption ("Finish Sign-In", "Try Again", ...).
    pub primary_title: String,
    /// Primary button enabled.
    pub primary_enabled: bool,
}

/// Parent to helper.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum HostMsg {
    /// Create the window and start loading. Must be the first message.
    Open(OpenParams),
    /// Re-render the chrome.
    View(ViewState),
    /// Answer to [`HelperMsg::NavRequest`] with the same `id`.
    NavDecision {
        /// Request id.
        id: u64,
        /// Whether the navigation may proceed.
        allow: bool,
    },
    /// Navigate the active view back.
    Back,
    /// Close the top popup.
    ClosePopup,
    /// Replace the active view's page with `about:blank` (a main-frame page
    /// that committed on a host the allowlist refuses).
    Blank,
    /// Read the whole cookie jar and answer with [`HelperMsg::Cookies`].
    ReadCookies,
    /// Raise the window.
    Focus,
    /// Close the window and exit.
    Close,
}

/// Which web view an event belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum View {
    /// The window's own page.
    Main,
    /// An OAuth popup.
    Popup,
}

/// How far a page load got.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoadStage {
    /// The response started to arrive (the URL is final after redirects).
    Committed,
    /// The page finished loading.
    Finished,
}

/// A button of the chrome that the parent decides about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Button {
    /// Back.
    Back,
    /// Close popup.
    ClosePopup,
    /// Finish Sign-In / Try Again.
    Finish,
    /// Cancel (also Escape and the window's close button).
    Cancel,
}

/// Machine-readable failure kinds of [`HelperMsg::Error`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// GTK could not open a display (no X11 or Wayland session).
    NoDisplay,
    /// The web view could not be created.
    WebView,
    /// Anything else.
    Other,
}

/// One cookie, `HttpOnly` ones included. The value is a secret.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct CookieItem {
    /// Name.
    pub name: String,
    /// Value (secret; wiped on drop).
    pub value: String,
    /// Domain as the engine reports it.
    pub domain: String,
    /// Path.
    pub path: String,
    /// `Secure` flag.
    pub secure: bool,
    /// `HttpOnly` flag.
    pub http_only: bool,
    /// Expiry as Unix seconds; absent for a session cookie.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_unix: Option<f64>,
}

impl fmt::Debug for CookieItem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CookieItem")
            .field("name", &self.name)
            .field("domain", &self.domain)
            .field("value", &"<redacted>")
            .finish_non_exhaustive()
    }
}

impl Drop for CookieItem {
    fn drop(&mut self) {
        self.value.zeroize();
    }
}

/// Helper to parent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum HelperMsg {
    /// The window is on screen; the parent may now send views.
    Ready,
    /// The engine asks whether a navigation may proceed; the helper blocks
    /// (up to a short timeout, then denies) until [`HostMsg::NavDecision`].
    NavRequest {
        /// Request id.
        id: u64,
        /// Target URL.
        url: String,
        /// Whether the navigation is for the view's own page. `false` for an
        /// embedded frame (captcha, bot check).
        main_frame: bool,
    },
    /// A page load progressed.
    Navigated {
        /// Which view.
        view: View,
        /// The URL of the page.
        url: String,
        /// Progress.
        stage: LoadStage,
    },
    /// State of the active view (the top popup when one is open).
    Snapshot {
        /// History has a previous entry.
        can_go_back: bool,
        /// History has a next entry.
        can_go_forward: bool,
        /// A load is in flight.
        loading: bool,
        /// Current URL.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        url: Option<String>,
    },
    /// A popup view was created.
    PopupOpened,
    /// A popup view went away.
    PopupClosed,
    /// The user pressed a chrome button.
    Click {
        /// Which one.
        button: Button,
    },
    /// Answer to [`HostMsg::ReadCookies`].
    Cookies {
        /// Every cookie of the (ephemeral) session.
        items: Vec<CookieItem>,
    },
    /// The window is gone; the helper exits right after.
    Closed,
    /// The helper could not start or lost its browser.
    Error {
        /// Kind.
        code: ErrorCode,
        /// Diagnostic text for logs (never shown, never holds secrets).
        message: String,
    },
}

/// Why a line could not be read or understood.
#[derive(Debug, PartialEq, Eq)]
pub enum CodecError {
    /// The line exceeded [`MAX_LINE_BYTES`].
    TooLong,
    /// The line is not UTF-8.
    NotUtf8,
    /// The line is not a known message. Carries only the position, never the
    /// text, because serde's own messages can quote cookie values.
    Malformed {
        /// 1-based line of the failure inside the JSON text.
        line: usize,
        /// 1-based column of the failure.
        column: usize,
    },
}

impl fmt::Display for CodecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLong => write!(f, "protocol line too long"),
            Self::NotUtf8 => write!(f, "protocol line is not UTF-8"),
            Self::Malformed { line, column } => {
                write!(f, "malformed protocol line at {line}:{column}")
            }
        }
    }
}

impl std::error::Error for CodecError {}

/// Serializes a message as one line without the trailing newline.
///
/// # Panics
///
/// Never in practice: the message types only hold strings, numbers and bools.
pub fn encode<T: Serialize>(msg: &T) -> String {
    serde_json::to_string(msg).expect("protocol messages always serialize")
}

/// Parses one line (without its newline).
pub fn decode<T: for<'de> Deserialize<'de>>(line: &str) -> Result<T, CodecError> {
    serde_json::from_str(line).map_err(|e| CodecError::Malformed {
        line: e.line(),
        column: e.column(),
    })
}

/// What [`read_line`] found.
#[derive(Debug, PartialEq, Eq)]
pub enum Line {
    /// A complete line (newline and any `\r` removed).
    Text(String),
    /// The stream ended.
    Eof,
}

/// Reads one newline-terminated line of at most [`MAX_LINE_BYTES`].
///
/// A line can carry cookies: wipe the returned `String` (`zeroize::Zeroize`)
/// once it is parsed. Rejected lines are wiped here.
pub fn read_line<R: BufRead>(reader: &mut R) -> io::Result<Result<Line, CodecError>> {
    let mut buf = Vec::new();
    let n = reader
        .by_ref()
        .take(MAX_LINE_BYTES as u64 + 1)
        .read_until(b'\n', &mut buf)?;
    if n == 0 {
        return Ok(Ok(Line::Eof));
    }
    if buf.last() == Some(&b'\n') {
        buf.pop();
        if buf.last() == Some(&b'\r') {
            buf.pop();
        }
    } else if buf.len() > MAX_LINE_BYTES {
        buf.zeroize();
        // Drop the rest of the oversized line so the next read is in sync.
        let mut sink = Vec::new();
        reader.read_until(b'\n', &mut sink)?;
        sink.zeroize();
        return Ok(Err(CodecError::TooLong));
    }
    let result = match String::from_utf8(buf) {
        Ok(s) => Ok(Line::Text(s)),
        Err(e) => {
            let mut bytes = e.into_bytes();
            bytes.zeroize();
            Err(CodecError::NotUtf8)
        }
    };
    Ok(result)
}
