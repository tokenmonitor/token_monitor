//! What differs between gtk 0.19 (this helper, WebKitGTK 4.1) and gtk 0.15
//! (the 4.0 helper) in the shared window code: the return values of signal
//! handlers and timers.

use gtk::glib::{ControlFlow, Propagation};

/// The return value of an event handler that has handled the event.
pub fn stop_event() -> Propagation {
    Propagation::Stop
}

/// The return value of an event handler that leaves the event to others.
pub fn proceed_event() -> Propagation {
    Propagation::Proceed
}

/// The return value of a timer that keeps running.
pub fn keep_timer() -> ControlFlow {
    ControlFlow::Continue
}
