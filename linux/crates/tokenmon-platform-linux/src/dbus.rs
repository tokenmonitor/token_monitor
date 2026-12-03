//! The shared session-bus connection for the adapters that listen to signals
//! (portal theme, logind, NetworkManager).
//!
//! One process-wide connection plus a one-thread tokio runtime that owns the
//! signal-listening tasks. Calls from sync code run on that runtime and wait
//! for the answer on the calling thread, so it never matters whether the
//! caller is itself inside a runtime. Everything that uses it sits behind a
//! trait with an in-memory fake, so tests never need a bus.

use std::future::Future;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use thiserror::Error;
use tokio::runtime::{Builder, Runtime};

/// How long a blocking call waits for the bus before giving up.
pub const CALL_TIMEOUT: Duration = Duration::from_secs(5);

/// A bus operation failed (no bus, no service, an error reply, a timeout).
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{0}")]
pub struct DbusError(pub String);

impl DbusError {
    /// Wraps any displayable error.
    pub fn new(e: impl std::fmt::Display) -> Self {
        Self(e.to_string())
    }
}

/// A connection to the user's session bus and the runtime serving it.
pub struct SessionBus {
    runtime: Runtime,
    connection: zbus::Connection,
}

static SHARED: OnceLock<Result<Arc<SessionBus>, DbusError>> = OnceLock::new();

impl SessionBus {
    /// The process-wide connection, made on first use.
    ///
    /// # Errors
    /// [`DbusError`] when there is no session bus; the failure is remembered.
    pub fn shared() -> Result<Arc<Self>, DbusError> {
        SHARED.get_or_init(|| Self::connect().map(Arc::new)).clone()
    }

    fn connect() -> Result<Self, DbusError> {
        let runtime = Builder::new_multi_thread()
            .worker_threads(1)
            .thread_name("tokenmon-dbus")
            .enable_all()
            .build()
            .map_err(DbusError::new)?;
        let connection = runtime
            .block_on(zbus::Connection::session())
            .map_err(DbusError::new)?;
        Ok(Self {
            runtime,
            connection,
        })
    }

    /// The zbus connection, for building proxies.
    #[must_use]
    pub fn connection(&self) -> &zbus::Connection {
        &self.connection
    }

    /// Runs `fut` on the bus runtime without waiting (signal listeners).
    pub fn spawn(&self, fut: impl Future<Output = ()> + Send + 'static) {
        self.runtime.spawn(fut);
    }

    /// Runs `fut` on the bus runtime and waits up to [`CALL_TIMEOUT`] for it.
    ///
    /// # Errors
    /// [`DbusError`] with the bus error, or on timeout.
    pub fn call<T: Send + 'static>(
        &self,
        fut: impl Future<Output = zbus::Result<T>> + Send + 'static,
    ) -> Result<T, DbusError> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.runtime.spawn(async move {
            let _ = tx.send(fut.await);
        });
        rx.recv_timeout(CALL_TIMEOUT)
            .map_err(|_| DbusError("the D-Bus service did not answer".into()))?
            .map_err(DbusError::new)
    }
}
