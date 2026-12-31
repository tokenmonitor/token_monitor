import SwiftUI
import WidgetKit

/// One plan as its page shows it: limits, what used the pool, the week by day
/// and the pace line.
struct PlanFullView: View {
    let entry: SnapshotEntry

    /// What a small phone has no room for goes first.
    private struct Room {
        var shares = true
        var breakdown = true
        var resets = true
    }

    var body: some View {
        let status = PlanStatus(entry.figures, now: entry.date)
        Group {
            if case let .ready(figures) = status {
                ViewThatFits(in: .vertical) {
                    page(figures, Room())
                    page(figures, Room(shares: false))
                    page(figures, Room(shares: false, breakdown: false))
                    page(figures, Room(shares: false, breakdown: false, resets: false))
                }
            } else {
                VStack(alignment: .leading) {
                    header(nil)
                    WidgetMessage(text: status.message)
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                }
            }
        }
        .widgetCard(light: entry.light)
    }

    private func page(_ figures: SharedSnapshot.Figures, _ room: Room) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            header(figures.usedPercent)
            ForEach(figures.windows ?? [], id: \.label) { window in
                limit(window, withReset: room.resets)
            }
            if room.breakdown, let breakdown = figures.breakdown {
                used(breakdown, withShares: room.shares)
            }
            if let days = figures.days, !days.isEmpty {
                DayColumns(days: days, accent: entry.plan.kind.barColor)
                    .frame(maxHeight: .infinity)
            } else {
                Spacer(minLength: 0)
            }
            if let pace = figures.pace, !ResetCaption.hasReset(pace.until, now: entry.date) {
                Text(pace.line)
                    .font(.system(size: 12, weight: .semibold))
                    .foregroundStyle(color(pace.tone))
                    .lineLimit(2)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
    }

    private func header(_ used: Double?) -> some View {
        HStack(spacing: 6) {
            PlanLogo(plan: entry.plan.kind, size: 16)
            Text(entry.plan.kind.name)
                .font(.system(size: 15, weight: .bold))
            Spacer(minLength: 8)
            if let used {
                Text("\(percentText(used)) used")
                    .font(.system(size: 13, weight: .semibold))
                    .monospacedDigit()
            }
        }
    }

    private func limit(_ window: SharedSnapshot.Window, withReset: Bool) -> some View {
        let ended = ResetCaption.hasReset(window.resetsAt, now: entry.date)
        return VStack(spacing: 3) {
            HStack {
                Text(window.name)
                Spacer(minLength: 8)
                if withReset, !ended, let at = window.resetsAt {
                    Text(ResetCaption.short(for: at, now: entry.date))
                        .foregroundStyle(.secondary)
                }
                Text(ended ? "-" : percentText(window.usedPercent))
                    .monospacedDigit()
                    .frame(width: 40, alignment: .trailing)
            }
            .font(.system(size: 12, weight: .semibold))
            .lineLimit(1)
            UsageBar(fraction: ended ? 0 : window.usedPercent / 100, accent: entry.plan.kind.barColor)
        }
    }

    private func used(_ breakdown: SharedSnapshot.Breakdown, withShares: Bool) -> some View {
        VStack(alignment: .leading, spacing: 5) {
            GeometryReader { geometry in
                HStack(spacing: 0) {
                    ForEach(Array(breakdown.bar.enumerated()), id: \.offset) { _, part in
                        Rectangle()
                            .fill(part.color?.color ?? Theme.track)
                            .frame(width: geometry.size.width * part.fraction)
                    }
                }
            }
            .frame(height: 8)
            .clipShape(Capsule())
            if withShares {
                HStack(spacing: 10) {
                    ForEach(Array(breakdown.legend.prefix(3).enumerated()), id: \.offset) { _, share in
                        HStack(spacing: 4) {
                            Circle().fill(share.color.color).frame(width: 7, height: 7)
                            Text("\(share.name) \(share.value)")
                        }
                    }
                }
                .font(.system(size: 11))
                .foregroundStyle(.secondary)
                .lineLimit(1)
            }
        }
    }

    private func color(_ tone: SharedSnapshot.Pace.Tone) -> Color {
        switch tone {
        case .good: Theme.good
        case .warning: Theme.warning
        case .risk: Theme.risk
        }
    }
}

struct PlanFullWidget: Widget {
    var body: some WidgetConfiguration {
        AppIntentConfiguration(kind: "PlanFull", intent: OnePlanIntent.self, provider: PlanProvider()) { entry in
            PlanFullView(entry: entry)
        }
        .configurationDisplayName("One plan in full")
        .description("A plan's limits, its week by day and today's pace.")
        .supportedFamilies([.systemLarge])
    }
}
