import SwiftUI

/// The `OpenRouter` page: the key's credit budget, spend and models. Every
/// figure and title is Rust's.
struct OpenRouterView: View {
    let model: AppModel
    @State private var showAll = false
    @State private var addingKey = false

    var body: some View {
        let page = model.openRouter(showAll: showAll)
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                header(page)
                if let message = page.message {
                    Text(message)
                        .foregroundStyle(.secondary)
                }
                if !page.stats.isEmpty {
                    budget(page)
                    stats(page.stats)
                    models(page)
                }
                footer(page)
            }
            .padding(16)
        }
        .refreshable { await model.refresh() }
        .sheet(isPresented: $addingKey) { AddKeyView(model: model) }
    }

    private func header(_ page: OpenRouterPage) -> some View {
        HStack(spacing: 12) {
            PlanLogo(plan: .openrouter)
            Text(PlanKind.openrouter.name)
                .font(.title2.bold())
            if let meta = page.meta {
                Text(meta)
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
            }
            Spacer()
            if model.isRefreshing {
                ProgressView()
            }
        }
    }

    private func budget(_ page: OpenRouterPage) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            CardTitle(page.title)
            if let used = page.usedText {
                Text(used)
                    .font(.title3.bold())
                    .monospacedDigit()
            }
            if let fraction = page.fraction {
                UsageBar(fraction: fraction, accent: PlanKind.openrouter.barColor)
            }
            if let line = page.caption ?? page.noLimitText {
                Text(line)
                    .font(.footnote)
                    .foregroundStyle(.secondary)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(16)
        .card()
    }

    private func stats(_ stats: [KeyStat]) -> some View {
        LazyVGrid(columns: [GridItem(.flexible()), GridItem(.flexible())], spacing: 8) {
            ForEach(stats, id: \.title) { stat in
                VStack(alignment: .leading, spacing: 4) {
                    CardTitle(stat.title)
                    Text(stat.value)
                        .font(.headline)
                        .monospacedDigit()
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(12)
                .card()
            }
        }
    }

    @ViewBuilder
    private func models(_ page: OpenRouterPage) -> some View {
        if let title = page.modelsTitle {
            VStack(alignment: .leading, spacing: 10) {
                CardTitle(title)
                ForEach(page.models, id: \.name) { line in
                    row(line)
                }
                if let toggle = page.toggleLabel {
                    Button(toggle) { showAll.toggle() }
                        .font(.footnote.weight(.semibold))
                }
            }
            .padding(16)
            .card()
        }
    }

    private func row(_ line: ModelLine) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack(spacing: 6) {
                Text(line.name)
                    .lineLimit(1)
                    .truncationMode(.middle)
                if let tag = line.tag {
                    Text(tag)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
                Spacer()
                Text(line.costText)
                    .monospacedDigit()
            }
            .font(.subheadline)
            UsageBar(fraction: line.fraction, accent: PlanKind.openrouter.barColor)
        }
    }

    private func footer(_ page: OpenRouterPage) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            if let stale = page.stale {
                Text(stale)
                    .foregroundStyle(Theme.risk)
            }
            if page.keySaved {
                HStack {
                    Text("API key saved")
                    Spacer()
                    SignOutButton { model.removeKey() }
                }
            }
            if page.needsKey {
                AddKeyButton { addingKey = true }
            }
        }
        .font(.footnote)
        .foregroundStyle(.secondary)
    }
}
