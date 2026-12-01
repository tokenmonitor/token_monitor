import SwiftUI

/// "Sign out" affordance for signed-in provider surfaces.
///
/// Renders as a full-width, right-aligned row: a tertiary icon that swaps to an
/// inline Yes/Cancel pair when pressed. `action` runs only after the user
/// confirms.
///
/// - Parameters:
///   - provider: Provider whose session this button ends; names the confirm prompt.
///   - action: Invoked after the user confirms; typically `auth.signOut()`.
struct ProviderSignOutButton: View {
    let provider: MonitorProvider
    let action: () -> Void

    @State private var isConfirming: Bool

    /// - Parameter isConfirming: Starts on the confirm/cancel pair when true.
    init(provider: MonitorProvider, isConfirming: Bool = false, action: @escaping () -> Void) {
        self.provider = provider
        self.action = action
        _isConfirming = State(initialValue: isConfirming)
    }

    var body: some View {
        HStack(spacing: 6) {
            Spacer()
            if isConfirming {
                confirmControls
            } else {
                signOutIcon
            }
        }
    }

    private var signOutIcon: some View {
        Button {
            isConfirming = true
        } label: {
            Image(systemName: "person.crop.circle.badge.minus")
                .font(PanelTypography.caption)
                .foregroundStyle(.tertiary)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help("Sign out")
        .accessibilityLabel("Sign out")
    }

    private var confirmControls: some View {
        VStack(alignment: .trailing, spacing: 4) {
            Text(ConfirmAction.question("sign out of \(provider.displayName)"))
                .font(PanelTypography.caption)
                .foregroundStyle(.secondary)
                .multilineTextAlignment(.trailing)
                .fixedSize(horizontal: false, vertical: true)
            HStack(spacing: 12) {
                Button("Yes") {
                    isConfirming = false
                    action()
                }
                .buttonStyle(.plain)
                .foregroundStyle(.red)
                .accessibilityLabel("Yes")

                Button("Cancel") {
                    isConfirming = false
                }
                .buttonStyle(.plain)
                .foregroundStyle(.secondary)
                .accessibilityLabel("Cancel")
            }
            .font(PanelTypography.caption)
        }
    }
}
