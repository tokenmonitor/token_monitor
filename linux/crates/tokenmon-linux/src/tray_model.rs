//! What the status-notifier tray shows, as plain data: the icon pixmaps in the
//! layout the StatusNotifierItem protocol wants, the panel colour the glyph is
//! drawn for, and the context menu as a flat list. The D-Bus glue that sends
//! them is in `shell`; nothing here needs a session.

use tokenmon_ui::tray_icon::{
    MenuAction, MenuEntry, TaskbarTheme, TrayBitmap, TrayContent, TrayIconCache, TrayIconRequest,
    TrayIconSize,
};

/// The sizes offered to the tray host, so it can pick the one nearest its
/// slot instead of rescaling a single bitmap.
pub const PIXMAP_SIZES: [TrayIconSize; 4] = [
    TrayIconSize::Px16,
    TrayIconSize::Px24,
    TrayIconSize::Px32,
    TrayIconSize::Px40,
];

/// One icon in the protocol's layout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pixmap {
    /// Width and height in pixels (icons are square).
    pub size: i32,
    /// `size * size * 4` bytes: alpha, red, green, blue per pixel (network
    /// byte order), straight (not premultiplied) alpha.
    pub argb: Vec<u8>,
}

/// Converts a rendered icon (straight RGBA) to the protocol's ARGB bytes.
///
/// ```
/// use tokenmon_linux::tray_model::to_pixmap;
/// use tokenmon_ui::tray_icon::TrayBitmap;
/// let bitmap = TrayBitmap { size: 1, rgba: vec![10, 20, 30, 200] };
/// assert_eq!(to_pixmap(&bitmap).argb, vec![200, 10, 20, 30]);
/// ```
#[must_use]
pub fn to_pixmap(bitmap: &TrayBitmap) -> Pixmap {
    let (pixels, _) = bitmap.rgba.as_chunks::<4>();
    let argb = pixels
        .iter()
        .flat_map(|[r, g, b, a]| [*a, *r, *g, *b])
        .collect();
    Pixmap {
        size: i32::try_from(bitmap.size).unwrap_or(i32::MAX),
        argb,
    }
}

/// The glyph colour for a panel: light glyphs on a dark panel. GNOME's top
/// bar is dark in every theme, so GNOME always asks for the dark variant;
/// elsewhere the panel follows the desktop's dark or light setting.
///
/// ```
/// use tokenmon_linux::tray_model::panel_theme;
/// use tokenmon_ui::tray_icon::TaskbarTheme;
/// assert_eq!(panel_theme(true, false), TaskbarTheme::Dark);
/// assert_eq!(panel_theme(false, false), TaskbarTheme::Light);
/// assert_eq!(panel_theme(false, true), TaskbarTheme::Dark);
/// ```
#[must_use]
pub fn panel_theme(desktop_is_dark: bool, panel_always_dark: bool) -> TaskbarTheme {
    if desktop_is_dark || panel_always_dark {
        TaskbarTheme::Dark
    } else {
        TaskbarTheme::Light
    }
}

/// Renders the TokenMon mark at every offered size for `theme`.
pub fn render_pixmaps(cache: &mut TrayIconCache, theme: TaskbarTheme) -> Vec<Pixmap> {
    PIXMAP_SIZES
        .iter()
        .map(|size| {
            to_pixmap(&cache.get_or_render(&TrayIconRequest {
                content: TrayContent::Mark,
                size: *size,
                theme,
            }))
        })
        .collect()
}

/// A context-menu row for the tray host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Row {
    /// A clickable item.
    Item {
        /// The text shown.
        label: String,
        /// What it does.
        action: MenuAction,
    },
    /// A separator line.
    Separator,
}

/// The menu entries as flat rows, dropping a leading, trailing or doubled
/// separator that would render as an empty line.
///
/// ```
/// use tokenmon_linux::tray_model::{Row, rows};
/// use tokenmon_ui::tray_icon::{MenuAction, MenuEntry};
/// let entries = vec![
///     MenuEntry::Separator,
///     MenuEntry::Item { label: "Quit".into(), action: MenuAction::Quit },
///     MenuEntry::Separator,
///     MenuEntry::Separator,
/// ];
/// assert_eq!(rows(&entries), vec![Row::Item { label: "Quit".into(), action: MenuAction::Quit }]);
/// ```
#[must_use]
pub fn rows(entries: &[MenuEntry]) -> Vec<Row> {
    let mut out: Vec<Row> = Vec::with_capacity(entries.len());
    for entry in entries {
        match entry {
            MenuEntry::Item { label, action } => out.push(Row::Item {
                label: label.clone(),
                action: *action,
            }),
            MenuEntry::Separator => {
                if !matches!(out.last(), None | Some(Row::Separator)) {
                    out.push(Row::Separator);
                }
            }
        }
    }
    if matches!(out.last(), Some(Row::Separator)) {
        out.pop();
    }
    out
}
