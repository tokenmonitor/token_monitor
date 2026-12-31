import SwiftUI
import WidgetKit

/// Today's hours with their legend, unless the day they were read on has ended.
struct TodayChart: View {
    let today: SharedSnapshot.Today?
    let now: Date

    /// The hours, unless the day they were read on has ended.
    var body: some View {
        if let today, !ResetCaption.hasReset(today.until, now: now), !today.hours.isEmpty {
            VStack(alignment: .leading, spacing: 6) {
                legend(today.legend)
                bars(today.hours)
            }
        } else {
            WidgetMessage(text: message)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }

    private var message: String {
        guard let today, !ResetCaption.hasReset(today.until, now: now) else {
            return "Open TokenMon to load today"
        }
        return today.empty ?? PlanStatus.noData.message
    }

    private func legend(_ entries: [SharedSnapshot.Today.Entry]) -> some View {
        HStack(spacing: 10) {
            ForEach(entries, id: \.title) { item in
                HStack(spacing: 4) {
                    Circle().fill(item.color.color).frame(width: 7, height: 7)
                    Text(item.title)
                }
            }
        }
        .font(.system(size: 11))
        .foregroundStyle(.secondary)
        .lineLimit(1)
    }

    private func bars(_ hours: [SharedSnapshot.Today.Hour]) -> some View {
        let labelled = hours.indices.filter { hours[$0].label != nil }
        return VStack(spacing: 3) {
            GeometryReader { geometry in
                HStack(alignment: .bottom, spacing: 3) {
                    ForEach(Array(hours.enumerated()), id: \.offset) { _, hour in
                        VStack(spacing: 0) {
                            ForEach(Array(hour.segments.enumerated().reversed()), id: \.offset) { _, part in
                                Rectangle()
                                    .fill(part.color.color)
                                    .frame(height: geometry.size.height * part.height)
                            }
                        }
                        .frame(maxWidth: .infinity, minHeight: 2, alignment: .bottom)
                        .background(alignment: .bottom) {
                            Rectangle().fill(Theme.track).frame(height: 2)
                        }
                        .clipShape(RoundedRectangle(cornerRadius: 2))
                    }
                }
                .frame(maxHeight: .infinity, alignment: .bottom)
            }
            HStack(spacing: 3) {
                ForEach(Array(hours.enumerated()), id: \.offset) { index, hour in
                    // The first and last labels stay inside the chart.
                    let edge: Alignment = index == labelled.first
                        ? .leading
                        : index == labelled.last ? .trailing : .center
                    Color.clear
                        .frame(height: 12)
                        .overlay(alignment: edge) {
                            if let label = hour.label {
                                Text(label)
                                    .font(.system(size: 9))
                                    .foregroundStyle(.secondary)
                                    .fixedSize()
                            }
                        }
                }
            }
        }
    }
}

/// Today's use by hour across providers, and the next resets.
struct TodayView: View {
    let entry: SnapshotEntry

    var body: some View {
        ViewThatFits(in: .vertical) {
            page(resets: 3)
            page(resets: 2)
            page(resets: 1)
        }
        .widgetCard(light: entry.light)
    }

    private func page(resets count: Int) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("Today")
                .font(.system(size: 15, weight: .bold))
            TodayChart(today: entry.snapshot?.today, now: entry.date)
                .frame(minHeight: 110, maxHeight: .infinity)
            let coming = ComingReset.list(entry.snapshot, now: entry.date).prefix(count)
            if !coming.isEmpty {
                Divider()
                Text("Next resets")
                    .font(.system(size: 12))
                    .foregroundStyle(.secondary)
                ForEach(Array(coming.enumerated()), id: \.offset) { _, next in
                    reset(next)
                }
            }
        }
    }

    private func reset(_ next: ComingReset) -> some View {
        HStack(spacing: 6) {
            PlanLogo(plan: next.plan, size: 13)
            Text("\(next.plan.name) \(next.window)")
                .fontWeight(.semibold)
            Spacer(minLength: 8)
            Text(ResetCaption.countdown(to: next.at, from: entry.date))
                .monospacedDigit()
        }
        .font(.system(size: 12))
        .lineLimit(1)
    }
}

struct TodayWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: "Today", provider: AllPlansProvider()) { entry in
            TodayView(entry: entry)
        }
        .configurationDisplayName("Today")
        .description("Your use by hour today and the next resets.")
        .supportedFamilies([.systemLarge])
    }
}
