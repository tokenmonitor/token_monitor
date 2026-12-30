import SwiftUI

/// First run: the plans to sign in to.
struct ConnectView: View {
    let model: AppModel
    /// Leaves this screen.
    let done: () -> Void

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                Text("Sign in to the ones you use. You can add more later.")
                    .foregroundStyle(.secondary)
                AccountList(plans: model.dashboard.plans) { state in
                    if state.signedIn {
                        Text("Signed in")
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(Theme.good)
                    } else {
                        SignInButton(model: model, plan: state.plan)
                    }
                }
                Button(action: done) {
                    Text("Continue")
                        .fontWeight(.semibold)
                        .frame(maxWidth: .infinity)
                }
                .buttonStyle(.borderedProminent)
                .controlSize(.large)
                .tint(Theme.action)
                .disabled(!model.dashboard.plans.contains(where: \.signedIn))
            }
            .padding(16)
        }
        .background(Theme.window)
        .navigationTitle("Connect your plans")
    }
}
