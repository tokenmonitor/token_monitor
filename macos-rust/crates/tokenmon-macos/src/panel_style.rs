//! How the shared Slint panel is dressed on macOS so it matches the Swift
//! panel: the system font and the dark system colours.
//!
//! The shared UI crate defaults to the Windows look (Segoe UI, a lighter dark
//! window). The values here are the Swift panel's measured ones: SF text from
//! the system font family and `windowBackgroundColor` / `separatorColor` in
//! the dark appearance.

use slint::Color;
use slint::ComponentHandle;
use tokenmon_ui::panels::ui;

/// Family name that resolves to the macOS system font (SF) in Slint's font
/// collection. An unknown name makes Slint fall back to its default family.
pub const SYSTEM_FONT_FAMILY: &str = ".SF NS";

/// Dark `windowBackgroundColor`, which is also the card (`controlBackgroundColor`)
/// colour, so cards are told apart by their border alone.
pub const DARK_WINDOW_RGB: (u8, u8, u8) = (30, 30, 30);

/// Alpha of the white hairline (`separatorColor`) in the dark appearance.
pub const DARK_SEPARATOR_ALPHA: f32 = 0.12;

/// Applies the macOS font and dark colours to a panel window.
pub fn apply(window: &ui::PanelWindow) {
    window
        .global::<ui::Typo>()
        .set_family(SYSTEM_FONT_FAMILY.into());
    let theme = window.global::<ui::Theme>();
    let (r, g, b) = DARK_WINDOW_RGB;
    theme.set_window_background_dark(Color::from_rgb_u8(r, g, b));
    theme.set_separator_dark(Color::from_argb_f32(DARK_SEPARATOR_ALPHA, 1.0, 1.0, 1.0));
}

/// Alpha of the hairline around the panel window, drawn in white (dark) or
/// black (light).
#[must_use]
pub fn window_border_alpha(dark: bool) -> f64 {
    if dark { 0.10 } else { 0.14 }
}
