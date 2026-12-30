import SwiftUI

/// One plan's usage.
struct PlanView: View {
    let model: AppModel
    let state: PlanState

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                header
                if state.signedIn {
                    usage
                    footer
                } else {
                    signedOut
                }
            }
            .padding(16)
        }
        .refreshable { await model.refresh() }
    }

    private var header: some View {
        HStack(spacing: 12) {
            PlanLogo(plan: state.plan.kind)
            Text(state.plan.kind.name)
                .font(.title2.bold())
            if let planName = state.planName {
                Text(planName)
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
            }
            Spacer()
            if model.isRefreshing {
                ProgressView()
            }
        }
    }

    @ViewBuilder
    private var usage: some View {
        if let error = state.error {
            Text(error)
                .font(.footnote)
                .foregroundStyle(Theme.risk)
        }
        if state.limits.isEmpty {
            Text(model.isRefreshing ? "Loading usage…" : "No usage yet. Pull to refresh.")
                .foregroundStyle(.secondary)
        } else {
            // A window can end while the page is open.
            TimelineView(.everyMinute) { timeline in
                windows(at: timeline.date)
            }
        }
    }

    @ViewBuilder
    private func windows(at now: Date) -> some View {
        VStack(spacing: 0) {
            ForEach(state.limits, id: \.label) { limit in
                LimitRow(limit: limit, accent: state.plan.kind.barColor, now: now)
            }
        }
        .card()
        // The breakdown is of the pool's week, so it ends with it.
        let weekEnded = state.limits.contains {
            $0.weekly && ResetCaption.hasReset($0.resetsAt, now: now)
        }
        if !weekEnded {
            DailyBudgetCard(model: model, state: state)
                .id(state.plan)
        }
        if !state.breakdown.isEmpty, !weekEnded {
            breakdown
        }
    }

    private var breakdown: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("Usage breakdown")
                .font(.footnote.weight(.semibold))
                .foregroundStyle(.secondary)
            ForEach(state.breakdown, id: \.name) { share in
                LabeledContent(share.name) {
                    Text("\(share.percent, format: .number.precision(.fractionLength(0)))%")
                        .monospacedDigit()
                }
            }
        }
        .padding(16)
        .card()
    }

    private var footer: some View {
        VStack(alignment: .leading, spacing: 8) {
            if let updatedAt = state.updatedAt {
                let date = Date(timeIntervalSince1970: TimeInterval(updatedAt))
                Text("Updated \(date, format: .relative(presentation: .named))")
            }
            if let email = state.email {
                Text(email)
            }
            Button("Sign Out", role: .destructive) { model.signOut(state.plan) }
        }
        .font(.footnote)
        .foregroundStyle(.secondary)
    }

    private var signedOut: some View {
        VStack(alignment: .leading, spacing: 12) {
            if let error = state.error {
                Text(error)
                    .font(.footnote)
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
        hasReset ? "Reset. Pull down to update." : ResetCaption.text(for: limit.resetsAt, now: now)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                Text(limit.label)
                    .fontWeight(.semibold)
                Spacer()
                if !hasReset {
                    Text("\(limit.usedPercent, format: .number.precision(.fractionLength(0)))% Used")
                        .monospacedDigit()
                }
            }
            if !hasReset {
                UsageBar(usedPercent: limit.usedPercent, accent: accent)
            }
            if let caption {
                Text(caption)
                    .font(.footnote)
                    .foregroundStyle(.tertiary)
            }
        }
        .padding(16)
    }
}

/// The share of a window used.
private struct UsageBar: View {
    let usedPercent: Double
    let accent: Color

    var body: some View {
        GeometryReader { geometry in
            ZStack(alignment: .leading) {
                Capsule().fill(Theme.track)
                Capsule()
                    .fill(accent)
                    .frame(width: geometry.size.width * min(max(usedPercent / 100, 0), 1))
            }
        }
        .frame(height: 8)
        .accessibilityHidden(true)
    }
}
