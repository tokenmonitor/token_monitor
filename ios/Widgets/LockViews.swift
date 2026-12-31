import SwiftUI

// The Lock Screen's three shapes. iOS draws them in its own single tint, so
// they use the text color and no provider color.

/// A plan's headline share as a ring around its mark.
struct LockCircleView: View {
    let entry: SnapshotEntry

    private var used: Double? {
        guard case let .ready(figures) = PlanStatus(entry.figures, now: entry.date) else { return nil }
        return figures.usedPercent
    }

    var body: some View {
        GeometryReader { geometry in
            // The drawing's circle is 72 across.
            let unit = min(geometry.size.width, geometry.size.height) / 72
            ZStack {
                ring(1, unit: unit).opacity(0.3)
                if let used, used > 0 {
                    ring(used / 100, unit: unit)
                }
                VStack(spacing: 2 * unit) {
                    PlanLogo(plan: entry.plan.kind, size: 17 * unit)
                    Text(used.map { $0.formatted(.number.precision(.fractionLength(0))) } ?? "-")
                        .font(.system(size: 16 * unit, weight: .bold))
                        .monospacedDigit()
                }
            }
            .frame(width: geometry.size.width, height: geometry.size.height)
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("\(entry.plan.kind.name), \(used.map(percentText) ?? "no figure") used")
    }

    /// Three quarters of a circle, open at the bottom, drawn up to `share`.
    private func ring(_ share: Double, unit: CGFloat) -> some View {
        Circle()
            .trim(from: 0, to: 0.75 * min(share, 1))
            .stroke(style: StrokeStyle(lineWidth: 6 * unit, lineCap: .round))
            .rotationEffect(.degrees(135))
            .padding(6 * unit)
    }
}

/// A plan's limits, a row for each.
struct LockRectangleView: View {
    let entry: SnapshotEntry

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 5) {
                PlanLogo(plan: entry.plan.kind, size: 14)
                Text(entry.plan.kind.name)
                    .font(.system(size: 14, weight: .semibold))
            }
            let status = PlanStatus(entry.figures, now: entry.date)
            if case let .ready(figures) = status, let windows = figures.windows, !windows.isEmpty {
                ForEach(windows, id: \.label) { window in
                    Spacer(minLength: 0)
                    row(window)
                }
                // A plan with one limit has room to say when it resets.
                if windows.count == 1, let at = windows[0].resetsAt, !ResetCaption.hasReset(at, now: entry.date) {
                    Spacer(minLength: 0)
                    let caption = ResetCaption.resets(at, now: entry.date)
                    Text(caption.prefix(1).uppercased() + caption.dropFirst())
                        .font(.system(size: 12))
                        .lineLimit(1)
                }
            } else {
                Spacer(minLength: 0)
                Text(status.message.isEmpty ? PlanStatus.noData.message : status.message)
                    .font(.system(size: 12))
                    .lineLimit(2)
            }
        }
        .padding(.vertical, 2)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    }

    private func row(_ window: SharedSnapshot.Window) -> some View {
        let ended = ResetCaption.hasReset(window.resetsAt, now: entry.date)
        return HStack(spacing: 6) {
            Text(window.name)
                .lineLimit(1)
                .minimumScaleFactor(0.7)
                .frame(width: 46, alignment: .leading)
            UsageBar(
                fraction: ended ? 0 : window.usedPercent / 100,
                accent: .primary,
                height: 6,
                track: .primary.opacity(0.3)
            )
            Text(ended ? "-" : percentText(window.usedPercent))
                .monospacedDigit()
                .lineLimit(1)
                .minimumScaleFactor(0.7)
                .frame(width: 34, alignment: .trailing)
        }
        .font(.system(size: 12, weight: .semibold))
    }
}

/// The line above the clock: the used-up window that stops the plan, else the
/// short one while it runs, else the headline one, with when it resets.
struct LockLineView: View {
    let entry: SnapshotEntry

    var body: some View {
        // The longest wording the line has room for.
        ViewThatFits(in: .horizontal) {
            line(\.full)
            line(\.brief)
        }
    }

    private func line(_ wording: KeyPath<Wording, String>) -> some View {
        Label {
            Text(words[keyPath: wording])
        } icon: {
            // Drawn at the line's size, which iOS does not scale.
            Image("\(entry.plan.rawValue)Inline")
        }
    }

    private struct Wording {
        let full: String
        let brief: String
    }

    private var words: Wording {
        let name = entry.plan.kind.name
        let status = PlanStatus(entry.figures, now: entry.date)
        guard case let .ready(figures) = status,
              let window = ([figures.usedUp].compactMap(\.self) + (figures.windows ?? []))
              .first(where: { !ResetCaption.hasReset($0.resetsAt, now: entry.date) })
        else {
            let none = "\(name) · \(status.short)"
            return Wording(full: none, brief: none)
        }
        let used = "\(name) \(percentText(window.usedPercent))"
        guard let at = window.resetsAt else { return Wording(full: used, brief: used) }
        return Wording(
            full: "\(used) · \(ResetCaption.resets(at, now: entry.date))",
            brief: "\(used) · \(ResetCaption.until(at, now: entry.date))"
        )
    }
}
