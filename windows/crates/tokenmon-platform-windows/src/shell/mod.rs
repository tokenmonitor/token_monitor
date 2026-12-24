//! The Windows shell adapters: HKCU registry access, the named mutex
//! single-instance lock, the named-pipe "show" IPC and opening a page in the
//! default browser.
//!
//! The traits, fakes, command-line parsing and the wire format are portable
//! and live in `tokenmon_platform::shell`.

#[cfg(windows)]
pub mod windows;

/// Whether `url` may be handed to the default browser: an `https` URL without
/// a NUL, which would cut short the string Windows reads.
///
/// ```
/// use tokenmon_platform_windows::shell::is_browser_url;
/// assert!(is_browser_url("https://tokenmon.xyz/leaderboard#me=0a1b"));
/// assert!(!is_browser_url("file:///C:/Windows"));
/// ```
pub fn is_browser_url(url: &str) -> bool {
    url.starts_with("https://") && !url.contains('\0')
}
