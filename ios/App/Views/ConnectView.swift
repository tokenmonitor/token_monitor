import SwiftUI

/// First run: the plans to sign in to.
struct ConnectView: View {
    let model: AppModel
    /// Leaves this screen.
    let done: () -> Void
    @State private var addingKey = false

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                Text("Sign in to the ones you use. You can add more later.")
                    .foregroundStyle(.secondary)
                AccountList(dashboard: model.dashboard) { state in
                    if state.signedIn {
                        Text("Signed in")
                            .textStep(.detail, weight: .semibold)
                            .foregroundStyle(Theme.good)
                    } else {
                        SignInButton(model: model, plan: state.plan)
                    }
                } key: {
                    if model.openRouter().keySaved {
                        Text("Key saved")
                            .textStep(.detail, weight: .semibold)
                            .foregroundStyle(Theme.good)
                    } else {
                        AddKeyButton { addingKey = true }
                    }
                }
                Button {
                    model.finishSetup()
                    done()
                } label: {
                    Text("Continue")
                        .fontWeight(.semibold)
                        .frame(maxWidth: .infinity)
                }
                .buttonStyle(.borderedProminent)
                .controlSize(.large)
                .tint(Theme.action)
                .disabled(!model.dashboard.plans.contains(where: \.signedIn) && !model.openRouter().keySaved)
            }
            .padding(Spacing.page)
        }
        .background(Theme.window)
        .navigationTitle("Connect your plans")
        .sheet(isPresented: $addingKey) { AddKeyView(model: model) }
    }
}
