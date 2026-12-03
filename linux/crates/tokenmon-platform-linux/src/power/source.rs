//! [`LinuxEventSource`]: logind and NetworkManager events into the gate.

use std::sync::{Arc, Mutex, PoisonError};

use tokenmon_platform::power::{PowerEvent, SystemEventSink, SystemEventSource};

use super::decode::{NetworkFilter, decode_prepare_for_sleep};
use crate::dbus::DbusError;

/// Called with the `start` flag of `PrepareForSleep`.
pub type SleepCallback = Arc<dyn Fn(bool) + Send + Sync>;
/// Called with a raw NetworkManager `State` value.
pub type NetworkStateCallback = Arc<dyn Fn(u32) + Send + Sync>;

/// The system-bus signals TokenMon listens to.
pub trait PowerBus: Send + Sync {
    /// Subscribes to logind `PrepareForSleep`.
    ///
    /// # Errors
    /// [`DbusError`] when there is no system bus or no logind.
    fn watch_sleep(&self, on_sleep: SleepCallback) -> Result<(), DbusError>;

    /// Subscribes to NetworkManager `State` changes.
    ///
    /// # Errors
    /// [`DbusError`] when NetworkManager is not running.
    fn watch_network(&self, on_state: NetworkStateCallback) -> Result<(), DbusError>;

    /// NetworkManager's current `State`.
    ///
    /// # Errors
    /// [`DbusError`] when NetworkManager is not running.
    fn network_state(&self) -> Result<u32, DbusError>;
}

/// What [`LinuxEventSource::start_checked`] managed to subscribe to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartReport {
    /// The logind subscription.
    pub sleep: Result<(), DbusError>,
    /// The NetworkManager subscription.
    pub network: Result<(), DbusError>,
}

/// Feeds a [`SystemEventSink`] from a [`PowerBus`].
pub struct LinuxEventSource {
    bus: Arc<dyn PowerBus>,
}

impl LinuxEventSource {
    /// A source over `bus`.
    #[must_use]
    pub fn new(bus: Arc<dyn PowerBus>) -> Self {
        Self { bus }
    }

    /// Starts delivering to `sink` and reports which signals are available.
    /// Either subscription may fail on its own; whatever works keeps working.
    pub fn start_checked(&self, sink: &Arc<dyn SystemEventSink>) -> StartReport {
        let on_sleep = {
            let sink = Arc::clone(sink);
            Arc::new(move |start: bool| match decode_prepare_for_sleep(start) {
                PowerEvent::WillSleep => sink.system_will_sleep(),
                PowerEvent::DidWake => sink.system_did_wake(),
            })
        };
        let filter = Arc::new(Mutex::new(NetworkFilter::new()));
        let on_state: NetworkStateCallback = {
            let sink = Arc::clone(sink);
            Arc::new(move |state: u32| {
                let forward = filter
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .accept(state);
                if let Some(satisfied) = forward {
                    sink.path_changed(satisfied);
                }
            })
        };
        let sleep = self.bus.watch_sleep(on_sleep);
        let network = self.bus.watch_network(Arc::clone(&on_state));
        if network.is_ok()
            && let Ok(state) = self.bus.network_state()
        {
            on_state(state);
        }
        StartReport { sleep, network }
    }
}

impl SystemEventSource for LinuxEventSource {
    fn start(&self, sink: Arc<dyn SystemEventSink>) {
        let report = self.start_checked(&sink);
        if let Err(e) = report.sleep {
            tracing::warn!(error = %e, "no logind sleep signal; wake relies on the poll fallback");
        }
        if let Err(e) = report.network {
            tracing::info!(error = %e, "no NetworkManager; wake resumes after the 30 s fallback");
        }
    }
}

/// In-memory bus for tests: drive signals by hand, or make parts unavailable.
#[derive(Default)]
pub struct FakePowerBus {
    sleep: Mutex<Option<SleepCallback>>,
    network: Mutex<Option<NetworkStateCallback>>,
    state: Mutex<Option<u32>>,
    no_logind: Mutex<bool>,
    no_network_manager: Mutex<bool>,
}

impl FakePowerBus {
    /// A bus with logind and a NetworkManager reporting `state`.
    #[must_use]
    pub fn new(state: u32) -> Self {
        let bus = Self::default();
        *bus.state.lock().unwrap_or_else(PoisonError::into_inner) = Some(state);
        bus
    }

    /// Makes logind absent.
    pub fn without_logind(self) -> Self {
        *self
            .no_logind
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = true;
        self
    }

    /// Makes NetworkManager absent.
    pub fn without_network_manager(self) -> Self {
        *self
            .no_network_manager
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = true;
        self
    }

    /// Emits `PrepareForSleep(start)`.
    pub fn prepare_for_sleep(&self, start: bool) {
        let cb = self
            .sleep
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Some(cb) = cb {
            cb(start);
        }
    }

    /// Emits a NetworkManager state change.
    pub fn nm_state(&self, state: u32) {
        *self.state.lock().unwrap_or_else(PoisonError::into_inner) = Some(state);
        let cb = self
            .network
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Some(cb) = cb {
            cb(state);
        }
    }
}

impl PowerBus for FakePowerBus {
    fn watch_sleep(&self, on_sleep: SleepCallback) -> Result<(), DbusError> {
        if *self
            .no_logind
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
        {
            return Err(DbusError("no logind".into()));
        }
        *self.sleep.lock().unwrap_or_else(PoisonError::into_inner) = Some(on_sleep);
        Ok(())
    }

    fn watch_network(&self, on_state: NetworkStateCallback) -> Result<(), DbusError> {
        if *self
            .no_network_manager
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
        {
            return Err(DbusError("no NetworkManager".into()));
        }
        *self.network.lock().unwrap_or_else(PoisonError::into_inner) = Some(on_state);
        Ok(())
    }

    fn network_state(&self) -> Result<u32, DbusError> {
        (*self.state.lock().unwrap_or_else(PoisonError::into_inner))
            .ok_or_else(|| DbusError("no NetworkManager".into()))
    }
}
