import SwiftUI

/// The All page: every provider's card, today's use by hour and the next resets.
/// Every figure is Rust's.
struct OverviewView: View {
    let model: AppModel
    /// Shows a provider's page.
    let open: (PlanKind) -> Void

    var body: some View {
        ScrollView {
            // The reset lines count down while the page is open.
            TimelineView(.everyMinute) { timeline in
                content(model.overview(), at: timeline.date)
            }
            .padding(Spacing.page)
        }
        .refreshable { await model.refresh() }
    }

    private func content(_ page: Overview, at now: Date) -> some View {
        VStack(alignment: .leading, spacing: Spacing.cardGap) {
            header
            ForEach(page.cards, id: \.source) { card in
                ProviderCard(card: card, now: now, open: open) {
                    switch card.source {
                    case .plan(let plan): model.startSignIn(plan)
                    // A key is entered on its own page.
                    case .openRouter: open(.openrouter)
                    }
                }
            }
            UsageTodayCard(page: page)
            if !page.resets.isEmpty {
                resets(page.resets)
            }
        }
    }

    private var header: some View {
        PageHeader(model: model, title: "TokenMon") {
            Image("MascotSmall")
                .resizable()
                .scaledToFit()
                .frame(width: 36)
                .accessibilityHidden(true)
        }
    }

    private func resets(_ rows: [Reset]) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            CardTitle("Next resets")
            ForEach(rows, id: \.self) { row in
                HStack(spacing: 8) {
                    PlanLogo(plan: row.source.kind, size: 16)
                    Text(row.title)
                        .fontWeight(.semibold)
                        .lineLimit(1)
                    Text(row.window)
                        .textStep(.note)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                        .minimumScaleFactor(0.7)
                    Spacer()
                    Text(row.inText)
                        .textStep(.detail)
                        .monospacedDigit()
                        .lineLimit(1)
                        .fixedSize()
                }
            }
        }
        .padding(Spacing.card)
        .card()
    }
}

/// A card's small capitals heading.
struct CardTitle: View {
    private let text: String

    init(_ text: String) {
        self.text = text
    }

    var body: some View {
        Text(text)
            .textCase(.uppercase)
            .textStep(.small, weight: .semibold)
            .tracking(1.4)
            .foregroundStyle(.secondary)
    }
}

/// One provider's figure; tapping it shows its page.
private struct ProviderCard: View {
    let card: Card
    let now: Date
    let open: (PlanKind) -> Void
    let signIn: () -> Void

    private var hasReset: Bool {
        ResetCaption.hasReset(card.resetsAt, now: now)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 7) {
            Button {
                open(card.source.kind)
            } label: {
                figures.contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            if let label = card.signIn {
                CapsuleButton(action: signIn) {
                    Text(label)
                }
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(Spacing.card)
        .card()
    }

    private var figures: some View {
        VStack(alignment: .leading, spacing: 7) {
            HStack(spacing: 7) {
                PlanLogo(plan: card.source.kind, size: 18)
                Text(card.title)
                    .fontWeight(.semibold)
                    .lineLimit(1)
                    .layoutPriority(1)
                Text(card.meta)
                    .textCase(.uppercase)
                    .textStep(.small)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                Spacer()
                if !hasReset, let used = card.usedText {
                    Text(used)
                        .textStep(.detail, weight: .semibold)
                        .monospacedDigit()
                        .lineLimit(1)
                        .fixedSize()
                }
            }
            if !hasReset, card.usedText != nil {
                UsageBar(fraction: card.fraction, accent: card.source.kind.barColor)
            }
            if let caption = hasReset ? "Reset. Pull down to update." : card.caption {
                Text(caption)
                    .textStep(.note)
                    .foregroundStyle(.tertiary)
            }
        }
    }
}

/// Today's use by hour, stacked by plan.
private struct UsageTodayCard: View {
    let page: Overview

    private static let height: CGFloat = 68

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            CardTitle("Usage today")
            if let empty = page.empty {
                Text(empty)
                    .textStep(.note)
                    .foregroundStyle(.secondary)
            } else {
                chart
                legend
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(Spacing.card)
        .card()
    }

    private var chart: some View {
        HStack(alignment: .bottom, spacing: 3) {
            ForEach(page.hours, id: \.hour) { hour in
                column(hour)
            }
        }
    }

    private func column(_ hour: Hour) -> some View {
        VStack(spacing: 4) {
            // The first segment is the bottom one.
            VStack(spacing: 0) {
                ForEach(Array(hour.segments.enumerated().reversed()), id: \.offset) { _, segment in
                    Color(segment.color)
                        .frame(height: Self.height * segment.height)
                }
                if hour.segments.isEmpty {
                    Theme.track.frame(height: 3)
                }
            }
            .clipShape(RoundedRectangle(cornerRadius: 5))
            .frame(height: Self.height, alignment: .bottom)
            // Wider than its column, so it takes no room from the bars.
            Color.clear
                .frame(height: 12)
                .overlay {
                    if let label = hour.label {
                        Text(label)
                            .font(.system(size: 10))
                            .foregroundStyle(.secondary)
                            .fixedSize()
                    }
                }
        }
        .frame(maxWidth: .infinity)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(hour.help)
        .accessibilityHidden(hour.segments.isEmpty)
    }

    private var legend: some View {
        HStack(spacing: 14) {
            ForEach(page.legend, id: \.title) { entry in
                HStack(spacing: 5) {
                    Circle()
                        .fill(Color(entry.color))
                        .frame(width: 7, height: 7)
                    Text(entry.title)
                        .textStep(.small)
                }
            }
        }
    }
}

extension Color {
    /// A color from the bridge.
    init(_ color: Rgba) {
        self.init(.sRGB, red: color.red, green: color.green, blue: color.blue, opacity: color.alpha)
    }
}
