//! [`FreedesktopToastBackend`]: the `ToastBackend` over a [`NotificationBus`].

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use tokenmon_platform::notify::{
    ActivationHandler, NotifyError, ToastBackend, ToastContent, parse_activation_arguments,
};

use super::bus::{ActionCallback, NotificationBus};
use super::plan::{DEFAULT_ACTION, ServerCapabilities, build_notification};

/// Shows toasts as desktop notifications.
///
/// Capabilities are read once on first use and cached. A toast with the same
/// tag as an earlier one replaces it (the server's `replaces_id`), so a
/// repeated alert updates instead of stacking.
pub struct FreedesktopToastBackend {
    bus: Arc<dyn NotificationBus>,
    caps: Mutex<Option<ServerCapabilities>>,
    ids_by_tag: Mutex<HashMap<String, u32>>,
}

impl FreedesktopToastBackend {
    /// A backend talking to `bus`.
    #[must_use]
    pub fn new(bus: Arc<dyn NotificationBus>) -> Self {
        Self {
            bus,
            caps: Mutex::new(None),
            ids_by_tag: Mutex::new(HashMap::new()),
        }
    }

    fn capabilities(&self) -> Result<ServerCapabilities, NotifyError> {
        let mut cached = self.caps.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(caps) = *cached {
            return Ok(caps);
        }
        let list = self
            .bus
            .capabilities()
            .map_err(|e| NotifyError::Show(e.to_string()))?;
        let caps = ServerCapabilities::from_list(list);
        *cached = Some(caps);
        Ok(caps)
    }
}

impl ToastBackend for FreedesktopToastBackend {
    fn show(
        &self,
        content: &ToastContent,
        on_activated: ActivationHandler,
    ) -> Result<(), NotifyError> {
        let caps = self.capabilities()?;
        let replaces = self
            .ids_by_tag
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&content.tag)
            .copied()
            .unwrap_or(0);
        let notification = build_notification(content, caps, replaces);
        let arguments = content.launch_arguments.clone();
        let on_action: ActionCallback = Arc::new(move |key: &str| {
            if key == DEFAULT_ACTION
                && let Some(provider) = parse_activation_arguments(&arguments)
            {
                on_activated(provider);
            }
        });
        let id = self
            .bus
            .notify(&notification, on_action)
            .map_err(|e| NotifyError::Show(e.to_string()))?;
        self.ids_by_tag
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(content.tag.clone(), id);
        Ok(())
    }
}
