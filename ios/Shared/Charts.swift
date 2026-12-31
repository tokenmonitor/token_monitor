import SwiftUI

// The drawing the app and the widgets share, with the values of the Mac's
// panel. Other text follows the phone's type scale.

/// One hour's bar, stacked from the bottom inside one rounded outline, or a
/// thin line for an hour with no use. `overview.slint` draws the same.
struct HourBar: View {
    /// Each provider's part, bottom first, as a share of the chart's height.
    let parts: [(height: Double, color: Color)]
    let chartHeight: CGFloat

    /// The Mac's stem, which a column narrower than it fills.
    static let width: CGFloat = 12
    static let radius: CGFloat = 5
    static let idleHeight: CGFloat = 2
    /// The hour under a bar, at the Mac's size on every screen: seventeen
    /// columns leave no room for it to grow.
    static let labelFont = Font.system(size: 12, weight: .semibold)
    static let labelHeight: CGFloat = 14
    /// Between the bars and the hour under them.
    static let labelGap: CGFloat = 5

    var body: some View {
        Group {
            if parts.isEmpty {
                RoundedRectangle(cornerRadius: Self.idleHeight / 2)
                    .fill(Theme.track)
                    .frame(height: Self.idleHeight)
            } else {
                VStack(spacing: 0) {
                    ForEach(Array(parts.enumerated().reversed()), id: \.offset) { _, part in
                        part.color.frame(height: chartHeight * part.height)
                    }
                }
                .clipShape(RoundedRectangle(cornerRadius: Self.radius))
            }
        }
        .frame(maxWidth: Self.width)
        .frame(maxWidth: .infinity)
        .frame(height: chartHeight, alignment: .bottom)
    }
}

/// A provider's color beside its name under the hour chart.
struct LegendMark: View {
    let color: Color

    static let textGap: CGFloat = 5
    static let entryGap: CGFloat = 10

    var body: some View {
        RoundedRectangle(cornerRadius: 2)
            .fill(color)
            .frame(width: 8, height: 10)
    }
}

/// The used part of a pool split by product: rounded segments with a gap.
struct SplitBar: View {
    /// Each segment's share of the width; `nil` color for the unused rest.
    let parts: [(fraction: Double, color: Color?)]

    private static let gap: CGFloat = 2

    var body: some View {
        GeometryReader { geometry in
            let gaps = Self.gap * CGFloat(max(parts.count - 1, 0))
            HStack(spacing: Self.gap) {
                ForEach(Array(parts.enumerated()), id: \.offset) { _, part in
                    RoundedRectangle(cornerRadius: 2)
                        .fill(part.color ?? Theme.track)
                        .frame(width: max(geometry.size.width - gaps, 0) * part.fraction)
                }
            }
        }
        .frame(height: 8)
        .accessibilityHidden(true)
    }
}

/// One product under the split bar: its color, name and share.
struct ShareChip: View {
    let color: Color
    let name: String
    let value: String

    /// Between two chips on a line.
    static let chipGap: CGFloat = 14

    var body: some View {
        HStack(spacing: 5) {
            Circle()
                .fill(color)
                .frame(width: 7, height: 7)
            Text(name)
                .foregroundStyle(.secondary)
                .lineLimit(1)
            Text(value)
                .foregroundStyle(.primary)
                .monospacedDigit()
        }
        .fontWeight(.semibold)
        .accessibilityElement(children: .combine)
    }
}

extension View {
    /// A section's heading in small capitals.
    func sectionHeading() -> some View {
        textCase(.uppercase)
            .tracking(1.4)
            .foregroundStyle(.secondary)
    }
}
