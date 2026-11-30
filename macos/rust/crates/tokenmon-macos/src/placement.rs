//! Where the panel opens under the status item.
//!
//! AppKit measures from the bottom-left corner of the primary screen; winit
//! (and so Slint's `set_position`) from its top-left. This module takes
//! AppKit rectangles, which is what `NSStatusItem` and `NSScreen` report, and
//! returns the top-left origin and height cap for the Slint window. All in
//! points (logical pixels); no AppKit types, so it is tested everywhere.

/// An AppKit rectangle: `(x, y)` is the bottom-left corner.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AppKitRect {
    /// Left edge.
    pub x: f64,
    /// Bottom edge (AppKit y grows upward).
    pub y: f64,
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
}

impl AppKitRect {
    /// Right edge.
    pub fn max_x(&self) -> f64 {
        self.x + self.width
    }

    /// Horizontal centre.
    pub fn mid_x(&self) -> f64 {
        self.x + self.width / 2.0
    }

    /// Top edge.
    pub fn max_y(&self) -> f64 {
        self.y + self.height
    }
}

/// The outcome: where to put the Slint window and how tall it may be.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PanelPlacement {
    /// Left edge, in winit's top-left coordinates.
    pub x: f64,
    /// Top edge, in winit's top-left coordinates.
    pub y: f64,
    /// Tallest the panel may be before its content must scroll.
    pub max_height: f64,
}

/// Gap between the status item and the panel, in points.
pub const GAP: f64 = 4.0;
/// Minimum distance to the screen edges, in points.
pub const EDGE_MARGIN: f64 = 8.0;

/// Centres a panel `panel_width` wide under `anchor`, keeps it inside
/// `visible` (the screen minus menu bar and Dock) and converts to winit's
/// top-left coordinates using the primary screen's height.
///
/// ```
/// use tokenmon_macos::placement::*;
/// let anchor = AppKitRect { x: 1000.0, y: 1080.0, width: 90.0, height: 24.0 };
/// let visible = AppKitRect { x: 0.0, y: 0.0, width: 1920.0, height: 1080.0 };
/// let p = place_under(anchor, visible, 1080.0, 420.0);
/// assert_eq!(p.x, 1045.0 - 210.0);
/// assert_eq!(p.y, 1080.0 - (1080.0 - GAP));
/// ```
pub fn place_under(
    anchor: AppKitRect,
    visible: AppKitRect,
    primary_height: f64,
    panel_width: f64,
) -> PanelPlacement {
    let lowest_x = visible.x + EDGE_MARGIN;
    let highest_x = (visible.max_x() - panel_width - EDGE_MARGIN).max(lowest_x);
    let x = (anchor.mid_x() - panel_width / 2.0).clamp(lowest_x, highest_x);
    let top_appkit = anchor.y - GAP;
    let max_height = (top_appkit - visible.y - EDGE_MARGIN).max(0.0);
    PanelPlacement {
        x,
        y: primary_height - top_appkit,
        max_height,
    }
}

/// `anchor` when the status item is on `visible`'s screen, otherwise a
/// zero-height anchor at the top-right corner of `visible`.
///
/// A status item the system has pushed out of the menu bar (behind the notch,
/// or into overflow) reports a frame off the screen; centring the panel under
/// it would leave no room below it.
///
/// ```
/// use tokenmon_macos::placement::*;
/// let visible = AppKitRect { x: 0.0, y: 0.0, width: 1512.0, height: 949.0 };
/// let hidden = AppKitRect { x: 0.0, y: -33.0, width: 133.0, height: 33.0 };
/// let at = reachable_anchor(hidden, visible, 420.0);
/// assert_eq!(at.y, 949.0);
/// assert_eq!(at.mid_x(), 1512.0 - 8.0 - 210.0);
/// ```
pub fn reachable_anchor(anchor: AppKitRect, visible: AppKitRect, panel_width: f64) -> AppKitRect {
    let on_screen = anchor.max_x() > visible.x
        && anchor.x < visible.max_x()
        && anchor.max_y() > visible.y
        && anchor.y >= visible.y;
    if on_screen {
        anchor
    } else {
        AppKitRect {
            x: visible.max_x() - EDGE_MARGIN - panel_width / 2.0,
            y: visible.max_y(),
            width: 0.0,
            height: 0.0,
        }
    }
}
