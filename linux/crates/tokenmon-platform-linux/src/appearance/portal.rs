//! The xdg-desktop-portal Settings interface behind a trait.

use std::sync::{Arc, Mutex, PoisonError};

use futures::StreamExt as _;
use zbus::zvariant::{OwnedValue, Value};

use crate::dbus::{DbusError, SessionBus};

const NAMESPACE: &str = "org.freedesktop.appearance";
const KEY: &str = "color-scheme";

/// Called with the raw `color-scheme` value whenever it changes.
pub type ColorSchemeCallback = Arc<dyn Fn(u32) + Send + Sync>;

/// `org.freedesktop.portal.Settings`, reduced to the color scheme.
pub trait SettingsPortal: Send + Sync {
    /// Reads `org.freedesktop.appearance` `color-scheme` (0 none, 1 dark, 2 light).
    ///
    /// # Errors
    /// [`DbusError`] when there is no portal or it has no such setting.
    fn color_scheme(&self) -> Result<u32, DbusError>;

    /// Calls `on_change` for every later `SettingChanged` of the color scheme.
    ///
    /// # Errors
    /// [`DbusError`] when the subscription cannot be made.
    fn watch(&self, on_change: ColorSchemeCallback) -> Result<(), DbusError>;
}

/// In-memory portal: tests set the value and it notifies watchers.
#[derive(Default)]
pub struct FakePortal {
    value: Mutex<Option<u32>>,
    watchers: Mutex<Vec<ColorSchemeCallback>>,
}

impl FakePortal {
    /// A portal answering `value` (`None`: the portal is missing and reads fail).
    #[must_use]
    pub fn new(value: Option<u32>) -> Self {
        Self {
            value: Mutex::new(value),
            watchers: Mutex::default(),
        }
    }

    /// Changes the value and emits `SettingChanged` to every watcher.
    pub fn set(&self, value: u32) {
        *self.value.lock().unwrap_or_else(PoisonError::into_inner) = Some(value);
        let watchers = self
            .watchers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        for watcher in watchers {
            watcher(value);
        }
    }
}

impl SettingsPortal for FakePortal {
    fn color_scheme(&self) -> Result<u32, DbusError> {
        (*self.value.lock().unwrap_or_else(PoisonError::into_inner))
            .ok_or_else(|| DbusError("no settings portal".into()))
    }

    fn watch(&self, on_change: ColorSchemeCallback) -> Result<(), DbusError> {
        self.watchers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(on_change);
        Ok(())
    }
}

#[zbus::proxy(
    interface = "org.freedesktop.portal.Settings",
    default_service = "org.freedesktop.portal.Desktop",
    default_path = "/org/freedesktop/portal/desktop"
)]
trait Settings {
    fn read(&self, namespace: &str, key: &str) -> zbus::Result<OwnedValue>;

    #[zbus(signal)]
    fn setting_changed(
        &self,
        namespace: String,
        key: String,
        value: OwnedValue,
    ) -> zbus::Result<()>;
}

/// The `u32` inside a portal value, unwrapping the extra variant layer that
/// `Read` adds (`v` inside `v`).
#[must_use]
pub fn color_scheme_from_value(value: &Value<'_>) -> Option<u32> {
    match value {
        Value::U32(v) => Some(*v),
        Value::Value(inner) => color_scheme_from_value(inner),
        _ => None,
    }
}

/// The real portal on the session bus.
pub struct ZbusSettingsPortal {
    bus: Arc<SessionBus>,
}

impl ZbusSettingsPortal {
    /// Connects to the session bus (shared with the other listeners).
    ///
    /// # Errors
    /// [`DbusError`] when there is no session bus.
    pub fn connect() -> Result<Self, DbusError> {
        Ok(Self {
            bus: SessionBus::shared()?,
        })
    }
}

impl SettingsPortal for ZbusSettingsPortal {
    fn color_scheme(&self) -> Result<u32, DbusError> {
        let connection = self.bus.connection().clone();
        let value = self.bus.call(async move {
            SettingsProxy::new(&connection)
                .await?
                .read(NAMESPACE, KEY)
                .await
        })?;
        color_scheme_from_value(&value)
            .ok_or_else(|| DbusError("color-scheme is not an unsigned integer".into()))
    }

    fn watch(&self, on_change: ColorSchemeCallback) -> Result<(), DbusError> {
        let connection = self.bus.connection().clone();
        let mut stream = self.bus.call(async move {
            SettingsProxy::new(&connection)
                .await?
                .receive_setting_changed()
                .await
        })?;
        self.bus.spawn(async move {
            while let Some(signal) = stream.next().await {
                let Ok(args) = signal.args() else { continue };
                if args.namespace == NAMESPACE
                    && args.key == KEY
                    && let Some(v) = color_scheme_from_value(&args.value)
                {
                    on_change(v);
                }
            }
        });
        Ok(())
    }
}
