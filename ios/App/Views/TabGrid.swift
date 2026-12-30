import SwiftUI

/// The page tabs, four to a row, each with its provider's logo and name.
struct TabGrid: View {
    let plans: [PlanKind]
    @Binding var selection: PlanKind

    private static let columns = 4
    private static let shape = RoundedRectangle(cornerRadius: 12)

    private var rows: [[PlanKind]] {
        stride(from: 0, to: plans.count, by: Self.columns).map {
            Array(plans[$0..<min($0 + Self.columns, plans.count)])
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

    private func tab(_ plan: PlanKind) -> some View {
        let selected = plan == selection
        return Button {
            selection = plan
        } label: {
            HStack(spacing: 3) {
                PlanLogo(plan: plan, size: 13)
                Text(plan.name)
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
