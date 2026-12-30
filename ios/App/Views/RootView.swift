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

/// The plan pages behind a segmented control.
private struct HomeView: View {
    let model: AppModel
    @AppStorage("page") private var page = PlanKind.claude.rawValue

    var body: some View {
        VStack(spacing: 0) {
            Picker("Plan", selection: $page) {
                ForEach(model.dashboard.plans, id: \.plan) { state in
                    Text(state.plan.kind.name).tag(state.plan.kind.rawValue)
                }
            }
            .pickerStyle(.segmented)
            .padding(.horizontal, 16)
            if let state = model.dashboard.plans.first(where: { $0.plan.kind.rawValue == page }) {
                PlanView(model: model, state: state)
            }
        }
        .background(Theme.window)
        .navigationTitle("TokenMon")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            NavigationLink("Plans") {
                ConnectView(model: model)
            }
        }
    }
}
