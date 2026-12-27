//! Geometry and text of the menu bar status image, drawn by the AppKit
//! renderer.
//!
//! The image is 22 pt tall, made of one segment per provider, each segment
//! an icon (16 pt), a fixed
//! `100%`-wide text slot and a 48 x 8 pt bar, separated by 7 pt gaps and 10 pt
//! between segments. Keeping the text slot fixed keeps the status item from
//! resizing (and dragging the panel along) whenever a percentage changes.

/// The menu bar chrome the image is drawn against: black ink on a light bar,
/// white on a dark one (the status image is not a template, so a light/dark
/// change needs a re-render).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Chrome {
    /// Light menu bar.
    Light,
    /// Dark menu bar.
    Dark,
}

impl Chrome {
    /// Ink color.
    pub const fn rgb(self) -> [u8; 3] {
        match self {
            Self::Light => [0, 0, 0],
            Self::Dark => [255, 255, 255],
        }
    }
}

/// Image height in points.
pub const HEIGHT: f32 = 22.0;
/// Provider icon edge in points.
pub const ICON: f32 = 16.0;
/// Gap between icon, text and bar.
pub const GAP: f32 = 7.0;
/// Bar width.
pub const BAR_WIDTH: f32 = 48.0;
/// Bar height.
pub const BAR_HEIGHT: f32 = 8.0;
/// Gap between two segments.
pub const SEGMENT_GAP: f32 = 10.0;
/// Text size in points (SF monospaced digits, medium).
pub const FONT_SIZE: f32 = 12.5;
/// Smallest visible fill in points, so a 0 % bar still shows its brand color.
pub const MIN_FILL: f32 = 2.0;
/// Opacity of the empty part of the bar relative to the chrome color.
pub const TRACK_ALPHA: f32 = 0.22;
/// The widest text a slot must hold.
pub const SLOT_SAMPLE: &str = "100%";

/// Where one segment's parts sit, in points from the image's left edge.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SegmentLayout {
    /// Left edge of the icon.
    pub icon_x: f32,
    /// Left edge of the text slot.
    pub text_x: f32,
    /// Left edge of the bar.
    pub bar_x: f32,
    /// Right edge of the segment.
    pub end_x: f32,
}

/// `NN%` for a used percentage, or an em dash when there is no data.
///
/// ```
/// use tokenmon_macos::status_layout::percent_text;
/// assert_eq!(percent_text(Some(63.4)), "63%");
/// assert_eq!(percent_text(Some(250.0)), "100%");
/// assert_eq!(percent_text(None), "\u{2014}");
/// ```
pub fn percent_text(used: Option<f64>) -> String {
    used.map_or_else(
        || "\u{2014}".to_owned(),
        |u| format!("{}%", u.clamp(0.0, 100.0).round() as i32),
    )
}

/// Width of the filled part of a bar: proportional, never under [`MIN_FILL`].
///
/// ```
/// use tokenmon_macos::status_layout::fill_width;
/// assert_eq!(fill_width(Some(50.0), 48.0), 24.0);
/// assert_eq!(fill_width(Some(0.0), 48.0), 2.0);
/// assert_eq!(fill_width(None, 48.0), 2.0);
/// ```
pub fn fill_width(used: Option<f64>, bar_width: f32) -> f32 {
    let frac = used.map_or(0.0, |u| u.clamp(0.0, 100.0) as f32 / 100.0);
    (bar_width * frac).max(MIN_FILL).min(bar_width)
}

