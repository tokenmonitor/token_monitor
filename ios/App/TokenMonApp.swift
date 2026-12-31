import SwiftUI

@main
struct TokenMonApp: App {
    private let launch = Result { try AppModel() }
    @AppStorage(Appearance.lightModeKey, store: Appearance.store) private var light = false

    init() {
        // Before launch ends, so a notification is never missed.
        Alerts.shared.activate()
    }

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
            .textStep(.body)
            .panelInk()
            .preferredColorScheme(Appearance.scheme(light: light))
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
