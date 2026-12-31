import Foundation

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
        let advice: Advice?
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
