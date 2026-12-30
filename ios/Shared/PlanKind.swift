import SwiftUI

/// How a provider looks, for the app and the widget. Raw values are the provider
/// ids, which the snapshot uses and the logo assets are named after.
enum PlanKind: String {
    case claude
    case chatgpt
    case grok
    case openrouter

    var name: String {
        switch self {
        case .claude: "Claude"
        case .chatgpt: "ChatGPT"
        case .grok: "Grok"
        case .openrouter: "OpenRouter"
        }
    }

    /// What the plan's figures measure.
    var limitsName: String {
        switch self {
        case .claude: "Claude limits"
        case .chatgpt: "Codex limits"
        case .grok: "SuperGrok limits"
        case .openrouter: "OpenRouter credits"
        }
    }

    /// The accent as bars and charts draw it.
    var barColor: Color {
        accent.opacity(0.85)
    }

    /// The provider's accent color (`theme.slint`).
    private var accent: Color {
        switch self {
        case .claude: Color(red: 217 / 255, green: 120 / 255, blue: 87 / 255)
        case .chatgpt: Color(red: 41 / 255, green: 133 / 255, blue: 117 / 255)
        case .grok: Color(red: 28 / 255, green: 97 / 255, blue: 209 / 255)
        case .openrouter: Color(red: 115 / 255, green: 92 / 255, blue: 230 / 255)
        }
    }
}

/// The provider's mark, in the text color.
struct PlanLogo: View {
    let plan: PlanKind
    var size: CGFloat = 28

    var body: some View {
        Image(plan.rawValue)
            .resizable()
            .scaledToFit()
            .frame(width: size, height: size)
            .accessibilityHidden(true)
    }
}
