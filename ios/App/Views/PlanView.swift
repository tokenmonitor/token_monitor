import SwiftUI

/// One plan's usage.
struct PlanView: View {
    let model: AppModel
    let state: PlanState

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: Spacing.cardGap) {
                header
                if state.signedIn {
                    usage
                    footer
                } else {
                    signedOut
                }
            }
            .padding(Spacing.page)
        }
        .refreshable { await model.refresh() }
    }

    private var header: some View {
        PageHeader(model: model, title: state.plan.kind.name, pill: state.planName) {
            PlanLogo(plan: state.plan.kind, size: Spacing.logo)
        }
    }

    @ViewBuilder
    private var usage: some View {
        if let error = state.error {
            Text(error)
                .textStep(.note)
                .foregroundStyle(Theme.risk)
        }
        if state.limits.isEmpty {
            Text(model.isRefreshing ? "Loading usage…" : "No usage yet. Pull to refresh.")
                .foregroundStyle(.secondary)
        } else {
            // A window can end while the page is open.
            TimelineView(.everyMinute) { timeline in
                VStack(alignment: .leading, spacing: Spacing.cardGap) {
                    windows(at: timeline.date)
                }
            }
        }
    }

    @ViewBuilder
    private func windows(at now: Date) -> some View {
        // Read on each tick: a countdown's words change with the minute.
        let limits = model.limits(state.plan)
        VStack(alignment: .leading, spacing: 0) {
            if let title = state.poolTitle {
                CardTitle(title)
                    .padding([.horizontal, .top], Spacing.card)
            }
            ForEach(limits, id: \.label) { limit in
                LimitRow(limit: limit, accent: state.plan.kind.barColor, now: now)
            }
        }
        .card()
        // The breakdown is of the pool's week, so it ends with it.
        let weekEnded = limits.contains {
            $0.weekly && ResetCaption.hasReset($0.resetsAt, now: now)
        }
        // The breakdown goes above the budget, as on the Mac.
        if let breakdown = state.breakdown, !weekEnded {
            BreakdownCard(breakdown: breakdown)
        }
        if !weekEnded {
            DailyBudgetCard(model: model, state: state)
                .id(state.plan)
        }
    }

    private var footer: some View {
        VStack(alignment: .leading, spacing: 7) {
            if let resets = state.resets {
                ResetsAvailablePill(resets: resets)
            }
            HStack(alignment: .bottom, spacing: 10) {
                VStack(alignment: .leading, spacing: 3) {
                    if let updatedAt = state.updatedAt {
                        let date = Date(timeIntervalSince1970: TimeInterval(updatedAt))
                        Text("Updated \(date, format: .relative(presentation: .named))")
                    }
                    if let email = state.email {
                        Text(email)
                            .lineLimit(1)
                            .truncationMode(.middle)
                    }
                }
                Spacer(minLength: 0)
                SignOutButton { model.signOut(state.plan) }
            }
        }
        .textStep(.note)
        .foregroundStyle(.secondary)
    }

    private var signedOut: some View {
        VStack(alignment: .leading, spacing: 10) {
            if let error = state.error {
                Text(error)
                    .textStep(.note)
                    .foregroundStyle(Theme.risk)
            }
            Text("Sign in to see your \(state.plan.kind.limitsName).")
                .foregroundStyle(.secondary)
            Button("Sign In") { model.startSignIn(state.plan) }
                .buttonStyle(.borderedProminent)
                .tint(Theme.action)
        }
    }
}

/// One rate-limit window: its name, share used, bar and reset.
private struct LimitRow: View {
    let limit: Limit
    let accent: Color
    let now: Date

    private var hasReset: Bool {
        ResetCaption.hasReset(limit.resetsAt, now: now)
    }

    private var caption: String? {
        hasReset ? "Reset. Pull down to update." : limit.caption
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 7) {
            HStack {
                Text(limit.label)
                    .fontWeight(.semibold)
                    .lineLimit(1)
                    .minimumScaleFactor(0.7)
                Spacer()
                if !hasReset {
                    Text("\(limit.usedPercent, format: .number.precision(.fractionLength(0)))% Used")
                        .fontWeight(.semibold)
                        .monospacedDigit()
                }
            }
            if !hasReset {
                UsageBar(fraction: limit.usedPercent / 100, accent: accent)
            }
            if let caption {
                Text(caption)
                    .textStep(.note)
                    .foregroundStyle(.tertiary)
            }
        }
        .padding(Spacing.card)
    }
}

/// The share of a limit used, from 0 to 1.
struct UsageBar: View {
    let fraction: Double
    let accent: Color

    var body: some View {
        GeometryReader { geometry in
            ZStack(alignment: .leading) {
                Capsule().fill(Theme.track)
                Capsule()
                    .fill(accent)
                    .frame(width: geometry.size.width * min(max(fraction, 0), 1))
            }
        }
        .frame(height: 8)
        .accessibilityHidden(true)
    }
}
