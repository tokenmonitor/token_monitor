import SwiftUI
import WidgetKit

struct OnePlanView: View {
    let entry: SnapshotEntry

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            WidgetHeader(plan: entry.plan.kind)
            Spacer(minLength: 0)
            let status = PlanStatus(entry.figures, now: entry.date)
            if case let .ready(figures) = status, let used = figures.usedPercent {
                usage(figures, used: used)
            } else {
                WidgetMessage(text: status.message)
                Spacer(minLength: 0)
            }
        }
        .widgetCard(light: entry.light)
    }

    /// The figures, without the time read where a small phone's widget has no
    /// room for it.
    private func usage(_ figures: SharedSnapshot.Figures, used: Double) -> some View {
        ViewThatFits(in: .vertical) {
            column(figures, used: used, withUpdated: true)
            column(figures, used: used, withUpdated: false)
        }
    }

    private func column(_ figures: SharedSnapshot.Figures, used: Double, withUpdated: Bool) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(percentText(used))
                .font(.system(size: 32, weight: .bold))
                .monospacedDigit()
            UsageBar(fraction: used / 100, accent: entry.plan.kind.barColor)
            if let label = figures.label {
                Text(label)
                    .font(.system(size: 13, weight: .semibold))
            }
            Group {
                if let reset = ResetCaption.day(for: figures.resetsAt) {
                    Text(reset)
                }
                if withUpdated, let updatedAt = figures.updatedAt {
                    Text("Updated \(ResetCaption.time(updatedAt, now: entry.date))")
                }
            }
            .font(.system(size: 11))
            .foregroundStyle(.secondary)
            .lineLimit(1)
            .minimumScaleFactor(0.8)
        }
    }
}

/// The shape for the place the widget is in.
private struct OnePlanPlaced: View {
    @Environment(\.widgetFamily) private var family
    let entry: SnapshotEntry

    var body: some View {
        switch family {
        case .accessoryCircular:
            ZStack {
                AccessoryWidgetBackground()
                LockCircleView(entry: entry)
            }
            .containerBackground(.clear, for: .widget)
        case .accessoryInline:
            LockLineView(entry: entry)
                .containerBackground(.clear, for: .widget)
        default:
            OnePlanView(entry: entry)
        }
    }
}

struct OnePlanWidget: Widget {
    var body: some WidgetConfiguration {
        AppIntentConfiguration(kind: "OnePlan", intent: OnePlanIntent.self, provider: PlanProvider()) { entry in
            OnePlanPlaced(entry: entry)
        }
        .configurationDisplayName("One plan")
        .description("How much of a plan's limit you have used. Touch and hold it to choose the plan.")
        .supportedFamilies([.systemSmall, .accessoryCircular, .accessoryInline])
    }
}
