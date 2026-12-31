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
            VStack(alignment: .leading, spacing: Spacing.cardGap) {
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
            .padding(Spacing.page)
        }
        .refreshable { await model.refresh() }
        .sheet(isPresented: $addingKey) { AddKeyView(model: model) }
    }

    private func header(_ page: OpenRouterPage) -> some View {
        PageHeader(model: model, title: PlanKind.openrouter.name, pill: page.meta) {
            PlanLogo(plan: .openrouter, size: Spacing.logo)
        }
    }

    private func budget(_ page: OpenRouterPage) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            CardTitle(page.title)
            if let used = page.usedText {
                Text(used)
                    .textStep(.title, weight: .semibold)
                    .monospacedDigit()
            }
            if let fraction = page.fraction {
                UsageBar(fraction: fraction, accent: PlanKind.openrouter.barColor)
            }
            if let line = page.caption ?? page.noLimitText {
                Text(line)
                    .textStep(.note)
                    .foregroundStyle(.secondary)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(Spacing.card)
        .card()
    }

    private func stats(_ stats: [KeyStat]) -> some View {
        LazyVGrid(
            columns: [GridItem(.flexible(), spacing: Spacing.cardGap), GridItem(.flexible())],
            spacing: Spacing.cardGap
        ) {
            ForEach(stats, id: \.title) { stat in
                VStack(alignment: .leading, spacing: 3) {
                    CardTitle(stat.title)
                        .lineLimit(1)
                        .minimumScaleFactor(0.7)
                    Text(stat.value)
                        .textStep(.body, weight: .semibold)
                        .monospacedDigit()
                        .lineLimit(1)
                        .minimumScaleFactor(0.7)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(10)
                .card()
            }
        }
    }

    @ViewBuilder
    private func models(_ page: OpenRouterPage) -> some View {
        if let title = page.modelsTitle {
            VStack(alignment: .leading, spacing: 8) {
                CardTitle(title)
                ForEach(page.models, id: \.name) { line in
                    row(line)
                }
                if let toggle = page.toggleLabel {
                    Button {
                        showAll.toggle()
                    } label: {
                        Text(toggle).tapMargin(15)
                    }
                    .textStep(.note, weight: .semibold)
                    .foregroundStyle(.primary)
                }
            }
            .padding(Spacing.card)
            .card()
        }
    }

    private func row(_ line: ModelLine) -> some View {
        VStack(alignment: .leading, spacing: 3) {
            HStack(spacing: 6) {
                Text(line.name)
                    .lineLimit(1)
                    .truncationMode(.middle)
                if let tag = line.tag {
                    Text(tag)
                        .textStep(.small)
                        .foregroundStyle(.secondary)
                }
                Spacer()
                Text(line.costText)
                    .fontWeight(.semibold)
                    .monospacedDigit()
                    .lineLimit(1)
                    .fixedSize()
            }
            .textStep(.detail)
            UsageBar(fraction: line.fraction, accent: PlanKind.openrouter.barColor)
        }
    }

    private func footer(_ page: OpenRouterPage) -> some View {
        VStack(alignment: .leading, spacing: 7) {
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
        .textStep(.note)
        .foregroundStyle(.secondary)
    }
}
