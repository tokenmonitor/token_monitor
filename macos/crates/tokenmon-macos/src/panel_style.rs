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

/// Extra letter spacing, in logical pixels, that gives Slint's SF text the
/// widths of the native text cut. AppKit tracks SF by point size; Slint draws
/// it untracked, about 8 to 11 percent narrower.
pub const TRACKING_MICRO: f32 = 0.62;
/// Tracking of 11 px text.
pub const TRACKING_CAPTION: f32 = 0.45;
/// Tracking of regular 12 px text.
pub const TRACKING_BODY: f32 = 0.38;
/// Tracking of semibold 12 px text.
pub const TRACKING_BODY_SEMIBOLD: f32 = 0.42;
/// Tracking of 13 px text.
pub const TRACKING_TITLE: f32 = 0.3;

/// Weight of regular text. The variable system font is drawn lighter than
/// CoreText draws it, so the weights are raised until the stroke ink matches.
pub const REGULAR_WEIGHT: i32 = 565;
/// Weight of semibold text.
pub const SEMIBOLD_WEIGHT: i32 = 780;

/// What the Accounts tab says about where sessions are kept: the Swift app's
/// note, with this app's data folder ([`crate::bundle::data_base_dir`] plus
/// the `TokenMon` folder `AppPaths` adds). Every sentence must stay true of
/// the Keychain vault (`keychain`) and the label files.
pub const MAC_PRIVACY_NOTE: &str = "TokenMon has no servers and never reads or stores your \
passwords. When you sign in, the provider's own page handles your login. TokenMon keeps only the \
session it needs (or the OpenRouter key you paste) on this Mac, in your login Keychain. \
Non-secret labels such as your email stay in ~/Library/Application \
Support/com.modelmonitor.app/TokenMon. A session is sent only to the provider it belongs to, and \
signing out deletes it.";

/// Dresses the Settings window for macOS: the system font, no Windows-only
/// desktop menu row, and the Mac privacy note.
pub fn apply_settings(window: &tokenmon_ui::settings::bind::SettingsWindow) {
    window.set_font_family(SYSTEM_FONT_FAMILY.into());
    window.set_has_desktop_menu(false);
    window.set_platform_privacy_note(MAC_PRIVACY_NOTE.into());
}

/// Applies the macOS font and dark colours to a panel window.
pub fn apply(window: &ui::PanelWindow) {
    let typo = window.global::<ui::Typo>();
    typo.set_family(SYSTEM_FONT_FAMILY.into());
    typo.set_regular(REGULAR_WEIGHT);
    typo.set_semibold(SEMIBOLD_WEIGHT);
    typo.set_tracking_micro(TRACKING_MICRO);
    typo.set_tracking_caption(TRACKING_CAPTION);
    typo.set_tracking_body(TRACKING_BODY);
    typo.set_tracking_body_semibold(TRACKING_BODY_SEMIBOLD);
    typo.set_tracking_title(TRACKING_TITLE);
    let theme = window.global::<ui::Theme>();
    let (r, g, b) = DARK_WINDOW_RGB;
    theme.set_window_background_dark(Color::from_rgb_u8(r, g, b));
    theme.set_separator_dark(Color::from_argb_f32(DARK_SEPARATOR_ALPHA, 1.0, 1.0, 1.0));
}

/// Alpha of the hairline around the panel window, drawn in white (dark) or
/// black (light).
#[must_use]
pub fn window_border_alpha(dark: bool) -> f64 {
    if dark { 0.055 } else { 0.14 }
}
