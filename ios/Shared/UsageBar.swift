import SwiftUI

/// The share of a limit used, from 0 to 1.
struct UsageBar: View {
    let fraction: Double
    let accent: Color
    var height: CGFloat = 8
    /// The unused part.
    var track = Theme.track

    var body: some View {
        GeometryReader { geometry in
            ZStack(alignment: .leading) {
                Capsule().fill(track)
                Capsule()
                    .fill(accent)
                    .frame(width: geometry.size.width * min(max(fraction, 0), 1))
            }
        }
        .frame(height: height)
        .accessibilityHidden(true)
    }
}
