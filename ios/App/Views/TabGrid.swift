import SwiftUI

/// A page behind the tabs. Raw values are stored.
enum Page: String, Hashable {
    case all
    case claude
    case chatgpt
    case grok
    case openrouter

    init(_ plan: PlanKind) {
        switch plan {
        case .claude: self = .claude
        case .chatgpt: self = .chatgpt
        case .grok: self = .grok
        case .openrouter: self = .openrouter
        }
    }

    /// The page's plan; none for the All page.
    var plan: PlanKind? {
        PlanKind(rawValue: rawValue)
    }
}

/// The page tabs, four to a row: All, then each provider with its logo and
/// name.
struct TabGrid: View {
    let pages: [Page]
    @Binding var selection: Page

    private static let columns = 4
    private static let shape = RoundedRectangle(cornerRadius: 12)

    private var rows: [[Page]] {
        stride(from: 0, to: pages.count, by: Self.columns).map {
            Array(pages[$0..<min($0 + Self.columns, pages.count)])
        }
    }

    var body: some View {
        VStack(spacing: 1) {
            ForEach(rows, id: \.self) { row in
                HStack(spacing: 1) {
                    ForEach(row, id: \.self, content: tab)
                    // Short rows keep the column width.
                    ForEach(row.count..<Self.columns, id: \.self) { _ in
                        Theme.window.accessibilityHidden(true)
                    }
                }
                .frame(height: 44)
            }
        }
        // The gaps between cells show this as the dividers.
        .background(Theme.track)
        .background(Theme.window)
        .clipShape(Self.shape)
        .overlay(Self.shape.strokeBorder(Theme.track))
    }

    private func tab(_ page: Page) -> some View {
        let selected = page == selection
        return Button {
            selection = page
        } label: {
            HStack(spacing: 3) {
                if let plan = page.plan {
                    PlanLogo(plan: plan, size: 13)
                }
                Text(page.plan?.name ?? "All")
                    .font(.system(size: 11.5, weight: selected ? .semibold : .regular))
                    .lineLimit(1)
                    .minimumScaleFactor(0.8)
            }
            .foregroundStyle(selected ? .primary : .secondary)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(selected ? Theme.selectedTab : .clear)
            .background(Theme.window)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(selected ? .isSelected : [])
    }
}
