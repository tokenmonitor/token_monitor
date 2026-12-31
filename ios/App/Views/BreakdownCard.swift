import SwiftUI

/// What used the pool: one bar split by product, then the legend.
struct BreakdownCard: View {
    let breakdown: Breakdown

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            CardTitle("Usage breakdown")
            SplitBar(parts: breakdown.bar.map { ($0.fraction, $0.color.map { Color($0) }) })
            LazyVGrid(
                columns: [GridItem(.adaptive(minimum: 96), spacing: ShareChip.chipGap, alignment: .leading)],
                alignment: .leading,
                spacing: 6
            ) {
                ForEach(breakdown.legend, id: \.name) { share in
                    ShareChip(color: Color(share.color), name: share.name, value: share.value)
                        .textStep(.small)
                }
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(Spacing.card)
        .card()
    }
}
