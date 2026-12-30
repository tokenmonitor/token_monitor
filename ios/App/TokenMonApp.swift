import SwiftUI

@main
struct TokenMonApp: App {
    private let launch = Result { try AppModel() }

    var body: some Scene {
        WindowGroup {
            Group {
                switch launch {
                case let .success(model):
                    RootView(model: model)
                case let .failure(error):
                    ContentUnavailableView(
                        "TokenMon could not start",
                        systemImage: "exclamationmark.triangle",
                        description: Text(String(describing: error))
                    )
                }
            }
            .panelInk()
            // TokenMon is dark, whatever the iPhone is set to.
            .preferredColorScheme(.dark)
        }
        .backgroundTask(.appRefresh(BackgroundRefresh.identifier)) {
            BackgroundRefresh.schedule()
            await refresh()
        }
    }

    private func refresh() async {
        if case let .success(model) = launch {
            await model.refresh()
        }
    }
}
