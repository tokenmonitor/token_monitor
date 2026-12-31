import SwiftUI
import WidgetKit

/// A limit that is still to reset.
struct ComingReset {
    let plan: PlanKind
    let window: String
    let at: Int64

    /// Every window of the providers shown that has not reset by `now`, soonest
    /// first.
    static func list(_ snapshot: SharedSnapshot?, now: Date) -> [ComingReset] {
        let keys = (snapshot?.cards ?? []).compactMap { card -> ComingReset? in
            guard let plan = PlanKind(rawValue: card.provider), let window = card.window,
                  let at = card.resetsAt, !ResetCaption.hasReset(at, now: now)
            else { return nil }
            return ComingReset(plan: plan, window: window, at: at)
        }
        let plans = (snapshot?.plans ?? [])
            .filter { $0.signedIn && $0.off != true }
            .flatMap { figures -> [ComingReset] in
                guard let plan = PlanKind(rawValue: figures.plan) else { return [] }
                return (figures.windows ?? []).compactMap { window in
                    guard let at = window.resetsAt, !ResetCaption.hasReset(at, now: now) else { return nil }
                    return ComingReset(plan: plan, window: window.name, at: at)
                }
            }
        return (plans + keys).sorted { $0.at < $1.at }
    }
}

struct NextResetView: View {
    let entry: SnapshotEntry

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text("Next reset")
                .font(.system(size: 13, weight: .semibold))
                .foregroundStyle(.secondary)
            Spacer(minLength: 0)
            let resets = ComingReset.list(entry.snapshot, now: entry.date)
            if let next = resets.first {
                coming(next, then: resets.dropFirst().first)
            } else {
                WidgetMessage(text: emptyText)
                Spacer(minLength: 0)
            }
        }
        .widgetCard(light: entry.light)
    }

    @ViewBuilder
    private func coming(_ next: ComingReset, then: ComingReset?) -> some View {
        Text(ResetCaption.countdown(to: next.at, from: entry.date))
            .font(.system(size: 31, weight: .bold))
            .monospacedDigit()
            .lineLimit(1)
            .minimumScaleFactor(0.7)
        HStack(spacing: 5) {
            PlanLogo(plan: next.plan, size: 14)
            Text("\(next.plan.name) \(next.window)")
                .font(.system(size: 13, weight: .semibold))
                .lineLimit(1)
                .minimumScaleFactor(0.7)
        }
        if let then {
            Text("then \(then.plan.name), \(ResetCaption.countdown(to: then.at, from: entry.date))")
                .font(.system(size: 12))
                .foregroundStyle(.secondary)
                .lineLimit(1)
                .minimumScaleFactor(0.8)
        }
    }

    private var emptyText: String {
        let signedIn = entry.snapshot?.plans.contains { $0.signedIn && $0.off != true } ?? false
        return (signedIn ? PlanStatus.noData : PlanStatus.signedOut).message
    }
}

struct NextResetWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: "NextReset", provider: AllPlansProvider()) { entry in
            NextResetView(entry: entry)
        }
        .configurationDisplayName("Next reset")
        .description("Which limit resets next, and when.")
        .supportedFamilies([.systemSmall])
    }
}
