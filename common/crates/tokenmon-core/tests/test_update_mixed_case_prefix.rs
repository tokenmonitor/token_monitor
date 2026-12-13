//! A channel whose asset prefix has capital letters (the macOS zip is
//! `TokenMon-X.Y.Z.zip`) still finds its archive.
#![allow(missing_docs)]

use tokenmon_core::update::{AppVersion, ReleaseSource, newer_release};

fn feed() -> &'static [u8] {
    br#"{"tag_name":"v2.0.0","html_url":"https://github.com/tokenmonitor/token_monitor/releases/tag/v2.0.0","assets":[
      {"name":"TokenMon-2.0.0-dSYM.zip","browser_download_url":"https://github.com/tokenmonitor/token_monitor/releases/download/v2.0.0/TokenMon-2.0.0-dSYM.zip"},
      {"name":"TokenMon-2.0.0.pkg","browser_download_url":"https://github.com/tokenmonitor/token_monitor/releases/download/v2.0.0/TokenMon-2.0.0.pkg"},
      {"name":"TokenMon-2.0.0.zip","browser_download_url":"https://github.com/tokenmonitor/token_monitor/releases/download/v2.0.0/TokenMon-2.0.0.zip","digest":"sha256:0000000000000000000000000000000000000000000000000000000000000000"}
    ]}"#
}

/// The macOS channel's `TokenMon-` prefix matches `TokenMon-2.0.0.zip` (never
/// the dSYM zip), so the app can install in place instead of opening a page.
#[test]
fn test_mixed_case_asset_prefix_selects_the_archive() {
    let current = AppVersion::parse("1.0.0").expect("version");
    let source = ReleaseSource::new("v", "TokenMon-");
    let release = newer_release(feed(), &current, &source)
        .expect("parses")
        .expect("newer");
    let archive = release.archive.expect("the zip is selected");
    assert_eq!(archive.name, "TokenMon-2.0.0.zip");
    assert!(archive.sha256.is_some());
}
