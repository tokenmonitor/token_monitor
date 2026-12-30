import SwiftUI

/// The app's screens, its sign-in sheet and the refresh on coming to the front.
struct RootView: View {
    @Bindable var model: AppModel
    @AppStorage("welcomed") private var welcomed = false
    @AppStorage("setUp") private var setUp = false
    @Environment(\.scenePhase) private var scenePhase

    var body: some View {
        screen
            .sheet(item: $model.signIn, onDismiss: model.reload) { controller in
                SignInSheet(controller: controller)
            }
            .onChange(of: scenePhase, initial: true) { _, phase in
                switch phase {
                case .active: Task { await model.refresh() }
                case .background: BackgroundRefresh.schedule()
                default: break
                }
            }
    }

    @ViewBuilder
    private var screen: some View {
        if !welcomed {
            WelcomeView { welcomed = true }
        } else if !setUp {
            NavigationStack {
                ConnectView(model: model) { setUp = true }
            }
        } else {
            NavigationStack {
                HomeView(model: model)
            }
        }
    }
}

/// The plan pages behind the tab grid.
private struct HomeView: View {
    let model: AppModel
    @AppStorage("page") private var page = PlanKind.claude

    var body: some View {
        VStack(spacing: 0) {
            TabGrid(plans: model.dashboard.plans.map(\.plan.kind), selection: $page)
                .padding(.horizontal, 16)
            if let state = model.dashboard.plans.first(where: { $0.plan.kind == page }) {
                PlanView(model: model, state: state)
            }
        }
        .background(Theme.window)
        // The page is named by its own header; the app shows no name of its own.
        .navigationTitle("")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            NavigationLink {
                SettingsView(model: model)
            } label: {
                Label("Settings", systemImage: "gearshape")
            }
        }
    }
}
