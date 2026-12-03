//! The message dialog shows the text it is given and reports button presses.
#![allow(missing_docs)]

use std::cell::Cell;
use std::rc::Rc;

use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter};
use tokenmon_ui::dialog::{DialogSpec, build};

struct TestPlatform;

impl Platform for TestPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer))
    }
}

/// One test: Slint platform state is per process.
#[test]
fn test_dialog_carries_its_text_and_reports_buttons() {
    slint::platform::set_platform(Box::new(TestPlatform)).expect("platform");
    let spec = DialogSpec {
        heading: "TokenMon".into(),
        message: "Are you sure you want to quit TokenMon?".into(),
        primary: "Yes".into(),
        secondary: "Cancel".into(),
        dark: true,
    };
    let window = build(&spec).expect("window");
    assert_eq!(window.get_heading(), "TokenMon");
    assert_eq!(
        window.get_message(),
        "Are you sure you want to quit TokenMon?"
    );
    assert_eq!(window.get_primary(), "Yes");
    assert_eq!(window.get_secondary(), "Cancel");
    assert!(window.get_dark());

    let presses = Rc::new(Cell::new((0, 0)));
    let a = Rc::clone(&presses);
    window.on_primary_clicked(move || a.set((a.get().0 + 1, a.get().1)));
    let b = Rc::clone(&presses);
    window.on_secondary_clicked(move || b.set((b.get().0, b.get().1 + 1)));
    window.invoke_primary_clicked();
    window.invoke_secondary_clicked();
    window.invoke_secondary_clicked();
    assert_eq!(presses.get(), (1, 2));
}
