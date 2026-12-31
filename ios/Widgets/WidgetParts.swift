import SwiftUI
import WidgetKit

/// Why a plan has no figures to draw, in the words a widget says it.
enum PlanStatus {
    case off
    case signedOut
    case noData
    case reset
    case ready(SharedSnapshot.Figures)

    init(_ figures: SharedSnapshot.Figures?, now: Date) {
        guard let figures else {
            self = .signedOut
            return
        }
        if figures.off == true {
            self = .off
        } else if !figures.signedIn {
            self = .signedOut
        } else if figures.usedPercent == nil {
            self = .noData
        } else if ResetCaption.hasReset(figures.resetsAt, now: now) {
            self = .reset
        } else {
            self = .ready(figures)
        }
    }

    var message: String {
        switch self {
        case .off: "Turned off in TokenMon"
        case .signedOut: "Sign in with TokenMon"
        case .noData: "Open TokenMon to load usage"
        case .reset: "Reset. Open TokenMon to update"
        case .ready: ""
        }
    }

    /// The same in the few words the line above the clock has room for.
    var short: String {
        switch self {
        case .off: "turned off"
        case .signedOut: "sign in"
        case .noData, .reset, .ready: "open TokenMon"
        }
    }
}

/// The provider's mark and name.
struct WidgetHeader: View {
    let plan: PlanKind

    var body: some View {
        HStack(spacing: 6) {
            PlanLogo(plan: plan, size: 18)
            Text(plan.name)
                .font(.system(size: 13, weight: .semibold))
                .lineLimit(1)
        }
    }
}

/// What a widget says in place of figures.
struct WidgetMessage: View {
    let text: String

    var body: some View {
        Text(text)
            .font(.system(size: 13))
            .foregroundStyle(.secondary)
    }
}

/// A share used as the widgets write it.
func percentText(_ value: Double) -> String {
    "\(value.formatted(.number.precision(.fractionLength(0))))%"
}

extension View {
    /// The widget's ground, ink and the app's Light mode switch.
    func widgetCard(light: Bool) -> some View {
        frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            .panelInk()
            .containerBackground(Theme.card, for: .widget)
            .environment(\.colorScheme, Appearance.scheme(light: light))
    }
}
