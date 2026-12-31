import SwiftUI

/// What used the pool: one bar split by product, then the legend.
struct BreakdownCard: View {
    let breakdown: Breakdown

    private static let gap: CGFloat = 2

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            CardTitle("Usage breakdown")
            bar
            LazyVGrid(
                columns: [GridItem(.adaptive(minimum: 96), alignment: .leading)],
                alignment: .leading,
                spacing: 6
            ) {
                ForEach(breakdown.legend, id: \.name) { share in
                    entry(share)
                }
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(Spacing.card)
        .card()
    }

    private var bar: some View {
        GeometryReader { geometry in
            let gaps = Self.gap * CGFloat(max(breakdown.bar.count - 1, 0))
            HStack(spacing: Self.gap) {
                ForEach(Array(breakdown.bar.enumerated()), id: \.offset) { _, part in
                    (part.color.map { Color($0) } ?? Theme.track)
                        .frame(width: max(geometry.size.width - gaps, 0) * part.fraction)
                }
            }
        }
        .frame(height: 8)
        .clipShape(Capsule())
        .accessibilityHidden(true)
    }

    private func entry(_ share: Share) -> some View {
        HStack(spacing: 5) {
            Circle()
                .fill(Color(share.color))
                .frame(width: 7, height: 7)
            Text(share.name)
                .lineLimit(1)
            Text(share.value)
                .fontWeight(.semibold)
                .monospacedDigit()
        }
        .textStep(.small)
        .accessibilityElement(children: .combine)
    }
}
