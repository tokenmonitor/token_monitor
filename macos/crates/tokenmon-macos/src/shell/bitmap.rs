//! AppKit bitmap reps and the images made from them.
#![allow(unsafe_code)]

use objc2::AnyThread;
use objc2::rc::Retained;
use objc2_app_kit::{NSBitmapImageRep, NSDeviceRGBColorSpace, NSImage};
use objc2_foundation::{NSPoint, NSRect, NSSize};

/// A zeroed 8-bit RGBA bitmap rep of `width` x `height` pixels, shown at
/// `size` points (so 2 pixels per point on Retina).
pub fn blank_rep(width: usize, height: usize, size: NSSize) -> Option<Retained<NSBitmapImageRep>> {
    // SAFETY: a null plane pointer asks AppKit to allocate the pixel storage;
    // all other arguments are plain values within the documented ranges.
    let rep = unsafe {
        NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(),
            std::ptr::null_mut(),
            width as isize,
            height as isize,
            8,
            4,
            true,
            false,
            NSDeviceRGBColorSpace,
            0,
            0,
        )
    }?;
    rep.setSize(size);
    Some(rep)
}

/// Wraps a rep in an `NSImage` of `size` points.
pub fn image_from_rep(rep: &NSBitmapImageRep, size: NSSize) -> Retained<NSImage> {
    let image = NSImage::initWithSize(NSImage::alloc(), size);
    image.addRepresentation(rep);
    image.setTemplate(false);
    image
}

/// Convenience for a point-based rect.
pub fn rect(x: f64, y: f64, w: f64, h: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(w, h))
}
