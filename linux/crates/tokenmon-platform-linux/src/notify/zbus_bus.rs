//! The real session-bus adapter for [`NotificationBus`].

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use futures::StreamExt as _;
use zbus::zvariant::Value;

use super::bus::{ActionCallback, BusError, NotificationBus};
use super::plan::Notification;

const CALL_TIMEOUT: Duration = Duration::from_secs(5);

#[zbus::proxy(
    interface = "org.freedesktop.Notifications",
    default_service = "org.freedesktop.Notifications",
    default_path = "/org/freedesktop/Notifications"
)]
trait Notifications {
    fn get_capabilities(&self) -> zbus::Result<Vec<String>>;

    #[allow(clippy::too_many_arguments)]
    fn notify(
        &self,
        app_name: &str,
        replaces_id: u32,
        app_icon: &str,
        summary: &str,
        body: &str,
        actions: &[&str],
        hints: HashMap<&str, Value<'_>>,
        expire_timeout: i32,
    ) -> zbus::Result<u32>;

    #[zbus(signal)]
    fn action_invoked(&self, id: u32, action_key: String) -> zbus::Result<()>;

    #[zbus(signal)]
    fn notification_closed(&self, id: u32, reason: u32) -> zbus::Result<()>;
}

type Handlers = Arc<Mutex<HashMap<u32, ActionCallback>>>;

struct Live {
    runtime: tokio::runtime::Runtime,
    proxy: NotificationsProxy<'static>,
    handlers: Handlers,
}

/// Talks to the notification server on the session bus. The connection and a
/// one-thread runtime that listens for `ActionInvoked` and
/// `NotificationClosed` are created on first use and kept for the process.
#[derive(Default)]
pub struct ZbusNotificationBus {
    live: OnceLock<Result<Live, BusError>>,
}

impl ZbusNotificationBus {
    /// A bus that connects on first use.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn live(&self) -> Result<&Live, BusError> {
        self.live
            .get_or_init(connect)
            .as_ref()
            .map_err(Clone::clone)
    }
}

fn bus_err(e: impl std::fmt::Display) -> BusError {
    BusError(e.to_string())
}

fn connect() -> Result<Live, BusError> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .map_err(bus_err)?;
    let handlers: Handlers = Arc::default();
    let listener = Arc::clone(&handlers);
    let proxy = runtime
        .block_on(async {
            let connection = zbus::Connection::session().await?;
            let proxy = NotificationsProxy::new(&connection).await?;
            let mut actions = proxy.receive_action_invoked().await?;
            let mut closed = proxy.receive_notification_closed().await?;
            tokio::spawn(async move {
                loop {
                    tokio::select! {
                        Some(signal) = actions.next() => {
                            if let Ok(args) = signal.args() {
                                let handler = listener
                                    .lock()
                                    .unwrap_or_else(PoisonError::into_inner)
                                    .get(&args.id)
                                    .cloned();
                                if let Some(handler) = handler {
                                    handler(&args.action_key);
                                }
                            }
                        }
                        Some(signal) = closed.next() => {
                            if let Ok(args) = signal.args() {
                                listener
                                    .lock()
                                    .unwrap_or_else(PoisonError::into_inner)
                                    .remove(&args.id);
                            }
                        }
                        else => break,
                    }
                }
            });
            zbus::Result::Ok(proxy)
        })
        .map_err(bus_err)?;
    Ok(Live {
        runtime,
        proxy,
        handlers,
    })
}

/// Runs `fut` on the bus runtime and waits for it on the calling thread.
fn call<T: Send + 'static>(
    live: &Live,
    fut: impl std::future::Future<Output = zbus::Result<T>> + Send + 'static,
) -> Result<T, BusError> {
    let (tx, rx) = std::sync::mpsc::channel();
    live.runtime.spawn(async move {
        let _ = tx.send(fut.await);
    });
    rx.recv_timeout(CALL_TIMEOUT)
        .map_err(|_| BusError("the notification server did not answer".into()))?
        .map_err(bus_err)
}

impl NotificationBus for ZbusNotificationBus {
    fn capabilities(&self) -> Result<Vec<String>, BusError> {
        let live = self.live()?;
        let proxy = live.proxy.clone();
        call(live, async move { proxy.get_capabilities().await })
    }

    fn notify(
        &self,
        notification: &Notification,
        on_action: ActionCallback,
    ) -> Result<u32, BusError> {
        let live = self.live()?;
        let proxy = live.proxy.clone();
        let n = notification.clone();
        let id = call(live, async move {
            let actions: Vec<&str> = n.actions.iter().map(String::as_str).collect();
            let hints = HashMap::from([("desktop-entry", Value::from(n.desktop_entry.as_str()))]);
            proxy
                .notify(
                    &n.app_name,
                    n.replaces_id,
                    &n.icon,
                    &n.summary,
                    &n.body,
                    &actions,
                    hints,
                    -1,
                )
                .await
        })?;
        live.handlers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(id, on_action);
        Ok(id)
    }
}
