import SwiftUI

/// The desktop panels' palette (`theme.slint`), in light and dark.
enum Theme {
    static let window = dynamic(light: 0xECECEC, dark: 0x323232)
    static let card = dynamic(light: 0xFFFFFF, dark: 0x1E1E1E)
    static let action = dynamic(light: 0x34303D, dark: 0x5A5468)
    static let good = dynamic(light: 0x087347, dark: 0x64D9A1)
    static let track = Color.primary.opacity(0.12)

    private static func dynamic(light: UInt32, dark: UInt32) -> Color {
        Color(uiColor: UIColor { traits in
            let value = traits.userInterfaceStyle == .dark ? dark : light
            return UIColor(
                red: CGFloat((value >> 16) & 0xFF) / 255,
                green: CGFloat((value >> 8) & 0xFF) / 255,
                blue: CGFloat(value & 0xFF) / 255,
                alpha: 1
            )
        })
    }
}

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
        case .claude: Color(red: 217 / 255, green: 120 / 255, blue: 87 / 255)
        case .chatGpt: Color(red: 41 / 255, green: 133 / 255, blue: 117 / 255)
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
