import SwiftUI

/// The daily budget: a column a day for one week, seen as use so far or as the
/// forecast for the days to come. Every figure is Rust's.
struct DailyBudgetCard: View {
    let model: AppModel
    let state: PlanState
    @AppStorage("forecast") private var forecast = false
    @State private var weekOffset: Int32 = 0
    /// The column tapped, whose day is described under the chart.
    @State private var selected: Int?

    var body: some View {
        if let chart = model.dailyChart(state.plan, weekOffset: weekOffset) {
            let forecasting = chart.canForecast && forecast
            VStack(alignment: .leading, spacing: 10) {
                header(chart, forecasting: forecasting)
                paging(chart)
                HStack(spacing: 0) {
                    // The seven columns stand for seven different days.
                    ForEach(Array(chart.columns.enumerated()), id: \.offset) { index, column in
                        Button {
                            selected = selected == index ? nil : index
                        } label: {
                            DayColumn(
                                column: column,
                                accent: state.plan.kind.barColor,
                                forecasting: forecasting,
                                selected: selected == index
                            )
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .accessibilityAddTraits(selected == index ? .isSelected : [])
                    }
                }
                if let selected, chart.columns.indices.contains(selected) {
                    detail(chart.columns[selected], forecasting: forecasting)
                }
                if let footer = chart.footer {
                    Text(footer)
                        .textStep(.detail)
                        .foregroundStyle(chart.tone.map { AnyShapeStyle($0.color) } ?? AnyShapeStyle(.secondary))
                }
            }
            .padding(Spacing.card)
            .card()
            .onChange(of: weekOffset) { selected = nil }
        }
    }

    private func detail(_ column: Column, forecasting: Bool) -> some View {
        let line = forecasting ? column.aheadDetail ?? column.detail : column.poured?.detail ?? column.detail
        return VStack(alignment: .leading, spacing: 2) {
            Text(column.title)
                .textStep(.detail, weight: .semibold)
            // A day still to come has nothing to say without a pace.
            Text(line ?? (column.future ? "No estimate yet" : "No reading for this day"))
                .textStep(.note)
                .foregroundStyle(.secondary)
        }
    }

    /// The title and allowance beside the two views, or above them when the
    /// line is too short for both.
    private func header(_ chart: DailyChart, forecasting: Bool) -> some View {
        ViewThatFits(in: .horizontal) {
            HStack(spacing: 7) {
                heading(chart)
                Spacer(minLength: 0)
                views(chart, forecasting: forecasting)
            }
            VStack(alignment: .leading, spacing: 7) {
                heading(chart)
                views(chart, forecasting: forecasting)
            }
        }
    }

    private func heading(_ chart: DailyChart) -> some View {
        HStack(spacing: 7) {
            CardTitle(chart.title)
                .lineLimit(1)
            if let allowance = chart.allowance {
                Text(allowance)
                    .textStep(.detail, weight: .semibold)
                    .monospacedDigit()
                    .lineLimit(1)
            }
        }
    }

    private func views(_ chart: DailyChart, forecasting: Bool) -> some View {
        HStack(spacing: 0) {
            view("Usage", selected: !forecasting) { forecast = false }
            view("Forecast", selected: forecasting) { forecast = true }
                .disabled(!chart.canForecast)
                .opacity(chart.canForecast ? 1 : 0.4)
        }
        .padding(2)
        .background(Theme.navButton, in: RoundedRectangle(cornerRadius: 9))
    }

    private func view(_ name: String, selected: Bool, choose: @escaping () -> Void) -> some View {
        Button(action: choose) {
            Text(name)
                .textStep(.note, weight: .semibold)
                .lineLimit(1)
                .fixedSize()
                .foregroundStyle(selected ? .primary : .secondary)
                .padding(.horizontal, 10)
                .padding(.vertical, 6)
                .background(
                    selected ? Theme.selectedSegment : .clear,
                    in: RoundedRectangle(cornerRadius: 7)
                )
                .tapMargin(9)
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(selected ? .isSelected : [])
    }

    private func paging(_ chart: DailyChart) -> some View {
        HStack {
            arrow("Previous week", image: "chevron.left", enabled: chart.canPrevious) {
                weekOffset -= 1
            }
            Spacer()
            Text(chart.range)
                .textStep(.detail, weight: .semibold)
                .lineLimit(1)
                .minimumScaleFactor(0.7)
            Spacer()
            arrow("Next week", image: "chevron.right", enabled: chart.canNext) {
                weekOffset += 1
            }
        }
    }

    private func arrow(
        _ name: String,
        image: String,
        enabled: Bool,
        turn: @escaping () -> Void
    ) -> some View {
        Button(action: turn) {
            Image(systemName: image)
                .textStep(.note, weight: .semibold)
                .frame(width: 44, height: 36)
                .background(Theme.navButton, in: RoundedRectangle(cornerRadius: 9))
                .tapMargin(4)
        }
        .buttonStyle(.plain)
        .disabled(!enabled)
        .opacity(enabled ? 1 : 0.4)
        .accessibilityLabel(name)
    }
}

/// One day: its bar over its figure and weekday, as `charts.slint` draws it.
private struct DayColumn: View {
    let column: Column
    let accent: Color
    let forecasting: Bool
    let selected: Bool

    private static let height: CGFloat = 72
    /// The stem's corners, which every fill in it has too.
    private static let shape = RoundedRectangle(cornerRadius: 6)
    /// The least a fill is drawn, so a small one still shows.
    private static let least: CGFloat = 6

    private var projecting: Bool {
        forecasting && column.ahead
    }

    private var poured: Poured? {
        forecasting ? nil : column.poured
    }

    private var dimmed: Double {
        guard column.future else { return 1 }
        return projecting || poured != nil ? 0.9 : 0.5
    }

    var body: some View {
        VStack(spacing: 4) {
            stem
            VStack(spacing: 1) {
                figure
                    .textStep(.small, weight: .semibold)
                    .monospacedDigit()
                    .lineLimit(1)
                    .minimumScaleFactor(0.6)
                    .frame(minHeight: 16)
                Text(column.weekday)
                    .lineLimit(1)
                    .textStep(.small, weight: .semibold)
                    .foregroundStyle(.secondary)
            }
            .opacity(dimmed)
        }
        .frame(maxWidth: .infinity)
        .accessibilityElement(children: .combine)
    }

    private var stem: some View {
        ZStack(alignment: .bottom) {
            Self.shape.fill(Theme.track)
            // The poured share goes first: today's reaches above its own use.
            if let poured, poured.fill > 0 {
                fill((poured.tone == .risk ? Theme.risk : Theme.warning).opacity(0.27), poured.fill)
            }
            if projecting, let covered = column.covered {
                Self.shape.fill((covered ? Theme.good : Theme.risk).opacity(0.27))
            }
            if column.fill > 0 {
                fill(accent.opacity(column.faded ? 0.45 : 1), column.fill)
            }
        }
        .frame(width: 16, height: Self.height)
        .overlay {
            if selected {
                Self.shape.strokeBorder(Theme.stemOutline)
            }
        }
    }

    /// A rounded part of the stem, up to `share` of it.
    private func fill(_ color: Color, _ share: Double) -> some View {
        Self.shape
            .fill(color)
            .frame(height: min(Self.height, max(Self.least, Self.height * share)))
    }

    @ViewBuilder
    private var figure: some View {
        if projecting {
            if let covered = column.covered {
                Image(systemName: covered ? "checkmark" : "xmark")
                    .foregroundStyle(covered ? Theme.good : Theme.risk)
                    .accessibilityLabel(covered ? "On track" : "At risk")
            } else {
                Text("—").foregroundStyle(.secondary)
            }
        } else if let poured, !poured.today {
            Text(poured.label).foregroundStyle(poured.tone.color)
        } else {
            // Blank for a day whose usage was never read.
            Text(column.used ?? " ")
        }
    }
}

extension Tone {
    var color: Color {
        switch self {
        case .good: Theme.good
        case .warning: Theme.warning
        case .risk: Theme.risk
        }
    }
}
