import SwiftUI

/// The Mac panel's colors. The dark window, card and card border are those of
/// `macos/crates/tokenmon-macos/src/panel_style.rs`; the rest, and every light
/// value, are `tokenmon-ui/ui/components/theme.slint`.
enum Theme {
    static let window = dynamic(light: 0xECECEC, dark: 0x1E1E1E)
    /// The window's color when dark, so a card is set apart by its border.
    static let card = dynamic(light: 0xFFFFFF, dark: 0x1E1E1E)
    static let border = ink(light: 0.10, dark: 0.12)

    static let primary = ink(light: 0.85, dark: 0.85)
    static let secondary = ink(light: 0.50, dark: 0.55)
    static let tertiary = ink(light: 0.26, dark: 0.25)

    /// The empty part of a usage bar, and the lines of the tab grid.
    static let track = primary.opacity(0.12)
    /// Around the day whose figures are shown.
    static let stemOutline = primary.opacity(0.35)
    static let selectedTab = primary.opacity(0.08)
    static let selectedSegment = primary.opacity(0.16)
    static let navButton = primary.opacity(0.08)

    static let action = dynamic(light: 0x34303D, dark: 0x5A5468)
    static let good = dynamic(light: 0x087347, dark: 0x64D9A1)
    static let warning = dynamic(light: 0xA45000, dark: 0xFFB354)
    static let risk = dynamic(light: 0xBC252D, dark: 0xFF7777)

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

    /// Black on light and white on dark, at the given opacity.
    private static func ink(light: CGFloat, dark: CGFloat) -> Color {
        Color(uiColor: UIColor { traits in
            traits.userInterfaceStyle == .dark
                ? UIColor(white: 1, alpha: dark)
                : UIColor(white: 0, alpha: light)
        })
    }
}

extension View {
    /// Draws the view's text in the panel's three strengths.
    func panelInk() -> some View {
        foregroundStyle(Theme.primary, Theme.secondary, Theme.tertiary)
    }

    /// Sets the view on a panel card: its fill and the hairline around it.
    func card() -> some View {
        let shape = RoundedRectangle(cornerRadius: 12)
        return background(Theme.card, in: shape)
            .overlay(shape.strokeBorder(Theme.border))
    }
}
