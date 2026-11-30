//! Status item composition and metrics, mirroring Swift's `MenuBarStatusRenderer`:
//! which glyph and content each selection shows, where the text sits, and the
//! hit regions.

use tokenmon_core::ProviderId;
use tokenmon_macos::logos::logo_svg;
use tokenmon_macos::skia_status::{Chrome, render};
use tokenmon_macos::status_layout::{
    BAR_HEIGHT, BAR_WIDTH, GAP, HEIGHT, ICON, StatusMode, bar_rgb, compose, hit_regions,
    provider_at, segment_layouts, text_left,
};
use tokenmon_ui::tray_icon::BarSegment;

fn seg(provider: ProviderId, used: Option<f64>) -> BarSegment {
    BarSegment { provider, used }
}

/// The All tab with "show selected provider" on is the TokenMon mark alone: an
/// em dash (no percentage) and an empty bar, never a provider from the composite.
#[test]
fn test_all_tab_shows_the_tokenmon_mark_with_no_value() {
    let composite = vec![
        seg(ProviderId::Grok, Some(3.0)),
        seg(ProviderId::Claude, Some(2.0)),
    ];
    let (mode, segments) = compose(ProviderId::Overview, true, composite);
    assert_eq!(mode, StatusMode::Selected);
    assert_eq!(segments, [seg(ProviderId::Overview, None)]);
    assert_eq!(
        logo_svg(ProviderId::Overview),
        logo_svg(ProviderId::Overview)
    );
    assert_ne!(logo_svg(ProviderId::Overview), logo_svg(ProviderId::Grok));
}

/// A provider tab selected shows that provider alone; no tab selected shows the composite.
#[test]
fn test_selected_provider_or_composite() {
    let one = vec![seg(ProviderId::Claude, Some(2.0))];
    assert_eq!(
        compose(ProviderId::Claude, true, one.clone()),
        (StatusMode::Selected, one)
    );
    let many = vec![
        seg(ProviderId::Grok, Some(3.0)),
        seg(ProviderId::Claude, Some(2.0)),
    ];
    assert_eq!(
        compose(ProviderId::Overview, false, many.clone()),
        (StatusMode::Composite, many)
    );
}

/// With nothing to show the status item falls back to the TokenMon mark.
#[test]
fn test_empty_content_falls_back_to_the_mark() {
    let (mode, segments) = compose(ProviderId::Claude, false, Vec::new());
    assert_eq!(
        (mode, segments),
        (StatusMode::Selected, vec![seg(ProviderId::Overview, None)])
    );
}

/// Swift's constants: 22 pt tall, 16 pt icon, 7 pt gaps, 48 x 8 pt bar.
#[test]
fn test_metrics_are_swifts() {
    assert_eq!(
        (HEIGHT, ICON, GAP, BAR_WIDTH, BAR_HEIGHT),
        (22.0, 16.0, 7.0, 48.0, 8.0)
    );
    let (layouts, width) = segment_layouts(1, 30.0);
    let l = layouts[0];
    assert_eq!((l.icon_x, l.text_x, l.bar_x), (0.0, 23.0, 60.0));
    assert_eq!(width, 110.0);
}

/// Selected mode left-aligns the text after the icon; composite centers it in the slot.
#[test]
fn test_text_alignment_per_mode() {
    assert_eq!(text_left(StatusMode::Selected, 23.0, 30.0, 18.0), 23.0);
    assert_eq!(text_left(StatusMode::Composite, 23.0, 30.0, 18.0), 29.0);
}

/// The Overview's bar uses the menu bar ink; providers keep their accent.
#[test]
fn test_overview_bar_uses_the_ink() {
    assert_eq!(
        bar_rgb(ProviderId::Overview, [255, 255, 255]),
        [255, 255, 255]
    );
    let (r, g, b) = ProviderId::Claude.accent().to_rgb8();
    assert_eq!(bar_rgb(ProviderId::Claude, [0, 0, 0]), [r, g, b]);
}

/// Selected mode is one region over the whole image; composite is one per
/// provider, and a click maps back to the provider under it.
#[test]
fn test_hit_regions() {
    let (layouts, width) = segment_layouts(2, 30.0);
    let two = [
        seg(ProviderId::Grok, Some(1.0)),
        seg(ProviderId::Claude, Some(2.0)),
    ];
    let composite = hit_regions(StatusMode::Composite, &two, &layouts, width);
    assert_eq!(composite.len(), 2);
    assert_eq!(provider_at(&composite, 5.0), Some(ProviderId::Grok));
    assert_eq!(
        provider_at(&composite, layouts[1].bar_x + 1.0),
        Some(ProviderId::Claude)
    );
    assert_eq!(
        provider_at(&composite, layouts[0].end_x + 3.0),
        None,
        "gap between segments"
    );
    let selected = hit_regions(StatusMode::Selected, &two[..1], &layouts[..1], width);
    assert_eq!(selected.len(), 1);
    assert_eq!(provider_at(&selected, width - 0.5), Some(ProviderId::Grok));
    assert_eq!(hit_regions(StatusMode::Selected, &[], &[], width).len(), 0);
}

/// Moving the text changes the bitmap between the two modes, same size.
#[test]
fn test_modes_render_differently_with_the_same_size() {
    let segments = [seg(ProviderId::Claude, Some(2.0))];
    let a = render(&segments, StatusMode::Selected, Chrome::Dark, 2);
    let b = render(&segments, StatusMode::Composite, Chrome::Dark, 2);
    assert_eq!(a.width_px, b.width_px);
    assert_ne!(a.rgba, b.rgba);
}
