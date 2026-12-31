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
                DayColumns(days: days, accent: entry.plan.kind.barColor)
            } else {
                WidgetMessage(text: status.message.isEmpty ? PlanStatus.noData.message : status.message)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .widgetCard(light: entry.light)
    }
}

struct WeekWidget: Widget {
    var body: some WidgetConfiguration {
        AppIntentConfiguration(kind: "Week", intent: OnePlanIntent.self, provider: PlanProvider()) { entry in
            WeekView(entry: entry)
        }
        .configurationDisplayName("One plan by day")
        .description("A plan's week, day by day. Touch and hold it to choose the plan.")
        .supportedFamilies([.systemMedium])
    }
}