/// Lays out `count` segments whose text slot is `slot_width` wide. Returns the
/// per-segment layout and the total image width (rounded up, plus 2 pt).
///
/// ```
/// use tokenmon_macos::status_layout::segment_layouts;
/// let (segments, width) = segment_layouts(2, 30.0);
/// assert_eq!(segments.len(), 2);
/// assert_eq!(segments[0].icon_x, 0.0);
/// assert!(segments[1].icon_x > segments[0].end_x);
/// assert!(width >= segments[1].end_x);
/// ```
pub fn segment_layouts(count: usize, slot_width: f32) -> (Vec<SegmentLayout>, f32) {
    let step = ICON + GAP + slot_width + GAP + BAR_WIDTH;
    let layouts: Vec<SegmentLayout> = (0..count)
        .map(|i| {
            let x = i as f32 * (step + SEGMENT_GAP);
            SegmentLayout {
                icon_x: x,
                text_x: x + ICON + GAP,
                bar_x: x + ICON + GAP + slot_width + GAP,
                end_x: x + step,
            }
        })
        .collect();
    let end = layouts.last().map_or(0.0, |l| l.end_x);
    (layouts, (end + 2.0).ceil().max(20.0))
}

/// How the status image is composed:
/// one provider drawn alone (used when "show selected
/// provider in the menu bar" is on, the Overview included) or several providers
/// side by side (`_render`, the composite).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusMode {
    /// One provider; its text sits left-aligned right after the icon.
    Selected,
    /// Several providers; each text is centered in its fixed slot.
    Composite,
}

/// Left edge of the percent text for a segment. It is left-aligned after the
/// icon in [`StatusMode::Selected`] (the "A\ 2%" look) and centers it in the
/// fixed slot in [`StatusMode::Composite`].
///
/// ```
/// use tokenmon_macos::status_layout::{StatusMode, text_left};
/// assert_eq!(text_left(StatusMode::Selected, 23.0, 30.0, 20.0), 23.0);
/// assert_eq!(text_left(StatusMode::Composite, 23.0, 30.0, 20.0), 28.0);
/// ```
pub fn text_left(mode: StatusMode, text_x: f32, slot: f32, text_width: f32) -> f32 {
    match mode {
        StatusMode::Selected => text_x,
        StatusMode::Composite => text_x + (slot - text_width) / 2.0,
    }
}

/// Fill color of a bar: the provider's accent, except the Overview, whose bar
/// uses the menu bar's ink.
pub fn bar_rgb(bar: tokenmon_ui::tray_icon::BarSegment, ink: [u8; 3]) -> [u8; 3] {
    if bar.provider == tokenmon_core::ProviderId::Overview {
        ink
    } else {
        let (r, g, b) = bar.color().to_rgb8();
        [r, g, b]
    }
}

/// What the status item shows and how it is composed.
///
/// With "show selected provider" on, only the selected tab is
/// drawn, and the Overview (All tab) is the TokenMon mark with an em dash and an
/// empty bar (the Overview has no percentage). Otherwise the composite is drawn.
pub fn compose(
    selected: tokenmon_core::ProviderId,
    show_selected: bool,
    bars: Vec<tokenmon_ui::tray_icon::BarSegment>,
) -> (StatusMode, Vec<tokenmon_ui::tray_icon::BarSegment>) {
    use tokenmon_core::ProviderId;
    use tokenmon_ui::tray_icon::BarSegment;
    if show_selected && selected == ProviderId::Overview {
        return (
            StatusMode::Selected,
            vec![BarSegment {
                provider: ProviderId::Overview,
                used: None,
                shared_pool: false,
            }],
        );
    }
    if show_selected && bars.len() == 1 {
        return (StatusMode::Selected, bars);
    }
    if bars.is_empty() {
        return (
            StatusMode::Selected,
            vec![BarSegment {
                provider: ProviderId::Overview,
                used: None,
                shared_pool: false,
            }],
        );
    }
    (StatusMode::Composite, bars)
}

/// A provider's clickable span in the image, in points from its left edge
/// A bar click opens that provider's panel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Region {
    /// The provider.
    pub provider: tokenmon_core::ProviderId,
    /// Left edge.
    pub min_x: f32,
    /// Right edge.
    pub max_x: f32,
}

