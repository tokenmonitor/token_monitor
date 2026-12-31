import Foundation
import SwiftUI

/// The folder the app and its widget share.
enum SharedFolder {
    static let group = "group.com.modelmonitor.app.ios"

    static var url: URL? {
        FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: group)
    }
}

/// The usage figures the app writes (`snapshot.rs`). It holds no cookie, token
/// or e-mail.
struct SharedSnapshot: Decodable {
    /// One plan's headline window.
    struct Figures: Decodable {
        /// The provider's id.
        let plan: String
        let signedIn: Bool
        /// The provider's switch is off.
        let off: Bool?
        let label: String?
        let usedPercent: Double?
        let resetsAt: Int64?
        let updatedAt: Int64?
        /// The short window, when there is one, then the headline one.
        let windows: [Window]?
        /// The used-up window that stops the plan.
        let usedUp: Window?
        let advice: Advice?
        /// This week by day.
        let days: [Day]?
        /// The daily budget's line.
        let pace: Pace?
        /// What used the pool.
        let breakdown: Breakdown?
    }

    /// The daily budget's line about today.
    struct Pace: Decodable {
        enum Tone: String, Decodable {
            case good
            case warning
            case risk
        }

        let line: String
        let tone: Tone
        /// When the day it speaks of ends.
        let until: Int64
    }

    /// A color the app chose.
    struct Tint: Decodable {
        let red: Double
        let green: Double
        let blue: Double
        let alpha: Double

        var color: Color {
            Color(.sRGB, red: red, green: green, blue: blue, opacity: alpha)
        }
    }

    /// What used the pool: one bar split by product, then the legend.
    struct Breakdown: Decodable {
        struct Part: Decodable {
            let fraction: Double
            /// `nil` for the unused rest.
            let color: Tint?
        }

        struct Share: Decodable {
            let name: String
            let value: String
            let color: Tint
        }

        let bar: [Part]
        let legend: [Share]
    }

    /// Today's use by hour.
    struct Today: Decodable {
        struct Segment: Decodable {
            let height: Double
            let color: Tint
        }

        struct Hour: Decodable {
            /// Bottom to top.
            let segments: [Segment]
            let label: String?
        }

        struct Entry: Decodable {
            let title: String
            let color: Tint
        }

        /// When the day ends.
        let until: Int64
        let hours: [Hour]
        let legend: [Entry]
        /// What the chart says when it has no hours.
        let empty: String?
    }

    /// One provider's card as the All page words it.
    struct Card: Decodable {
        /// The provider's id.
        let provider: String
        let title: String
        /// The share used, as text.
        let used: String?
        /// Fill of the bar, from 0 to 1.
        let fraction: Double
        let resetsAt: Int64?
        /// The window that resets, for a provider with no plan entry.
        let window: String?
        /// Money left as text, for a provider that sells credit.
        let left: String?
        let updatedAt: Int64?
    }

    /// One day of a plan's week.
    struct Day: Decodable {
        let weekday: String
        /// The day's use as text; `nil` when it was never read.
        let used: String?
        /// Height of its fill, from 0 to 1.
        let fill: Double
        let future: Bool
    }

    /// One rate-limit window.
    struct Window: Decodable {
        let label: String
        let usedPercent: Double
        let resetsAt: Int64?
        /// The window is five hours long.
        let fiveHour: Bool?

        /// The name a widget has room for.
        var name: String {
            fiveHour == true ? "5-hour" : label
        }
    }

    /// Whether to keep using a plan now, as the app decided it.
    struct Advice: Decodable {
        enum Verdict: String, Decodable {
            case go
            case easy
            case stop
        }

        let verdict: Verdict
        let leftPercent: Double?
        /// The pace line that says to go easy or to stop.
        let note: String?
        /// When the used-up window resets.
        let resetsAt: Int64?
        /// From this moment the advice is out of date.
        let validUntil: Int64?
    }

    let plans: [Figures]
    /// The providers that are on and signed in, in the app's order.
    let cards: [Card]?
    let today: Today?

    /// The snapshot on disk, or `nil` before the app has written one.
    static func read() -> SharedSnapshot? {
        guard let url = SharedFolder.url?.appending(path: "snapshot.json"),
              let data = try? Data(contentsOf: url)
        else { return nil }
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        return try? decoder.decode(SharedSnapshot.self, from: data)
    }
}
