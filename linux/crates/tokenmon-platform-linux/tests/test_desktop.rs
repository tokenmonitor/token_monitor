#![cfg_attr(not(unix), allow(missing_docs))]
#![cfg(unix)]
//! Desktop and session detection from environment variables, table driven.

use std::collections::HashMap;

use tokenmon_platform_linux::desktop::{
    DesktopEnvironment as D, PortalBackend, SessionType as S, TrayExpectation, detect,
};

fn info(pairs: &[(&str, &str)]) -> tokenmon_platform_linux::desktop::DesktopInfo {
    let map: HashMap<String, String> = pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect();
    detect(&|k| map.get(k).cloned())
}

/// Each real-world `XDG_CURRENT_DESKTOP` value maps to the right desktop,
/// including the derivatives that also list GNOME.
#[test]
fn current_desktop_values_map_to_desktops() {
    let table: &[(&str, D)] = &[
        ("ubuntu:GNOME", D::Gnome),
        ("GNOME", D::Gnome),
        ("GNOME-Classic:GNOME", D::Gnome),
        ("KDE", D::Kde),
        ("X-Cinnamon", D::Cinnamon),
        ("XFCE", D::Xfce),
        ("LXQt", D::Lxqt),
        ("MATE", D::Mate),
        ("Budgie:GNOME", D::Budgie),
        ("COSMIC", D::Cosmic),
        ("Unity:Unity7:ubuntu", D::Unity),
        ("pantheon", D::Pantheon),
        ("DEEPIN", D::Deepin),
        ("sway", D::Other),
        ("", D::Other),
    ];
    for (value, expected) in table {
        let got = info(&[("XDG_CURRENT_DESKTOP", value)]).desktop;
        assert_eq!(got, *expected, "XDG_CURRENT_DESKTOP={value:?}");
    }
}

/// With no `XDG_CURRENT_DESKTOP`, the session names identify the desktop.
#[test]
fn session_names_are_the_fallback() {
    assert_eq!(info(&[("DESKTOP_SESSION", "plasma")]).desktop, D::Kde);
    assert_eq!(info(&[("GDMSESSION", "cinnamon")]).desktop, D::Cinnamon);
    assert_eq!(
        info(&[("DESKTOP_SESSION", "budgie-desktop")]).desktop,
        D::Budgie
    );
    assert_eq!(
        info(&[("DESKTOP_SESSION", "ubuntu-wayland")]).desktop,
        D::Gnome
    );
    assert_eq!(info(&[("DESKTOP_SESSION", "mystery")]).desktop, D::Other);
}

/// `XDG_CURRENT_DESKTOP` wins over the session variables.
#[test]
fn current_desktop_beats_session_variables() {
    let i = info(&[
        ("XDG_CURRENT_DESKTOP", "XFCE"),
        ("DESKTOP_SESSION", "gnome"),
    ]);
    assert_eq!(i.desktop, D::Xfce);
}

/// Matching ignores case and the `X-` prefix.
#[test]
fn matching_is_case_insensitive() {
    assert_eq!(
        info(&[("XDG_CURRENT_DESKTOP", "x-cinnamon")]).desktop,
        D::Cinnamon
    );
    assert_eq!(info(&[("XDG_CURRENT_DESKTOP", "kde")]).desktop, D::Kde);
}

/// Session type follows `XDG_SESSION_TYPE`, then `WAYLAND_DISPLAY`, then `DISPLAY`.
#[test]
fn session_type_resolution_order() {
    assert_eq!(info(&[("XDG_SESSION_TYPE", "wayland")]).session, S::Wayland);
    assert_eq!(
        info(&[
            ("XDG_SESSION_TYPE", "X11"),
            ("WAYLAND_DISPLAY", "wayland-0")
        ])
        .session,
        S::X11
    );
    assert_eq!(
        info(&[
            ("XDG_SESSION_TYPE", "tty"),
            ("WAYLAND_DISPLAY", "wayland-0")
        ])
        .session,
        S::Wayland
    );
    assert_eq!(info(&[("DISPLAY", ":0")]).session, S::X11);
    assert_eq!(
        info(&[("WAYLAND_DISPLAY", ""), ("DISPLAY", "")]).session,
        S::Unknown
    );
}

