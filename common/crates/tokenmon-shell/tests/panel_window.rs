//! The one panel window: what it routes, shows and lets the taskbar park.
#![allow(missing_docs, clippy::unwrap_used)]

mod common;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use tokenmon_app::panel_host::ParkWindow;
use tokenmon_core::AppTheme;
use tokenmon_shell::panel_window::{PANEL_WIDTH_DIP, PanelWindow};
use tokenmon_ui::panels::common::UpdatePillVm;
use tokenmon_ui::panels::events::{PanelEvent, PanelHandler};

/// A window with the events it sent, its close count and its moved flag.
struct Fixture {
    window: PanelWindow,
    events: Rc<RefCell<Vec<PanelEvent>>>,
    closes: Rc<Cell<u32>>,
    moved: Rc<Cell<bool>>,
}

fn fixture() -> Fixture {
    common::headless();
    let events: Rc<RefCell<Vec<PanelEvent>>> = Rc::default();
    let seen = Rc::clone(&events);
    let handler: PanelHandler = Rc::new(move |event| seen.borrow_mut().push(event));
    let closes: Rc<Cell<u32>> = Rc::default();
    let counted = Rc::clone(&closes);
    let on_close: Rc<dyn Fn()> = Rc::new(move || counted.set(counted.get() + 1));
    let moved: Rc<Cell<bool>> = Rc::default();
    let window = PanelWindow::create(&handler, &on_close, Rc::clone(&moved)).unwrap();
    Fixture {
        window,
        events,
        closes,
        moved,
    }
}

#[test]
fn test_close_button_and_system_close_both_ask_the_shell_and_keep_the_window() {
    let f = fixture();
    f.window.show();
    f.window.component().invoke_close_panel();
    assert_eq!(f.closes.get(), 1);
    f.window
        .window()
        .dispatch_event(slint::platform::WindowEvent::CloseRequested);
    assert_eq!(f.closes.get(), 2);
    // The shell decides whether to hide or minimize it.
    assert!(f.window.is_visible());
}

#[test]
fn test_actions_reach_the_handler_and_a_drag_without_a_native_window_moves_nothing() {
    let f = fixture();
    f.window.component().invoke_select_tab(0, 1);
    assert_eq!(
        *f.events.borrow(),
        vec![PanelEvent::SelectTab { row: 0, col: 1 }]
    );
    f.window.component().invoke_begin_move();
    assert!(!f.moved.get());
}

#[test]
fn test_taskbar_parking_drives_the_window() {
    let f = fixture();
    let park: &dyn ParkWindow = &f.window;
    assert!(!park.shown());
    park.show();
    assert!(park.shown());
    park.set_minimized(true);
    // Without a native window the system reports nothing as minimized.
    assert!(!park.minimized());
    park.hide();
    assert!(!park.shown());
}

#[test]
fn test_theme_height_cap_and_update_pill_are_applied() {
    let f = fixture();
    f.window.set_theme(AppTheme::Dark);
    f.window.set_panel_max_height(300.0);
    assert!((f.window.component().get_panel_max_height() - 300.0).abs() < f32::EPSILON);
    let (width, height) = f.window.logical_size();
    assert!((width - PANEL_WIDTH_DIP).abs() < f32::EPSILON);
    assert!(height > 0.0);
    let pill = UpdatePillVm {
        label: "Update available",
        help: "Version 9".to_owned(),
        status: None,
        enabled: true,
    };
    f.window.set_update_pill(Some(&pill));
    assert_eq!(f.window.component().get_update_label(), "Update available");
    f.window.set_update_pill(None);
    assert_eq!(f.window.component().get_update_label(), "");
}
