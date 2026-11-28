//! The status item uses the same logomarks as the panels (and the Swift app).

use tokenmon_core::ProviderId;
use tokenmon_macos::logos::logo_svg;

/// Every provider (and Overview) has an embedded SVG mark, and they differ.
#[test]
fn test_every_provider_has_a_distinct_svg_mark() {
    let mut seen = std::collections::BTreeSet::new();
    for p in ProviderId::ALL_CASES {
        let text = std::str::from_utf8(logo_svg(p)).expect("utf-8");
        assert!(text.contains("<svg"), "{p}");
        assert!(seen.insert(text.to_owned()), "{p} shares a mark");
    }
}

/// Claude's mark is the Anthropic "A\" glyph, not a generic asterisk.
#[test]
fn test_claude_uses_the_anthropic_mark() {
    let text = std::str::from_utf8(logo_svg(ProviderId::Claude)).expect("utf-8");
    assert!(text.contains("M32.84 10H26.72L37.88 38H44L32.84 10Z"));
}
