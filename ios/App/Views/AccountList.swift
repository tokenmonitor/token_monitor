import SwiftUI

/// A card with a row per provider: each plan, then the `OpenRouter` key.
struct AccountList<Trailing: View, Key: View>: View {
    let plans: [PlanState]
    /// What a plan's row offers.
    @ViewBuilder let trailing: (PlanState) -> Trailing
    /// What the key's row offers.
    @ViewBuilder let key: () -> Key

    var body: some View {
        VStack(spacing: 0) {
            ForEach(plans, id: \.plan) { state in
                AccountRow(
                    kind: state.plan.kind,
                    detail: state.email ?? state.plan.kind.limitsName,
                    error: state.signedIn ? nil : state.error
                ) {
                    trailing(state)
                }
                Divider()
            }
            AccountRow(kind: .openrouter, detail: PlanKind.openrouter.limitsName, error: nil) {
                key()
            }
        }
        .card()
    }
}

private struct AccountRow<Trailing: View>: View {
    let kind: PlanKind
    let detail: String
    let error: String?
    @ViewBuilder let trailing: Trailing

    var body: some View {
        HStack(spacing: 12) {
            PlanLogo(plan: kind)
            VStack(alignment: .leading, spacing: 2) {
                Text(kind.name)
                    .fontWeight(.semibold)
                Text(detail)
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                if let error {
                    Text(error)
                        .font(.footnote)
                        .foregroundStyle(Theme.risk)
                }
            }
            Spacer()
            trailing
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
