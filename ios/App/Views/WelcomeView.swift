import SwiftUI

/// The first screen.
struct WelcomeView: View {
    let start: () -> Void

    var body: some View {
        VStack(spacing: 14) {
            Spacer()
            Image("Mascot")
                .resizable()
                .scaledToFit()
                .frame(maxWidth: 198)
                .accessibilityLabel("TokenMon")
            Text("Will my tokens last the week?")
                .textStep(.hero, weight: .bold)
            Text("See how much of each AI plan you have used, and when it resets.")
                .foregroundStyle(.secondary)
            Spacer()
            Button(action: start) {
                Text("Get started")
                    .fontWeight(.semibold)
                    .frame(maxWidth: .infinity)
            }
            .buttonStyle(.borderedProminent)
            .controlSize(.large)
            .tint(Theme.action)
            Text("Your sign-ins stay on this iPhone.")
                .textStep(.note)
                .foregroundStyle(.secondary)
        }
        .multilineTextAlignment(.center)
        .padding(24)
        .frame(maxWidth: .infinity)
        .background(Theme.window)
    }
}
