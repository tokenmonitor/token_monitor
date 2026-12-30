import BackgroundTasks
import os

/// Asks iOS to wake the app so the widget's figures stay current. The system
/// decides when, and may not.
enum BackgroundRefresh {
    static let identifier = "com.modelmonitor.app.ios.refresh"
    private static let delay: TimeInterval = 30 * 60

    static func schedule() {
        let request = BGAppRefreshTaskRequest(identifier: identifier)
        request.earliestBeginDate = Date(timeIntervalSinceNow: delay)
        do {
            try BGTaskScheduler.shared.submit(request)
        } catch {
            Logger(subsystem: "com.modelmonitor.app.ios", category: "refresh")
                .warning("background refresh not scheduled: \(error.localizedDescription, privacy: .public)")
        }
    }
}
