#![cfg_attr(not(unix), allow(missing_docs))]
#![cfg(unix)]
#![allow(missing_docs)]

use tokenmon_app::tray::Rect;
use tokenmon_linux::anchor::{ANCHOR_SIZE, PanelSide, anchor_from_click, fallback_anchor};

/// A click position that is a real point centres the anchor on it and never
/// reaches above the screen.
#[test]
fn test_click_anchor_is_centred_and_clamped_at_the_top() {
    let r = anchor_from_click(1000, 10).expect("a position");
    assert_eq!((r.width, r.height), (ANCHOR_SIZE, ANCHOR_SIZE));
    assert_eq!(r.x, 1000 - ANCHOR_SIZE / 2);
    assert_eq!(r.y, 0);
    let low = anchor_from_click(500, 1060).expect("a position");
    assert_eq!(low.y, 1060 - ANCHOR_SIZE / 2);
}

/// Hosts that cannot report a position send zeros: no anchor, so the
/// default corner is used.
#[test]
fn test_zero_click_has_no_anchor() {
    assert!(anchor_from_click(0, 0).is_none());
    assert!(anchor_from_click(-5, -5).is_none());
}

/// The default anchor sits at the right end of the top or bottom edge, and
/// follows a monitor that does not start at the origin.
#[test]
fn test_fallback_follows_the_panel_side_and_monitor_origin() {
    let second = Rect {
        x: 1920,
        y: 0,
        width: 2560,
        height: 1440,
    };
    let top = fallback_anchor(second, PanelSide::Top);
    assert_eq!(top.y, 0);
    assert_eq!(top.x, 1920 + 2560 - 64 - ANCHOR_SIZE);
    let bottom = fallback_anchor(second, PanelSide::Bottom);
    assert_eq!(bottom.y, 1440 - ANCHOR_SIZE);
}
