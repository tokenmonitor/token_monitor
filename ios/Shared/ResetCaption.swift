import Foundation

/// When a limit resets and when figures were fetched, in words.
enum ResetCaption {
    /// Whether the window has ended, so that figures fetched for it are out of
    /// date.
    static func hasReset(_ resetsAt: Int64?, now: Date) -> Bool {
        resetsAt.map { date($0) <= now } ?? false
    }

    /// The day and time, which stays true however long it is on screen.
    static func day(for resetsAt: Int64?) -> String? {
        guard let resetsAt else { return nil }
        let reset = date(resetsAt)
        return "Resets \(reset.formatted(.dateTime.weekday(.abbreviated).hour().minute()))"
    }

    /// The time left until `seconds`, as `3h 20m`, `2d 4h` or `45m`.
    static func countdown(to seconds: Int64, from now: Date) -> String {
        let minutes = max(Int(date(seconds).timeIntervalSince(now) / 60), 0)
        let (days, hours) = (minutes / 1440, minutes / 60)
        if days > 0 {
            return "\(days)d \(hours % 24)h"
        }
        return hours > 0 ? "\(hours)h \(minutes % 60)m" : "\(minutes)m"
    }

    /// `resets in 3h 20m` within a day, else the day, as `resets Sat`.
    static func resets(_ seconds: Int64, now: Date) -> String {
        let within = date(seconds).timeIntervalSince(now) < 24 * 60 * 60
        return "resets \(within ? "in " : "")\(until(seconds, now: now))"
    }

    /// The time left within a day, else the day.
    static func until(_ seconds: Int64, now: Date) -> String {
        date(seconds).timeIntervalSince(now) < 24 * 60 * 60
            ? countdown(to: seconds, from: now)
            : shortDay(seconds, now: now)
    }

    /// A short line for a window: the time left within a day, else the day.
    static func short(for seconds: Int64, now: Date) -> String {
        let moment = date(seconds)
        if moment.timeIntervalSince(now) < 24 * 60 * 60 {
            return "\(countdown(to: seconds, from: now)) left"
        }
        return "Resets \(moment.formatted(.dateTime.weekday(.abbreviated)))"
    }

    /// The day alone: a weekday within a week, else the date.
    static func shortDay(_ seconds: Int64, now: Date) -> String {
        let moment = date(seconds)
        if moment.timeIntervalSince(now) < 7 * 24 * 60 * 60 {
            return moment.formatted(.dateTime.weekday(.abbreviated))
        }
        return moment.formatted(.dateTime.month(.abbreviated).day())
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
