//! Which URLs are handed to the default browser.

use tokenmon_platform_windows::shell::is_browser_url;

/// An `https` page is opened, its fragment and `=` included.
#[test]
fn test_https_urls_are_opened() {
    assert!(is_browser_url("https://tokenmon.xyz/leaderboard#me=0a1b2c"));
    assert!(is_browser_url("https://github.com/a/b/releases?x=1&y=2"));
}

/// Anything the shell could run or browse as a file is not.
#[test]
fn test_other_urls_are_refused() {
    for url in [
        "http://tokenmon.xyz",
        "file:///C:/Windows",
        "C:\\Windows\\notepad.exe",
        "tokenmon.xyz",
        "",
        "https://tokenmon.xyz/\0calc",
    ] {
        assert!(!is_browser_url(url), "{url:?}");
    }
}

/// The opener refuses such a URL before the shell sees it.
#[cfg(windows)]
#[test]
fn test_open_url_refuses_a_non_https_url() {
    let err = tokenmon_platform_windows::shell::windows::open_url("file:///C:/Windows")
        .expect_err("refused");
    assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput);
}
