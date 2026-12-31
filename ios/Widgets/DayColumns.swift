import SwiftUI

/// A week's daily bars with each day's figure and name. A day never read has no
/// bar and no figure.
struct DayColumns: View {
    let days: [SharedSnapshot.Day]
    let accent: Color

    var body: some View {
        HStack(alignment: .bottom, spacing: 6) {
            ForEach(days, id: \.weekday) { day in
                column(day)
            }
        }
    }

    /// The app's order and spacing: the bar over its figure and weekday.
    private func column(_ day: SharedSnapshot.Day) -> some View {
        VStack(spacing: 4) {
            GeometryReader { geometry in
                ZStack(alignment: .bottom) {
                    DayStem.shape.fill(Theme.track)
                    if day.used != nil, day.fill > 0 {
                        DayStem.shape
                            .fill(accent)
                            .frame(height: max(geometry.size.height * min(day.fill, 1), DayStem.least))
                    }
                }
            }
            .frame(width: DayStem.width)
            .frame(minHeight: 40, maxHeight: 120)
            VStack(spacing: 1) {
                Text(day.used ?? " ")
                    .monospacedDigit()
                    .lineLimit(1)
                    .minimumScaleFactor(0.7)
                Text(day.weekday)
                    .foregroundStyle(.secondary)
            }
            .font(.system(size: 10, weight: .semibold))
            .opacity(day.future ? 0.5 : 1)
        }
        .frame(maxWidth: .infinity)
    }
}
