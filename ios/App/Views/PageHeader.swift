import SwiftUI

/// The top of a page: its mark and name, then the gear.
struct PageHeader<Mark: View>: View {
    let model: AppModel
    let title: String
    /// Words after the name, such as a plan's.
    var pill: String?
    @ViewBuilder let mark: Mark

    var body: some View {
        HStack(spacing: 10) {
            mark
            Text(title)
                .font(.title3.weight(.semibold))
                .lineLimit(1)
                .layoutPriority(1)
            if let pill {
                Pill(text: pill)
            }
            Spacer(minLength: 0)
            if model.isRefreshing {
                ProgressView()
            }
            NavigationLink {
                SettingsView(model: model)
            } label: {
                Image(systemName: "gearshape")
                    .font(.body)
                    .foregroundStyle(.secondary)
                    .frame(width: 36, height: 36)
                    .contentShape(Rectangle())
            }
            .accessibilityLabel("Settings")
        }
    }
}
