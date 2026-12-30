//! The window shell the Linux and Windows apps share: the one panel window, what
//! drives it, and the startup and exit around it. Each app supplies what its
//! desktop decides.

pub mod lifecycle;
pub mod panel_window;
pub mod platform;
pub mod tick;
pub mod ui;
