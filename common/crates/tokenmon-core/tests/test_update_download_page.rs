//! "Update available" sends people to the project's download page when a
//! channel has one, and to GitHub otherwise.
#![allow(missing_docs)]

use tokenmon_core::update::{AppVersion, ReleaseSource, newer_release};

fn feed() -> &'static [u8] {
    br#"{"tag_name":"windows-v2.0.0","html_url":"https://github.com/tokenmonitor/token_monitor/releases/tag/windows-v2.0.0","assets":[]}"#
}

/// A configured download page replaces the GitHub release page in the
/// offered release.
#[test]
fn test_download_page_replaces_the_github_release_page() {
    let current = AppVersion::parse("1.0.0").expect("version");
    let source = ReleaseSource::new("windows-v", "tokenmon-windows-")
        .with_download_page("https://tokenmon.xyz/download.html?platform=windows");
    let release = newer_release(feed(), &current, &source)
        .expect("parses")
        .expect("newer");
    assert_eq!(
        release.page_url,
        "https://tokenmon.xyz/download.html?platform=windows"
    );
}

/// Without one, the feed's own release page is kept.
#[test]
fn test_no_download_page_keeps_the_github_release_page() {
    let current = AppVersion::parse("1.0.0").expect("version");
    let source = ReleaseSource::new("windows-v", "tokenmon-windows-");
    let release = newer_release(feed(), &current, &source)
        .expect("parses")
        .expect("newer");
    assert_eq!(
        release.page_url,
        "https://github.com/tokenmonitor/token_monitor/releases/tag/windows-v2.0.0"
    );
}

/// Only https pages are accepted as the download page.
#[test]
fn test_download_page_must_be_https() {
    let source = ReleaseSource::new("windows-v", "x").with_download_page("http://tokenmon.xyz/x");
    assert!(source.download_page.is_none());
    let ok = ReleaseSource::new("windows-v", "x").with_download_page("https://tokenmon.xyz/x");
    assert_eq!(ok.releases_page_url(), "https://tokenmon.xyz/x");
}
