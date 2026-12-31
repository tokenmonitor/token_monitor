import SwiftUI
import WidgetKit

struct MascotView: View {
    let entry: SnapshotEntry

    var body: some View {
        VStack(spacing: 2) {
            Image("Mascot")
                .resizable()
                .scaledToFit()
                .frame(maxHeight: .infinity)
                .accessibilityHidden(true)
            words
        }
        .multilineTextAlignment(.center)
        .widgetCard(light: entry.light)
    }

    @ViewBuilder
    private var words: some View {
        let status = PlanStatus(entry.figures, now: entry.date)
        if case let .ready(figures) = status, let advice = figures.advice, current(advice) {
            Text(advice.go ? "Keep going" : "Take a break")
                .font(.system(size: 15, weight: .bold))
            line(detail(advice))
        } else {
            line(status.message.isEmpty ? PlanStatus.noData.message : status.message)
        }
    }

    private func line(_ text: String) -> some View {
        Text(text)
            .font(.system(size: 12))
            .foregroundStyle(.secondary)
            .lineLimit(2)
            .minimumScaleFactor(0.75)
    }

    private func current(_ advice: SharedSnapshot.Advice) -> Bool {
        !ResetCaption.hasReset(advice.validUntil, now: entry.date)
    }

    private func detail(_ advice: SharedSnapshot.Advice) -> String {
        if let resetsAt = advice.resetsAt {
            return "\(entry.plan.kind.name) resets in \(ResetCaption.countdown(to: resetsAt, from: entry.date))"
        }
        if let note = advice.note {
            return "\(entry.plan.kind.name): \(note)"
        }
        return "\(percentText(advice.leftPercent ?? 0)) of \(entry.plan.kind.name) left this week"
    }
}

struct MascotWidget: Widget {
    var body: some WidgetConfiguration {
        AppIntentConfiguration(kind: "Mascot", intent: OnePlanIntent.self, provider: PlanProvider()) { entry in
            MascotView(entry: entry)
        }
        .configurationDisplayName("Keep going?")
        .description("Whether your pace leaves room to carry on.")
        .supportedFamilies([.systemSmall])
    }
}
