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
            // What there is no room for goes: today's hours first, then the
            // five-hour lines, before any text is shrunk.
            ViewThatFits(in: .vertical) {
                together(cards, spacing: 14, withFiveHour: true, withToday: true)
                together(cards, spacing: 8, withFiveHour: true, withToday: true)
                together(cards, spacing: 14, withFiveHour: true)
                together(cards, spacing: 8, withFiveHour: true)
                together(cards, spacing: 10, withFiveHour: false)
            }
        } else {
            ForEach(cards, id: \.provider) { card in
                CardRow(card: card, now: entry.date, detailed: true, figureWidth: CardRow.figureWidth(for: cards))
                    .frame(maxHeight: .infinity)
            }
        }
    }

    private func together(
        _ cards: [SharedSnapshot.Card],
        spacing: CGFloat,
        withFiveHour: Bool,
        withToday: Bool = false
    ) -> some View {
        VStack(alignment: .leading, spacing: spacing) {
            VStack(spacing: spacing) {
                ForEach(cards, id: \.provider) { card in
                    VStack(spacing: 4) {
                        CardRow(card: card, now: entry.date, detailed: true, figureWidth: CardRow.figureWidth(for: cards))
                        if withFiveHour {
                            fiveHour(card.provider, figureWidth: CardRow.figureWidth(for: cards))
                        }
                    }
                }
            }
            .fixedSize(horizontal: false, vertical: true)
            if withToday {
                today
            } else {
                Spacer(minLength: 0)
            }
        }
        .padding(.vertical, spacing)
    }

    /// Today's hours in the room the rows leave.
    private var today: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text("Usage today")
                .font(.system(size: 11, weight: .semibold))
                .sectionHeading()
            TodayChart(today: entry.snapshot?.today, now: entry.date)
                .frame(minHeight: 70, maxHeight: .infinity)
        }
    }

    /// A plan's five-hour window under its row, while it runs.
    @ViewBuilder
    private func fiveHour(_ provider: String, figureWidth: CGFloat) -> some View {
        let figures = entry.snapshot?.plans.first { $0.plan == provider }
        if let plan = PlanKind(rawValue: provider),
           let window = figures?.windows?.first(where: { $0.fiveHour == true }),
           !ResetCaption.hasReset(window.resetsAt, now: entry.date)
        {
            HStack(spacing: CardRow.spacing) {
                Text(window.name)
                    .frame(width: CardRow.nameWidth, alignment: .leading)
                    .padding(.leading, CardRow.markWidth + CardRow.spacing)
                UsageBar(fraction: window.usedPercent / 100, accent: plan.barColor, height: 5)
                Text(percentText(window.usedPercent))
                    .monospacedDigit()
                    .frame(width: figureWidth, alignment: .trailing)
                Text(window.resetsAt.map { ResetCaption.countdown(to: $0, from: entry.date) } ?? "")
                    .lineLimit(1)
                    .minimumScaleFactor(0.7)
                    .frame(width: CardRow.detailWidth, alignment: .trailing)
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
