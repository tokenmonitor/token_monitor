import UserNotifications

/// Threshold alerts as local notifications. They are checked when the app
/// refreshes, so one can arrive late.
final class Alerts: NSObject, UNUserNotificationCenterDelegate, Sendable {
    static let shared = Alerts()

    private var center: UNUserNotificationCenter {
        .current()
    }

    /// Lets an alert show while TokenMon is open.
    func activate() {
        center.delegate = self
    }

    func userNotificationCenter(
        _: UNUserNotificationCenter,
        willPresent _: UNNotification
    ) async -> UNNotificationPresentationOptions {
        [.banner, .sound]
    }

    /// What iOS lets TokenMon do.
    func status() async -> UNAuthorizationStatus {
        await center.notificationSettings().authorizationStatus
    }

    /// Whether iOS lets TokenMon notify.
    func allowed() async -> Bool {
        await status() == .authorized
    }

    /// Asks iOS for permission, which it does only once; the answer.
    func ask() async -> Bool {
        (try? await center.requestAuthorization(options: [.alert, .sound])) ?? false
    }

    func post(_ alert: Alert) async {
        let content = UNMutableNotificationContent()
        content.title = alert.title
        content.body = alert.body
        content.sound = .default
        try? await center.add(UNNotificationRequest(identifier: alert.id, content: content, trigger: nil))
    }
}
