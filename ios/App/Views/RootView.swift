import SwiftUI

/// The app's screen, its sign-in sheet and the refresh on coming to the front.
struct RootView: View {
    @Bindable var model: AppModel
    @Environment(\.scenePhase) private var scenePhase

    var body: some View {
        NavigationStack {
            ConnectView(model: model)
        }
        .sheet(item: $model.signIn, onDismiss: model.reload) { controller in
            SignInSheet(controller: controller)
        }
        .onChange(of: scenePhase, initial: true) { _, phase in
            if phase == .active {
                Task { await model.refresh() }
            }
        }
    }
}
