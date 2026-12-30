import SwiftUI

/// The app's entry point.
@main
struct TokenMonApp: App {
    var body: some Scene {
        WindowGroup {
            Text("TokenMon \(coreVersion())")
        }
    }
}
