//! The one panel window (issue #81): every provider tab is a body inside a
//! single Slint window, so the shell treats a tab switch as "apply this view
//! to the window and select that body".

use std::rc::Rc;

use slint::ComponentHandle;
use tokenmon_core::AppTheme;
use tokenmon_ui::panels::common::UpdatePillVm;
use tokenmon_ui::panels::switcher::RowVm;
use tokenmon_ui::panels::{bridge, events, ui};

use tokenmon_app::panel::PanelView;

/// The panel's width in logical pixels (`PanelWindow` in the UI crate).
pub const PANEL_WIDTH_DIP: f32 = 420.0;

/// The panel window, whichever provider it shows.
pub struct PanelWindow {
    window: ui::PanelWindow,
}

impl PanelWindow {
    /// Creates the window, routes every body's actions to `handler` and the
    /// close button to `on_close`. Dragging the handle beside the close button
    /// moves the window and sets `moved`, so it is no longer re-anchored to the
    /// tray icon.
    pub fn create(
        handler: &events::PanelHandler,
        on_close: &Rc<dyn Fn()>,
        moved: Rc<std::cell::Cell<bool>>,
    ) -> Result<Self, slint::PlatformError> {
        let window = ui::PanelWindow::new()?;
        tokenmon_ui::i18n::reapply();
        events::connect_all(&window, handler);
        window.set_closable(true);
        window.set_movable(true);
        let weak = window.as_weak();
        window.on_begin_move(move || {
            use slint::winit_030::WinitWindowAccessor;
            if let Some(panel) = weak.upgrade()
                && panel
                    .window()
                    .with_winit_window(|native| native.drag_window().is_ok())
                    == Some(true)
            {
                moved.set(true);
            }
        });
        let close = Rc::clone(on_close);
        window.on_close_panel(move || close());
        // Alt+F4 closes it like its close button (minimized to the taskbar
        // while "Show TokenMon in the taskbar" is on).
        let close = Rc::clone(on_close);
        window.window().on_close_requested(move || {
            close();
            slint::CloseRequestResponse::KeepWindowShown
        });
        Ok(Self { window })
    }

    /// The Slint window.
    pub fn window(&self) -> &slint::Window {
        self.window.window()
    }

    /// Whether it is on screen.
    pub fn is_visible(&self) -> bool {
        self.window().is_visible()
    }

    /// Shows it.
    pub fn show(&self) {
        let _ = self.window.show();
    }

    /// Whether the system reports it minimized (false when it cannot tell, as
    /// on Wayland).
    pub fn is_minimized(&self) -> bool {
        use slint::winit_030::WinitWindowAccessor;
        self.window()
            .with_winit_window(slint::winit_030::winit::window::Window::is_minimized)
            .flatten()
            .unwrap_or(false)
    }

    /// Minimizes it to the taskbar (`true`) or restores it.
    pub fn set_minimized(&self, on: bool) {
        use slint::winit_030::WinitWindowAccessor;
        self.window()
            .with_winit_window(|native| native.set_minimized(on));
    }

    /// The size the layout wants, in logical pixels. Read from the component,
    /// not from the window: before the first show the window's own size is not
    /// meaningful (it may be zero or at the wrong scale), which put the panel
    /// at the icon's centre and off-screen (#81).
    pub fn logical_size(&self) -> (f32, f32) {
        (PANEL_WIDTH_DIP, self.window.get_content_height())
    }

    /// Caps the window height (logical pixels); taller content scrolls
    /// inside it (#87).
    pub fn set_panel_max_height(&self, dip: f32) {
        self.window.set_panel_max_height(dip);
    }

    /// The native window handle, once the window exists.
    pub fn hwnd(&self) -> Option<isize> {
        super::system::hwnd_of(self.window())
    }

    /// Renders the panel with the light or dark palette.
    pub fn set_theme(&self, theme: AppTheme) {
        bridge::apply_theme(&self.window, theme);
    }

    /// Hides it.
    pub fn hide(&self) {
        let _ = self.window.hide();
    }

    /// Shows the "Update available" pill, or hides it with `None`.
    pub fn set_update_pill(&self, pill: Option<&UpdatePillVm>) {
        bridge::apply_update_pill(&self.window, pill);
    }

    /// Fills the window from `view` and the switcher grid and selects the
    /// view's body in place.
    pub fn apply(&self, view: &PanelView, rows: &[RowVm]) {
        let w = &self.window;
        w.set_tabs(bridge::tab_rows(rows));
        match view {
            PanelView::Overview(v) => bridge::apply_overview(&w.global::<ui::OverviewVm>(), v),
            PanelView::Grok(v) => bridge::apply_grok(&w.global::<ui::GrokVm>(), v),
            PanelView::Grokbot(v) => bridge::apply_grokbot(&w.global::<ui::GrokbotVm>(), v),
            PanelView::Cursor(v) => bridge::apply_cursor(&w.global::<ui::CursorVm>(), v),
            PanelView::Claude(v) => bridge::apply_claude(&w.global::<ui::ClaudeVm>(), v),
            PanelView::ChatGpt(v) => bridge::apply_chatgpt(&w.global::<ui::ChatGptVm>(), v),
            PanelView::OpenCode(v) => bridge::apply_opencode(&w.global::<ui::OpenCodeVm>(), v),
            PanelView::OpenRouter(v) => {
                bridge::apply_openrouter(&w.global::<ui::OpenRouterVm>(), v);
            }
            PanelView::Gemini(v) => {
                bridge::apply_gemini(&w.global::<ui::GeminiVm>(), v);
            }
        }
        w.set_selected(bridge::provider_tab(view.provider()));
    }
}

impl tokenmon_app::panel_host::ParkWindow for PanelWindow {
    fn shown(&self) -> bool {
        self.is_visible()
    }
    fn minimized(&self) -> bool {
        self.is_minimized()
    }
    fn set_minimized(&self, on: bool) {
        Self::set_minimized(self, on);
    }
    fn show(&self) {
        Self::show(self);
    }
    fn hide(&self) {
        Self::hide(self);
    }
}
