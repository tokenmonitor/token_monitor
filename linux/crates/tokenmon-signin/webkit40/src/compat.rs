//! What differs between gtk 0.15 (this helper, WebKitGTK 4.0) and gtk 0.19
//! (the 4.1 helper) in the shared window code: the return values of signal
//! handlers and timers.

use gtk::Inhibit;
use gtk::glib::Continue;

/// The return value of an event handler that has handled the event.
pub fn stop_event() -> Inhibit {
    Inhibit(true)
}

/// The return value of an event handler that leaves the event to others.
pub fn proceed_event() -> Inhibit {
    Inhibit(false)
}

/// The return value of a timer that keeps running.
pub fn keep_timer() -> Continue {
    Continue(true)
}
