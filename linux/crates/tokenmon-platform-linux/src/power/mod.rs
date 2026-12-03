//! Sleep, wake and network events for the polling gate.
//!
//! * [`decode`]: pure mapping of logind's `PrepareForSleep(bool)` and
//!   NetworkManager's `State` to gate events, and [`NetworkFilter`] which
//!   forwards only real reachability changes.
//! * [`source`]: the [`PowerBus`] system-bus seam, its [`FakePowerBus`]
//!   and [`LinuxEventSource`], the
//!   [`SystemEventSource`](tokenmon_platform::power::SystemEventSource) that
//!   feeds a [`SystemEventSink`](tokenmon_platform::power::SystemEventSink).
//! * [`zbus_power`]: [`ZbusPowerBus`], the real system-bus adapter.
//!
//! A missing logind or NetworkManager is not an error for the app: the gate's
//! own 30 s fallback resumes polling after a wake.

pub mod decode;
pub mod source;
pub mod zbus_power;

pub use decode::{NetworkFilter, decode_prepare_for_sleep, network_level_from_nm_state};
pub use source::{FakePowerBus, LinuxEventSource, PowerBus, StartReport};
pub use zbus_power::ZbusPowerBus;

use std::sync::Arc;

/// The production event source on the system bus.
pub fn system_event_source() -> LinuxEventSource {
    LinuxEventSource::new(Arc::new(ZbusPowerBus::new()))
}
