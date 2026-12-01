//! Usage alerts as macOS notifications (`UNUserNotificationCenter`), as the
//! Swift app's `ThresholdNotifier` posts them: the shared title, body and
//! request identifier, the default sound, no trigger.

use block2::RcBlock;
use objc2::runtime::Bool;
use objc2_foundation::{NSError, NSString};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNMutableNotificationContent, UNNotificationRequest,
    UNNotificationSound, UNUserNotificationCenter,
};
use tokenmon_core::alerts::{Notifier, ThresholdAlert};

/// Posts threshold alerts. The notification center exists only for a process
/// running from an app bundle; outside one, alerts are logged instead.
pub struct MacNotifier {
    bundled: bool,
}

impl MacNotifier {
    /// A notifier; `bundled` says whether this process runs from an `.app`.
    pub fn new(bundled: bool) -> Self {
        Self { bundled }
    }

    /// Asks for alert and sound permission. macOS shows its prompt only while
    /// the user has not answered yet.
    pub fn request_authorization(&self) {
        if !self.bundled {
            return;
        }
        let done = RcBlock::new(|granted: Bool, _error: *mut NSError| {
            if !granted.as_bool() {
                tracing::info!("notifications are not allowed");
            }
        });
        UNUserNotificationCenter::currentNotificationCenter()
            .requestAuthorizationWithOptions_completionHandler(
                UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound,
                &done,
            );
    }
}

impl Notifier for MacNotifier {
    fn deliver(&self, alert: &ThresholdAlert) {
        if !self.bundled {
            tracing::info!(provider = %alert.provider, "alert outside an app bundle: {}", alert.body());
            return;
        }
        let content = UNMutableNotificationContent::new();
        content.setTitle(&NSString::from_str(&alert.localized_title()));
        content.setBody(&NSString::from_str(&alert.body()));
        content.setSound(Some(&UNNotificationSound::defaultSound()));
        let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
            &NSString::from_str(&alert.id()),
            &content,
            None,
        );
        UNUserNotificationCenter::currentNotificationCenter()
            .addNotificationRequest_withCompletionHandler(&request, None);
    }
}
