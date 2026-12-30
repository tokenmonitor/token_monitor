import SwiftUI

@main
struct TokenMonApp: App {
    private let launch = Result { try AppModel() }

    var body: some Scene {
        WindowGroup {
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
