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
                rows(Array(cards.prefix(6)))
                if let next = ComingReset.list(entry.snapshot, now: entry.date).first {
                    footer(next)
                }
            }
        }
        .widgetCard(light: entry.light)
    }

    /// Few providers keep their rows together and add their five-hour window;
    /// more share the height.
    @ViewBuilder
    private func rows(_ cards: [SharedSnapshot.Card]) -> some View {
        if cards.count <= 4 {
            // Without room for them, the five-hour lines go before any text
            // is shrunk.
            ViewThatFits(in: .vertical) {
                together(cards, spacing: 14, withFiveHour: true)
                together(cards, spacing: 8, withFiveHour: true)
                together(cards, spacing: 10, withFiveHour: false)
            }
            Spacer(minLength: 0)
        } else {
            ForEach(cards, id: \.provider) { card in
                CardRow(card: card, now: entry.date, detailed: true)
                    .frame(maxHeight: .infinity)
            }
        }
    }

    private func together(_ cards: [SharedSnapshot.Card], spacing: CGFloat, withFiveHour: Bool) -> some View {
        VStack(spacing: spacing) {
            ForEach(cards, id: \.provider) { card in
                VStack(spacing: 4) {
                    CardRow(card: card, now: entry.date, detailed: true)
                    if withFiveHour {
                        fiveHour(card.provider)
                    }
                }
            }
        }
        .padding(.top, spacing)
        .fixedSize(horizontal: false, vertical: true)
    }

    /// A plan's five-hour window under its row, while it runs.
    @ViewBuilder
    private func fiveHour(_ provider: String) -> some View {
        let figures = entry.snapshot?.plans.first { $0.plan == provider }
        if let plan = PlanKind(rawValue: provider),
           let window = figures?.windows?.first(where: { $0.fiveHour == true }),
           !ResetCaption.hasReset(window.resetsAt, now: entry.date)
        {
            HStack(spacing: 8) {
                Text(window.name)
                    .frame(width: 76, alignment: .leading)
                    .padding(.leading, 23)
                    .frame(width: 99, alignment: .leading)
                UsageBar(fraction: window.usedPercent / 100, accent: plan.barColor)
                    .scaleEffect(y: 0.6)
                Text(percentText(window.usedPercent))
                    .monospacedDigit()
                    .frame(width: 52, alignment: .trailing)
                Text(window.resetsAt.map { ResetCaption.countdown(to: $0, from: entry.date) } ?? "")
                    .lineLimit(1)
                    .minimumScaleFactor(0.7)
                    .frame(width: 46, alignment: .trailing)
            }
            .font(.system(size: 11))
            .foregroundStyle(.secondary)
        }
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
