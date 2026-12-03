//! Where the panel opens. Linux gives no tray icon rectangle: the host sends
//! the click's screen position (or `0, 0` when it does not know it), and
//! Wayland lets the compositor place the window anyway. So the anchor is a
//! small rectangle at the click, or a corner of the monitor on the side
//! where desktops usually keep their panel.

use tokenmon_app::tray::Rect;

/// Edge length of the stand-in rectangle, in physical pixels.
pub const ANCHOR_SIZE: i32 = 24;

/// Which side of the screen the desktop's panel is usually on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelSide {
    /// A top bar (GNOME, Xfce, MATE, Budgie, COSMIC by default).
    Top,
    /// A bottom panel (KDE Plasma, Cinnamon, LXQt by default).
    Bottom,
}

/// The anchor for a tray click at `(x, y)`, or `None` when the host gave no
/// position (`0, 0`, or negative values) and the default must be used.
///
/// ```
/// use tokenmon_linux::anchor::anchor_from_click;
/// let r = anchor_from_click(1800, 12).expect("a real position");
/// assert_eq!((r.x, r.y), (1788, 0));
/// assert!(anchor_from_click(0, 0).is_none());
/// ```
#[must_use]
pub fn anchor_from_click(x: i32, y: i32) -> Option<Rect> {
    if x <= 0 && y <= 0 {
        return None;
    }
    Some(Rect {
        x: x - ANCHOR_SIZE / 2,
        y: (y - ANCHOR_SIZE / 2).max(0),
        width: ANCHOR_SIZE,
        height: ANCHOR_SIZE,
    })
}

/// The anchor when no click position is known: the monitor's corner nearest
/// where a tray usually sits (right end of the top or bottom panel).
///
/// ```
/// use tokenmon_app::tray::Rect;
/// use tokenmon_linux::anchor::{PanelSide, fallback_anchor};
/// let monitor = Rect { x: 0, y: 0, width: 1920, height: 1080 };
/// let top = fallback_anchor(monitor, PanelSide::Top);
/// assert_eq!((top.x, top.y), (1832, 0));
/// let bottom = fallback_anchor(monitor, PanelSide::Bottom);
/// assert_eq!((bottom.x, bottom.y), (1832, 1056));
/// ```
#[must_use]
pub fn fallback_anchor(monitor: Rect, side: PanelSide) -> Rect {
    let margin = 64;
    let y = match side {
        PanelSide::Top => monitor.y,
        PanelSide::Bottom => monitor.y + monitor.height - ANCHOR_SIZE,
    };
    Rect {
        x: monitor.x + monitor.width - margin - ANCHOR_SIZE,
        y,
        width: ANCHOR_SIZE,
        height: ANCHOR_SIZE,
    }
}

/// Which side of the screen `desktop`'s panel is on by default.
///
/// ```
/// use tokenmon_linux::anchor::{PanelSide, panel_side_for};
/// use tokenmon_platform_linux::desktop::DesktopEnvironment;
/// assert_eq!(panel_side_for(DesktopEnvironment::Gnome), PanelSide::Top);
/// assert_eq!(panel_side_for(DesktopEnvironment::Kde), PanelSide::Bottom);
/// ```
#[must_use]
pub fn panel_side_for(desktop: tokenmon_platform_linux::desktop::DesktopEnvironment) -> PanelSide {
    use tokenmon_platform_linux::desktop::DesktopEnvironment as D;
    match desktop {
        D::Kde | D::Cinnamon | D::Lxqt | D::Deepin | D::Unity => PanelSide::Bottom,
        D::Gnome | D::Xfce | D::Mate | D::Budgie | D::Cosmic | D::Pantheon | D::Other => {
            PanelSide::Top
        }
    }
}

/// Whether the desktop's panel stays dark whatever the theme (GNOME's top
/// bar), so the tray glyph must always be the light-on-dark one.
///
/// ```
/// use tokenmon_linux::anchor::panel_always_dark;
/// use tokenmon_platform_linux::desktop::DesktopEnvironment;
/// assert!(panel_always_dark(DesktopEnvironment::Gnome));
/// assert!(!panel_always_dark(DesktopEnvironment::Kde));
/// ```
#[must_use]
pub fn panel_always_dark(desktop: tokenmon_platform_linux::desktop::DesktopEnvironment) -> bool {
    matches!(
        desktop,
        tokenmon_platform_linux::desktop::DesktopEnvironment::Gnome
    )
}
