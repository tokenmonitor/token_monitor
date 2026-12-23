//! The Slint panel window and its AppKit tuning (route 1 of the M0 panel
//! decision: the winit window Slint creates, tuned through objc2).
//!
//! Tuning: status-bar window level so it floats above normal windows,
//! "can join all spaces" + "full screen auxiliary" so it can open over a
//! full-screen app and on whichever Space is active, and an explicit
//! activate + make-key so focus loss (`Focused(false)`) can close it.
#![allow(unsafe_code)]

use std::rc::Rc;

use crate::panel_style;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSApplication, NSView, NSWindow, NSWindowCollectionBehavior};
use slint::ComponentHandle;
use slint::winit_030::{WinitWindowAccessor, winit};
use tokenmon_app::panel::PanelView;
use tokenmon_core::AppTheme;
use tokenmon_ui::panels::switcher::RowVm;
use tokenmon_ui::panels::{bridge, events, ui};

/// `NSStatusWindowLevel`.
const STATUS_WINDOW_LEVEL: isize = 25;

/// Panel width in logical pixels (`PanelWindow` in the UI crate).
pub const PANEL_WIDTH: f32 = 420.0;

/// Corner radius of the Swift panel (`MenuBarPanelView`: continuous, 12 pt).
pub const PANEL_CORNER_RADIUS: f64 = 12.0;

/// The one panel window.
pub struct PanelWindow {
    window: ui::PanelWindow,
    dark: std::cell::Cell<bool>,
    /// The resize observer installed by [`Self::pin_top_on_resize`].
    resize_observer: std::cell::RefCell<
        Option<Retained<objc2::runtime::ProtocolObject<dyn objc2_foundation::NSObjectProtocol>>>,
    >,
}

impl PanelWindow {
    /// Creates the window and routes its actions to `handler`.
    pub fn create(handler: &events::PanelHandler) -> Result<Self, slint::PlatformError> {
        let window = ui::PanelWindow::new()?;
        tokenmon_ui::i18n::reapply();
        panel_style::apply(&window);
        events::connect_all(&window, handler);
        Ok(Self {
            window,
            dark: std::cell::Cell::new(true),
            resize_observer: std::cell::RefCell::new(None),
        })
    }

    /// The Slint window.
    pub fn window(&self) -> &slint::Window {
        self.window.window()
    }

    /// Whether it is on screen.
    pub fn is_visible(&self) -> bool {
        self.window().is_visible()
    }

    /// The layout's preferred size in logical pixels.
    pub fn logical_size(&self) -> (f32, f32) {
        (PANEL_WIDTH, self.window.get_content_height())
    }

    /// Caps the height; taller content scrolls inside the window.
    pub fn set_max_height(&self, dip: f32) {
        self.window.set_panel_max_height(dip);
    }

    /// Light or dark palette.
    pub fn set_theme(&self, theme: AppTheme) {
        self.dark.set(theme.is_dark());
        bridge::apply_theme(&self.window, theme);
    }

    /// Shows the window.
    pub fn show(&self) {
        let _ = self.window.show();
    }

    /// Hides the window.
    pub fn hide(&self) {
        let _ = self.window.hide();
    }

    /// Checks and crosses on the Forecast's days ahead (the `forecastChecks` setting).
    pub fn set_forecast_checks(&self, on: bool) {
        bridge::apply_forecast_checks(&self.window, on);
    }

    /// Whether the Forecast's checks and crosses are drawn.
    pub fn forecast_checks(&self) -> bool {
        bridge::forecast_checks(&self.window)
    }

    /// Shows or hides the footer's update pill.
    pub fn set_update_pill(&self, pill: Option<&tokenmon_ui::panels::common::UpdatePillVm>) {
        bridge::apply_update_pill(&self.window, pill);
    }

    /// Fills the window from `view` and selects its body.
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

    /// Registers `on_focus` for focus changes, `on_escape` for Escape and
    /// `on_resize` for a change of the window's size.
    pub fn watch(
        &self,
        on_focus: Rc<dyn Fn(bool)>,
        on_escape: Rc<dyn Fn()>,
        on_resize: Rc<dyn Fn()>,
    ) {
        use slint::winit_030::EventResult;
        self.window().on_winit_window_event(move |_, event| {
            use winit::event::WindowEvent;
            use winit::keyboard::{Key, NamedKey};
            match event {
                WindowEvent::Focused(focused) => on_focus(*focused),
                WindowEvent::Resized(_) => on_resize(),
                WindowEvent::KeyboardInput { event, .. }
                    if event.state.is_pressed()
                        && event.logical_key == Key::Named(NamedKey::Escape) =>
                {
                    on_escape();
                }
                _ => {}
            }
            EventResult::Propagate
        });
    }

