import AppIntents
import SwiftUI
import WidgetKit

// What the widgets share: the plan setting and the times to redraw. They read
// the snapshot and make no request, since only the app talks to providers.

/// The plan a widget shows. Raw values are the snapshot's provider ids.
enum WidgetPlan: String, AppEnum, CaseIterable {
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

/// A widget's one setting. Placed widgets store it under this type's name.
struct OnePlanIntent: WidgetConfigurationIntent {
    static let title: LocalizedStringResource = "Plan"

    @Parameter(title: "Plan", default: .claude)
    var plan: WidgetPlan
}

/// The snapshot as of one moment.
struct SnapshotEntry: TimelineEntry {
    let date: Date
    /// The plan the widget is set to.
    var plan = WidgetPlan.claude
    /// `nil` until the app has written a snapshot.
    let snapshot: SharedSnapshot?
    /// The app's Light mode switch.
    let light: Bool

    var figures: SharedSnapshot.Figures? {
        snapshot?.plans.first { $0.plan == plan.rawValue }
    }
}

enum Timelines {
    /// Countdowns move in these steps.
    private static let step: TimeInterval = 5 * 60
    /// How far ahead entries are laid out, should iOS delay the next reload.
    private static let span: TimeInterval = 6 * 60 * 60
    private static let reload: TimeInterval = 30 * 60

    static func entry(_ plan: WidgetPlan, at date: Date = .now) -> SnapshotEntry {
        SnapshotEntry(date: date, plan: plan, snapshot: SharedSnapshot.read(), light: Appearance.isLight)
    }

    /// Entries for the coming hours, with one at every reset and at every end
    /// of an advice, so old figures do not pass as current.
    static func timeline(_ plan: WidgetPlan) -> Timeline<SnapshotEntry> {
        let now = Date.now
        let first = entry(plan, at: now)
        let ends = (first.snapshot?.plans ?? []).flatMap { figures in
            [figures.resetsAt, figures.advice?.validUntil, figures.pace?.until]
                + (figures.windows ?? []).map(\.resetsAt)
        } + (first.snapshot?.cards ?? []).map(\.resetsAt) + [first.snapshot?.today?.until]
        var dates = Set(stride(from: 0, through: span, by: step).map { now.addingTimeInterval($0) })
        for end in ends.compactMap(\.self) {
            let moment = Date(timeIntervalSince1970: TimeInterval(end))
            if moment > now, moment < now.addingTimeInterval(span) {
                dates.insert(moment)
            }
        }
        let entries = dates.sorted().map {
            SnapshotEntry(date: $0, plan: plan, snapshot: first.snapshot, light: first.light)
        }
        return Timeline(entries: entries, policy: .after(now.addingTimeInterval(reload)))
    }
}

/// Entries for a widget set to a plan.
struct PlanProvider: AppIntentTimelineProvider {
    func placeholder(in _: Context) -> SnapshotEntry {
        SnapshotEntry(date: .now, snapshot: nil, light: Appearance.isLight)
    }

    func snapshot(for configuration: OnePlanIntent, in _: Context) async -> SnapshotEntry {
        Timelines.entry(configuration.plan)
    }

    func timeline(for configuration: OnePlanIntent, in _: Context) async -> Timeline<SnapshotEntry> {
        Timelines.timeline(configuration.plan)
    }
}

/// Entries for a widget that shows every plan.
struct AllPlansProvider: TimelineProvider {
    func placeholder(in _: Context) -> SnapshotEntry {
        SnapshotEntry(date: .now, snapshot: nil, light: Appearance.isLight)
    }

    func getSnapshot(in _: Context, completion: @escaping (SnapshotEntry) -> Void) {
        completion(Timelines.entry(.claude))
    }

    func getTimeline(in _: Context, completion: @escaping (Timeline<SnapshotEntry>) -> Void) {
        completion(Timelines.timeline(.claude))
    }
}
