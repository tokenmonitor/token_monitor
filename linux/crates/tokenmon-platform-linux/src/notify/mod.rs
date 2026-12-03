//! Desktop notifications through `org.freedesktop.Notifications`.
//!
//! * [`plan`]: the pure part: server capabilities parsed from
//!   `GetCapabilities`, and [`plan::build_notification`], which turns a
//!   [`ToastContent`](tokenmon_platform::notify::ToastContent) into the call
//!   arguments (markup-escaped body when the server renders markup, a
//!   `default` action only when the server supports actions).
//! * [`bus`]: the [`NotificationBus`] seam and the in-memory [`FakeBus`].
//! * [`backend`]: [`FreedesktopToastBackend`], the
//!   [`ToastBackend`](tokenmon_platform::notify::ToastBackend) the shell plugs
//!   into `ToastNotifier`.
//! * [`zbus_bus`]: [`ZbusNotificationBus`], the real session-bus adapter.
//!
//! Clicking the notification body fires the `default` action, which runs the
//! activation handler with the provider the alert was about.

pub mod backend;
pub mod bus;
pub mod plan;
pub mod zbus_bus;

pub use backend::FreedesktopToastBackend;
pub use bus::{ActionCallback, BusError, FakeBus, NotificationBus};
pub use plan::{
    APP_NAME, DEFAULT_ACTION, DESKTOP_ENTRY, Notification, ServerCapabilities, build_notification,
};
pub use zbus_bus::ZbusNotificationBus;

use std::sync::Arc;

use tokenmon_core::alerts::Notifier;
use tokenmon_platform::notify::{ActivationHandler, ToastNotifier};

/// The production notifier on the session bus: alerts become desktop
/// notifications, and clicking one calls `on_activated` with its provider.
pub fn session_notifier(on_activated: ActivationHandler) -> impl Notifier {
    let backend = FreedesktopToastBackend::new(Arc::new(ZbusNotificationBus::new()));
    ToastNotifier::new(backend, on_activated)
}
