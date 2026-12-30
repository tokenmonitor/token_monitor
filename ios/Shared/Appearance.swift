import SwiftUI

/// Whether TokenMon is light. It is dark unless the user switches that on in
/// Settings, whatever the iPhone is set to. The app keeps the choice in the
/// App Group, where its widget reads it.
enum Appearance {
    static let lightModeKey = "lightMode"
    static var store: UserDefaults? {
        UserDefaults(suiteName: SharedFolder.group)
    }

    static var isLight: Bool {
        store?.bool(forKey: lightModeKey) ?? false
    }

    static func scheme(light: Bool) -> ColorScheme {
        light ? .light : .dark
    }
}
