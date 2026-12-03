#![cfg_attr(not(unix), allow(missing_docs))]
#![cfg(unix)]
#![allow(missing_docs)]

use tokenmon_linux::anchor::{PanelSide, panel_always_dark, panel_side_for};
use tokenmon_platform_linux::desktop::DesktopEnvironment as D;

/// Panels at the bottom: Plasma, Cinnamon, LXQt; a top bar: GNOME, Xfce,
/// MATE, Budgie, COSMIC.
#[test]
fn test_default_panel_side_per_desktop() {
    for d in [D::Kde, D::Cinnamon, D::Lxqt] {
        assert_eq!(panel_side_for(d), PanelSide::Bottom, "{d}");
    }
    for d in [D::Gnome, D::Xfce, D::Mate, D::Budgie, D::Cosmic, D::Other] {
        assert_eq!(panel_side_for(d), PanelSide::Top, "{d}");
    }
}

/// Only GNOME's top bar ignores the theme.
#[test]
fn test_only_gnome_has_an_always_dark_panel() {
    assert!(panel_always_dark(D::Gnome));
    for d in [
        D::Kde,
        D::Xfce,
        D::Cinnamon,
        D::Lxqt,
        D::Mate,
        D::Budgie,
        D::Cosmic,
    ] {
        assert!(!panel_always_dark(d), "{d}");
    }
}
