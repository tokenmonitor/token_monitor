//! What the desktop decides for the shared shell. Each app implements it.

use slint::Window;
use tokenmon_app::tray::{Rect, TrayData};
use tokenmon_core::AppTheme;
use tokenmon_ui::settings::bind::SettingsWindow;
use tokenmon_ui::tray_icon::MenuEntry;

use crate::panel_window::PanelWindow;

/// The calls [`Ui`](crate::ui::Ui) makes into Linux or Windows. Every method
/// runs on the UI thread.
pub trait ShellPlatform {
    /// The desktop's own dark or light setting.
    fn system_theme(&self) -> AppTheme;

    /// The app theme is now `theme`, or `settings` has just been opened with
    /// it: restyle what Slint does not draw.
    fn theme_changed(&self, theme: AppTheme, settings: Option<&Window>);

    /// Places a panel that is not minimized: beside the tray icon at `anchor`,
    /// or, when the user has `moved` it, where it was left.
    fn place(&self, window: &PanelWindow, anchor: Option<Rect>, moved: bool);

    /// Brings the panel to the front. `true` when it has to be placed again.
    fn raise(&self, window: &PanelWindow) -> bool;

    /// The panel has just been shown.
    fn after_show(&self, window: &PanelWindow, in_taskbar: bool);

    /// Gives the hidden panel a taskbar button or takes it away.
    fn set_taskbar_button(&self, window: &PanelWindow, on: bool);

    /// Applies a change of "Show TokenMon in the taskbar" to a panel on screen.
    /// `true` when it has to be raised again.
    fn restyle_taskbar(&self, window: &PanelWindow, on: bool) -> bool;

    /// Sets what Settings shows differently on this desktop, on every open.
    fn prepare_settings(&self, window: &SettingsWindow);

    /// Redraws the tray icon and tooltip for `data`. `anchor` is where the
    /// icon was last seen and `theme` the theme the app is showing.
    fn refresh_tray(&self, data: &TrayData<'_>, anchor: Option<Rect>, theme: AppTheme);

    /// Replaces the tray's context menu.
    fn set_tray_menu(&self, entries: &[MenuEntry]);

    /// Runs at the end of every tick. `show` opens the panel.
    fn after_tick(&self, show: &dyn Fn());

    /// Asks the user a yes or no question.
    fn confirm(&self, question: &str) -> bool;
}
