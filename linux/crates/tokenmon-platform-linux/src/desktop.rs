//! Desktop environment and session detection from environment variables.
//!
//! [`detect`] reads `XDG_CURRENT_DESKTOP` (a colon list such as
//! `ubuntu:GNOME`), `DESKTOP_SESSION`, `GDMSESSION`, `XDG_SESSION_TYPE`,
//! `WAYLAND_DISPLAY` and `DISPLAY` through an injected lookup and returns a
//! [`DesktopInfo`]: which desktop, X11 or Wayland, and the [`Capabilities`]
//! the UI decides on (what tray to expect, whether windows can be placed,
//! which portal backend should answer). The same table drives the support
//! matrix in the docs.

use std::fmt;

/// The desktop environment the user is logged in to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DesktopEnvironment {
    /// GNOME Shell (also Ubuntu, Fedora Workstation, Pop!_OS GNOME).
    Gnome,
    /// KDE Plasma.
    Kde,
    /// Cinnamon (Linux Mint).
    Cinnamon,
    /// Xfce.
    Xfce,
    /// LXQt.
    Lxqt,
    /// MATE.
    Mate,
    /// Budgie.
    Budgie,
    /// COSMIC (System76).
    Cosmic,
    /// Unity (legacy Ubuntu).
    Unity,
    /// Pantheon (elementary OS).
    Pantheon,
    /// Deepin.
    Deepin,
    /// Anything else, including window-manager-only sessions.
    Other,
}

/// Display server protocol of the session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SessionType {
    /// X11 / Xorg.
    X11,
    /// Wayland.
    Wayland,
    /// Neither could be determined (a tty, or no display variables).
    Unknown,
}

/// How a tray icon will show up on this desktop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TrayExpectation {
    /// The shell hosts StatusNotifierItem icons itself.
    NativeSni,
    /// GNOME Shell shows no tray icons without the AppIndicator extension.
    NeedsAppIndicatorExtension,
    /// Cinnamon shows them through the XApp status applet.
    XAppApplet,
    /// Unknown; assume the icon may not be visible and keep a window route.
    Unknown,
}

/// The xdg-desktop-portal backend that should be answering on this desktop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PortalBackend {
    /// `xdg-desktop-portal-gnome`.
    Gnome,
    /// `xdg-desktop-portal-kde`.
    Kde,
    /// `xdg-desktop-portal-cosmic`.
    Cosmic,
    /// `xdg-desktop-portal-lxqt`.
    Lxqt,
    /// `xdg-desktop-portal-gtk`, the generic fallback for GTK-based desktops.
    Gtk,
    /// No known backend; portal calls may fail.
    Unknown,
}

/// What this desktop lets TokenMon do, for UX decisions and the support matrix.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Capabilities {
    /// How the tray icon is expected to appear.
    pub tray: TrayExpectation,
    /// Whether the app may place its panel at an absolute screen position
    /// (X11 yes; Wayland compositors do not allow it).
    pub can_position_windows: bool,
    /// The portal backend that should provide the Settings interface.
    pub portal: PortalBackend,
}

impl Capabilities {
    /// The distribution package that adds a missing tray, when there is one.
    ///
    /// ```
    /// use tokenmon_platform_linux::desktop::{Capabilities, DesktopEnvironment, SessionType};
    /// let c = Capabilities::for_desktop(DesktopEnvironment::Gnome, SessionType::Wayland);
    /// assert_eq!(c.tray_package(), Some("gnome-shell-extension-appindicator"));
    /// ```
    #[must_use]
    pub const fn tray_package(&self) -> Option<&'static str> {
        match self.tray {
            TrayExpectation::NeedsAppIndicatorExtension => {
                Some("gnome-shell-extension-appindicator")
            }
            _ => None,
        }
    }

    /// Capabilities of `desktop` running a `session` of the given type.
    #[must_use]
    pub const fn for_desktop(desktop: DesktopEnvironment, session: SessionType) -> Self {
        use DesktopEnvironment as D;
        let tray = match desktop {
            D::Gnome => TrayExpectation::NeedsAppIndicatorExtension,
            D::Cinnamon => TrayExpectation::XAppApplet,
            D::Kde | D::Xfce | D::Lxqt | D::Mate | D::Budgie | D::Cosmic | D::Unity | D::Deepin => {
                TrayExpectation::NativeSni
            }
            D::Pantheon | D::Other => TrayExpectation::Unknown,
        };
        let portal = match desktop {
            D::Gnome => PortalBackend::Gnome,
            D::Kde => PortalBackend::Kde,
            D::Cosmic => PortalBackend::Cosmic,
            D::Lxqt => PortalBackend::Lxqt,
            D::Cinnamon | D::Xfce | D::Mate | D::Budgie | D::Unity | D::Pantheon => {
                PortalBackend::Gtk
            }
            D::Deepin | D::Other => PortalBackend::Unknown,
        };
        Self {
            tray,
            can_position_windows: !matches!(session, SessionType::Wayland),
            portal,
        }
    }
}

