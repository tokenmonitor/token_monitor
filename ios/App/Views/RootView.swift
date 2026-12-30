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

/// The All page and the providers' pages behind the tab grid.
private struct HomeView: View {
    let model: AppModel
    @AppStorage("page") private var page = Page.all

    private var pages: [Page] {
        [.all] + model.dashboard.providers.filter(\.on).map { Page($0.source.kind) }
    }

    /// The stored page, or All when its provider is off.
    private var current: Page {
        pages.contains(page) ? page : .all
    }

    var body: some View {
        VStack(spacing: 0) {
            TabGrid(pages: pages, selection: Binding(get: { current }, set: { page = $0 }))
                .padding(.horizontal, 16)
            if let state = model.dashboard.plans.first(where: { $0.plan.kind == current.plan }) {
                PlanView(model: model, state: state)
            } else if current == .openrouter {
                OpenRouterView(model: model)
            } else {
                OverviewView(model: model) { page = Page($0) }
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
