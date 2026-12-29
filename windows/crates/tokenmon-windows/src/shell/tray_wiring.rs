//! Tray icon wiring: the real tray icon and its click and menu events. Windows
//! glue only; every decision is in `tokenmon_app::tray`,
//! `tokenmon_app::placement` and `tokenmon_app::panel`.

use super::{
    Duration, Icon, Menu, MenuAction, MenuEntry, MenuEvent, MenuItem, MouseButton,
    MouseButtonState, PredefinedMenuItem, Rc, Rect, StartupFailure, TRAY_ATTEMPTS, TrayBackend,
    TrayBitmap, TrayController, TrayIcon, TrayIconBuilder, TrayIconEvent, Ui, WindowsShell, center,
    context_menu, debug_panel, display, menu_command, resolve_anchor, retry, system, with_ui,
};

/// Drives the real tray icon.
pub(super) struct TrayIconBackend(pub(super) TrayIcon);

impl TrayBackend for TrayIconBackend {
    fn update(&mut self, bitmap: &TrayBitmap, tooltip: &str) -> bool {
        let icon = match Icon::from_rgba(bitmap.rgba.clone(), bitmap.size, bitmap.size) {
            Ok(icon) => icon,
            Err(e) => {
                tracing::warn!(error = %e, "tray icon bitmap rejected");
                return false;
            }
        };
        // Both are attempted; a failure of either is retried on the next tick.
        let icon_set = self.0.set_icon(Some(icon));
        let tip_set = self.0.set_tooltip(Some(tooltip));
        for e in [icon_set.as_ref().err(), tip_set.as_ref().err()]
            .into_iter()
            .flatten()
        {
            tracing::warn!(error = %e, "tray icon update failed; will retry");
        }
        icon_set.is_ok() && tip_set.is_ok()
    }
}

pub(super) fn tray_menu(entries: &[MenuEntry]) -> Menu {
    let menu = Menu::new();
    for entry in entries {
        match entry {
            MenuEntry::Item { label, action } => {
                let _ = menu.append(&MenuItem::with_id(
                    action.id().to_string(),
                    label,
                    true,
                    None,
                ));
            }
            MenuEntry::Separator => {
                let _ = menu.append(&PredefinedMenuItem::separator());
            }
        }
    }
    menu
}

/// Creates the tray icon and routes its clicks and menu.
///
/// # Errors
/// [`StartupFailure::Tray`] when the icon cannot be created after retries.
pub(super) fn wire_tray(
    ui: &Rc<Ui>,
    shell: &WindowsShell,
    show_panel: bool,
) -> Result<(), StartupFailure> {
    let settings = ui.app.settings.snapshot();
    let entries = context_menu(&settings);
    let build = || -> Result<TrayIcon, String> {
        let icon = Icon::from_rgba(vec![0; 16 * 16 * 4], 16, 16).map_err(|e| e.to_string())?;
        TrayIconBuilder::new()
            .with_icon(icon)
            .with_tooltip("TokenMon")
            .with_menu(Box::new(tray_menu(&entries)))
            .with_menu_on_left_click(false)
            .build()
            .map_err(|e| e.to_string())
    };
    let tray = retry(
        TRAY_ATTEMPTS,
        |failures| {
            tracing::warn!(failures, "tray icon not created yet; retrying");
            std::thread::sleep(Duration::from_secs(1));
        },
        build,
    )
    .map_err(StartupFailure::Tray)?;

    // Any tray event tells where the icon is; a left click toggles the panel.
    TrayIconEvent::set_event_handler(Some(|event: TrayIconEvent| {
        #[derive(Clone, Copy)]
        enum Phase {
            Hover,
            Press,
            Release,
        }
        let (rect, phase) = match &event {
            TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Down,
                rect,
                ..
            } => (*rect, Phase::Press),
            TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                rect,
                ..
            } => (*rect, Phase::Release),
            TrayIconEvent::Click { rect, .. }
            | TrayIconEvent::Enter { rect, .. }
            | TrayIconEvent::Move { rect, .. }
            | TrayIconEvent::Leave { rect, .. } => (*rect, Phase::Hover),
            _ => return,
        };
        // Resolved now, while the overflow flyout (if the icon lives there)
        // is still open: an icon inside it anchors to the notification area.
        let icon = Rect {
            x: rect.position.x as i32,
            y: rect.position.y as i32,
            width: i32::try_from(rect.size.width).unwrap_or(0),
            height: i32::try_from(rect.size.height).unwrap_or(0),
        };
        let probe = display::monitor_at(center(icon).0, center(icon).1);
        let overflow = system::overflow_flyout_rect();
        let notify = system::notification_area_rect();
        let (anchor, source) = resolve_anchor(
            Some(icon),
            overflow,
            notify,
            probe.monitor,
            probe.work,
            probe.dpi,
        );
        if debug_panel() && !matches!(phase, Phase::Hover) {
            tracing::info!(
                ?icon,
                ?overflow,
                ?notify,
                ?anchor,
                ?source,
                dpi = probe.dpi,
                "panel: tray event anchor"
            );
        }
        with_ui(move |ui| {
            ui.set_anchor(anchor);
            match phase {
                Phase::Hover => {}
                Phase::Press => {
                    let action = ui.tray_press();
                    if debug_panel() {
                        tracing::info!(?action, "panel: tray press");
                    }
                }
                Phase::Release => ui.tray_release(),
            }
        });
    }));

    // Right-click menu actions.
    MenuEvent::set_event_handler(Some(|event: MenuEvent| {
        let Some(action) = event.id.0.parse().ok().and_then(MenuAction::from_id) else {
            return;
        };
        with_ui(move |ui| ui.run_command(menu_command(action)));
    }));

    *shell.tray.borrow_mut() = Some(TrayController::new(TrayIconBackend(tray)));
    ui.start_ticking(entries);

    if show_panel {
        ui.show_selected();
    }
    Ok(())
}
