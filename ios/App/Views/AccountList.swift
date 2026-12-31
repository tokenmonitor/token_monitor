import SwiftUI

/// A card with a row per provider, in the order of the settings.
struct AccountList<Trailing: View, Key: View>: View {
    let dashboard: Dashboard
    /// When each provider was last read, where the list says so.
    var updated: (Source) -> Int64? = { _ in nil }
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
                    updatedAt: updated(source),
                    error: state.signedIn ? nil : state.error
                ) {
                    trailing(state)
                }
            }
        case .openRouter:
            AccountRow(
                kind: .openrouter,
                detail: PlanKind.openrouter.limitsName,
                updatedAt: updated(source),
                error: nil
            ) {
                key()
            }
        }
    }
}

private struct AccountRow<Trailing: View>: View {
    let kind: PlanKind
    let detail: String
    let updatedAt: Int64?
    let error: String?
    @ViewBuilder let trailing: Trailing

    var body: some View {
        HStack(spacing: 10) {
            PlanLogo(plan: kind, size: Spacing.logo)
            VStack(alignment: .leading, spacing: 2) {
                Text(kind.name)
                    .fontWeight(.semibold)
                Text(detail)
                    .textStep(.note)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                    .truncationMode(.middle)
                if let updatedAt {
                    let date = Date(timeIntervalSince1970: TimeInterval(updatedAt))
                    Text("Updated \(date, format: .relative(presentation: .named))")
                        .textStep(.note)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }
                if let error {
                    Text(error)
                        .textStep(.note)
                        .foregroundStyle(Theme.risk)
                }
            }
            Spacer(minLength: 0)
            trailing
                .lineLimit(1)
                .fixedSize()
        }
        .padding(Spacing.card)
    }
}

/// Opens the plan's sign-in sheet.
struct SignInButton: View {
    let model: AppModel
    let plan: Plan

    var body: some View {
        CapsuleButton {
            model.startSignIn(plan)
        } label: {
            Text("Sign In")
        }
    }
}
