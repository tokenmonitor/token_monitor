import SwiftUI
import WidgetKit

struct TwoLimitsView: View {
    let entry: SnapshotEntry

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            WidgetHeader(plan: entry.plan.kind)
            Spacer(minLength: 0)
            let status = PlanStatus(entry.figures, now: entry.date)
            if case let .ready(figures) = status, let windows = figures.windows, !windows.isEmpty {
                ForEach(windows, id: \.label) { window in
                    row(window)
                }
            } else {
                // A snapshot without windows asks for a refresh.
                WidgetMessage(text: status.message.isEmpty ? PlanStatus.noData.message : status.message)
                Spacer(minLength: 0)
            }
        }
        .widgetCard(light: entry.light)
    }

    private func row(_ window: SharedSnapshot.Window) -> some View {
        let ended = ResetCaption.hasReset(window.resetsAt, now: entry.date)
        return VStack(alignment: .leading, spacing: 1) {
            HStack(spacing: 4) {
                Text(window.name)
                    .lineLimit(1)
                Spacer(minLength: 0)
                Text(ended ? "-" : percentText(window.usedPercent))
                    .monospacedDigit()
            }
            .font(.system(size: 13, weight: .semibold))
            UsageBar(fraction: ended ? 0 : window.usedPercent / 100, accent: entry.plan.kind.barColor)
            Text(caption(window, ended: ended))
                .font(.system(size: 11))
                .foregroundStyle(.secondary)
                .lineLimit(1)
                .minimumScaleFactor(0.8)
        }
    }

    private func caption(_ window: SharedSnapshot.Window, ended: Bool) -> String {
        if ended {
            return "Reset. Open to update"
        }
        return window.resetsAt.map { ResetCaption.short(for: $0, now: entry.date) } ?? " "
    }
}

/// The shape for the place the widget is in.
private struct TwoLimitsPlaced: View {
    @Environment(\.widgetFamily) private var family
    let entry: SnapshotEntry

    var body: some View {
        if family == .accessoryRectangular {
            LockRectangleView(entry: entry)
                .containerBackground(.clear, for: .widget)
        } else {
            TwoLimitsView(entry: entry)
        }
    }
}

struct TwoLimitsWidget: Widget {
    var body: some WidgetConfiguration {
        AppIntentConfiguration(kind: "TwoLimits", intent: OnePlanIntent.self, provider: PlanProvider()) { entry in
            TwoLimitsPlaced(entry: entry)
        }
        .configurationDisplayName("Two limits")
        .description("A plan's short and weekly limits. Touch and hold it to choose the plan.")
        .supportedFamilies([.systemSmall, .accessoryRectangular])
    }
}
