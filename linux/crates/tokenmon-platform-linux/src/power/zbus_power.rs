//! The real system-bus adapter for [`PowerBus`].

use std::sync::Arc;

use futures::StreamExt as _;

use super::source::{NetworkStateCallback, PowerBus, SleepCallback};
use crate::dbus::{Bus, DbusError};

#[zbus::proxy(
    interface = "org.freedesktop.login1.Manager",
    default_service = "org.freedesktop.login1",
    default_path = "/org/freedesktop/login1"
)]
trait Login1Manager {
    #[zbus(signal)]
    fn prepare_for_sleep(&self, start: bool) -> zbus::Result<()>;
}

#[zbus::proxy(
    interface = "org.freedesktop.NetworkManager",
    default_service = "org.freedesktop.NetworkManager",
    default_path = "/org/freedesktop/NetworkManager"
)]
trait NetworkManager {
    #[zbus(property)]
    fn state(&self) -> zbus::Result<u32>;
}

/// logind and NetworkManager on the system bus.
#[derive(Debug, Default, Clone, Copy)]
pub struct ZbusPowerBus;

impl ZbusPowerBus {
    /// A bus that connects on first use.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

fn system() -> Result<Arc<Bus>, DbusError> {
    Bus::system()
}

impl PowerBus for ZbusPowerBus {
    fn watch_sleep(&self, on_sleep: SleepCallback) -> Result<(), DbusError> {
        let bus = system()?;
        let connection = bus.connection().clone();
        let mut stream = bus.call(async move {
            Login1ManagerProxy::new(&connection)
                .await?
                .receive_prepare_for_sleep()
                .await
        })?;
        bus.spawn(async move {
            while let Some(signal) = stream.next().await {
                if let Ok(args) = signal.args() {
                    on_sleep(args.start);
                }
            }
        });
        Ok(())
    }

    fn watch_network(&self, on_state: NetworkStateCallback) -> Result<(), DbusError> {
        let bus = system()?;
        let connection = bus.connection().clone();
        let mut stream = bus.call(async move {
            Ok(NetworkManagerProxy::new(&connection)
                .await?
                .receive_state_changed()
                .await)
        })?;
        bus.spawn(async move {
            while let Some(change) = stream.next().await {
                if let Ok(state) = change.get().await {
                    on_state(state);
                }
            }
        });
        Ok(())
    }

    fn network_state(&self) -> Result<u32, DbusError> {
        let bus = system()?;
        let connection = bus.connection().clone();
        bus.call(async move { NetworkManagerProxy::new(&connection).await?.state().await })
    }
}