/// GNOME needs the AppIndicator extension and names its package; Cinnamon uses the
/// XApp applet; KDE and Xfce host icons natively.
#[test]
fn tray_expectations_per_desktop() {
    let gnome = info(&[("XDG_CURRENT_DESKTOP", "ubuntu:GNOME")]).capabilities;
    assert_eq!(gnome.tray, TrayExpectation::NeedsAppIndicatorExtension);
    assert_eq!(
        gnome.tray_package(),
        Some("gnome-shell-extension-appindicator")
    );
    let cinnamon = info(&[("XDG_CURRENT_DESKTOP", "X-Cinnamon")]).capabilities;
    assert_eq!(cinnamon.tray, TrayExpectation::XAppApplet);
    assert_eq!(cinnamon.tray_package(), None);
    for name in ["KDE", "XFCE", "LXQt", "MATE", "Budgie:GNOME", "COSMIC"] {
        let c = info(&[("XDG_CURRENT_DESKTOP", name)]).capabilities;
        assert_eq!(c.tray, TrayExpectation::NativeSni, "{name}");
    }
    assert_eq!(info(&[]).capabilities.tray, TrayExpectation::Unknown);
}

/// Window placement is allowed on X11 and refused on Wayland, on every desktop.
#[test]
fn window_positioning_depends_on_session_type() {
    let x11 = info(&[("XDG_CURRENT_DESKTOP", "KDE"), ("XDG_SESSION_TYPE", "x11")]);
    let wl = info(&[
        ("XDG_CURRENT_DESKTOP", "KDE"),
        ("XDG_SESSION_TYPE", "wayland"),
    ]);
    assert!(x11.capabilities.can_position_windows);
    assert!(!wl.capabilities.can_position_windows);
    assert!(info(&[]).capabilities.can_position_windows);
}

/// The expected portal backend follows the desktop.
#[test]
fn portal_backend_hints() {
    let backend = |d: &str| info(&[("XDG_CURRENT_DESKTOP", d)]).capabilities.portal;
    assert_eq!(backend("GNOME"), PortalBackend::Gnome);
    assert_eq!(backend("KDE"), PortalBackend::Kde);
    assert_eq!(backend("COSMIC"), PortalBackend::Cosmic);
    assert_eq!(backend("LXQt"), PortalBackend::Lxqt);
    assert_eq!(backend("XFCE"), PortalBackend::Gtk);
    assert_eq!(backend("foo"), PortalBackend::Unknown);
}

/// Complete scenarios for the support matrix: Ubuntu, Fedora, KDE, Cinnamon,
/// Xfce, LXQt, MATE, Budgie, COSMIC and an unknown desktop.
#[test]
fn support_matrix_scenarios() {
    let ubuntu = info(&[
        ("XDG_CURRENT_DESKTOP", "ubuntu:GNOME"),
        ("XDG_SESSION_TYPE", "wayland"),
        ("WAYLAND_DISPLAY", "wayland-0"),
    ]);
    assert_eq!((ubuntu.desktop, ubuntu.session), (D::Gnome, S::Wayland));
    let fedora = info(&[
        ("XDG_CURRENT_DESKTOP", "GNOME"),
        ("XDG_SESSION_TYPE", "wayland"),
    ]);
    assert_eq!(fedora.desktop, D::Gnome);
    let mint = info(&[
        ("XDG_CURRENT_DESKTOP", "X-Cinnamon"),
        ("XDG_SESSION_TYPE", "x11"),
        ("DISPLAY", ":0"),
    ]);
    assert_eq!((mint.desktop, mint.session), (D::Cinnamon, S::X11));
    let budgie = info(&[("XDG_CURRENT_DESKTOP", "Budgie:GNOME"), ("DISPLAY", ":0")]);
    assert_eq!((budgie.desktop, budgie.session), (D::Budgie, S::X11));
    let unknown = info(&[("XDG_CURRENT_DESKTOP", "weird"), ("DISPLAY", ":0")]);
    assert_eq!(unknown.desktop, D::Other);
    assert_eq!(D::Kde.to_string(), "KDE Plasma");
}
