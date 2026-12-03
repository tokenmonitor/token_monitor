//! The Linux channel: tag `linux-v<version>`, one `.tar.gz` per architecture.
#![allow(missing_docs)]

use tokenmon_core::update::{AppVersion, ReleaseSource, newer_release};

fn feed() -> Vec<u8> {
    let base = "https://github.com/tokenmonitor/token_monitor/releases/download/linux-v1.5.0";
    format!(
        r#"[
          {{"tag_name":"linux-v1.5.0","html_url":"https://github.com/tokenmonitor/token_monitor/releases/tag/linux-v1.5.0",
            "assets":[
              {{"name":"tokenmon-linux-1.5.0-aarch64.tar.gz","browser_download_url":"{base}/tokenmon-linux-1.5.0-aarch64.tar.gz","digest":"sha256:{a}"}},
              {{"name":"tokenmon-linux-1.5.0-x86_64.tar.gz","browser_download_url":"{base}/tokenmon-linux-1.5.0-x86_64.tar.gz","digest":"sha256:{b}"}},
              {{"name":"SHA256SUMS","browser_download_url":"{base}/SHA256SUMS"}}
            ]}},
          {{"tag_name":"v9.0.0","assets":[]}},
          {{"tag_name":"windows-v9.0.0","assets":[]}}
        ]"#,
        a = "a".repeat(64),
        b = "b".repeat(64),
    )
    .into_bytes()
}

/// The architecture filter picks the matching tarball and nothing else, and
/// other platforms' tags are ignored.
#[test]
fn test_linux_channel_selects_the_tarball_for_this_architecture() {
    let current = AppVersion::parse("1.4.0").expect("version");
    let x86 =
        ReleaseSource::new("linux-v", "tokenmon-linux-").with_archive("tar.gz", Some("x86_64"));
    let release = newer_release(&feed(), &current, &x86)
        .expect("parses")
        .expect("a newer release");
    assert_eq!(release.version.to_string(), "1.5.0");
    let archive = release.archive.expect("an archive");
    assert_eq!(archive.name, "tokenmon-linux-1.5.0-x86_64.tar.gz");
    assert_eq!(archive.sha256.as_deref(), Some("b".repeat(64).as_str()));
    assert!(release.installer.is_none());

    let arm =
        ReleaseSource::new("linux-v", "tokenmon-linux-").with_archive("tar.gz", Some("AARCH64"));
    let arm_release = newer_release(&feed(), &current, &arm)
        .expect("parses")
        .expect("newer");
    assert_eq!(
        arm_release.archive.expect("archive").name,
        "tokenmon-linux-1.5.0-aarch64.tar.gz"
    );
}

/// No tarball for the running architecture means no installable archive.
#[test]
fn test_linux_channel_without_a_matching_architecture_has_no_archive() {
    let current = AppVersion::parse("1.4.0").expect("version");
    let riscv =
        ReleaseSource::new("linux-v", "tokenmon-linux-").with_archive("tar.gz", Some("riscv64"));
    let release = newer_release(&feed(), &current, &riscv)
        .expect("parses")
        .expect("a newer release");
    assert!(release.archive.is_none());
}
