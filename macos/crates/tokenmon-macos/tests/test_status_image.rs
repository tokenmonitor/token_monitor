//! Status-image text, bar and segment layout.

use tokenmon_macos::status_layout::{
    BAR_WIDTH, MIN_FILL, fill_width, percent_text, segment_layouts,
};

/// Percent text rounds, clamps and shows a dash for no data.
#[test]
fn test_percent_text_rounds_clamps_and_dashes() {
    assert_eq!(percent_text(Some(62.5)), "63%");
    assert_eq!(percent_text(Some(-4.0)), "0%");
    assert_eq!(percent_text(Some(101.0)), "100%");
    assert_eq!(percent_text(None), "\u{2014}");
}

/// A bar is proportional but never thinner than the sliver, and never wider
/// than the bar.
#[test]
fn test_fill_width_has_a_sliver_floor_and_a_cap() {
    assert_eq!(fill_width(Some(100.0), BAR_WIDTH), BAR_WIDTH);
    assert_eq!(fill_width(Some(500.0), BAR_WIDTH), BAR_WIDTH);
    assert_eq!(fill_width(Some(0.1), BAR_WIDTH), MIN_FILL);
    assert_eq!(fill_width(None, BAR_WIDTH), MIN_FILL);
}

/// Segments advance by a constant step and the empty layout keeps a minimum width.
#[test]
fn test_segment_layouts_advance_and_minimum_width() {
    let (three, width) = segment_layouts(3, 30.0);
    let step = three[1].icon_x - three[0].icon_x;
    assert_eq!(three[2].icon_x - three[1].icon_x, step);
    assert!(width >= three[2].end_x);
    let (none, min_width) = segment_layouts(0, 30.0);
    assert_eq!(none.len(), 0);
    assert_eq!(min_width, 20.0);
}
