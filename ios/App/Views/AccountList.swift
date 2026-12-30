import SwiftUI

/// A card with a row per plan: its name, account and what `trailing` offers.
struct AccountList<Trailing: View>: View {
    let plans: [PlanState]
    @ViewBuilder let trailing: (PlanState) -> Trailing

    var body: some View {
        VStack(spacing: 0) {
            ForEach(plans, id: \.plan) { state in
                row(state)
                if state.plan != plans.last?.plan {
                    Divider()
                }
            }
        }
        .card()
    }

    private func row(_ state: PlanState) -> some View {
        HStack(spacing: 12) {
            PlanLogo(plan: state.plan.kind)
            VStack(alignment: .leading, spacing: 2) {
                Text(state.plan.kind.name)
                    .fontWeight(.semibold)
                Text(state.email ?? state.plan.kind.limitsName)
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                if let error = state.error, !state.signedIn {
                    Text(error)
                        .font(.footnote)
                        .foregroundStyle(Theme.risk)
                }
            }
            Spacer()
            trailing(state)
        }
        .padding(16)
    }
}

/// Opens the plan's sign-in sheet.
struct SignInButton: View {
    let model: AppModel
    let plan: Plan

    var body: some View {
        Button("Sign In") { model.startSignIn(plan) }
            .buttonStyle(.bordered)
            .buttonBorderShape(.capsule)
    }
}