/// Hit regions for `segments` laid out as `layouts` in `width` points.
/// [`StatusMode::Selected`] is one region covering the whole image.
pub fn hit_regions(
    mode: StatusMode,
    segments: &[tokenmon_ui::tray_icon::BarSegment],
    layouts: &[SegmentLayout],
    width: f32,
) -> Vec<Region> {
    match (mode, segments.first()) {
        (StatusMode::Selected, Some(first)) => vec![Region {
            provider: first.provider,
            min_x: 0.0,
            max_x: width,
        }],
        _ => segments
            .iter()
            .zip(layouts)
            .map(|(s, l)| Region {
                provider: s.provider,
                min_x: l.icon_x,
                max_x: l.end_x,
            })
            .collect(),
    }
}

/// How far outside every region a click may land and still pick the nearest
/// provider, in points.
pub const CLICK_TOLERANCE: f32 = 8.0;

/// The provider under a click at `x`, tolerating the gaps between segments
/// and the button's padding: an exact hit wins,
/// otherwise the nearest region within `tolerance`, otherwise `None`.
///
/// ```
/// use tokenmon_core::ProviderId;
/// use tokenmon_macos::status_layout::{provider_snapped, Region};
/// let r = [
///     Region { provider: ProviderId::Grok, min_x: 0.0, max_x: 50.0 },
///     Region { provider: ProviderId::Claude, min_x: 60.0, max_x: 110.0 },
/// ];
/// assert_eq!(provider_snapped(&r, 56.0, 8.0), Some(ProviderId::Claude));
/// assert_eq!(provider_snapped(&r, 130.0, 8.0), None);
/// ```
pub fn provider_snapped(
    regions: &[Region],
    x: f32,
    tolerance: f32,
) -> Option<tokenmon_core::ProviderId> {
    if let Some(exact) = provider_at(regions, x) {
        return Some(exact);
    }
    regions
        .iter()
        .map(|r| {
            let distance = if x < r.min_x {
                r.min_x - x
            } else {
                x - r.max_x
            };
            (distance, r.provider)
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .filter(|(distance, _)| *distance <= tolerance)
        .map(|(_, provider)| provider)
}

/// What a left click on the status item does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClickResponse {
    /// Show this provider's tab in the open panel.
    SwitchTab(tokenmon_core::ProviderId),
    /// Close the open panel.
    Close,
    /// Open the panel, on this provider's tab when a bar was clicked.
    Open(Option<tokenmon_core::ProviderId>),
}

/// The response to a click on `clicked`'s bar (`None` for a miss). With the
/// panel open, another provider's bar switches tabs in place and the active
/// provider (or a miss) closes it; with it closed, the click opens it on the
/// clicked provider, and a miss keeps the selection.
///
/// ```
/// use tokenmon_core::ProviderId::{Claude, Grok};
/// use tokenmon_macos::status_layout::{click_response, ClickResponse};
/// assert_eq!(click_response(Some(Claude), Grok, true), ClickResponse::SwitchTab(Claude));
/// assert_eq!(click_response(Some(Grok), Grok, true), ClickResponse::Close);
/// assert_eq!(click_response(Some(Claude), Grok, false), ClickResponse::Open(Some(Claude)));
/// ```
pub fn click_response(
    clicked: Option<tokenmon_core::ProviderId>,
    selected: tokenmon_core::ProviderId,
    panel_visible: bool,
) -> ClickResponse {
    if !panel_visible {
        return ClickResponse::Open(clicked);
    }
    match clicked {
        Some(p) if p != selected => ClickResponse::SwitchTab(p),
        _ => ClickResponse::Close,
    }
}

/// The provider whose region contains `x`, if any.
pub fn provider_at(regions: &[Region], x: f32) -> Option<tokenmon_core::ProviderId> {
    regions
        .iter()
        .find(|r| x >= r.min_x && x <= r.max_x)
        .map(|r| r.provider)
}
