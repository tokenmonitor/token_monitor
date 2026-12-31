import SwiftUI
import WidgetKit

/// One line for a provider: mark, name, bar and share used, and on the large
/// widget what is left of its money or the day it resets.
struct CardRow: View {
    let card: SharedSnapshot.Card
    let now: Date
    var detailed = false
    /// The share's column, one width for every row of a list.
    let figureWidth: CGFloat

    /// Wide enough for a dollar amount only when a row shows one.
    static func figureWidth(for cards: [SharedSnapshot.Card]) -> CGFloat {
        cards.contains { $0.used?.hasPrefix("$") == true } ? 52 : 40
    }

    /// The columns, which a line under a row lines up with.
    static let markWidth: CGFloat = 15
    static let nameWidth: CGFloat = 76
    static let detailWidth: CGFloat = 46
    static let spacing: CGFloat = 8

    var body: some View {
        if let plan = PlanKind(rawValue: card.provider) {
            // A window that has ended says nothing about the new one.
            let ended = ResetCaption.hasReset(card.resetsAt, now: now)
            HStack(spacing: Self.spacing) {
                PlanLogo(plan: plan, size: Self.markWidth)
                Text(card.title)
                    .font(.system(size: 13, weight: .semibold))
                    .lineLimit(1)
                    .minimumScaleFactor(0.8)
                    .frame(width: Self.nameWidth, alignment: .leading)
                UsageBar(fraction: ended ? 0 : card.fraction, accent: plan.barColor)
                Text(ended ? "-" : card.used ?? "-")
                    .font(.system(size: 13, weight: .semibold))
                    .monospacedDigit()
                    .lineLimit(1)
                    .minimumScaleFactor(0.7)
                    .frame(width: figureWidth, alignment: .trailing)
                if detailed {
                    Text(ended ? "" : detail)
                        .font(.system(size: 12))
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                        .minimumScaleFactor(0.7)
                        .frame(width: Self.detailWidth, alignment: .trailing)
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
                    CardRow(card: card, now: entry.date, figureWidth: CardRow.figureWidth(for: cards))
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
