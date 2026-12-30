import SwiftUI

extension Plan {
    var name: String {
        switch self {
        case .claude: "Claude"
        case .chatGpt: "ChatGPT"
        }
    }

    /// The provider's accent color.
    var accent: Color {
        switch self {
        case .claude: Theme.claude
        case .chatGpt: Theme.chatGpt
        }
    }

    /// The asset catalog name of the provider's logo.
    var logo: String {
        switch self {
        case .claude: "claude"
        case .chatGpt: "chatGpt"
        }
    }
}

/// The provider's mark, in the text color.
struct PlanLogo: View {
    let plan: Plan
    var size: CGFloat = 28

    var body: some View {
        Image(plan.logo)
            .resizable()
            .scaledToFit()
            .frame(width: size, height: size)
            .accessibilityHidden(true)
    }
}
