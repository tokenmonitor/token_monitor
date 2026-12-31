import SwiftUI

/// A card with a switch per provider.
struct ProviderSwitches: View {
    let model: AppModel

    var body: some View {
        VStack(spacing: 0) {
            ForEach(model.dashboard.providers, id: \.source) { provider in
                if provider.source != model.dashboard.providers.first?.source {
                    Divider()
                }
                row(provider)
            }
        }
        .card()
    }

    private func row(_ provider: ProviderSwitch) -> some View {
        let isOn = Binding(
            get: { provider.on },
            set: { model.setProvider(provider.source, on: $0) }
        )
        return Toggle(isOn: isOn) {
            HStack(spacing: 10) {
                PlanLogo(plan: provider.source.kind, size: Spacing.logo)
                Text(provider.source.kind.name)
                    .fontWeight(.semibold)
            }
        }
        .disabled(provider.locked)
        .padding(.horizontal, Spacing.card)
        .padding(.vertical, 10)
    }
}
