//! Status item clicks: which provider's bar was hit and what the click does
//! (ports of Swift `MenuBarStatusRenderer.providerSnapped` and
//! `MenuBarController.clickResponse`).

use tokenmon_core::ProviderId::{self, Claude, Grok, Grokbot};
use tokenmon_macos::status_layout::{
    CLICK_TOLERANCE, ClickResponse, Region, StatusMode, click_response, hit_regions,
    provider_snapped, segment_layouts,
};
use tokenmon_ui::tray_icon::BarSegment;

fn regions(providers: &[ProviderId]) -> Vec<Region> {
    let segments: Vec<BarSegment> = providers
        .iter()
        .map(|&provider| BarSegment {
            provider,
            used: Some(40.0),
        })
        .collect();
    let (layouts, width) = segment_layouts(segments.len(), 30.0);
    hit_regions(StatusMode::Composite, &segments, &layouts, width)
}

/// Each bar of the composite image resolves to its own provider.
#[test]
fn test_each_bar_resolves_to_its_provider() {
    let r = regions(&[Grok, Grokbot, Claude]);
    for region in &r {
        let mid = region.min_x.midpoint(region.max_x);
        assert_eq!(
            provider_snapped(&r, mid, CLICK_TOLERANCE),
            Some(region.provider)
        );
    }
}

/// A click in the gap between two bars picks the nearer one; a far miss
/// picks none.
#[test]
fn test_gap_clicks_snap_and_far_misses_do_not() {
    let r = regions(&[Grok, Claude]);
    let gap_start = r[0].max_x;
    assert_eq!(
        provider_snapped(&r, gap_start + 2.0, CLICK_TOLERANCE),
        Some(Grok)
    );
    assert_eq!(
        provider_snapped(&r, r[1].min_x - 2.0, CLICK_TOLERANCE),
        Some(Claude)
    );
    assert_eq!(
        provider_snapped(&r, r[1].max_x + CLICK_TOLERANCE + 1.0, CLICK_TOLERANCE),
        None
    );
}

/// With the panel open, another bar switches tabs and the active bar or a
/// miss closes it; with it closed, a click opens it on the clicked bar.
#[test]
fn test_click_responses_match_swift() {
    assert_eq!(
        click_response(Some(Claude), Grok, true),
        ClickResponse::SwitchTab(Claude)
    );
    assert_eq!(click_response(Some(Grok), Grok, true), ClickResponse::Close);
    assert_eq!(click_response(None, Grok, true), ClickResponse::Close);
    assert_eq!(
        click_response(Some(Claude), Grok, false),
        ClickResponse::Open(Some(Claude))
    );
    assert_eq!(click_response(None, Grok, false), ClickResponse::Open(None));
}
