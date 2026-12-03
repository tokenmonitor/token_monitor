#![cfg_attr(not(unix), allow(missing_docs))]
#![cfg(unix)]
//! Theme parsers, source precedence and the watcher, with a fake portal and fake sources.

use std::sync::{Arc, Mutex};

use tokenmon_core::AppTheme;
use tokenmon_core::AppTheme::{Dark, Light};
use tokenmon_platform_linux::appearance::SystemSources;
use tokenmon_platform_linux::appearance::portal::color_scheme_from_value;
use tokenmon_platform_linux::appearance::{
    FakePortal, FakeSources, SettingsPortal, ThemeCallback, ThemeWatcher, resolve_theme,
    theme_from_color_scheme, theme_from_gsettings_color_scheme, theme_from_gtk_theme_name,
    theme_from_kdeglobals, unquote_gsettings,
};
use zbus::zvariant::Value;

/// Portal values: 1 is dark, 2 is light, 0 and unknown values express no preference.
#[test]
fn color_scheme_values() {
    assert_eq!(theme_from_color_scheme(1), Some(Dark));
    assert_eq!(theme_from_color_scheme(2), Some(Light));
    assert_eq!(theme_from_color_scheme(0), None);
    assert_eq!(theme_from_color_scheme(7), None);
}

/// GTK theme names are dark when they end in `-dark` or `:dark`, in any case, with spaces trimmed.
#[test]
fn gtk_theme_names() {
    for name in ["Adwaita-dark", "Yaru-DARK", " Adwaita:dark ", "Arc-Dark"] {
        assert_eq!(theme_from_gtk_theme_name(name), Dark, "{name}");
    }
    for name in ["Adwaita", "Yaru", "dark-but-not-suffix-x", "", "Darker"] {
        assert_eq!(theme_from_gtk_theme_name(name), Light, "{name}");
    }
}

/// `gsettings` output is unquoted, and only `prefer-dark` and `prefer-light` express a preference.
#[test]
fn gsettings_output() {
    assert_eq!(unquote_gsettings("'Adwaita-dark'\n"), "Adwaita-dark");
    assert_eq!(unquote_gsettings("plain"), "plain");
    assert_eq!(
        theme_from_gsettings_color_scheme("'prefer-dark'"),
        Some(Dark)
    );
    assert_eq!(
        theme_from_gsettings_color_scheme("'prefer-light'"),
        Some(Light)
    );
    assert_eq!(theme_from_gsettings_color_scheme("'default'"), None);
    assert_eq!(theme_from_gsettings_color_scheme(""), None);
}

/// KDE's ColorScheme is read from `[General]` only; names containing "dark" are dark.
#[test]
fn kdeglobals_color_scheme() {
    assert_eq!(
        theme_from_kdeglobals("[General]\nColorScheme=BreezeDark\n"),
        Some(Dark)
    );
    assert_eq!(
        theme_from_kdeglobals("[General]\nColorScheme = Breeze Dark\n"),
        Some(Dark)
    );
    assert_eq!(
        theme_from_kdeglobals("[General]\nColorScheme=BreezeLight\n"),
        Some(Light)
    );
    assert_eq!(
        theme_from_kdeglobals("[KDE]\nColorScheme=BreezeDark\n"),
        None
    );
    assert_eq!(theme_from_kdeglobals("[General]\nname=x\n"), None);
    assert_eq!(theme_from_kdeglobals(""), None);
}

/// The portal's answer wins over every fallback, but "no preference" defers to them.
#[test]
fn precedence_portal_then_env_then_gsettings_then_kde() {
    let all_dark = FakeSources::default()
        .with_env("GTK_THEME", "Adwaita:dark")
        .with_gsettings(
            "org.gnome.desktop.interface",
            "color-scheme",
            "'prefer-dark'",
        )
        .with_kdeglobals("[General]\nColorScheme=BreezeDark\n");
    assert_eq!(resolve_theme(Some(2), &all_dark), Light);
    assert_eq!(resolve_theme(Some(0), &all_dark), Dark);
    assert_eq!(resolve_theme(None, &all_dark), Dark);

    let gsettings_only = FakeSources::default()
        .with_gsettings(
            "org.gnome.desktop.interface",
            "color-scheme",
            "'prefer-dark'",
        )
        .with_kdeglobals("[General]\nColorScheme=BreezeLight\n");
    assert_eq!(resolve_theme(None, &gsettings_only), Dark);

    let gtk_name = FakeSources::default()
        .with_gsettings("org.gnome.desktop.interface", "color-scheme", "'default'")
        .with_gsettings("org.gnome.desktop.interface", "gtk-theme", "'Yaru-dark'");
    assert_eq!(resolve_theme(None, &gtk_name), Dark);

    let kde_only = FakeSources::default().with_kdeglobals("[General]\nColorScheme=BreezeDark\n");
    assert_eq!(resolve_theme(None, &kde_only), Dark);
}

