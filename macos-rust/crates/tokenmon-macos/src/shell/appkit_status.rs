//! The AppKit / Core Text status-image renderer (candidate B of the M0 text
//! decision): same layout as [`crate::skia_status`], but text is drawn with
//! `NSString` and the system font (SF, monospaced digits, medium), the track
//! and fill with `NSBezierPath`, into an `NSBitmapImageRep` like the Swift app.
//! The provider logo is the shared tiny-skia glyph in both renderers, so the
//! comparison isolates text, anti-aliasing and bar rendering.
#![allow(unsafe_code)]

use objc2::AnyThread;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::{
    NSBezierPath, NSBitmapImageRep, NSColor, NSCompositingOperation, NSFont, NSFontAttributeName,
    NSFontWeightMedium, NSForegroundColorAttributeName, NSGraphicsContext, NSImage,
    NSRectFillUsingOperation, NSStringDrawing,
};
use objc2_foundation::{NSData, NSDictionary, NSPoint, NSRect, NSSize, NSString};
use tokenmon_ui::tray_icon::BarSegment;

use super::bitmap::{blank_rep, image_from_rep, rect};
use crate::skia_status::Chrome;
use crate::status_layout::{
    BAR_HEIGHT, BAR_WIDTH, FONT_SIZE, HEIGHT, ICON, Region, SLOT_SAMPLE, StatusMode, TRACK_ALPHA,
    bar_rgb, fill_width, hit_regions, percent_text, segment_layouts, text_left,
};

/// A rendered AppKit status image and its backing rep (for PNG export).
pub struct AppKitStatus {
    /// The image to hand to the status item button.
    pub image: Retained<NSImage>,
    /// The bitmap it was drawn into.
    pub rep: Retained<NSBitmapImageRep>,
    /// Each provider's clickable span, in points from the image's left edge.
    pub regions: Vec<Region>,
}

/// Opacity of the menu bar's label colour (`NSColor.labelColor`), which the
/// Swift renderer draws the text, marks and the Overview bar with.
const LABEL_ALPHA: f64 = 0.85;

fn color(chrome_rgb: [u8; 3], alpha: f64) -> Retained<NSColor> {
    NSColor::colorWithSRGBRed_green_blue_alpha(
        f64::from(chrome_rgb[0]) / 255.0,
        f64::from(chrome_rgb[1]) / 255.0,
        f64::from(chrome_rgb[2]) / 255.0,
        alpha,
    )
}

fn attributes(font: &NSFont, ink: &NSColor) -> Retained<NSDictionary<NSString, AnyObject>> {
    // SAFETY: the two statics are valid attribute-name constants.
    let (font_key, color_key) = unsafe { (NSFontAttributeName, NSForegroundColorAttributeName) };
    let font_obj: &AnyObject = font;
    let ink_obj: &AnyObject = ink;
    NSDictionary::from_slices(&[font_key, color_key], &[font_obj, ink_obj])
}

/// Draws `provider`'s SVG mark in `target`, tinted with `ink` (template
/// rendering, as the Swift `drawProviderIcon` does).
fn draw_logo_mark(provider: tokenmon_core::ProviderId, target: NSRect, ink: &NSColor) {
    let data = NSData::with_bytes(crate::logos::logo_svg(provider));
    let Some(image) = NSImage::initWithData(NSImage::alloc(), &data) else {
        return;
    };
    NSGraphicsContext::saveGraphicsState_class();
    NSBezierPath::bezierPathWithRect(target).addClip();
    // SAFETY: drawing into the bitmap context current at the call site; a zero
    // source rect means the whole image and no hints is valid.
    unsafe {
        image.drawInRect_fromRect_operation_fraction_respectFlipped_hints(
            target,
            NSRect::ZERO,
            NSCompositingOperation::SourceOver,
            1.0,
            true,
            None,
        );
    }
    ink.setFill();
    NSRectFillUsingOperation(target, NSCompositingOperation::SourceIn);
    NSGraphicsContext::restoreGraphicsState_class();
}

