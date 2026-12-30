import SwiftUI

/// The plans and whether each is signed in.
struct ConnectView: View {
    let model: AppModel
    /// Set during first-run setup: leaves this screen.
    var done: (() -> Void)?

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                Text("Sign in to the ones you use. You can add more later.")
                    .foregroundStyle(.secondary)
                VStack(spacing: 0) {
                    ForEach(model.dashboard.plans, id: \.plan) { state in
                        row(state)
                        if state.plan != model.dashboard.plans.last?.plan {
                            Divider()
                        }
                    }
                }
                .background(Theme.card, in: RoundedRectangle(cornerRadius: 16))
                if let done {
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
            }
            .padding(16)
        }
        .background(Theme.window)
        .navigationTitle("Connect your plans")
    }

    private func row(_ state: PlanState) -> some View {
        HStack(spacing: 12) {
            PlanLogo(plan: state.plan)
            VStack(alignment: .leading, spacing: 2) {
                Text(state.plan.name)
                    .fontWeight(.semibold)
                Text(subtitle(state))
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                if let error = state.error, !state.signedIn {
                    Text(error)
                        .font(.footnote)
                        .foregroundStyle(.red)
                }
            }
            Spacer()
            if state.signedIn {
                Text("Signed in")
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(Theme.good)
            } else {
                Button("Sign In") { model.startSignIn(state.plan) }
                    .buttonStyle(.bordered)
                    .buttonBorderShape(.capsule)
            }
        }
        .padding(16)
    }

    private func subtitle(_ state: PlanState) -> String {
        if let email = state.email {
            return email
        }
        return state.plan == .chatGpt ? "Codex limits" : "Claude limits"
    }
}
