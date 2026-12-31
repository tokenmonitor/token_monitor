import SwiftUI

/// The app's type scale. Each step has its size at the default text size and
/// grows with the phone's text size setting as its system style does. The tab
/// grid and the hourly axis keep their own sizes.
enum TextStep {
    /// The first screen's headline.
    case hero
    /// A page's name and its headline figure.
    case title
    /// Row names and figures; the app's default.
    case body
    /// Second-rank figures and buttons.
    case detail
    /// Captions.
    case note
    /// Headings, pills and legends.
    case small

    fileprivate var size: CGFloat {
        switch self {
        case .hero: 25
        case .title: 18
        case .body: 15
        case .detail: 14
        case .note: 12
        case .small: 11
        }
    }

    fileprivate var style: Font.TextStyle {
        switch self {
        case .hero: .title
        case .title: .title3
        case .body: .body
        case .detail: .subheadline
        case .note: .footnote
        case .small: .caption
        }
    }
}

/// The distances and mark sizes the pages share.
enum Spacing {
    /// Between a page's content and the screen's sides.
    static let page: CGFloat = 16
    /// Inside a card.
    static let card: CGFloat = 14
    /// Between cards.
    static let cardGap: CGFloat = 10
    /// A provider's mark beside a page's or a row's name.
    static let logo: CGFloat = 25
}

private struct ScaledText: ViewModifier {
    @ScaledMetric private var size: CGFloat
    private let weight: Font.Weight

    init(_ step: TextStep, weight: Font.Weight) {
        _size = ScaledMetric(wrappedValue: step.size, relativeTo: step.style)
        self.weight = weight
    }

    func body(content: Content) -> some View {
        content.font(.system(size: size, weight: weight))
    }
}

extension View {
    /// Sets the text of this view and of those inside it to a step of the
    /// scale.
    func textStep(_ step: TextStep, weight: Font.Weight = .regular) -> some View {
        modifier(ScaledText(step, weight: weight))
    }

    /// Widens a button label's target above and below without moving anything,
    /// for a control drawn shorter than 44 pt.
    func tapMargin(_ inset: CGFloat) -> some View {
        padding(.vertical, inset)
            .contentShape(Rectangle())
            .padding(.vertical, -inset)
    }
}

/// A small capsule button, such as a row's Sign In.
struct CapsuleButton<Label: View>: View {
    let action: () -> Void
    @ViewBuilder let label: Label

    var body: some View {
        Button(action: action) {
            label
                .textStep(.detail, weight: .semibold)
                .foregroundStyle(.primary)
                .padding(.horizontal, 12)
                .padding(.vertical, 7)
                .background(Color(uiColor: .tertiarySystemFill), in: Capsule())
                .tapMargin(7)
        }
        .buttonStyle(.plain)
    }
}
