import SwiftUI

/// The top of a page: its mark and name, then the gear.
struct PageHeader<Mark: View>: View {
    let model: AppModel
    let title: String
    /// Words after the name, such as a plan's.
    var pill: String?
    @ViewBuilder let mark: Mark

    var body: some View {
        HStack(spacing: 8) {
            mark
            Text(title)
                .textStep(.title, weight: .semibold)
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
                    .textStep(.body)
                    .foregroundStyle(.secondary)
                    .frame(width: 44, height: 44)
                    .contentShape(Rectangle())
            }
            // A full-size target that adds no height to the header.
            .padding(.vertical, -8)
            .accessibilityLabel("Settings")
        }
    }
}
