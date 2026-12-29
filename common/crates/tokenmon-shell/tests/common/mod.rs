//! A headless Slint platform for the shell's tests.

use std::rc::Rc;

use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter};

struct TestPlatform;

impl Platform for TestPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer))
    }
}

/// Gives this test thread windows that need no display.
pub fn headless() {
    // Slint keeps the platform per thread; a second call on one is refused.
    let _ = slint::platform::set_platform(Box::new(TestPlatform));
}
