import SwiftUI
import WidgetKit

/// Every provider on one large widget, and the next limit to reset.
struct EverythingView: View {
    let entry: SnapshotEntry

    var body: some View {
        let cards = entry.snapshot?.cards ?? []
        VStack(spacing: 0) {
            header(cards)
            if cards.isEmpty {
                WidgetMessage(text: PlanStatus.signedOut.message)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                ForEach(cards.prefix(6), id: \.provider) { card in
                    CardRow(card: card, now: entry.date, detailed: true)
                        .frame(maxHeight: .infinity)
                }
                if let next = ComingReset.list(entry.snapshot, now: entry.date).first {
                    footer(next)
                }
            }
        }
        .widgetCard(light: entry.light)
    }

    /// The name, and the age of the oldest figures shown.
    private func header(_ cards: [SharedSnapshot.Card]) -> some View {
        HStack {
            Text("TokenMon")
                .font(.system(size: 15, weight: .bold))
            Spacer(minLength: 8)
            if let oldest = cards.compactMap(\.updatedAt).min() {
                Text("Updated \(ResetCaption.time(oldest, now: entry.date))")
                    .font(.system(size: 12))
                    .foregroundStyle(.secondary)
            }
        }
    }

    private func footer(_ next: ComingReset) -> some View {
        VStack(spacing: 8) {
            Divider()
            HStack(spacing: 6) {
                Text("Next reset")
                    .foregroundStyle(.secondary)
                Spacer(minLength: 8)
                PlanLogo(plan: next.plan, size: 13)
                Text("\(next.plan.name) \(next.window)")
                    .fontWeight(.semibold)
                Text(ResetCaption.countdown(to: next.at, from: entry.date))
                    .fontWeight(.semibold)
                    .monospacedDigit()
            }
            .font(.system(size: 13))
            .lineLimit(1)
            .minimumScaleFactor(0.8)
        }
    }
}

struct EverythingWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: "Everything", provider: AllPlansProvider()) { entry in
            EverythingView(entry: entry)
        }
        .configurationDisplayName("Everything")
        .description("All your providers and the next reset.")
        .supportedFamilies([.systemLarge])
    }
}
