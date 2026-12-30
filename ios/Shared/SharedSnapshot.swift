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