/// The detected desktop, session type and what follows from them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DesktopInfo {
    /// The desktop environment.
    pub desktop: DesktopEnvironment,
    /// X11 or Wayland.
    pub session: SessionType,
    /// What the desktop supports.
    pub capabilities: Capabilities,
}

impl fmt::Display for DesktopEnvironment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Gnome => "GNOME",
            Self::Kde => "KDE Plasma",
            Self::Cinnamon => "Cinnamon",
            Self::Xfce => "Xfce",
            Self::Lxqt => "LXQt",
            Self::Mate => "MATE",
            Self::Budgie => "Budgie",
            Self::Cosmic => "COSMIC",
            Self::Unity => "Unity",
            Self::Pantheon => "Pantheon",
            Self::Deepin => "Deepin",
            Self::Other => "Other",
        })
    }
}

/// Matches one token of `XDG_CURRENT_DESKTOP` or a session name.
fn match_token(token: &str) -> Option<DesktopEnvironment> {
    use DesktopEnvironment as D;
    let t = token.trim().to_ascii_lowercase();
    let t = t.strip_prefix("x-").unwrap_or(&t);
    match t {
        "budgie" | "budgie-desktop" => Some(D::Budgie),
        "cosmic" | "cosmic-session" => Some(D::Cosmic),
        "kde" | "plasma" | "plasmawayland" | "plasmax11" => Some(D::Kde),
        "cinnamon" | "cinnamon2d" => Some(D::Cinnamon),
        "xfce" | "xubuntu" => Some(D::Xfce),
        "lxqt" | "lubuntu" => Some(D::Lxqt),
        "mate" => Some(D::Mate),
        "unity" | "unity7" => Some(D::Unity),
        "pantheon" => Some(D::Pantheon),
        "deepin" | "dde" => Some(D::Deepin),
        "gnome" | "gnome-xorg" | "gnome-wayland" | "gnome-classic" | "ubuntu" | "ubuntu-xorg"
        | "ubuntu-wayland" => Some(D::Gnome),
        _ => None,
    }
}

/// Picks the desktop from a colon list: a specific desktop beats the generic
/// `GNOME` token that derivatives (Budgie, Unity, Ubuntu) also list.
fn from_list(list: &str) -> Option<DesktopEnvironment> {
    let found: Vec<DesktopEnvironment> = list.split(':').filter_map(match_token).collect();
    found
        .iter()
        .copied()
        .find(|d| *d != DesktopEnvironment::Gnome)
        .or_else(|| found.first().copied())
}

/// The desktop environment named by the variables, [`DesktopEnvironment::Other`]
/// when none matches.
pub fn detect_desktop(get: &dyn Fn(&str) -> Option<String>) -> DesktopEnvironment {
    ["XDG_CURRENT_DESKTOP", "DESKTOP_SESSION", "GDMSESSION"]
        .iter()
        .filter_map(|k| get(k))
        .find_map(|v| from_list(&v))
        .unwrap_or(DesktopEnvironment::Other)
}

/// X11 or Wayland: `XDG_SESSION_TYPE` first, then `WAYLAND_DISPLAY`, then `DISPLAY`.
pub fn detect_session(get: &dyn Fn(&str) -> Option<String>) -> SessionType {
    let non_empty = |k: &str| get(k).filter(|v| !v.is_empty());
    match non_empty("XDG_SESSION_TYPE")
        .map(|v| v.to_ascii_lowercase())
        .as_deref()
    {
        Some("wayland") => return SessionType::Wayland,
        Some("x11") => return SessionType::X11,
        _ => {}
    }
    if non_empty("WAYLAND_DISPLAY").is_some() {
        SessionType::Wayland
    } else if non_empty("DISPLAY").is_some() {
        SessionType::X11
    } else {
        SessionType::Unknown
    }
}

/// Detects the desktop, session and capabilities from an environment lookup.
///
/// # Examples
///
/// ```
/// use tokenmon_platform_linux::desktop::{detect, DesktopEnvironment, SessionType};
///
/// let env = |k: &str| match k {
///     "XDG_CURRENT_DESKTOP" => Some("ubuntu:GNOME".to_owned()),
///     "XDG_SESSION_TYPE" => Some("wayland".to_owned()),
///     _ => None,
/// };
/// let info = detect(&env);
/// assert_eq!(info.desktop, DesktopEnvironment::Gnome);
/// assert_eq!(info.session, SessionType::Wayland);
/// assert!(!info.capabilities.can_position_windows);
/// ```
pub fn detect(get: &dyn Fn(&str) -> Option<String>) -> DesktopInfo {
    let desktop = detect_desktop(get);
    let session = detect_session(get);
    DesktopInfo {
        desktop,
        session,
        capabilities: Capabilities::for_desktop(desktop, session),
    }
}

/// [`detect`] on the process environment.
pub fn detect_from_process() -> DesktopInfo {
    detect(&|k| std::env::var(k).ok())
}
