import Foundation

/// When a limit resets and when figures were fetched, in words.
enum ResetCaption {
    /// Whether the window has ended, so that figures fetched for it are out of
    /// date.
    static func hasReset(_ resetsAt: Int64?, now: Date) -> Bool {
        resetsAt.map { date($0) <= now } ?? false
    }

    /// The time left within a day, else the day. For a screen that is redrawn.
    static func text(for resetsAt: Int64?, now: Date) -> String? {
        guard let resetsAt else { return nil }
        let seconds = date(resetsAt).timeIntervalSince(now)
        if seconds < 24 * 3600 {
            let left = Duration.seconds(seconds)
                .formatted(.units(allowed: [.hours, .minutes], width: .narrow))
            return "Resets in \(left)"
        }
        return day(for: resetsAt)
    }

    /// The day and time, which stays true however long it is on screen.
    static func day(for resetsAt: Int64?) -> String? {
        guard let resetsAt else { return nil }
        let reset = date(resetsAt)
        return "Resets \(reset.formatted(.dateTime.weekday(.abbreviated).hour().minute()))"
    }

    /// The clock time today, else with the day.
    static func time(_ seconds: Int64, now: Date) -> String {
        let moment = date(seconds)
        if Calendar.current.isDate(moment, inSameDayAs: now) {
            return moment.formatted(.dateTime.hour().minute())
        }
        return moment.formatted(.dateTime.weekday(.abbreviated).hour().minute())
    }

    private static func date(_ seconds: Int64) -> Date {
        Date(timeIntervalSince1970: TimeInterval(seconds))
    }
}
