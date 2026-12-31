import SwiftUI

/// A card with a row per provider, in the order of the settings.
struct AccountList<Trailing: View, Key: View>: View {
    let dashboard: Dashboard
    /// What a plan's row offers.
    @ViewBuilder let trailing: (PlanState) -> Trailing
    /// What the key's row offers.
    @ViewBuilder let key: () -> Key

    var body: some View {
        VStack(spacing: 0) {
            ForEach(dashboard.providers, id: \.source) { provider in
                if provider.source != dashboard.providers.first?.source {
                    Divider()
                }
                row(provider.source)
            }
        }
        .card()
    }

    @ViewBuilder
    private func row(_ source: Source) -> some View {
        switch source {
        case .plan(let plan):
            if let state = dashboard.plans.first(where: { $0.plan == plan }) {
                AccountRow(
                    kind: plan.kind,
                    detail: state.email ?? plan.kind.limitsName,
                    error: state.signedIn ? nil : state.error
                ) {
                    trailing(state)
                }
            }
        case .openRouter:
            AccountRow(kind: .openrouter, detail: PlanKind.openrouter.limitsName, error: nil) {
                key()
            }
        }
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
                    .lineLimit(1)
                    .truncationMode(.middle)
                if let error {
                    Text(error)
                        .font(.footnote)
                        .foregroundStyle(Theme.risk)
                }
            }
            Spacer(minLength: 0)
            trailing
                .lineLimit(1)
                .fixedSize()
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
            .font(.subheadline.weight(.semibold))
            .buttonStyle(.bordered)
            .buttonBorderShape(.capsule)
    }
}
