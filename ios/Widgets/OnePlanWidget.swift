import AppIntents
import SwiftUI
import WidgetKit

/// The plan a widget shows. Raw values are the snapshot's provider ids.
enum WidgetPlan: String, AppEnum {
    case claude
    case chatgpt
    case grok

    static let typeDisplayRepresentation: TypeDisplayRepresentation = "Plan"
    static let caseDisplayRepresentations: [WidgetPlan: DisplayRepresentation] = [
        .claude: "Claude",
        .chatgpt: "ChatGPT",
        .grok: "Grok",
    ]

    var kind: PlanKind {
        switch self {
        case .claude: .claude
        case .chatgpt: .chatgpt
        case .grok: .grok
        }
    }
}

/// The widget's one setting.
struct OnePlanIntent: WidgetConfigurationIntent {
    static let title: LocalizedStringResource = "Plan"

    @Parameter(title: "Plan", default: .claude)
    var plan: WidgetPlan
}

struct OnePlanEntry: TimelineEntry {
    let date: Date
    let plan: WidgetPlan
    /// `nil` until the app has written a snapshot.
    let figures: SharedSnapshot.Figures?
    /// The app's Light mode switch.
    let light: Bool
}

/// Reads the snapshot. It makes no request: only the app talks to providers.
struct OnePlanProvider: AppIntentTimelineProvider {
    func placeholder(in _: Context) -> OnePlanEntry {
        OnePlanEntry(date: .now, plan: .claude, figures: nil, light: Appearance.isLight)
    }

    func snapshot(for configuration: OnePlanIntent, in _: Context) async -> OnePlanEntry {
        entry(configuration.plan, at: .now)
    }

    func timeline(for configuration: OnePlanIntent, in _: Context) async -> Timeline<OnePlanEntry> {
        let now = Date.now
        var entries = [entry(configuration.plan, at: now)]
        // Redraws when the window resets, so old figures do not pass as current.
        if let resetsAt = entries[0].figures?.resetsAt {
            let reset = Date(timeIntervalSince1970: TimeInterval(resetsAt))
            if reset > now {
                entries.append(entry(configuration.plan, at: reset))
            }
        }
        return Timeline(entries: entries, policy: .after(now.addingTimeInterval(30 * 60)))
    }

    private func entry(_ plan: WidgetPlan, at date: Date) -> OnePlanEntry {
        let figures = SharedSnapshot.read()?.plans.first { $0.plan == plan.rawValue }
        return OnePlanEntry(date: date, plan: plan, figures: figures, light: Appearance.isLight)
    }
}

struct OnePlanView: View {
    let entry: OnePlanEntry

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 6) {
                PlanLogo(plan: entry.plan.kind, size: 18)
                Text(entry.plan.kind.name)
                    .font(.system(size: 13, weight: .semibold))
            }
            Spacer(minLength: 0)
            if entry.figures?.off == true {
                message("Turned off in TokenMon")
            } else if let figures = entry.figures, figures.signedIn, let used = figures.usedPercent {
                if ResetCaption.hasReset(figures.resetsAt, now: entry.date) {
                    message("Reset. Open TokenMon to update")
                } else {
                    usage(figures, used: used)
                }
            } else if entry.figures?.signedIn == true {
                message("Open TokenMon to load usage")
            } else {
                message("Sign in with TokenMon")
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
        .panelInk()
        .containerBackground(Theme.card, for: .widget)
    }

    @ViewBuilder
    private func message(_ text: String) -> some View {
        Text(text)
            .font(.system(size: 13))
            .foregroundStyle(.secondary)
        Spacer(minLength: 0)
    }

    @ViewBuilder
    private func usage(_ figures: SharedSnapshot.Figures, used: Double) -> some View {
        Text("\(used, format: .number.precision(.fractionLength(0)))%")
            .font(.system(size: 34, weight: .bold))
            .monospacedDigit()
        ProgressView(value: min(max(used / 100, 0), 1))
            .tint(entry.plan.kind.barColor)
        if let label = figures.label {
            Text(label)
                .font(.system(size: 13, weight: .semibold))
        }
        Group {
            if let reset = ResetCaption.day(for: figures.resetsAt) {
                Text(reset)
                    .foregroundStyle(.tertiary)
            }
            if let updatedAt = figures.updatedAt {
                Text("Updated \(ResetCaption.time(updatedAt, now: entry.date))")
            }
        }
        .font(.system(size: 11))
        .foregroundStyle(.secondary)
        .lineLimit(1)
        .minimumScaleFactor(0.8)
    }
}

struct OnePlanWidget: Widget {
    var body: some WidgetConfiguration {
        AppIntentConfiguration(kind: "OnePlan", intent: OnePlanIntent.self, provider: OnePlanProvider()) { entry in
            OnePlanView(entry: entry)
                .environment(\.colorScheme, Appearance.scheme(light: entry.light))
        }
        .configurationDisplayName("One plan")
        .description("How much of a plan's weekly limit you have used.")
        .supportedFamilies([.systemSmall])
    }
}

@main
struct TokenMonWidgets: WidgetBundle {
    var body: some Widget {
        OnePlanWidget()
    }
}
