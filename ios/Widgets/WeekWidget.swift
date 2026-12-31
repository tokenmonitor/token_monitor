import SwiftUI
import WidgetKit

/// A plan's week by day. A day never read has no bar and no figure.
struct WeekView: View {
    let entry: SnapshotEntry

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            let status = PlanStatus(entry.figures, now: entry.date)
            HStack(spacing: 6) {
                PlanLogo(plan: entry.plan.kind, size: 16)
                Text("\(entry.plan.kind.name) this week")
                    .font(.system(size: 13, weight: .semibold))
                    .lineLimit(1)
                Spacer(minLength: 8)
                if case let .ready(figures) = status, let used = figures.usedPercent {
                    Text("\(percentText(used)) used")
                        .font(.system(size: 13, weight: .semibold))
                        .monospacedDigit()
                }
            }
            if case let .ready(figures) = status, let days = figures.days, !days.isEmpty {
                HStack(alignment: .bottom, spacing: 6) {
                    ForEach(days, id: \.weekday) { day in
                        column(day)
                    }
                }
            } else {
                WidgetMessage(text: status.message.isEmpty ? PlanStatus.noData.message : status.message)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .widgetCard(light: entry.light)
    }

    private func column(_ day: SharedSnapshot.Day) -> some View {
        VStack(spacing: 3) {
            Text(day.used ?? " ")
                .font(.system(size: 10, weight: .semibold))
                .monospacedDigit()
                .lineLimit(1)
                .minimumScaleFactor(0.7)
                .foregroundStyle(day.future ? .tertiary : .primary)
            GeometryReader { geometry in
                let shape = RoundedRectangle(cornerRadius: 5)
                ZStack(alignment: .bottom) {
                    shape.fill(Theme.track)
                    if day.used != nil, day.fill > 0 {
                        shape
                            .fill(entry.plan.kind.barColor)
                            .frame(height: max(geometry.size.height * min(day.fill, 1), 6))
                    }
                }
            }
            .frame(maxWidth: 24)
            Text(day.weekday)
                .font(.system(size: 10, weight: .semibold))
                .foregroundStyle(day.future ? .tertiary : .secondary)
        }
        .frame(maxWidth: .infinity)
    }
}

struct WeekWidget: Widget {
    var body: some WidgetConfiguration {
        AppIntentConfiguration(kind: "Week", intent: OnePlanIntent.self, provider: PlanProvider()) { entry in
            WeekView(entry: entry)
        }
        .configurationDisplayName("One plan by day")
        .description("A plan's week, day by day.")
        .supportedFamilies([.systemMedium])
    }
}