    /// The backing `NSWindow`, once the winit window exists.
    pub fn ns_window(&self) -> Option<Retained<NSWindow>> {
        use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
        self.window().with_winit_window(|w| {
            let RawWindowHandle::AppKit(handle) = w.window_handle().ok()?.as_raw() else {
                return None;
            };
            // SAFETY: winit guarantees `ns_view` is a live `NSView` for as
            // long as the window exists, and we only retain it on the main
            // thread inside this callback.
            let view: Retained<NSView> =
                unsafe { Retained::retain(handle.ns_view.as_ptr().cast()) }?;
            view.window()
        })?
    }

    /// Puts the native window at `x` with its top edge at `top` (AppKit
    /// coordinates) and the given size, in one step, so a change of height
    /// never moves the top edge even for a frame. `false` before the native
    /// window exists.
    pub fn set_frame_top_left(&self, x: f64, top: f64, width: f64, height: f64) -> bool {
        use objc2_foundation::{NSPoint, NSRect, NSSize};
        let Some(ns_window) = self.ns_window() else {
            return false;
        };
        let frame = NSRect::new(NSPoint::new(x, top - height), NSSize::new(width, height));
        ns_window.setFrame_display(frame, true);
        true
    }

    /// Keeps the window's top edge at the pinned spot whenever AppKit resizes
    /// it. Slint's constraint updates make winit resize the native window,
    /// sometimes through a taller intermediate size that AppKit pushes below
    /// the menu bar; the shrink back then keeps the lower origin. Correcting
    /// inside AppKit's own resize notification fixes the frame before it is
    /// drawn. `false` before the native window exists.
    pub fn pin_top_on_resize(&self, pinned: Rc<std::cell::Cell<Option<(f64, f64)>>>) -> bool {
        use objc2_app_kit::NSWindowDidResizeNotification;
        use objc2_foundation::{NSNotification, NSNotificationCenter, NSPoint, NSRect};
        let Some(ns_window) = self.ns_window() else {
            return false;
        };
        let weak = objc2::rc::Weak::from_retained(&ns_window);
        let block = block2::RcBlock::new(move |_note: std::ptr::NonNull<NSNotification>| {
            let (Some(window), Some((x, top))) = (weak.load(), pinned.get()) else {
                return;
            };
            let frame = window.frame();
            let off_top = (frame.origin.y + frame.size.height - top).abs() > 0.5;
            if off_top || (frame.origin.x - x).abs() > 0.5 {
                window.setFrame_display(
                    NSRect::new(NSPoint::new(x, top - frame.size.height), frame.size),
                    true,
                );
            }
        });
        // SAFETY: the observer runs on the posting (main) thread and only
        // reads and sets the frame of a window it holds weakly. The token is
        // kept for the life of the panel window.
        let token = unsafe {
            NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
                Some(NSWindowDidResizeNotification),
                Some(&ns_window),
                None,
                &block,
            )
        };
        *self.resize_observer.borrow_mut() = Some(token);
        true
    }

    /// The native window frame in AppKit coordinates, for diagnostics.
    pub fn frame_description(&self) -> Option<(f64, f64, f64, f64)> {
        let f = self.ns_window()?.frame();
        Some((f.origin.x, f.origin.y, f.size.width, f.size.height))
    }

    /// Applies the level / Spaces tuning, then activates the app and makes
    /// the panel key so it receives focus-loss events.
    pub fn tune_and_focus(&self, mtm: MainThreadMarker) -> bool {
        let Some(ns_window) = self.ns_window() else {
            return false;
        };
        ns_window.setLevel(STATUS_WINDOW_LEVEL);
        ns_window.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary
                | NSWindowCollectionBehavior::IgnoresCycle,
        );
        ns_window.setHidesOnDeactivate(false);
        round_corners(&ns_window, PANEL_CORNER_RADIUS, self.dark.get());
        #[allow(deprecated)]
        NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
        ns_window.makeKeyAndOrderFront(None);
        true
    }
}

/// Rounds the window like the Swift panel: a clear, shadowed window whose
/// content view layer clips to `radius` and carries a hairline border.
fn round_corners(window: &NSWindow, radius: f64, dark: bool) {
    use objc2_app_kit::NSColor;
    window.setOpaque(false);
    window.setBackgroundColor(Some(&NSColor::clearColor()));
    window.setHasShadow(true);
    if let Some(view) = window.contentView() {
        view.setWantsLayer(true);
        if let Some(layer) = view.layer() {
            let ink = if dark { 1.0 } else { 0.0 };
            let border = NSColor::colorWithSRGBRed_green_blue_alpha(
                ink,
                ink,
                ink,
                panel_style::window_border_alpha(dark),
            );
            layer.setCornerRadius(radius);
            layer.setMasksToBounds(true);
            layer.setBorderWidth(1.0);
            layer.setBorderColor(Some(&border.CGColor()));
        }
    }
    window.invalidateShadow();
}