/// Renders `segments` with AppKit at `scale` pixels per point.
pub fn render(
    segments: &[BarSegment],
    mode: StatusMode,
    chrome: Chrome,
    scale: usize,
) -> Option<AppKitStatus> {
    let ink = chrome.rgb();
    let font = NSFont::monospacedDigitSystemFontOfSize_weight(
        f64::from(FONT_SIZE),
        // SAFETY: a constant provided by AppKit.
        unsafe { NSFontWeightMedium },
    );
    let ink_color = color(ink, LABEL_ALPHA);
    let attrs = attributes(&font, &ink_color);
    // SAFETY: `attrs` holds a font and a color, the attributes sizing reads.
    let measure = |text: &str| unsafe { NSString::from_str(text).sizeWithAttributes(Some(&attrs)) };
    let slot = measure(SLOT_SAMPLE).width.ceil() as f32;
    let (layouts, width_pt) = segment_layouts(segments.len(), slot);
    let size = NSSize::new(f64::from(width_pt), f64::from(HEIGHT));
    let rep = blank_rep(
        (width_pt as usize * scale).max(1),
        HEIGHT as usize * scale,
        size,
    )?;
    let ctx = NSGraphicsContext::graphicsContextWithBitmapImageRep(&rep)?;
    NSGraphicsContext::saveGraphicsState_class();
    NSGraphicsContext::setCurrentContext(Some(&ctx));
    let mid = f64::from(HEIGHT) / 2.0;
    for (segment, at) in segments.iter().zip(&layouts) {
        draw_logo_mark(
            segment.provider,
            rect(
                f64::from(at.icon_x),
                mid - f64::from(ICON) / 2.0,
                f64::from(ICON),
                f64::from(ICON),
            ),
            &ink_color,
        );
        let text = percent_text(segment.used);
        let ns_text = NSString::from_str(&text);
        // SAFETY: as for `measure`.
        let text_size = unsafe { ns_text.sizeWithAttributes(Some(&attrs)) };
        // SAFETY: drawing into the bitmap context set current above.
        unsafe {
            ns_text.drawAtPoint_withAttributes(
                NSPoint::new(
                    f64::from(text_left(mode, at.text_x, slot, text_size.width as f32)),
                    mid - text_size.height / 2.0 - 0.5,
                ),
                Some(&attrs),
            );
        }
        let accent_rgb = bar_rgb(segment.provider, ink);
        draw_bar(
            rect(
                f64::from(at.bar_x),
                mid - f64::from(BAR_HEIGHT) / 2.0,
                f64::from(BAR_WIDTH),
                f64::from(BAR_HEIGHT),
            ),
            segment.used,
            accent_rgb,
            if segment.provider == tokenmon_core::ProviderId::Overview {
                LABEL_ALPHA
            } else {
                1.0
            },
            ink,
        );
    }
    NSGraphicsContext::restoreGraphicsState_class();
    let image = image_from_rep(&rep, size);
    let regions = hit_regions(mode, segments, &layouts, width_pt);
    Some(AppKitStatus {
        image,
        rep,
        regions,
    })
}

fn draw_bar(
    bar: objc2_foundation::NSRect,
    used: Option<f64>,
    accent: [u8; 3],
    fill_alpha: f64,
    ink: [u8; 3],
) {
    let radius = bar.size.height / 2.0;
    let track = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(bar, radius, radius);
    color(ink, f64::from(TRACK_ALPHA)).setFill();
    track.fill();
    NSGraphicsContext::saveGraphicsState_class();
    track.addClip();
    color(accent, fill_alpha).setFill();
    let fill = rect(
        bar.origin.x,
        bar.origin.y,
        f64::from(fill_width(used, BAR_WIDTH)),
        bar.size.height,
    );
    NSBezierPath::fillRect(fill);
    NSGraphicsContext::restoreGraphicsState_class();
}
