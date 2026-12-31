import SwiftUI
import WidgetKit

struct MascotView: View {
    let entry: SnapshotEntry

    var body: some View {
        let status = PlanStatus(entry.figures, now: entry.date)
        let advice = current(status)
        VStack(spacing: 2) {
            // His eyes are closed for a break.
            Image(advice?.verdict == .stop ? "MascotResting" : "Mascot")
                .resizable()
                .scaledToFit()
                .frame(maxHeight: .infinity)
                .accessibilityHidden(true)
            if let advice {
                Text(title(advice.verdict))
                    .font(.system(size: 15, weight: .bold))
                line(detail(advice))
            } else {
                line(status.message.isEmpty ? PlanStatus.noData.message : status.message)
            }
        }
        .frame(maxWidth: .infinity)
        .multilineTextAlignment(.center)
        .widgetCard(light: entry.light)
    }

    /// The advice, while there are figures and it still holds.
    private func current(_ status: PlanStatus) -> SharedSnapshot.Advice? {
        guard case let .ready(figures) = status, let advice = figures.advice,
              !ResetCaption.hasReset(advice.validUntil, now: entry.date)
        else { return nil }
        return advice
    }

    private func title(_ verdict: SharedSnapshot.Advice.Verdict) -> String {
        switch verdict {
        case .go: "Keep going"
        case .easy: "Go easy"
        case .stop: "Take a break"
        }
    }

    private func line(_ text: String) -> some View {
        Text(text)
            .font(.system(size: 12))
            .foregroundStyle(.secondary)
            // The words keep their height; the character takes what is left.
            .lineLimit(3)
            .minimumScaleFactor(0.75)
            .fixedSize(horizontal: false, vertical: true)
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
        .description("Whether your pace leaves room to carry on. Touch and hold it to choose the plan.")
        .supportedFamilies([.systemSmall])
    }
}
