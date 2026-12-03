//! The status-notifier tray icon (KDE, Xfce, LXQt, MATE, Budgie, COSMIC, Cinnamon's
//! XApp applet, GNOME with the AppIndicator extension). Decisions are in
//! [`crate::tray_model`] and `tokenmon_app::tray`; this only speaks the
//! protocol through `ksni` and reports clicks back to the UI thread.

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

use ksni::menu::StandardItem;
use ksni::{Handle, MenuItem, OfflineReason, ToolTip, Tray, TrayMethods};
use tokenmon_app::tray::TrayBackend;
use tokenmon_ui::tray_icon::{MenuAction, TaskbarTheme, TrayBitmap, TrayIconCache};

use crate::tray_model::{Pixmap, Row, render_pixmaps};

/// Whether a tray host (a StatusNotifierWatcher) is listening.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostState {
    /// Not known yet (just started).
    Unknown,
    /// A host is showing the icon.
    Online,
    /// No host: the desktop has no tray (GNOME without the extension).
    Offline,
}

/// Shared flag the tray service writes and the UI tick reads.
#[derive(Debug, Default, Clone)]
pub struct HostWatch(Arc<AtomicU8>);

impl HostWatch {
    /// The current state.
    pub fn get(&self) -> HostState {
        match self.0.load(Ordering::Relaxed) {
            1 => HostState::Online,
            2 => HostState::Offline,
            _ => HostState::Unknown,
        }
    }

    fn set(&self, state: HostState) {
        self.0.store(
            match state {
                HostState::Unknown => 0,
                HostState::Online => 1,
                HostState::Offline => 2,
            },
            Ordering::Relaxed,
        );
    }
}

/// Callbacks into the UI. They run on the tray service's task, so they only
/// post work to the UI thread.
pub struct TrayCallbacks {
    /// The icon was activated (left click) at screen position `(x, y)`.
    pub activate: Box<dyn Fn(i32, i32) + Send + Sync>,
    /// A menu item was chosen.
    pub menu: Box<dyn Fn(MenuAction) + Send + Sync>,
}

/// The tray as the protocol sees it.
pub struct TokenTray {
    pixmaps: Vec<Pixmap>,
    tooltip: String,
    rows: Vec<Row>,
    callbacks: Arc<TrayCallbacks>,
    watch: HostWatch,
}

impl Tray for TokenTray {
    fn id(&self) -> String {
        "tokenmon".to_owned()
    }

    fn title(&self) -> String {
        "TokenMon".to_owned()
    }

    fn icon_name(&self) -> String {
        // Fallback for hosts that ignore the pixmaps: the installed app icon.
        "tokenmon".to_owned()
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        self.pixmaps
            .iter()
            .map(|p| ksni::Icon {
                width: p.size,
                height: p.size,
                data: p.argb.clone(),
            })
            .collect()
    }

    fn tool_tip(&self) -> ToolTip {
        ToolTip {
            title: "TokenMon".to_owned(),
            description: self.tooltip.clone(),
            icon_name: "tokenmon".to_owned(),
            icon_pixmap: Vec::new(),
        }
    }

    fn activate(&mut self, x: i32, y: i32) {
        (self.callbacks.activate)(x, y);
    }

    fn secondary_activate(&mut self, x: i32, y: i32) {
        (self.callbacks.activate)(x, y);
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        self.rows
            .iter()
            .map(|row| match row {
                Row::Item { label, action } => {
                    let action = *action;
                    StandardItem {
                        label: label.clone(),
                        activate: Box::new(move |tray: &mut Self| (tray.callbacks.menu)(action)),
                        ..Default::default()
                    }
                    .into()
                }
                Row::Separator => MenuItem::Separator,
            })
            .collect()
    }

    fn watcher_online(&self) {
        self.watch.set(HostState::Online);
    }

    fn watcher_offline(&self, reason: OfflineReason) -> bool {
        tracing::warn!(?reason, "no status notifier host is listening");
        self.watch.set(HostState::Offline);
        // Keep running: the host may appear later (login before the shell is up).
        true
    }
}

/// The running tray, driven from the UI thread.
pub struct LinuxTray {
    handle: Handle<TokenTray>,
    runtime: tokio::runtime::Handle,
    cache: TrayIconCache,
    theme: TaskbarTheme,
}

/// Starts the tray service; `watch` reports whether a host is listening. A missing host is not an error: the icon appears when one does.
///
/// # Errors
/// The D-Bus session bus cannot be reached.
pub fn spawn(
    runtime: &tokio::runtime::Handle,
    rows: Vec<Row>,
    theme: TaskbarTheme,
    callbacks: TrayCallbacks,
    watch: &HostWatch,
) -> Result<LinuxTray, ksni::Error> {
    let mut cache = TrayIconCache::default();
    let tray = TokenTray {
        pixmaps: render_pixmaps(&mut cache, theme),
        tooltip: "TokenMon".to_owned(),
        rows,
        callbacks: Arc::new(callbacks),
        watch: watch.clone(),
    };
    let handle = runtime.block_on(tray.assume_sni_available(true).spawn())?;
    Ok(LinuxTray {
        handle,
        runtime: runtime.clone(),
        cache,
        theme,
    })
}

impl LinuxTray {
    /// Replaces the context menu.
    pub fn set_rows(&self, rows: Vec<Row>) {
        let handle = self.handle.clone();
        self.runtime.spawn(async move {
            let _ = handle.update(|t| t.rows = rows).await;
        });
    }

    /// Redraws the icon for another panel theme.
    pub fn set_theme(&mut self, theme: TaskbarTheme) {
        if theme == self.theme {
            return;
        }
        self.theme = theme;
        let pixmaps = render_pixmaps(&mut self.cache, theme);
        let handle = self.handle.clone();
        self.runtime.spawn(async move {
            let _ = handle.update(|t| t.pixmaps = pixmaps).await;
        });
    }

    /// Stops the service and drops the icon.
    pub fn shutdown(self) {
        let handle = self.handle;
        self.runtime
            .block_on(async move { handle.shutdown().await });
    }
}

/// What the tray controller drives: tooltip updates for the running tray.
pub struct TrayProxy {
    handle: Handle<TokenTray>,
    runtime: tokio::runtime::Handle,
}

impl LinuxTray {
    /// A backend for `TrayController` that shares this tray.
    pub fn proxy(&self) -> TrayProxy {
        TrayProxy {
            handle: self.handle.clone(),
            runtime: self.runtime.clone(),
        }
    }
}

impl TrayBackend for TrayProxy {
    fn update(&mut self, _bitmap: &TrayBitmap, tooltip: &str) -> bool {
        // The controller picks one bitmap size; the tray offers every size
        // itself so the host chooses, and takes the tooltip from here.
        let tooltip = tooltip.to_owned();
        let handle = self.handle.clone();
        self.runtime.spawn(async move {
            let _ = handle.update(|t| t.tooltip = tooltip).await;
        });
        !self.handle.is_closed()
    }
}
