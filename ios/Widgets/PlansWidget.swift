import SwiftUI
import WidgetKit

/// One line for a provider: mark, name, bar and share used, and on the large
/// widget what is left of its money or the day it resets.
struct CardRow: View {
    let card: SharedSnapshot.Card
    let now: Date
    var detailed = false

    var body: some View {
        if let plan = PlanKind(rawValue: card.provider) {
            // A window that has ended says nothing about the new one.
            let ended = ResetCaption.hasReset(card.resetsAt, now: now)
            HStack(spacing: 8) {
                PlanLogo(plan: plan, size: 15)
                Text(card.title)
                    .font(.system(size: 13, weight: .semibold))
                    .lineLimit(1)
                    .minimumScaleFactor(0.8)
                    .frame(width: 76, alignment: .leading)
                UsageBar(fraction: ended ? 0 : card.fraction, accent: plan.barColor)
                Text(ended ? "-" : card.used ?? "-")
                    .font(.system(size: 13, weight: .semibold))
                    .monospacedDigit()
                    .lineLimit(1)
                    .frame(width: 40, alignment: .trailing)
                if detailed {
                    Text(ended ? "" : detail)
                        .font(.system(size: 12))
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                        .minimumScaleFactor(0.7)
                        .frame(width: 46, alignment: .trailing)
                }
            }
        }
    }

    private var detail: String {
        card.left ?? card.resetsAt.map { ResetCaption.shortDay($0, now: now) } ?? ""
    }
}

struct PlansView: View {
    let entry: SnapshotEntry

    var body: some View {
        let cards = entry.snapshot?.cards ?? []
        VStack(spacing: 0) {
            if cards.isEmpty {
                WidgetMessage(text: PlanStatus.signedOut.message)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                // Rows share the height, so fewer plans sit further apart.
                ForEach(cards.prefix(4), id: \.provider) { card in
                    CardRow(card: card, now: entry.date)
                        .frame(maxHeight: .infinity)
                }
            }
        }
        .widgetCard(light: entry.light)
    }
}

struct PlansWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: "Plans", provider: AllPlansProvider()) { entry in
            PlansView(entry: entry)
        }
        .configurationDisplayName("Your plans")
        .description("How much of each plan you have used.")
        .supportedFamilies([.systemMedium])
    }
}
