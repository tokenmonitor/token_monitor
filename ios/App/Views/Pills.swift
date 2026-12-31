import SwiftUI

/// A short label in a capsule, such as a plan's name.
struct Pill: View {
    let text: String

    var body: some View {
        Text(text)
            .font(.caption.weight(.semibold))
            .lineLimit(1)
            .padding(.horizontal, 8)
            .padding(.vertical, 3)
            .background(Theme.selectedSegment, in: Capsule())
    }
}

/// How many saved limit resets the account has.
struct ResetsAvailablePill: View {
    let resets: ResetsPill

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack(spacing: 6) {
                Text(resets.label)
                Text(resets.count)
                    .monospacedDigit()
            }
            .font(.caption.weight(.semibold))
            .foregroundStyle(.primary)
            .padding(.horizontal, 10)
            .padding(.vertical, 5)
            .background(Color(resets.accent).opacity(0.22), in: Capsule())
            .accessibilityElement(children: .combine)
            .accessibilityHint(resets.help)
            // A reset about to be lost says when.
            if resets.expiresSoon {
                Text(resets.help)
                    .foregroundStyle(Theme.warning)
            }
        }
    }
}

/// The red button that ends a session.
struct SignOutButton: View {
    let action: () -> Void

    var body: some View {
        Button("Sign Out", role: .destructive, action: action)
            .font(.subheadline.weight(.semibold))
            .foregroundStyle(Theme.risk)
    }
}
