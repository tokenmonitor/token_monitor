//! The notification-server seam and its in-memory fake.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use thiserror::Error;

use super::plan::Notification;

/// The bus call failed (no session bus, no notification server, refused).
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{0}")]
pub struct BusError(pub String);

/// Called with the action key when the user invokes an action on a notification.
pub type ActionCallback = Arc<dyn Fn(&str) + Send + Sync>;

/// `org.freedesktop.Notifications`, reduced to what TokenMon uses.
pub trait NotificationBus: Send + Sync {
    /// The server's capability strings (`GetCapabilities`).
    ///
    /// # Errors
    /// [`BusError`] when the server cannot be reached.
    fn capabilities(&self) -> Result<Vec<String>, BusError>;

    /// Shows `notification` and returns the server's id for it. `on_action`
    /// runs when the user invokes one of its actions, from any thread.
    ///
    /// # Errors
    /// [`BusError`] when the server refuses or cannot be reached.
    fn notify(
        &self,
        notification: &Notification,
        on_action: ActionCallback,
    ) -> Result<u32, BusError>;
}

/// In-memory server for tests: records calls and simulates clicks.
#[derive(Default)]
pub struct FakeBus {
    caps: Mutex<Vec<String>>,
    sent: Mutex<Vec<(u32, Notification, ActionCallback)>>,
    next_id: AtomicU32,
    capability_calls: AtomicU32,
    fail: Mutex<bool>,
}

impl FakeBus {
    /// A server advertising `caps`.
    #[must_use]
    pub fn with_capabilities(caps: &[&str]) -> Self {
        let bus = Self::default();
        *bus.caps.lock().unwrap_or_else(PoisonError::into_inner) =
            caps.iter().map(|c| (*c).to_owned()).collect();
        bus
    }

    /// Makes every call fail (or succeed again).
    pub fn set_fail(&self, fail: bool) {
        *self.fail.lock().unwrap_or_else(PoisonError::into_inner) = fail;
    }

    /// Notifications sent so far with the id the server gave them.
    #[must_use]
    pub fn sent(&self) -> Vec<(u32, Notification)> {
        self.sent
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .map(|(id, n, _)| (*id, n.clone()))
            .collect()
    }

    /// How many times capabilities were requested.
    #[must_use]
    pub fn capability_calls(&self) -> u32 {
        self.capability_calls.load(Ordering::SeqCst)
    }

    /// Simulates the user invoking `key` on the notification with server id `id`.
    pub fn invoke(&self, id: u32, key: &str) {
        let callback = self
            .sent
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .rev()
            .find(|(i, _, _)| *i == id)
            .map(|(_, _, cb)| Arc::clone(cb));
        if let Some(cb) = callback {
            cb(key);
        }
    }

    fn failing(&self) -> Result<(), BusError> {
        if *self.fail.lock().unwrap_or_else(PoisonError::into_inner) {
            Err(BusError("injected bus failure".into()))
        } else {
            Ok(())
        }
    }
}

impl NotificationBus for FakeBus {
    fn capabilities(&self) -> Result<Vec<String>, BusError> {
        self.capability_calls.fetch_add(1, Ordering::SeqCst);
        self.failing()?;
        Ok(self
            .caps
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone())
    }

    fn notify(
        &self,
        notification: &Notification,
        on_action: ActionCallback,
    ) -> Result<u32, BusError> {
        self.failing()?;
        // A replacement keeps the id it replaces, like a real server.
        let id = if notification.replaces_id == 0 {
            self.next_id.fetch_add(1, Ordering::SeqCst) + 1
        } else {
            notification.replaces_id
        };
        self.sent
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((id, notification.clone(), on_action));
        Ok(id)
    }
}
