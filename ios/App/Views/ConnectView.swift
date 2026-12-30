import SwiftUI

/// The plans and whether each is signed in.
struct ConnectView: View {
    let model: AppModel

    var body: some View {
        List {
            Section {
                ForEach(model.dashboard.plans, id: \.plan) { state in
                    row(state)
                }
            } header: {
                Text("Sign in to the ones you use.")
            }
        }
        .navigationTitle("Connect your plans")
        .refreshable { await model.refresh() }
    }

    private func row(_ state: PlanState) -> some View {
        HStack {
            VStack(alignment: .leading) {
                Text(state.plan == .claude ? "Claude" : "ChatGPT")
                ForEach(state.limits, id: \.label) { limit in
                    Text("\(limit.label): \(limit.usedPercent, format: .number.precision(.fractionLength(0)))% used")
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                }
                if let error = state.error {
                    Text(error)
                        .font(.footnote)
                        .foregroundStyle(.red)
                }
            }
            Spacer()
            if state.signedIn {
                Button("Sign Out", role: .destructive) { model.signOut(state.plan) }
            } else {
                Button("Sign In") { model.startSignIn(state.plan) }
            }
        }
        .buttonStyle(.bordered)
    }
}
