import Foundation

/// When a limit resets, in words: the time left within a day, else the day.
enum ResetCaption {
    static func text(for resetsAt: Int64?, now: Date) -> String? {
        guard let resetsAt else { return nil }
        let date = Date(timeIntervalSince1970: TimeInterval(resetsAt))
        let seconds = date.timeIntervalSince(now)
        if seconds <= 0 {
            return "Resets now"
        }
        if seconds < 24 * 3600 {
            let left = Duration.seconds(seconds)
                .formatted(.units(allowed: [.hours, .minutes], width: .narrow))
            return "Resets in \(left)"
        }
        return "Resets \(date.formatted(.dateTime.weekday(.wide).hour().minute()))"
    }
}