/// With no information at all the theme is light, and an empty `GTK_THEME` is ignored.
#[test]
fn default_is_light() {
    assert_eq!(resolve_theme(None, &FakeSources::default()), Light);
    let empty_env = FakeSources::default().with_env("GTK_THEME", "");
    assert_eq!(resolve_theme(None, &empty_env), Light);
}

/// The nested variant layer of the portal's `Read` is unwrapped, other types rejected.
#[test]
fn portal_values_are_unwrapped() {
    assert_eq!(color_scheme_from_value(&Value::U32(1)), Some(1));
    let nested = Value::Value(Box::new(Value::Value(Box::new(Value::U32(2)))));
    assert_eq!(color_scheme_from_value(&nested), Some(2));
    assert_eq!(color_scheme_from_value(&Value::Str("x".into())), None);
}

type Seen = Arc<Mutex<Vec<AppTheme>>>;

fn recorder() -> (ThemeCallback, Seen) {
    let seen: Seen = Arc::default();
    let sink = Arc::clone(&seen);
    (Arc::new(move |t| sink.lock().expect("lock").push(t)), seen)
}

fn watcher(portal: Option<Arc<FakePortal>>) -> ThemeWatcher {
    ThemeWatcher::new(
        portal.map(|p| p as Arc<dyn SettingsPortal>),
        Arc::new(FakeSources::default()),
    )
}

/// Starting reports the current theme once; `SettingChanged` reports only real changes.
#[test]
fn watcher_reports_initial_and_changes_once() {
    let portal = Arc::new(FakePortal::new(Some(2)));
    let w = watcher(Some(Arc::clone(&portal)));
    let (cb, seen) = recorder();
    w.start(&cb);
    portal.set(2);
    portal.set(1);
    portal.set(1);
    portal.set(2);
    assert_eq!(*seen.lock().expect("lock"), vec![Light, Dark, Light]);
}

/// A portal that fails to answer falls back to the other sources, and `refresh` picks up changes.
#[test]
fn watcher_without_portal_uses_fallbacks_and_refresh() {
    let w = watcher(None);
    let (cb, seen) = recorder();
    w.start(&cb);
    w.refresh(&cb);
    assert_eq!(*seen.lock().expect("lock"), vec![Light]);
    assert_eq!(w.current(), Light);
}

/// `current` re-reads the portal so a caller can poll it without a subscription.
#[test]
fn current_reads_the_portal() {
    let portal = Arc::new(FakePortal::new(Some(1)));
    let w = watcher(Some(Arc::clone(&portal)));
    assert_eq!(w.current(), Dark);
}

/// System sources read `kdeglobals` from the given path and nothing from a missing file.
#[test]
fn system_sources_read_kdeglobals_file() {
    use tokenmon_platform_linux::appearance::ThemeSources;
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("kdeglobals");
    let sources = SystemSources::new(&path);
    assert_eq!(sources.kdeglobals(), None);
    std::fs::write(&path, "[General]\nColorScheme=BreezeDark\n").expect("write");
    assert_eq!(
        sources
            .kdeglobals()
            .as_deref()
            .and_then(theme_from_kdeglobals),
        Some(Dark)
    );
}

/// A portal that errors on read defers to the fallback sources instead of forcing light.
#[test]
fn failing_portal_falls_back_to_sources() {
    let portal: Arc<dyn SettingsPortal> = Arc::new(FakePortal::new(None));
    let sources = FakeSources::default().with_env("GTK_THEME", "Adwaita:dark");
    let w = ThemeWatcher::new(Some(portal), Arc::new(sources));
    let (cb, seen) = recorder();
    w.start(&cb);
    assert_eq!(*seen.lock().expect("lock"), vec![Dark]);
}
