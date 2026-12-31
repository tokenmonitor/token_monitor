import SwiftUI
import WidgetKit

/// The accounts, the usage alert and how TokenMon looks.
struct SettingsView: View {
    let model: AppModel
    @AppStorage(Appearance.lightModeKey, store: Appearance.store) private var light = false
    @State private var addingKey = false

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 7) {
                heading("Providers")
                ProviderSwitches(model: model)
                Text("Providers you turn off stay signed in. At least one stays on.")
                    .textStep(.note)
                    .foregroundStyle(.secondary)
                    .padding(.horizontal, 4)
                heading("Accounts")
                    .padding(.top, 14)
                AccountList(dashboard: model.dashboard, updated: updatedAt) { state in
                    if state.signedIn {
                        SignOutButton { model.signOut(state.plan) }
                    } else {
                        SignInButton(model: model, plan: state.plan)
                    }
                } key: {
                    if model.openRouter().keySaved {
                        SignOutButton { model.removeKey() }
                    } else {
                        AddKeyButton { addingKey = true }
                    }
                }
                heading("Alerts")
                    .padding(.top, 14)
                AlertsCard(model: model)
                heading("Appearance")
                    .padding(.top, 14)
                Toggle("Light mode", isOn: $light)
                    .fontWeight(.semibold)
                    .padding(Spacing.card)
                    .card()
                Text("TokenMon has no servers and never sees your passwords.")
                    .textStep(.note)
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity)
                    .multilineTextAlignment(.center)
                    .padding(.top, 14)
            }
            .padding(Spacing.page)
        }
        .background(Theme.window)
        .navigationTitle("Settings")
        .sheet(isPresented: $addingKey) { AddKeyView(model: model) }
        .onChange(of: light) {
            WidgetCenter.shared.reloadAllTimelines()
        }
    }

    private func updatedAt(_ source: Source) -> Int64? {
        switch source {
        case .plan(let plan):
            model.dashboard.plans.first { $0.plan == plan && $0.signedIn }?.updatedAt
        case .openRouter:
            model.openRouter().updatedAt
        }
    }

    private func heading(_ text: String) -> some View {
        Text(text)
            .textCase(.uppercase)
            .textStep(.small, weight: .semibold)
            .tracking(1.4)
            .foregroundStyle(.secondary)
            .padding(.horizontal, 4)
            .accessibilityAddTraits(.isHeader)
    }
}
