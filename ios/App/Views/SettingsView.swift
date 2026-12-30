import SwiftUI
import WidgetKit

/// The accounts, the usage alert and how TokenMon looks.
struct SettingsView: View {
    let model: AppModel
    @AppStorage(Appearance.lightModeKey, store: Appearance.store) private var light = false
    @State private var addingKey = false

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 8) {
                heading("Providers")
                ProviderSwitches(model: model)
                Text("A provider that is off stays signed in. One stays on.")
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                    .padding(.horizontal, 4)
                heading("Accounts")
                    .padding(.top, 16)
                AccountList(dashboard: model.dashboard) { state in
                    if state.signedIn {
                        Button("Sign Out", role: .destructive) { model.signOut(state.plan) }
                            .font(.subheadline.weight(.semibold))
                    } else {
                        SignInButton(model: model, plan: state.plan)
                    }
                } key: {
                    if model.openRouter().keySaved {
                        Button("Sign Out", role: .destructive) { model.removeKey() }
                            .font(.subheadline.weight(.semibold))
                    } else {
                        AddKeyButton { addingKey = true }
                    }
                }
                heading("Alerts")
                    .padding(.top, 16)
                AlertsCard(model: model)
                heading("Appearance")
                    .padding(.top, 16)
                Toggle("Light mode", isOn: $light)
                    .fontWeight(.semibold)
                    .padding(16)
                    .card()
                Text("TokenMon has no servers and never sees your passwords.")
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity)
                    .multilineTextAlignment(.center)
                    .padding(.top, 16)
            }
            .padding(16)
        }
        .background(Theme.window)
        .navigationTitle("Settings")
        .sheet(isPresented: $addingKey) { AddKeyView(model: model) }
        .onChange(of: light) {
            WidgetCenter.shared.reloadAllTimelines()
        }
    }

    private func heading(_ text: String) -> some View {
        Text(text)
            .textCase(.uppercase)
            .font(.caption.weight(.semibold))
            .tracking(1.4)
            .foregroundStyle(.secondary)
            .padding(.horizontal, 4)
            .accessibilityAddTraits(.isHeader)
    }
}
