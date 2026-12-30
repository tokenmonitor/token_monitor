//! The threshold alert, by the desktop's rule. Rust decides what is due; Swift
//! posts it as a local notification.

use tokenmon_core::alerts::ThresholdAlert;

/// The alert setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct AlertSettings {
    /// The switch.
    pub enabled: bool,
    /// The share used that raises an alert.
    pub percent: u32,
    /// The lowest share that can be chosen.
    pub lowest: u32,
    /// The highest.
    pub highest: u32,
}

/// An alert to show.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Alert {
    /// The same for the same plan and threshold.
    pub id: String,
    /// Its title.
    pub title: String,
    /// What crossed, and by how much.
    pub body: String,
}

impl From<&ThresholdAlert> for Alert {
    fn from(alert: &ThresholdAlert) -> Self {
        Self {
            id: alert.id(),
            title: alert.localized_title(),
            body: alert.body(),
        }
    }
}
