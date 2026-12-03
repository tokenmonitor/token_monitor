#![cfg_attr(not(unix), allow(missing_docs))]
#![cfg(unix)]
#![allow(missing_docs)]

use tokenmon_linux::tray_model::{PIXMAP_SIZES, Row, panel_theme, render_pixmaps, rows, to_pixmap};
use tokenmon_ui::tray_icon::{
    MenuAction, MenuEntry, TaskbarTheme, TrayBitmap, TrayIconCache, TrayIconSize,
};

/// Straight RGBA becomes alpha-first bytes, pixel by pixel, in row order.
#[test]
fn test_rgba_converts_to_argb_network_order() {
    let bitmap = TrayBitmap {
        size: 2,
        rgba: vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16],
    };
    let pixmap = to_pixmap(&bitmap);
    assert_eq!(pixmap.size, 2);
    assert_eq!(
        pixmap.argb,
        vec![4, 1, 2, 3, 8, 5, 6, 7, 12, 9, 10, 11, 16, 13, 14, 15]
    );
}

/// Every offered size is rendered square with a full byte buffer.
#[test]
fn test_every_offered_size_renders_square_with_full_buffers() {
    let mut cache = TrayIconCache::default();
    let dark = render_pixmaps(&mut cache, TaskbarTheme::Dark);
    assert_eq!(dark.len(), PIXMAP_SIZES.len());
    for (pixmap, size) in dark.iter().zip(PIXMAP_SIZES) {
        let px = i32::try_from(size.pixels()).expect("small size");
        assert_eq!(pixmap.size, px);
        assert_eq!(pixmap.argb.len(), (px * px * 4) as usize);
    }
    assert!(PIXMAP_SIZES.contains(&TrayIconSize::Px32));
}

/// GNOME's bar is always dark; elsewhere the panel follows the desktop.
#[test]
fn test_panel_theme_rules() {
    assert_eq!(panel_theme(false, true), TaskbarTheme::Dark);
    assert_eq!(panel_theme(true, false), TaskbarTheme::Dark);
    assert_eq!(panel_theme(false, false), TaskbarTheme::Light);
}

/// Separators at the edges or doubled up are dropped so no empty line shows.
#[test]
fn test_menu_rows_drop_stray_separators() {
    let item = |label: &str, action| MenuEntry::Item {
        label: label.into(),
        action,
    };
    let entries = vec![
        MenuEntry::Separator,
        item("Overview", MenuAction::OpenOverview),
        MenuEntry::Separator,
        MenuEntry::Separator,
        item("Quit", MenuAction::Quit),
        MenuEntry::Separator,
    ];
    let got = rows(&entries);
    assert_eq!(got.len(), 3);
    assert!(matches!(got[1], Row::Separator));
    assert!(matches!(
        &got[2],
        Row::Item {
            action: MenuAction::Quit,
            ..
        }
    ));
}
